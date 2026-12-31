//! The one way out of the sandbox: HTTP(S) to hosts the manifest declared. Bodies are capped,
//! redirects are followed only to allowed hosts, and artwork downloads land in a cache directory.

use crate::api::{base64_encode, is_home_name, is_local_network, HttpRequest, HttpResponse, Manifest, UNTRUSTED_CERTIFICATE};
pub use crate::api::host_of;
use crate::{PluginError, Result};
use lounge_words::mark;
use std::fmt::Display;
use std::io::Read;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::TlsConfig;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
/// The longest one request may ask to wait, for a server that is slow by nature.
const LONGEST_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a server has to take the connection, however long it may then think.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

pub struct Fetcher {
    agent: ureq::Agent,
    /// Where this fetcher was built to reach, for which servers may show a certificate of their own.
    reach: Reach,
    pub max_body: usize,
    /// Whether an answer that points elsewhere is followed there.
    follow: bool,
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new()
    }
}

/// An answer whose body is still to be read.
pub struct Opened {
    pub status: u16,
    pub headers: std::collections::BTreeMap<String, String>,
    /// The address as an error names it, without its password or query string.
    pub named: String,
    pub body: Box<dyn Read + Send>,
}

/// A finished artwork download.
pub struct Download {
    pub path: PathBuf,
    /// Bytes fetched from the network; 0 when the file was already cached.
    pub fetched: u64,
}

/// A fetch that gave no answer, in English as the plugin is told it and in the language in use
/// as people read it. Plugins tell refusals apart by their English, so that never changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub english: String,
    pub spoken: String,
    /// Whether the address asked last was never reached, so nothing of the request arrived there.
    pub unreached: bool,
}

impl Refusal {
    /// `template` with `values` in its places, in English and as the language in use says it.
    pub(crate) fn new(template: &str, values: &[(&str, &dyn Display)]) -> Refusal {
        Refusal { english: lounge_words::fill(template, values), spoken: lounge_words::fill(&lounge_words::tr(template), values), unreached: false }
    }

    /// A failure that has English words alone.
    pub fn plain(english: String) -> Refusal {
        Refusal { spoken: english.clone(), english, unreached: false }
    }

    /// `text` with this refusal in the language in use wherever a plugin passed its English on.
    /// The SDK cuts passwords and query strings from an error before a plugin sees it, so the
    /// English is looked for in that form too.
    pub fn spoken_in(&self, text: &str) -> String {
        if self.spoken == self.english {
            return text.to_string();
        }
        if text.contains(&self.english) {
            return text.replace(&self.english, &self.spoken);
        }
        let cut = cut_by_the_sdk(&self.english);
        if cut != self.english && text.contains(&cut) {
            return text.replace(&cut, &cut_by_the_sdk(&self.spoken));
        }
        text.to_string()
    }
}

/// Why a fetch stopped: the plugin may not reach the host, or the request failed.
enum Stopped {
    Denied(Refusal),
    Failed(Refusal),
}

impl From<Refusal> for Stopped {
    fn from(refusal: Refusal) -> Stopped {
        Stopped::Failed(refusal)
    }
}

impl From<Refusal> for PluginError {
    fn from(refusal: Refusal) -> PluginError {
        PluginError::Fetch(refusal.english)
    }
}

type Answer = std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>;

/// How long a request may take: all of it, or the answer's head with longer for the body.
#[derive(Clone, Copy)]
enum Within {
    Whole(Duration),
    Head { head: Duration, body: Duration },
}

impl From<Duration> for Within {
    fn from(whole: Duration) -> Within {
        Within::Whole(whole)
    }
}

/// The request with its timeout set, taking a certificate of the server's `own` where told to.
fn configured<Any>(request: ureq::RequestBuilder<Any>, within: impl Into<Within>, own: bool) -> ureq::RequestBuilder<Any> {
    let mut config = match within.into() {
        Within::Whole(whole) => request.config().timeout_global(Some(whole)),
        Within::Head { head, body } => request.config().timeout_global(Some(body)).timeout_resolve(Some(head)).timeout_send_request(Some(head)).timeout_send_body(Some(head)).timeout_recv_response(Some(head)),
    };
    if own {
        config = config.tls_config(TlsConfig::builder().disable_verification(true).build());
    }
    config.build()
}

impl Fetcher {
    /// A fetcher that may connect anywhere, for addresses the person typed themselves.
    pub fn new() -> Fetcher {
        Fetcher::connecting_within(CONNECT_TIMEOUT)
    }

    /// [`Fetcher::new`] with its own limit on connecting to a server.
    pub fn connecting_within(connect: Duration) -> Fetcher {
        Fetcher::with_resolver(Lookup(DefaultResolver::default()), Reach::default(), connect)
    }

    /// This fetcher keeping to the address it is given: an answer that points elsewhere is
    /// handed back as it came.
    pub fn staying_put(mut self) -> Fetcher {
        self.follow = false;
        self
    }

