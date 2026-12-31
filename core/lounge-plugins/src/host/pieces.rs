//! An answer handed to a plugin a piece at a time. A thread reads the body as it arrives and
//! the call takes each piece when it asks, so only a few pieces are ever held.

use super::{hand_back, State, NOT_WANTED};
use crate::api::{self, HttpRequest};
use crate::host::Services;
use crate::http::{failed_reading, not_unpacked, oversized, timed_out, unpacking_failure, Opened, Refusal};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wasmi::Caller;

/// How many pieces may wait for the plugin before the thread stops reading ahead.
const AHEAD: usize = 16;
/// How long the call waits past the request's own time for the thread to say how it went.
const GRACE: Duration = Duration::from_millis(250);
/// How often a wait looks whether the call's answer is still wanted.
const LOOK: Duration = Duration::from_millis(200);
/// How many of a call's reading threads may still be running when it opens another answer. A
/// thread whose answer was let go runs on until its server sends or the call's time is up.
const MOST_READING: usize = 4;

/// An answer's status and headers.
type Head = (u16, BTreeMap<String, String>);

/// What the reading thread sends to the call.
enum Sent {
    Head(u16, BTreeMap<String, String>),
    /// A piece with [api::PIECE_MORE] before it, as the plugin is handed it.
    Piece(Vec<u8>),
    End,
    Failed(Failure),
    /// The service only fetches whole answers.
    NotOffered,
}

