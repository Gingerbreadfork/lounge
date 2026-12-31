//! An answer read a piece at a time, for one too large to hold whole.

use crate::{host, mark, HttpRequest, PIECES_SPENT, PIECE_END, PIECE_FAILED, PIECE_MORE};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::Read;

/// The error reading stops with once a call has read all it may in pieces.
pub const PIECES_TOO_LARGE: &str = mark!("The plugin reached the 128 MB it may read in pieces, so it stopped early.");

/// The error reading an answer stops with once the call has asked for another in pieces. The
/// TV reads one answer at a time and lets go of the one before.
pub const PIECES_LET_GO: &str = "Another answer was asked for in pieces before this one was read to its end.";

thread_local! {
    /// How many answers the call has asked for in pieces.
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

/// The answer to [`fetch_in_pieces`]: its status and headers, and its body to read with
/// [`Read`]. Only one piece of the body is held at a time.
pub struct Pieces {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    /// The piece in hand, or the whole body from a Lounge that sends no pieces.
    held: Vec<u8>,
    at: usize,
    /// Whether the TV may have another piece.
    more: bool,
    in_pieces: bool,
    /// Which of the call's answers asked for in pieces this is.
    asked: u64,
    stopped: Option<String>,
    read: u64,
}

/// Performs `request` as [`host::fetch`] does and returns the answer with its body still to
/// read, a gzip file unpacked, so a body of up to 128 MB costs a plugin no more memory than a
/// piece of it. The TV reads one answer at a time: asking for another, even one that fails,
/// ends the reading of this one with [`PIECES_LET_GO`]. Lounge 1.1.1 and older answer with the
/// whole body as the server sent it, and fail with [`host::TOO_LARGE`] for one over 8 MB.
pub fn fetch_in_pieces(request: &HttpRequest) -> Result<Pieces, String> {
    opened(request, false)
}

/// As [`fetch_in_pieces`], with each piece handed over as soon as the server has sent some of
/// it, for an answer that is read while it is written, such as a model's words. A read then
/// returns what has come so far and waits only when nothing has. Lounge 1.2.5 and older fill
/// each piece first, so a short answer comes there once the server has ended it.
pub fn fetch_as_it_comes(request: &HttpRequest) -> Result<Pieces, String> {
    opened(request, true)
}

/// The answer to `request` with its body still to read, in pieces filled or as they come.
fn opened(request: &HttpRequest, as_it_comes: bool) -> Result<Pieces, String> {
    if request.body_base64.is_some() && host::lounge_version().is_none() {
        return Err(host::BYTES_NEED_NEWER.to_string());
    }
    let asked = ASKED.with(|asked| asked.replace(asked.get() + 1) + 1);
    let (mut head, in_pieces) = host::asked_in_pieces(request, as_it_comes).map_err(host::refusal)?;
    let (status, headers) = (head.status, std::mem::take(&mut head.headers));
    let held = if in_pieces { Vec::new() } else { crate::body_bytes(head) };
    Ok(Pieces { status, headers, held, at: 0, more: in_pieces, in_pieces, asked, stopped: None, read: 0 })
}

impl Pieces {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The value of a response header, whatever case its name is written in.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// Whether the TV hands the body over in pieces. False on Lounge 1.1.1 and older, where
    /// the whole body is in hand and a gzip file is still packed.
    pub fn in_pieces(&self) -> bool {
        self.in_pieces
    }

    /// Why the body ended before its end, once reading has failed: [`PIECES_TOO_LARGE`],
    /// [`host::BUDGET_SPENT`], [`PIECES_LET_GO`], or what went wrong with its addresses redacted.
    pub fn stopped(&self) -> Option<&str> {
        self.stopped.as_deref()
    }

    /// How many bytes of the body have been read.
    pub fn bytes_read(&self) -> u64 {
        self.read
    }

    /// Takes the next piece from the TV, or notes that there is none.
    fn next(&mut self) {
        // The TV's next piece belongs to the answer asked for last.
        if ASKED.with(Cell::get) != self.asked {
            (self.more, self.stopped) = (false, Some(PIECES_LET_GO.to_string()));
            return;
        }
        // The piece read is let go first, so that the next can take its place in memory.
        (self.held, self.at) = (Vec::new(), 0);
        let answer = host::piece().unwrap_or_default();
        match answer.first() {
            Some(&PIECE_MORE) => (self.held, self.at) = (answer, 1),
            Some(&PIECE_END) => self.more = false,
            lead => {
                let why = if lead == Some(&PIECE_FAILED) { String::from_utf8_lossy(&answer[1..]).into_owned() } else { "The TV handed over no piece.".to_string() };
                self.more = false;
                self.stopped = Some(if why.contains("body is larger than") || why.contains(PIECES_SPENT) { PIECES_TOO_LARGE.to_string() } else { host::refusal(why) });
            }
        }
    }
}

impl Read for Pieces {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.held.len() {
            if !self.more {
                return match &self.stopped {
                    Some(why) => Err(std::io::Error::other(why.clone())),
                    None => Ok(0),
                };
            }
            self.next();
        }
        let n = buf.len().min(self.held.len() - self.at);
        buf[..n].copy_from_slice(&self.held[self.at..self.at + n]);
        self.at += n;
        self.read += n as u64;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Host};
    use crate::{HttpResponse, Manifest, Plugin};

    struct Guide;
    impl Plugin for Guide {
        fn manifest() -> Manifest {
            Manifest { id: "tv.lounge.pieces".into(), name: "Guide".into(), version: "1".into(), fetch_hosts: vec!["tv.example".into()], ..Default::default() }
        }
        fn refresh(_: &crate::RefreshContext) -> Result<Vec<crate::Item>, String> {
            Ok(Vec::new())
        }
    }

    const URL: &str = "http://tv.example/guide.xml";

    fn body_of(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    /// An answer of status 200 with `bytes` as its body.
    fn bytes(bytes: &[u8]) -> HttpResponse {
        HttpResponse { status: 200, body_base64: Some(crate::base64_encode(bytes)), ..Default::default() }
    }

    fn read(pieces: &mut Pieces) -> (Vec<u8>, Option<String>) {
        let mut body = Vec::new();
        let failed = pieces.read_to_end(&mut body).err().map(|e| e.to_string());
        (body, failed)
    }

    #[test]
    fn a_body_reads_the_same_however_it_is_cut() {
        let tv = Host::of::<Guide>();
        let body = body_of(200_000);
        tv.answer_with("GET", URL, HttpResponse { headers: [("ETag".to_string(), "v1".to_string())].into(), ..bytes(&body) });
        for size in [1, 7, 4096, PIECE_BYTES_ASKED] {
            tv.pieces_of(size);
            let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
            assert!(pieces.ok() && pieces.in_pieces());
            assert_eq!(pieces.header("etag"), Some("v1"));
            // Reads of an odd length cross every piece's end.
            let mut whole = Vec::new();
            let mut some = [0u8; 1000];
            loop {
                let n = pieces.read(&mut some).unwrap();
                if n == 0 {
                    break;
                }
                whole.extend_from_slice(&some[..n]);
            }
            assert!(whole == body, "in pieces of {size}");
            assert_eq!((pieces.bytes_read(), pieces.stopped()), (200_000, None));
        }
        assert_eq!(tv.requests().len(), 4);
    }

    /// The size of a TV's own pieces.
    const PIECE_BYTES_ASKED: usize = crate::PIECE_BYTES;

    #[test]
    fn an_answer_with_no_body_ends_at_once() {
        let tv = Host::of::<Guide>();
        tv.answer_with("GET", URL, HttpResponse { status: 304, ..Default::default() });
        let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        assert_eq!((pieces.status, pieces.ok()), (304, false));
        assert_eq!(read(&mut pieces), (Vec::new(), None));
        // A request the TV refuses fails as a fetch of it does.
        let refused = fetch_in_pieces(&HttpRequest::get("http://elsewhere.example/")).err().unwrap();
        assert!(host::is_off_the_list(&refused), "{refused}");
    }

    #[test]
    fn a_gzip_file_comes_unpacked_from_a_tv_that_sends_pieces() {
        use std::io::Write;
        let body = body_of(50_000);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&body).unwrap();
        let packed = gz.finish().unwrap();
        let tv = Host::of::<Guide>();
        tv.answer_with("GET", URL, bytes(&packed));
        let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        assert!(read(&mut pieces).0 == body);
        // An older Lounge hands the file over as the server sent it.
        tv.whole_answers();
        let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        assert!(!pieces.in_pieces());
        assert!(read(&mut pieces).0 == packed);
    }

    #[test]
    fn an_older_lounge_answers_whole_and_refuses_what_is_too_large() {
        let tv = Host::of::<Guide>();
        tv.whole_answers().answer(URL, "<tv></tv>");
        let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        assert_eq!(read(&mut pieces), (b"<tv></tv>".to_vec(), None));
        let large = "x".repeat(8 * 1024 * 1024 + 1);
        let other = "http://tv.example/large.xml";
        tv.answer(other, &large);
        assert_eq!(fetch_in_pieces(&HttpRequest::get(other)).err().as_deref(), Some(host::TOO_LARGE));
        // A TV that sends pieces hands the same body over.
        let tv = {
            drop(tv);
            Host::of::<Guide>()
        };
        tv.answer(other, &large);
        let mut pieces = fetch_in_pieces(&HttpRequest::get(other)).unwrap();
        assert_eq!(read(&mut pieces).0.len(), large.len());
    }

    #[test]
    fn an_answer_asked_for_after_another_takes_its_place() {
        let tv = Host::of::<Guide>();
        let other = "http://tv.example/other.xml";
        tv.answer_with("GET", URL, bytes(&body_of(100_000))).answer_with("GET", other, bytes(&vec![9u8; 100_000]));
        let mut first = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        let mut some = vec![0u8; 10_000];
        first.read_exact(&mut some).unwrap();
        // The first answer reads on to the end of the piece it has in hand and no further.
        let mut second = fetch_in_pieces(&HttpRequest::get(other)).unwrap();
        let (rest, failed) = read(&mut first);
        assert!([some.as_slice(), &rest].concat() == body_of(crate::PIECE_BYTES));
        assert_eq!((failed.as_deref(), first.stopped()), (Some(PIECES_LET_GO), Some(PIECES_LET_GO)));
        assert!(read(&mut second) == (vec![9u8; 100_000], None));
        // An asking that fails takes the place of the answer before it all the same.
        let mut third = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        tv.fail("GET", "http://tv.example/gone.xml", "Nothing answered at http://tv.example/gone.xml.");
        assert!(fetch_in_pieces(&HttpRequest::get("http://tv.example/gone.xml")).is_err());
        assert_eq!(read(&mut third), (Vec::new(), Some(PIECES_LET_GO.to_string())));
        // The TV has let go of it as well.
        assert_eq!(testing::piece().unwrap()[0], crate::PIECE_FAILED);
    }

    #[test]
    fn a_lounge_too_old_to_say_its_version_sends_no_pieces() {
        let tv = Host::of::<Guide>();
        tv.lounge(None).answer(URL, "<tv></tv>");
        let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        assert!(!pieces.in_pieces());
        assert_eq!(read(&mut pieces), (b"<tv></tv>".to_vec(), None));
    }

    #[test]
    fn a_gzip_file_that_does_not_unpack_says_so_as_the_tv_does() {
        use std::io::Write;
        let body = body_of(50_000);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&body).unwrap();
        let packed = gz.finish().unwrap();
        let tv = Host::of::<Guide>();
        // What follows the file and is no gzip file is passed over.
        tv.answer_with("GET", URL, bytes(&[packed.as_slice(), &[0u8; 300]].concat()));
        let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        assert!(read(&mut pieces) == (body.clone(), None));
        // A file that is cut off hands over what unpacked of it, and then says so.
        let cut = "http://tv.example/cut.xml.gz?key=secret";
        tv.answer_with("GET", cut, bytes(&packed[..packed.len() / 2]));
        let mut pieces = fetch_in_pieces(&HttpRequest::get(cut)).unwrap();
        let (read, failed) = read(&mut pieces);
        assert!(!read.is_empty() && body.starts_with(&read));
        assert_eq!(failed.as_deref(), Some("The server at http://tv.example/cut.xml.gz sent a file that could not be unpacked."));
        assert!(host::is_not_unpacked(pieces.stopped().unwrap()) && !host::is_not_unpacked(host::BUDGET_SPENT));
    }

    #[test]
    fn a_body_that_stops_short_says_why() {
        let tv = Host::of::<Guide>();
        tv.answer_with("GET", URL, bytes(&body_of(10_000))).pieces_of(3_000);
        let no_more = format!("The plugin has been handed {PIECES_SPENT}.");
        for (why, told) in [(testing::SPENT, host::BUDGET_SPENT), (testing::TOO_MUCH, PIECES_TOO_LARGE), (no_more.as_str(), PIECES_TOO_LARGE), ("Nothing answered at http://tv.example/guide.xml?key=secret", "Nothing answered at http://tv.example/guide.xml?…")] {
            tv.stop_pieces_after(7_000, why);
            let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
            let (body, failed) = read(&mut pieces);
            assert!(body == body_of(7_000));
            assert_eq!(failed.as_deref(), Some(told));
            assert_eq!(pieces.stopped(), Some(told));
            // It goes on saying so.
            assert_eq!(pieces.read(&mut [0u8; 8]).unwrap_err().to_string(), told);
        }
        // The next answer is read to its end.
        let mut pieces = fetch_in_pieces(&HttpRequest::get(URL)).unwrap();
        assert_eq!(read(&mut pieces).0.len(), 10_000);
    }
}