    /// A fetcher for a plugin: loopback, unspecified and this device's own addresses are refused
    /// whatever name leads to them, and home-network addresses too, except as `reach` allows.
    pub fn guarded(reach: Reach) -> Fetcher {
        Fetcher::with_resolver(GuardedResolver { inner: Lookup(DefaultResolver::default()), reach: reach.clone() }, reach, CONNECT_TIMEOUT)
    }

    fn with_resolver(resolver: impl Resolver, reach: Reach, connect: Duration) -> Fetcher {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(DEFAULT_TIMEOUT))
            .timeout_connect(Some(connect))
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(concat!("Lounge/", env!("CARGO_PKG_VERSION"), " (Android TV; plugin host)"))
            .build();
        Fetcher { agent: ureq::Agent::with_parts(config, DefaultConnector::default(), resolver), reach, max_body: 8 * 1024 * 1024, follow: true }
    }

    /// Whether `host` may show a certificate of its own: only when the plugin asked for that, and
    /// only for a server it was given or names, or a home-network name it may reach. The resolver
    /// then lets such a connection land on home-network addresses alone.
    fn trusts_own_certificate(&self, host: &str) -> bool {
        let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_ascii_lowercase();
        self.reach.self_signed && (self.reach.home.contains(&host) || (self.reach.any_home_name && is_home_name(&host)))
    }

    /// What `host` answers to the request `send` makes, which is told whether to take a certificate
    /// of the server's own. A server allowed one may turn out to be on the public internet, and is
    /// then asked with its certificate checked.
    fn answer(&self, host: &str, send: impl Fn(bool) -> Answer) -> Answer {
        match send(self.trusts_own_certificate(host)) {
            Err(ureq::Error::Io(e)) if e.kind() == std::io::ErrorKind::PermissionDenied && e.to_string().ends_with(ONTO_THE_INTERNET) => send(false),
            answer => answer,
        }
    }

    /// Perform `req` on behalf of a plugin; `allowed` decides per host, including for redirects.
    /// The plugin's headers and body go only to the origin it addressed: a redirect elsewhere
    /// drops them.
    /// The timeout covers the whole fetch, redirects included.
    pub fn fetch(&self, req: &HttpRequest, allowed: &dyn Fn(&str) -> bool) -> Result<HttpResponse> {
        self.fetch_or_stop(req, allowed).map_err(|stopped| match stopped {
            Stopped::Denied(refusal) => PluginError::Denied(refusal.english),
            Stopped::Failed(refusal) => PluginError::Fetch(refusal.english),
        })
    }

    /// As [Self::fetch], with a failure worded for people as well as for the plugin.
    pub fn fetch_worded(&self, req: &HttpRequest, allowed: &dyn Fn(&str) -> bool) -> std::result::Result<HttpResponse, Refusal> {
        self.fetch_or_stop(req, allowed).map_err(|(Stopped::Denied(refusal) | Stopped::Failed(refusal))| refusal)
    }

    fn fetch_or_stop(&self, req: &HttpRequest, allowed: &dyn Fn(&str) -> bool) -> std::result::Result<HttpResponse, Stopped> {
        let (mut response, named) = self.answered(req, None, allowed)?;
        let status = response.status().as_u16();
        let headers = headers_of(&response);
        // ureq's limit counts bytes before they are unpacked, so the unpacked body is capped too.
        let mut bytes = Vec::new();
        response
            .body_mut()
            .with_config()
            .limit(self.max_body as u64)
            .reader()
            .take(self.max_body as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| fetch_error(e.into(), &named))?;
        if bytes.len() > self.max_body {
            return Err(fetch_error(ureq::Error::BodyExceedsLimit(self.max_body as u64), &named).into());
        }
        Ok(match String::from_utf8(bytes) {
            Ok(text) => HttpResponse { status, headers, body: text, body_base64: None },
            Err(e) => HttpResponse { status, headers, body: String::new(), body_base64: Some(base64_encode(e.as_bytes())) },
        })
    }

    /// Asks as [Self::fetch_worded] does and hands the answer over with its body still to
    /// read, of at most `max` bytes as the server sent them. The request's timeout covers the
    /// answer's head, and the body may be read until `until`.
    pub fn open(&self, req: &HttpRequest, until: Instant, max: u64, allowed: &dyn Fn(&str) -> bool) -> std::result::Result<Opened, Refusal> {
        let (response, named) = self.answered(req, Some(until), allowed).map_err(|(Stopped::Denied(refusal) | Stopped::Failed(refusal))| refusal)?;
        let (status, headers) = (response.status().as_u16(), headers_of(&response));
        Ok(Opened { status, headers, named: redact(&named), body: Box::new(response.into_body().into_with_config().limit(max).reader()) })
    }

    /// The answer to `req` once its redirects are followed, with the address an error names.
    /// With `body_until` the timeout covers the answer's head, and the body may be read until then.
    fn answered(&self, req: &HttpRequest, body_until: Option<Instant>, allowed: &dyn Fn(&str) -> bool) -> std::result::Result<(ureq::http::Response<ureq::Body>, String), Stopped> {
        let timeout = if req.timeout_ms == 0 { DEFAULT_TIMEOUT } else { Duration::from_millis(req.timeout_ms as u64).min(LONGEST_TIMEOUT) };
        let deadline = Instant::now() + timeout;
        let mut url = req.url.clone();
        // The address as an error names it. One on another server may be private, so only its server is told.
        let mut named = url.clone();
        let mut method = req.method.to_ascii_uppercase();
        let mut body: Option<Vec<u8>> = (req.body.is_some() || req.body_base64.is_some()).then(|| req.body_bytes());
        let mut headers = req.headers.clone();
        for _hop in 0..5 {
            let host = host_of(&url).ok_or_else(|| not_web(&named))?;
            if !allowed(&host) {
                return Err(Stopped::Denied(host_refused(&host)));
            }
            let timeout = time_left(deadline, &named)?;
            let within = match body_until {
                Some(until) => Within::Head { head: timeout, body: until.saturating_duration_since(Instant::now()).max(timeout) },
                None => Within::Whole(timeout),
            };
            let (address, basic) = credentials_of(&url);
            // A header the plugin set itself wins over a name and password in the URL.
            let basic = basic.filter(|_| !headers.keys().any(|k| k.eq_ignore_ascii_case("authorization")));
            let send = |own: bool| match method.as_str() {
                "POST" | "PUT" | "PATCH" => {
                    let mut b = match method.as_str() {
                        "POST" => self.agent.post(&address),
                        "PUT" => self.agent.put(&address),
                        _ => self.agent.patch(&address),
                    };
                    for (k, v) in &headers {
                        b = b.header(k, v);
                    }
                    if let Some(basic) = &basic {
                        b = b.header("Authorization", basic);
                    }
                    configured(b, within, own).send(body.as_deref().unwrap_or_default())
                }
                _ => {
                    let mut b = match method.as_str() {
                        "DELETE" => self.agent.delete(&address),
                        "HEAD" => self.agent.head(&address),
                        _ => self.agent.get(&address),
                    };
                    for (k, v) in &headers {
                        b = b.header(k, v);
                    }
                    if let Some(basic) = &basic {
                        b = b.header("Authorization", basic);
                    }
                    configured(b, within, own).call()
                }
            };
            let response = self.answer(&host, send).map_err(|e| fetch_error(e, &named))?;
            let status = response.status().as_u16();
            if self.follow
                && matches!(status, 301 | 302 | 303 | 307 | 308)
                && let Some(loc) = response.headers().get("location").and_then(|v| v.to_str().ok())
            {
                let next = resolve_relative(&url, loc);
                if origin_of(&next) != origin_of(&url) {
                    headers.clear();
                    body = None;
                }
                if status == 303 || (matches!(status, 301 | 302) && method == "POST") {
                    method = "GET".into();
                    body = None;
                }
                named = if origin_of(&next) == origin_of(&req.url) { next.clone() } else { server_alone(&next) };
                url = next;
                continue;
            }
            return Ok((response, named));
        }
        Err(too_many_redirects(&named).into())
    }

    /// The cached download of `url` in `dir`, if there is one.
    pub fn cached(url: &str, dir: &Path) -> Option<PathBuf> {
        let path = cache_path(url, dir);
        std::fs::metadata(&path).ok().filter(|m| m.len() > 0).map(|_| path)
    }

    /// Download artwork to `<dir>/<sha256(url)>.img`, reusing a file already there; `allowed`
    /// decides per host, including for redirects. The timeout covers the whole download.
    pub fn download(&self, url: &str, dir: &Path, max: usize, timeout: Duration, allowed: &dyn Fn(&str) -> bool) -> Result<Download> {
        self.download_with(url, &Default::default(), dir, max, timeout, allowed)
    }

    /// As [Self::download], sending `headers` with the request. They go only to the origin
    /// the address names: a redirect to another host, port or scheme is followed without them.
    pub fn download_with(&self, url: &str, headers: &std::collections::BTreeMap<String, String>, dir: &Path, max: usize, timeout: Duration, allowed: &dyn Fn(&str) -> bool) -> Result<Download> {
        let asked = origin_of(url);
        // Once a redirect has left that origin the headers are not sent again, even back at it.
        let mut left = false;
        if let Some(path) = Self::cached(url, dir) {
            return Ok(Download { path, fetched: 0 });
        }
        let path = cache_path(url, dir);
        let deadline = Instant::now() + timeout.min(DEFAULT_TIMEOUT);
        let mut url = url.to_string();
        for _hop in 0..5 {
            if !is_web(&url) {
                return Err(PluginError::Denied(format!("Lounge didn't fetch {}, which is not an http or https link.", redact(&url))));
            }
            let host = host_of(&url).ok_or_else(|| not_web(&url))?;
            if !allowed(&host) {
                return Err(PluginError::Denied(not_allowed(&host)));
            }
            // A download that is refused leaves no folder behind it.
            std::fs::create_dir_all(dir)?;
            let timeout = time_left(deadline, &url)?;
            let (address, basic) = credentials_of(&url);
            left |= origin_of(&url) != asked;
            let send = |own: bool| {
                let mut request = self.agent.get(&address);
                let mut authorised = false;
                if !left {
                    for (name, value) in headers {
                        authorised |= name.eq_ignore_ascii_case("Authorization");
                        request = request.header(name, value);
                    }
                }
                // A sign-in the address carries stands in only where the headers bring none.
                if let Some(basic) = basic.as_ref().filter(|_| !authorised) {
                    request = request.header("Authorization", basic);
                }
                configured(request, timeout, own).call()
            };
            let mut response = self.answer(&host, send).map_err(|e| fetch_error(e, &url))?;
            let status = response.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308)
                && let Some(loc) = response.headers().get("location").and_then(|v| v.to_str().ok())
            {
                url = resolve_relative(&url, loc);
                continue;
            }
            if !(200..300).contains(&status) {
                return Err(PluginError::Fetch(format!("The server at {} answered with error {status}. Check the address, then try again.", redact(&url))));
            }
            // Each download writes its own temporary file, so two fetching one URL never collide.
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let tmp = path.with_extension(format!("{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            let written = (|| -> Result<u64> {
                let mut reader = response.body_mut().with_config().limit(max as u64).reader();
                let mut file = std::fs::File::create(&tmp)?;
                let mut buf = [0u8; 16 * 1024];
                let mut total = 0u64;
                loop {
                    let n = reader.read(&mut buf).map_err(|e| fetch_error(e.into(), &url))?;
                    if n == 0 {
                        break;
                    }
                    // The reader's limit counts packed bytes; what lands on disk is held to `max`.
                    total += n as u64;
                    if total > max as u64 {
                        return Err(fetch_error(ureq::Error::BodyExceedsLimit(max as u64), &url).into());
                    }
                    std::io::Write::write_all(&mut file, &buf[..n])?;
                }
                Ok(total)
            })();
            let written = match written {
                Ok(0) => Err(PluginError::Fetch(format!("The server at {} answered with nothing.", redact(&url)))),
                other => other,
            };
            return match written.and_then(|n| std::fs::rename(&tmp, &path).map(|_| n).map_err(PluginError::from)) {
                Ok(fetched) => Ok(Download { path, fetched }),
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    Err(e)
                }
            };
        }
        Err(too_many_redirects(&url).into())
    }
}