/// Why an answer has no more to hand over. It is put in words on the call's own thread.
enum Failure {
    Refused(Refusal),
    /// Reading the body from the address named failed.
    Reading(std::io::Error, String),
    /// The body from the address named is a gzip file that does not unpack, and how it failed.
    NotUnpacked(String, String),
    /// The body from the address named is more than a call may read in pieces.
    TooLarge(String, u64),
    /// What the call read in pieces before left too little for this answer.
    Spent,
    Budget,
    /// Nothing is being read, or the thread that read is gone.
    Gone(&'static str),
}

impl Failure {
    fn worded(self) -> Refusal {
        match self {
            Failure::Refused(refusal) => refusal,
            Failure::Reading(e, named) => failed_reading(e, &named),
            Failure::NotUnpacked(named, _) => not_unpacked(&named),
            Failure::TooLarge(named, most) => oversized(&named, most),
            Failure::Spent => Refusal::plain(format!("The plugin has been handed {}.", api::PIECES_SPENT)),
            Failure::Budget => super::budget_spent(),
            Failure::Gone(why) => Refusal::plain(why.into()),
        }
    }
}

const STOPPED_ARRIVING: &str = "The answer stopped arriving.";

/// The answer a call is reading in pieces. Letting go of it stops the thread at its next piece.
pub(super) struct Pieces {
    from: Receiver<Sent>,
}

/// Starts reading the answer to `request` for the call, which has let go of any it was reading.
/// Returns the answer's head, or nothing where the service only fetches whole answers.
pub(super) fn open(caller: &mut Caller<'_, State>, request: &HttpRequest, asked: api::InPieces) -> Option<Result<Head, Refusal>> {
    let st = caller.data_mut();
    // Each thread holds the count for as long as it runs.
    if Arc::strong_count(&st.pieces_reading) > MOST_READING {
        return Some(Err(super::budget_spent()));
    }
    let (to, from) = sync_channel(AHEAD);
    let reading = Reading {
        services: Arc::clone(&st.services),
        plugin: st.plugin.clone(),
        request: request.clone(),
        unpacked: asked.unpacked,
        as_it_comes: asked.as_it_comes,
        until: st.deadline,
        left: st.pieces_left,
        most: st.pieces_bytes,
        to,
        _running: Arc::clone(&st.pieces_reading),
    };
    if std::thread::Builder::new().name("plugin-pieces".into()).spawn(move || reading.run()).is_err() {
        return Some(Err(Refusal::plain("The TV could not start reading the answer.".into())));
    }
    let pieces = Pieces { from };
    match pieces.from.recv_timeout(Duration::from_millis(u64::from(request.timeout_ms)) + GRACE) {
        Ok(Sent::Head(status, headers)) => {
            st.pieces = Some(pieces);
            Some(Ok((status, headers)))
        }
        Ok(Sent::NotOffered) => None,
        Ok(Sent::Failed(failure)) => Some(Err(failure.worded())),
        Ok(Sent::Piece(_) | Sent::End) | Err(RecvTimeoutError::Disconnected) => Some(Err(Failure::Gone(STOPPED_ARRIVING).worded())),
        Err(RecvTimeoutError::Timeout) => Some(Err(timed_out(&request.url))),
    }
}

/// Answers a read of [api::PIECE_SETTING]: the next piece, the end, or why there is no more.
/// Only the time spent waiting for a piece counts against the call's fetch budget.
pub(super) fn next(caller: &mut Caller<'_, State>) -> Result<i64, wasmi::Error> {
    let began = Instant::now();
    let sent = loop {
        let st = caller.data();
        let Some(pieces) = &st.pieces else { break Sent::Failed(Failure::Gone("No answer is being read in pieces.")) };
        if st.stopped() {
            return Err(wasmi::Error::new(NOT_WANTED));
        }
        let left = st.fetch_left.saturating_sub(began.elapsed()).min(st.deadline.saturating_duration_since(Instant::now()));
        if left.is_zero() {
            break Sent::Failed(Failure::Budget);
        }
        match pieces.from.recv_timeout(left.min(LOOK)) {
            Ok(sent) => break sent,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Sent::Failed(Failure::Gone(STOPPED_ARRIVING)),
        }
    };
    let st = caller.data_mut();
    st.fetch_left = st.fetch_left.saturating_sub(began.elapsed());
    match sent {
        Sent::Piece(piece) => {
            st.pieces_left = st.pieces_left.saturating_sub(piece.len() as u64 - 1);
            hand_back(caller, &piece)
        }
        Sent::End => {
            st.pieces = None;
            hand_back(caller, &[api::PIECE_END])
        }
        Sent::Failed(failure) => {
            st.pieces = None;
            if let Failure::NotUnpacked(_, how) = &failure {
                st.services.log(&st.plugin, api::LOG_WARN, &format!("a gzip file did not unpack: {how}"));
            }
            let refusal = failure.worded();
            if refusal.spoken != refusal.english && !st.refused.contains(&refusal) {
                st.refused.push(refusal.clone());
            }
            let mut told = vec![api::PIECE_FAILED];
            told.extend_from_slice(refusal.english.as_bytes());
            hand_back(caller, &told)
        }
        Sent::Head(..) | Sent::NotOffered => {
            st.pieces = None;
            hand_back(caller, &[api::PIECE_FAILED])
        }
    }
}

/// What the thread reads an answer with.
struct Reading {
    services: Arc<dyn Services>,
    plugin: String,
    request: HttpRequest,
    unpacked: bool,
    /// Whether a piece is sent on as soon as it holds some bytes, not once it is full.
    as_it_comes: bool,
    /// When the call ends, whatever has been read by then.
    until: Instant,
    /// The bytes the call may still be handed in pieces, of the `most` a call may.
    left: u64,
    most: u64,
    to: SyncSender<Sent>,
    /// Counts this thread among the call's for as long as it runs.
    _running: Arc<()>,
}

impl Reading {
    /// Asks, says how the answer began, then sends its body on a piece at a time. It ends when
    /// the body does, when the call has let go, or when the call may be handed no more.
    fn run(self) {
        // One byte more than the call may have tells a body too large from one of just that size.
        let opened = match self.services.fetch_open(&self.plugin, &self.request, self.until, self.most + 1) {
            None => return drop(self.to.send(Sent::NotOffered)),
            Some(Err(refusal)) => return drop(self.to.send(Sent::Failed(Failure::Refused(refusal)))),
            Some(Ok(opened)) => opened,
        };
        let Opened { status, headers, named, body } = opened;
        if self.to.send(Sent::Head(status, headers)).is_err() {
            return;
        }
        let _ = self.to.send(self.pieces(body, &named));
    }