fn cache_path(url: &str, dir: &Path) -> PathBuf {
    use sha2::Digest;
    let name = hex::encode(sha2::Sha256::digest(url.as_bytes()));
    dir.join(format!("{}.img", &name[..32]))
}

/// A failed request as a sentence for the plugin: what happened at which address, without the
/// address's query string or password.
fn fetch_error(e: ureq::Error, url: &str) -> Refusal {
    use std::io::ErrorKind;
    let at = redact(url);
    // Translators: {address} is a web address.
    let didnt_answer = || Refusal::new(mark!("Nothing answered at {address}. Check that it is on and reachable, then try again."), &[("address", &at)]);
    // Translators: {address} is a web address.
    let too_slow = || Refusal::new(mark!("The server at {address} took too long to answer. Check that it is on, then try again."), &[("address", &at)]);
    // Translators: {address} is a web address and {reason} what was wrong with its certificate, in English.
    let untrusted = |why: &dyn Display| Refusal::new(mark!("Lounge couldn't trust the certificate of {address}: {reason}."), &[("address", &at), ("reason", why)]);
    // A name that is not found and a connection that is not made leave nothing sent. One that
    // breaks later may have delivered the request.
    let unreached = match &e {
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect) => true,
        ureq::Error::Io(io) => {
            matches!(io.kind(), ErrorKind::ConnectionRefused | ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::AddrNotAvailable) || io.to_string().starts_with(LOOKUP_FAILED)
        }
        _ => false,
    };
    let refusal = match e {
        ureq::Error::Timeout(_) => too_slow(),
        // Translators: {address} is a web address.
        ureq::Error::HostNotFound => Refusal::new(mark!("The server at {address} couldn't be found. Check the address and the TV's internet connection."), &[("address", &at)]),
        ureq::Error::ConnectionFailed => didnt_answer(),
        ureq::Error::BodyExceedsLimit(max) => oversized(url, max),
        ureq::Error::TooManyRedirects => too_many_redirects(url),
        ureq::Error::Io(io) if io.kind() == ErrorKind::PermissionDenied => turned_away(&at, &io.to_string()),
        ureq::Error::Io(io) if io.kind() == ErrorKind::TimedOut => too_slow(),
        ureq::Error::Io(io)
            if matches!(
                io.kind(),
                ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::NotConnected | ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::AddrNotAvailable
            ) =>
        {
            didnt_answer()
        }
        // A certificate that is turned away comes up through the connection, as a failure to read from it.
        ureq::Error::Io(io) if io.to_string().starts_with(UNTRUSTED_CERTIFICATE) => untrusted(&io),
        tls @ (ureq::Error::Tls(_) | ureq::Error::Rustls(_)) => untrusted(&tls),
        // Translators: {address} is a web address and {reason} what went wrong, in English.
        other => Refusal::new(mark!("Nothing answered at {address}: {reason}."), &[("address", &at), ("reason", &other)]),
    };
    Refusal { unreached, ..refusal }
}

/// Why the guarded resolver turns a name away.
const INTO_THE_HOME: &str = "leads into the home network, where the plugin may reach only the addresses it is given";
const ONTO_THE_INTERNET: &str = "leads to the public internet, where a certificate is always checked";
const TO_THIS_DEVICE: &str = "leads to this device itself";

/// The refusal for a name the guarded resolver turned away, which gave `why` as the name and
/// one of its reasons.
fn turned_away(at: &str, why: &str) -> Refusal {
    let sentences = [
        // Translators: {address} is a web address and {host} the name of the server in it.
        (INTO_THE_HOME, mark!("Lounge didn't fetch {address}: {host} leads into the home network, where the plugin may reach only the addresses it is given.")),
        // Translators: {address} is a web address and {host} the name of the server in it.
        (ONTO_THE_INTERNET, mark!("Lounge didn't fetch {address}: {host} leads to the public internet, where a certificate is always checked.")),
        // Translators: {address} is a web address and {host} the name of the server in it. "This device" is the TV.
        (TO_THIS_DEVICE, mark!("Lounge didn't fetch {address}: {host} leads to this device itself.")),
    ];
    for (reason, sentence) in sentences {
        if let Some(host) = why.strip_suffix(reason) {
            return Refusal::new(sentence, &[("address", &at), ("host", &host.trim_end())]);
        }
    }
    // Translators: {address} is a web address and {reason} why it was refused, in English.
    Refusal::new(mark!("Lounge didn't fetch {address}: {reason}."), &[("address", &at), ("reason", &why)])
}