    /// Sends the pieces of `body` and returns what to send last. A send that fails means the
    /// call has let go.
    fn pieces(&self, body: Box<dyn Read + Send>, named: &str) -> Sent {
        let from_server = Arc::new(AtomicBool::new(false));
        let body = FromServer { body, failed: Arc::clone(&from_server), until: self.until };
        // A failure the server's bytes did not bring is one of unpacking them.
        let failed = |e: std::io::Error| {
            let ours = self.unpacked && !from_server.load(Ordering::Relaxed);
            let how = if ours { Some(e.to_string()) } else { unpacking_failure(&e) };
            Sent::Failed(how.map_or_else(|| Failure::Reading(e, named.into()), |how| Failure::NotUnpacked(named.into(), how)))
        };
        let mut body: Box<dyn Read> = if self.unpacked {
            match unpacking(body) {
                Ok(body) => body,
                Err(e) => return failed(e),
            }
        } else {
            Box::new(body)
        };
        let mut left = self.left;
        loop {
            if left == 0 {
                return match body.read(&mut [0u8]) {
                    Ok(0) => Sent::End,
                    // The answer alone is more than a call may read, or what was read before it left it too little.
                    Ok(_) if self.left == self.most => Sent::Failed(Failure::TooLarge(named.into(), self.most)),
                    Ok(_) => Sent::Failed(Failure::Spent),
                    Err(e) => failed(e),
                };
            }
            let want = left.min(api::PIECE_BYTES as u64);
            let mut piece = Vec::with_capacity(want as usize + 1);
            piece.push(api::PIECE_MORE);
            // What was read before a failure is handed over before it.
            let read = if self.as_it_comes { read_some(&mut body, want, &mut piece) } else { body.by_ref().take(want).read_to_end(&mut piece) };
            let got = piece.len() as u64 - 1;
            left -= got;
            if got > 0 && self.to.send(Sent::Piece(piece)).is_err() {
                return Sent::End;
            }
            // A piece sent as it comes may be short of full with more to follow.
            let ended = if self.as_it_comes { got == 0 } else { got < want };
            match read {
                Err(e) => return failed(e),
                Ok(_) if ended => return Sent::End,
                Ok(_) => {}
            }
        }
    }
}

/// Adds to `piece` what one read of `body` gives, up to `want` bytes. Nothing added is the
/// body's end.
fn read_some(body: &mut dyn Read, want: u64, piece: &mut Vec<u8>) -> std::io::Result<usize> {
    let held = piece.len();
    piece.resize(held + want as usize, 0);
    let read = loop {
        match body.read(&mut piece[held..]) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            read => break read,
        }
    };
    piece.truncate(held + *read.as_ref().unwrap_or(&0));
    piece.shrink_to_fit();
    read
}

/// The body as the server sends it, noting a failure to read it. Reading fails once the call's
/// time is up, so that a body that unpacks to nothing does not keep the thread at work.
struct FromServer {
    body: Box<dyn Read + Send>,
    failed: Arc<AtomicBool>,
    until: Instant,
}

impl Read for FromServer {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = if Instant::now() < self.until { self.body.read(buf) } else { Err(std::io::ErrorKind::TimedOut.into()) };
        read.inspect_err(|_| self.failed.store(true, Ordering::Relaxed))
    }
}

/// `body` unpacked where it is a gzip file, and as it is otherwise.
fn unpacking(body: FromServer) -> std::io::Result<Box<dyn Read>> {
    let mut body = Ahead { held: Vec::new(), at: 0, inner: BufReader::new(body) };
    Ok(if body.begins_member()? { Box::new(Members { member: Some(flate2::bufread::GzDecoder::new(body)) }) } else { Box::new(body) })
}

/// A reader that can look at its next two bytes without using them up.
struct Ahead<R> {
    held: Vec<u8>,
    at: usize,
    inner: R,
}

impl<R: BufRead> Ahead<R> {
    /// Whether what comes next begins a gzip member.
    fn begins_member(&mut self) -> std::io::Result<bool> {
        self.held.drain(..self.at);
        self.at = 0;
        while self.held.len() < 2 {
            let more = self.inner.fill_buf()?;
            if more.is_empty() {
                break;
            }
            let n = more.len().min(2 - self.held.len());
            self.held.extend_from_slice(&more[..n]);
            self.inner.consume(n);
        }
        Ok(self.held == [0x1f, 0x8b])
    }
}

impl<R: BufRead> Read for Ahead<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.held.len() {
            return self.inner.read(buf);
        }
        let n = buf.len().min(self.held.len() - self.at);
        buf[..n].copy_from_slice(&self.held[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

impl<R: BufRead> BufRead for Ahead<R> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.at == self.held.len() { self.inner.fill_buf() } else { Ok(&self.held[self.at..]) }
    }

    fn consume(&mut self, n: usize) {
        if self.at == self.held.len() { self.inner.consume(n) } else { self.at += n }
    }
}

/// A gzip file of one member or several, unpacked. What follows the last member that is not
/// another is passed over, as gzip passes it over.
struct Members<R: BufRead> {
    member: Option<flate2::bufread::GzDecoder<Ahead<R>>>,
}

impl<R: BufRead> Read for Members<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let Some(member) = &mut self.member else { return Ok(0) };
            let n = member.read(buf)?;
            if n > 0 || buf.is_empty() {
                return Ok(n);
            }
            let mut rest = self.member.take().map(flate2::bufread::GzDecoder::into_inner);
            if let Some(rest) = rest.as_mut()
                && !rest.begins_member()?
            {
                return Ok(0);
            }
            self.member = rest.map(flate2::bufread::GzDecoder::new);
        }
    }
}