/// The error for an answer larger than `max` bytes. The SDK, and plugins built with older
/// versions of it, recognise it by "body is larger than".
pub fn too_large(url: &str, max: u64) -> String {
    oversized(url, max).english
}

pub(crate) fn oversized(url: &str, max: u64) -> Refusal {
    let at = redact(url);
    if max >= 1 << 20 {
        // Translators: {address} is a web address and {megabytes} a whole number.
        Refusal::new(mark!("The server at {address} sent too much: the body is larger than {megabytes} MB."), &[("address", &at), ("megabytes", &(max >> 20))])
    } else {
        // Translators: {address} is a web address and {kilobytes} a whole number.
        Refusal::new(mark!("The server at {address} sent too much: the body is larger than {kilobytes} KB."), &[("address", &at), ("kilobytes", &max.div_ceil(1024))])
    }
}

/// The refusal of a host the plugin did not name. Plugins may look for "allow list" in it.
pub fn not_allowed(host: &str) -> String {
    host_refused(host).english
}

pub(crate) fn host_refused(host: &str) -> Refusal {
    // Translators: {host} is the name of a server. The allow list is the plugin's list of the servers it may reach.
    Refusal::new(mark!("This plugin may not reach {host}, which isn't on its allow list. Check the addresses in its settings."), &[("host", &host)])
}

fn not_web(url: &str) -> Refusal {
    // Translators: {address} is what the plugin gave as a web address.
    Refusal::new(mark!("Lounge can't fetch {address}, which isn't a web address."), &[("address", &redact(url))])
}

fn too_many_redirects(url: &str) -> Refusal {
    // Translators: {address} is a web address.
    Refusal::new(mark!("The address {address} redirected too many times. Check it, then try again."), &[("address", &redact(url))])
}

/// What a plugin is told when reading a body from `url` fails with `e`. A body the server
/// packed on the way that does not unpack is said as a gzip file that does not is.
pub(crate) fn failed_reading(e: std::io::Error, url: &str) -> Refusal {
    if unpacking_failure(&e).is_some() {
        return not_unpacked(url);
    }
    match e.into() {
        // Any other failure met while unpacking is the connection's own.
        ureq::Error::Decompress(_, io) => fetch_error(ureq::Error::Io(io), url),
        e => fetch_error(e, url),
    }
}

/// What ureq says of a connection that closed before the body was all there.
const PEER_GONE: &str = "Peer disconnected";

/// How unpacking failed, where `e` says that a body the server packed on the way does not
/// unpack. A connection that drops or breaks part-way comes up through the unpacking too, and
/// is not that.
pub(crate) fn unpacking_failure(e: &std::io::Error) -> Option<String> {
    use std::io::ErrorKind::{InvalidInput, UnexpectedEof};
    match e.get_ref().and_then(|inner| inner.downcast_ref::<ureq::Error>()) {
        Some(ureq::Error::Decompress(_, io)) if io.kind() == InvalidInput || (io.kind() == UnexpectedEof && io.to_string() != PEER_GONE) => Some(io.to_string()),
        _ => None,
    }
}

/// What a plugin is told when the body from `url` is a gzip file that does not unpack.
pub(crate) fn not_unpacked(url: &str) -> Refusal {
    // Translators: {address} is a web address. The file is one packed with gzip.
    Refusal::new(mark!("The server at {address} sent a file that could not be unpacked."), &[("address", &redact(url))])
}

/// What a plugin is told when the server at `url` took too long.
pub(crate) fn timed_out(url: &str) -> Refusal {
    fetch_error(ureq::Error::Timeout(ureq::Timeout::Global), url)
}

/// The time left before `deadline`, or the timeout error once it has passed.
fn time_left(deadline: Instant, url: &str) -> std::result::Result<Duration, Refusal> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() { Err(fetch_error(ureq::Error::Timeout(ureq::Timeout::Global), url)) } else { Ok(left) }
}

/// A URL fit for a log: no user name, password or query string.
pub fn redact(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.split(['?', '#']).next().unwrap_or("").to_string() };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest[..authority_end].rsplit('@').next().unwrap_or("");
    let path = rest[authority_end..].split(['?', '#']).next().unwrap_or("");
    format!("{scheme}://{authority}{path}")
}

/// A URL with nothing after its server and port.
pub fn server_alone(url: &str) -> String {
    let at = redact(url);
    let path = at.find("://").and_then(|i| at[i + 3..].find('/').map(|j| i + 3 + j));
    at[..path.unwrap_or(at.len())].to_string()
}

/// `text` as the SDK hands an error to a plugin: each web address in it without its password,
/// and with "?…" where its query string was.
fn cut_by_the_sdk(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = [rest.find("http://"), rest.find("https://")].into_iter().flatten().min() {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')')).unwrap_or(tail.len());
        let (scheme, address) = tail[..end].split_at(tail.find("://").map_or(0, |at| at + 3));
        let query = address.find(['?', '#']);
        let kept = &address[..query.unwrap_or(address.len())];
        let (authority, path) = kept.split_at(kept.find('/').unwrap_or(kept.len()));
        let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        out.push_str(&format!("{scheme}{host}{path}{}", if query.is_some() { "?…" } else { "" }));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// Where a plugin's fetches may lead besides the public internet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reach {
    /// Names that may lead into this device itself: loopback names and literals the plugin lists
    /// or was given.
    pub this_device: Vec<String>,
    /// Names that may lead into the home network: those the plugin names exactly or was given.
    pub home: Vec<String>,
    /// Whether any home-network literal or `.local` name may lead there as well.
    pub any_home_name: bool,
    /// Whether every name may lead into the home network, link-local addresses aside: for a link
    /// a person gave, not one a plugin builds.
    pub whole_home: bool,
    /// Whether the servers in `home`, and home-network names when `any_home_name`, may show a
    /// certificate of their own instead of one a public authority signed.
    pub self_signed: bool,
}

/// Where a plugin's fetches may lead besides the public internet, with its settings filled in.
pub fn reach(manifest: &Manifest, setting: &dyn Fn(&str) -> Option<String>) -> Reach {
    let mut this_device = local_hosts(manifest);
    this_device.extend(given_local_hosts(manifest, setting));
    this_device.sort();
    this_device.dedup();
    Reach { this_device, home: manifest.home_hosts(setting), any_home_name: manifest.reaches_local_network(), whole_home: false, self_signed: manifest.self_signed_servers }
}

/// Hosts that may lead back into the TV: only loopback names and address literals the plugin
/// lists itself, so no DNS name can point a plugin at the TV's own services.
pub fn local_hosts(manifest: &Manifest) -> Vec<String> {
    let mut hosts: Vec<String> = manifest
        .fetch_hosts
        .iter()
        .map(|h| h.trim().trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase())
        .filter(|h| spells_an_address(h))
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

/// A loopback name or an address literal, the only spellings that may lead back into the TV.
fn spells_an_address(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host.parse::<IpAddr>().is_ok()
}

/// The loopback names and address literals a person typed into the settings the allow list
/// names with `$key`. A server on the TV itself is reached this way, and a DNS name never is.
/// A setting the person only picks from, whose values are the plugin's own, does not count.
fn given_local_hosts(manifest: &Manifest, setting: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    use crate::api::SettingKind::{List, Password, SecretUrl, Text, Url};
    let typed = |key: &str| manifest.settings.iter().any(|s| s.key == key && matches!(s.kind, Text | Url | Password | SecretUrl | List));
    let given = manifest.fetch_hosts.iter().filter_map(|h| h.strip_prefix('$')).filter(|key| typed(key)).filter_map(setting);
    given.flat_map(|value| typed_addresses(&value)).collect()
}

/// The loopback names and address literals among the addresses in a setting's value. Several
/// may be set side by side with commas, and whatever follows a link's host is that link's own.
fn typed_addresses(value: &str) -> Vec<String> {
    let address = |piece: &str| crate::api::host_in_setting(piece).map(|h| h.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase()).filter(|h| spells_an_address(h));
    let mut found = Vec::new();
    // Split as the allow list splits a setting, so no other kind of space parts a link in two.
    for entry in value.split([' ', '\n', '\t', '\r']).filter(|entry| !entry.is_empty()) {
        // A name and password, a query or a fragment may hold commas of their own.
        if entry.contains(['@', '?', '#']) {
            found.extend(address(entry));
            continue;
        }
        for piece in entry.split(|c| lounge_words::is_comma(c) || lounge_words::is_semicolon(c)).filter(|piece| !piece.is_empty()) {
            found.extend(address(piece));
            if piece.split_once("://").map_or(piece, |(_, rest)| rest).contains('/') {
                break;
            }
        }
    }
    found
}

/// The manifest's allow list, with the plugin's settings for its `$key` entries, applied to every
/// hop by name. The fetcher then checks the address each name resolves to, so loopback, the TV's
/// own addresses and the home network stay out of reach whatever the name; this check keeps the
/// obvious spellings from even being tried.
pub fn host_permitted(manifest: &Manifest, host: &str, setting: &dyn Fn(&str) -> Option<String>) -> bool {
    if !manifest.allows_host_with(host, setting) {
        return false;
    }
    let h = host.to_ascii_lowercase();
    let local = h == "localhost" || h == "0.0.0.0" || h == "::1" || h == "::" || h.starts_with("127.") || h.ends_with(".localhost");
    !local || manifest.fetch_hosts.iter().any(|allowed| allowed.eq_ignore_ascii_case(&h)) || given_local_hosts(manifest, setting).contains(&h.trim_start_matches('[').trim_end_matches(']').to_string())
}

/// An answer's headers as a plugin is handed them.
fn headers_of(response: &ureq::http::Response<ureq::Body>) -> std::collections::BTreeMap<String, String> {
    let mut headers = std::collections::BTreeMap::new();
    for (name, value) in response.headers() {
        if let Ok(value) = value.to_str() {
            join_header(&mut headers, name.as_str(), value);
        }
    }
    headers
}

/// Adds a response header to what a plugin is handed. One sent more than once reaches it as
/// one, its values joined as HTTP joins them. A cookie's value can hold a comma of its own, so
/// of several cookies the last is kept.
fn join_header(headers: &mut std::collections::BTreeMap<String, String>, name: &str, value: &str) {
    let name = name.to_ascii_lowercase();
    match headers.get_mut(&name) {
        Some(held) if name != "set-cookie" => *held = format!("{held}, {value}"),
        _ => drop(headers.insert(name, value.to_string())),
    }
}

/// How the standard library's error for a name that could not be looked up begins.
const LOOKUP_FAILED: &str = "failed to lookup address information";

/// A resolver whose lookup, when it runs out of time, says that the lookup did. The time that
/// ran out is otherwise named after the whole request, as for a server slow to answer.
#[derive(Debug)]
struct Lookup<R = DefaultResolver>(R);

impl<R: Resolver> Resolver for Lookup<R> {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        self.0.resolve(uri, config, timeout).map_err(|e| if matches!(e, ureq::Error::Timeout(_)) { ureq::Error::Timeout(ureq::Timeout::Resolve) } else { e })
    }
}

/// Refuses addresses that lead back into the device, and into the home network for a name the
/// plugin did not name or was not given, so a public name cannot be pointed at a router or a NAS.
#[derive(Debug)]
struct GuardedResolver<R = DefaultResolver> {
    inner: R,
    reach: Reach,
}

impl<R: Resolver> Resolver for GuardedResolver<R> {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.inner.resolve(uri, config, timeout)?;
        let host = uri.host().unwrap_or("").trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_ascii_lowercase();
        // A connection that will not check the certificate may only land on the home network,
        // whatever the name resolves to, decided on the same lookup the connection uses.
        let unverified = config.tls_config().disable_verification() && uri.scheme_str().is_some_and(|s| s.eq_ignore_ascii_case("https"));
        if self.reach.this_device.contains(&host) {
            // An address the plugin lists or was given may be anywhere, so the same rule holds for it.
            if unverified && addrs.iter().any(|a| !is_local_network(a.ip()) && !is_own_address(a.ip())) {
                return Err(ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{host} {ONTO_THE_INTERNET}"))));
            }
            return Ok(addrs);
        }
        let named = self.reach.home.contains(&host) || (self.reach.any_home_name && is_home_name(&host));
        let mut out = self.empty();
        let mut kept_out_of_home = false;
        let mut kept_off_the_internet = false;
        for addr in addrs.iter() {
            if is_own(addr) {
                continue;
            }
            let home = named || (self.reach.whole_home && !is_link_local(addr.ip()));
            if !home && is_local_network(addr.ip()) {
                kept_out_of_home = true;
                continue;
            }
            if unverified && !is_local_network(addr.ip()) {
                kept_off_the_internet = true;
                continue;
            }
            out.push(*addr);
        }
        if out.is_empty() {
            let why = if kept_out_of_home {
                INTO_THE_HOME
            } else if kept_off_the_internet {
                ONTO_THE_INTERNET
            } else {
                TO_THIS_DEVICE
            };
            return Err(ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{host} {why}"))));
        }
        Ok(out)
    }
}

/// Loopback, unspecified, or an address one of this device's interfaces holds.
pub fn is_own_address(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
        v4 => v4,
    };
    let this_network = matches!(ip, IpAddr::V4(v4) if v4.octets()[0] == 0);
    if ip.is_loopback() || ip.is_unspecified() || this_network {
        return true;
    }
    // Binding succeeds only to an address the device itself holds.
    std::net::UdpSocket::bind(SocketAddr::new(ip, 0)).is_ok()
}

/// Whether an address as it was looked up is this device's. A link-local address is told apart
/// by the interface it was found on, which the address alone does not carry.
fn is_own(addr: &SocketAddr) -> bool {
    match addr {
        SocketAddr::V6(v6) if v6.scope_id() != 0 => is_own_address(addr.ip()) || std::net::UdpSocket::bind(SocketAddr::V6(std::net::SocketAddrV6::new(*v6.ip(), 0, 0, v6.scope_id()))).is_ok(),
        _ => is_own_address(addr.ip()),
    }
}

fn is_link_local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    }
}

/// An http or https link, the only kind a download follows.
fn is_web(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
}

/// `url` without a user name and password, and those as an `Authorization: Basic` value. ureq
/// would send them still percent-encoded, and a password with a symbol in it would never match.
fn credentials_of(url: &str) -> (String, Option<String>) {
    let Some((scheme, rest)) = url.split_once("://") else { return (url.to_string(), None) };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let Some((userinfo, hostport)) = rest[..authority_end].rsplit_once('@') else { return (url.to_string(), None) };
    let (user, password) = userinfo.split_once(':').unwrap_or((userinfo, ""));
    let pair = format!("{}:{}", percent_decode(user), percent_decode(password));
    (format!("{scheme}://{hostport}{}", &rest[authority_end..]), Some(format!("Basic {}", base64_encode(pair.as_bytes()))))
}

/// `%XX` escapes turned back into the bytes they stand for; anything else is left as it is.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'%' && i + 3 <= bytes.len())
            .then(|| std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok()))
            .flatten();
        match escaped {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Scheme, host and port, for telling whether a redirect leaves the origin.
fn origin_of(url: &str) -> Option<(String, String, Option<u16>)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let hostport = authority.rsplit('@').next()?;
    let port = if hostport.starts_with('[') {
        hostport.rsplit_once("]:").and_then(|(_, p)| p.parse().ok())
    } else {
        hostport.rsplit_once(':').and_then(|(_, p)| p.parse().ok())
    };
    let scheme = scheme.to_ascii_lowercase();
    let port = port.or(match scheme.as_str() {
        "http" => Some(80),
        "https" => Some(443),
        _ => None,
    });
    Some((scheme, host_of(url)?, port))
}

fn has_scheme(reference: &str) -> bool {
    let end = reference.find([':', '/', '?', '#']);
    match end {
        Some(i) if i > 0 && reference.as_bytes()[i] == b':' => {
            let scheme = &reference[..i];
            scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        }
        _ => false,
    }
}

/// Resolve a `Location` against the URL that sent it, as RFC 3986 section 5.2 does.
pub fn resolve_relative(base: &str, reference: &str) -> String {
    let reference = reference.trim();
    if has_scheme(reference) {
        return reference.to_string();
    }
    let Some((scheme, rest)) = base.split_once("://") else { return reference.to_string() };
    if let Some(r) = reference.strip_prefix("//") {
        return format!("{scheme}://{r}");
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let after = rest[authority_end..].split('#').next().unwrap_or("");
    let base_path = after.split('?').next().unwrap_or("");
    if reference.is_empty() {
        return format!("{scheme}://{authority}{after}");
    }
    if reference.starts_with('#') {
        return format!("{scheme}://{authority}{after}{reference}");
    }
    if reference.starts_with('?') {
        return format!("{scheme}://{authority}{base_path}{reference}");
    }
    let split = reference.find(['?', '#']).unwrap_or(reference.len());
    let (ref_path, tail) = reference.split_at(split);
    let merged = if ref_path.starts_with('/') {
        ref_path.to_string()
    } else if base_path.is_empty() {
        format!("/{ref_path}")
    } else {
        format!("{}{ref_path}", &base_path[..base_path.rfind('/').map(|i| i + 1).unwrap_or(0)])
    };
    format!("{scheme}://{authority}{}{tail}", remove_dot_segments(&merged))
}

fn remove_dot_segments(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let segments: Vec<&str> = path.split('/').collect();
    let last = segments.len().saturating_sub(1);
    for (i, seg) in segments.iter().enumerate() {
        match *seg {
            "." => {
                if i == last {
                    out.push("");
                }
            }
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
                if i == last {
                    out.push("");
                }
            }
            s => out.push(s),
        }
    }
    let joined = out.join("/");
    if joined.starts_with('/') { joined } else { format!("/{joined}") }
}

#[cfg(test)]
mod tests;
