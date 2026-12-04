//! The one way out of the sandbox: HTTP(S) to hosts the manifest declared. Bodies are capped,
//! redirects are followed only to allowed hosts, and artwork downloads land in a cache directory.

use crate::api::{base64_encode, is_home_name, is_local_network, HttpRequest, HttpResponse, Manifest};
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
}

impl Refusal {
    /// `template` with `values` in its places, in English and as the language in use says it.
    pub(crate) fn new(template: &str, values: &[(&str, &dyn Display)]) -> Refusal {
        Refusal { english: lounge_words::fill(template, values), spoken: lounge_words::fill(&lounge_words::tr(template), values) }
    }

    /// A failure that has English words alone.
    pub fn plain(english: String) -> Refusal {
        Refusal { spoken: english.clone(), english }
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

impl Fetcher {
    /// A fetcher that may connect anywhere, for addresses the person typed themselves.
    pub fn new() -> Fetcher {
        Fetcher::with_resolver(DefaultResolver::default(), Reach::default())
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
        Fetcher::with_resolver(GuardedResolver { inner: DefaultResolver::default(), reach: reach.clone() }, reach)
    }

    fn with_resolver(resolver: impl Resolver, reach: Reach) -> Fetcher {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(DEFAULT_TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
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

    /// The request with its timeout set, and the certificate check left out where
    /// [Self::trusts_own_certificate] allows.
    fn configured<Any>(&self, request: ureq::RequestBuilder<Any>, host: &str, timeout: Duration) -> ureq::RequestBuilder<Any> {
        let mut config = request.config().timeout_global(Some(timeout));
        if self.trusts_own_certificate(host) {
            config = config.tls_config(TlsConfig::builder().disable_verification(true).build());
        }
        config.build()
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
        let timeout = if req.timeout_ms == 0 { DEFAULT_TIMEOUT } else { Duration::from_millis(req.timeout_ms as u64).min(LONGEST_TIMEOUT) };
        let deadline = Instant::now() + timeout;
        let mut url = req.url.clone();
        let mut method = req.method.to_ascii_uppercase();
        let mut body: Option<Vec<u8>> = (req.body.is_some() || req.body_base64.is_some()).then(|| req.body_bytes());
        let mut headers = req.headers.clone();
        for _hop in 0..5 {
            let host = host_of(&url).ok_or_else(|| not_web(&url))?;
            if !allowed(&host) {
                return Err(Stopped::Denied(host_refused(&host)));
            }
            let timeout = time_left(deadline, &url)?;
            let (address, basic) = credentials_of(&url);
            // A header the plugin set itself wins over a name and password in the URL.
            let basic = basic.filter(|_| !headers.keys().any(|k| k.eq_ignore_ascii_case("authorization")));
            let mut response = match method.as_str() {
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
                    self.configured(b, &host, timeout).send(body.as_deref().unwrap_or_default()).map_err(|e| fetch_error(e, &url))?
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
                    self.configured(b, &host, timeout).call().map_err(|e| fetch_error(e, &url))?
                }
            };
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
                url = next;
                continue;
            }
            let mut out_headers = std::collections::BTreeMap::new();
            for (k, v) in response.headers() {
                if let Ok(v) = v.to_str() {
                    out_headers.insert(k.as_str().to_ascii_lowercase(), v.to_string());
                }
            }
            // ureq's limit counts bytes before they are unpacked, so the unpacked body is capped too.
            let mut bytes = Vec::new();
            response
                .body_mut()
                .with_config()
                .limit(self.max_body as u64)
                .reader()
                .take(self.max_body as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| fetch_error(e.into(), &url))?;
            if bytes.len() > self.max_body {
                return Err(fetch_error(ureq::Error::BodyExceedsLimit(self.max_body as u64), &url).into());
            }
            return Ok(match String::from_utf8(bytes) {
                Ok(text) => HttpResponse { status, headers: out_headers, body: text, body_base64: None },
                Err(e) => HttpResponse { status, headers: out_headers, body: String::new(), body_base64: Some(base64_encode(e.as_bytes())) },
            });
        }
        Err(too_many_redirects(&url).into())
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
        std::fs::create_dir_all(dir)?;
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
            let timeout = time_left(deadline, &url)?;
            let (address, basic) = credentials_of(&url);
            let mut request = self.agent.get(&address);
            let mut authorised = false;
            left |= origin_of(&url) != asked;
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
            let mut response = self.configured(request, &host, timeout).call().map_err(|e| fetch_error(e, &url))?;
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
    match e {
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
        // Translators: {address} is a web address and {reason} what was wrong with its certificate, in English.
        tls @ (ureq::Error::Tls(_) | ureq::Error::Rustls(_)) => Refusal::new(mark!("Lounge couldn't trust the certificate of {address}: {reason}."), &[("address", &at), ("reason", &tls)]),
        // Translators: {address} is a web address and {reason} what went wrong, in English.
        other => Refusal::new(mark!("Nothing answered at {address}: {reason}."), &[("address", &at), ("reason", &other)]),
    }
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

fn oversized(url: &str, max: u64) -> Refusal {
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
    /// Names that may lead into this device itself: loopback names and literals the plugin lists.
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
    Reach { this_device: local_hosts(manifest), home: manifest.home_hosts(setting), any_home_name: manifest.reaches_local_network(), whole_home: false, self_signed: manifest.self_signed_servers }
}

/// Hosts that may lead back into the TV: only loopback names and address literals the plugin
/// lists itself, so no DNS name can point a plugin at the TV's own services.
pub fn local_hosts(manifest: &Manifest) -> Vec<String> {
    let mut hosts: Vec<String> = manifest
        .fetch_hosts
        .iter()
        .map(|h| h.trim().trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase())
        .filter(|h| h == "localhost" || h.ends_with(".localhost") || h.parse::<std::net::IpAddr>().is_ok())
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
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
    !local || manifest.fetch_hosts.iter().any(|allowed| allowed.eq_ignore_ascii_case(&h))
}

/// Refuses addresses that lead back into the device, and into the home network for a name the
/// plugin did not name or was not given, so a public name cannot be pointed at a router or a NAS.
#[derive(Debug)]
struct GuardedResolver {
    inner: DefaultResolver,
    reach: Reach,
}

impl Resolver for GuardedResolver {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.inner.resolve(uri, config, timeout)?;
        let host = uri.host().unwrap_or("").trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_ascii_lowercase();
        // A connection that will not check the certificate may only land on the home network,
        // whatever the name resolves to, decided on the same lookup the connection uses.
        let unverified = config.tls_config().disable_verification() && uri.scheme_str().is_some_and(|s| s.eq_ignore_ascii_case("https"));
        if self.reach.this_device.contains(&host) {
            // An address the plugin lists itself may be anywhere, so the same rule holds for it.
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
            if is_own_address(addr.ip()) {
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
mod tests {
    use super::*;

    #[test]
    fn hosts_and_redirects() {
        assert_eq!(host_of("https://user:pw@API.Example.com:8096/path?q=1").as_deref(), Some("api.example.com"));
        assert_eq!(host_of("nonsense"), None);
        assert_eq!(host_of("http://[::1]:8787/api").as_deref(), Some("::1"));
        assert_eq!(host_of("http://[fe80::1%25eth0]/x").as_deref(), Some("fe80::1%25eth0"));
        assert_eq!(resolve_relative("https://a.com/x/y", "/z"), "https://a.com/z");
        assert_eq!(resolve_relative("https://a.com/x/y", "z"), "https://a.com/x/z");
        assert_eq!(resolve_relative("https://a.com/x/y", "https://b.com/q"), "https://b.com/q");
    }

    #[test]
    fn locations_resolve_like_a_browser() {
        let base = "http://a.com:8096/web/index.html?x=1#top";
        assert_eq!(resolve_relative(base, "/login?next=https://app/"), "http://a.com:8096/login?next=https://app/");
        assert_eq!(resolve_relative(base, "//cdn.b.com/i.jpg"), "http://cdn.b.com/i.jpg");
        assert_eq!(resolve_relative(base, "?page=2"), "http://a.com:8096/web/index.html?page=2");
        assert_eq!(resolve_relative(base, "../img/a.png"), "http://a.com:8096/img/a.png");
        assert_eq!(resolve_relative(base, "./b/../c"), "http://a.com:8096/web/c");
        assert_eq!(resolve_relative("http://a.com", "x"), "http://a.com/x");
        assert_eq!(resolve_relative(base, "HTTPS://Other.org/"), "HTTPS://Other.org/");
    }

    #[test]
    fn origins_include_the_port() {
        assert_eq!(origin_of("http://a.com/x"), origin_of("HTTP://A.com:80/y"));
        assert_ne!(origin_of("http://a.com/x"), origin_of("https://a.com/x"));
        assert_ne!(origin_of("http://a.com:8096/x"), origin_of("http://a.com:8920/x"));
        assert_ne!(origin_of("http://a.com/x"), origin_of("http://b.com/x"));
        assert_eq!(origin_of("http://[::1]:8787/"), Some(("http".into(), "::1".into(), Some(8787))));
    }

    #[test]
    fn redaction_keeps_only_where() {
        assert_eq!(redact("http://u:p@nextpvr:8866/service?method=x&sid=secret"), "http://nextpvr:8866/service");
        assert_eq!(redact("https://a.com"), "https://a.com");
    }

    #[test]
    fn own_addresses_are_recognised() {
        for ip in ["127.0.0.1", "127.8.9.1", "0.0.0.0", "0.1.2.3", "::1", "::", "::ffff:127.0.0.1"] {
            assert!(is_own_address(ip.parse().unwrap()), "{ip}");
        }
        assert!(!is_own_address("192.0.2.77".parse().unwrap()));
        assert!(!is_own_address("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn only_literal_local_names_may_reach_the_tv() {
        let m = Manifest { fetch_hosts: vec!["*".into(), "localhost".into(), "[::1]".into(), "192.168.1.5".into(), "evil.example".into(), "*.local".into()], ..Default::default() };
        assert_eq!(local_hosts(&m), vec!["192.168.1.5", "::1", "localhost"]);
    }

    #[test]
    fn credentials_in_a_url_become_a_decoded_basic_header() {
        let (address, basic) = credentials_of("http://kodi:p%40ss%21@tv.lan:8080/image/x?y=1");
        assert_eq!(address, "http://tv.lan:8080/image/x?y=1");
        assert_eq!(basic.as_deref(), Some(format!("Basic {}", base64_encode(b"kodi:p@ss!")).as_str()));
        assert_eq!(credentials_of("https://example.com/a@b"), ("https://example.com/a@b".to_string(), None));
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn refusals_read_as_sentences_without_secrets() {
        let err = Fetcher::new().fetch(&HttpRequest::get("https://evil.example/x?token=1"), &|_| false).unwrap_err();
        assert_eq!(err.to_string(), "This plugin may not reach evil.example, which isn't on its allow list. Check the addresses in its settings.");
        assert_eq!(too_large("http://me:pw@iptv.example/get.php?password=pw", 8 << 20), "The server at http://iptv.example/get.php sent too much: the body is larger than 8 MB.");
        assert_eq!(too_large("http://a.tv/p.jpg", 1024), "The server at http://a.tv/p.jpg sent too much: the body is larger than 1 KB.");
    }

    #[test]
    fn a_refusal_is_found_as_the_sdk_passes_it_on() {
        let refusal = Refusal { english: "Nothing answered at http://a/x: no route to http://me:pw@b/y?key=1.".into(), spoken: "Keine Antwort von http://a/x: no route to http://me:pw@b/y?key=1.".into() };
        assert_eq!(refusal.spoken_in("Kodi: Nothing answered at http://a/x: no route to http://me:pw@b/y?key=1."), "Kodi: Keine Antwort von http://a/x: no route to http://me:pw@b/y?key=1.");
        assert_eq!(refusal.spoken_in("Kodi: Nothing answered at http://a/x: no route to http://b/y?…"), "Kodi: Keine Antwort von http://a/x: no route to http://b/y?…");
        assert_eq!(refusal.spoken_in("Kodi didn't answer."), "Kodi didn't answer.");
    }

    #[test]
    fn only_hosts_a_plugin_was_given_lead_into_the_home_network() {
        let request = |url: &str| HttpRequest { timeout_ms: 300, ..HttpRequest::get(url.to_string()) };
        let err = Fetcher::guarded(Reach::default()).fetch(&request("http://192.168.77.1:9/"), &|_| true).unwrap_err();
        assert_eq!(err.to_string(), "Lounge didn't fetch http://192.168.77.1:9/: 192.168.77.1 leads into the home network, where the plugin may reach only the addresses it is given.");
        // Named, or covered by the home network entry, the address is tried and simply does not answer.
        for reach in [Reach { home: vec!["192.168.77.1".into()], ..Reach::default() }, Reach { any_home_name: true, ..Reach::default() }] {
            let err = Fetcher::guarded(reach).fetch(&request("http://192.168.77.1:9/"), &|_| true).unwrap_err();
            assert!(!err.to_string().contains("home network"), "{err}");
        }
    }

    /// A server with a certificate of its own, like Sunshine's web interface, answering one
    /// request per connection on loopback.
    fn self_signed_server() -> u16 {
        use rustls::pki_types::pem::PemObject;
        let cert = rustls::pki_types::CertificateDer::from_pem_slice(include_bytes!("../testdata/self-signed.crt")).unwrap();
        let key = rustls::pki_types::PrivateKeyDer::from_pem_slice(include_bytes!("../testdata/self-signed.key")).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .unwrap();
        let config = std::sync::Arc::new(config);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut tcp = stream;
                let mut tls = rustls::ServerConnection::new(config.clone()).unwrap();
                let mut stream = rustls::Stream::new(&mut tls, &mut tcp);
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                // A client that distrusts the certificate hangs up during the handshake.
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(n) if n > 0 => request.extend_from_slice(&buf[..n]),
                        _ => break,
                    }
                }
                if !request.is_empty() {
                    let _ = std::io::Write::write_all(&mut stream, b"HTTP/1.1 200 OK\r\ncontent-length: 7\r\nconnection: close\r\n\r\ntrusted");
                    stream.conn.send_close_notify();
                    let _ = stream.conn.complete_io(stream.sock);
                }
            }
        });
        port
    }

    #[test]
    fn a_servers_own_certificate_is_trusted_only_where_the_plugin_asked() {
        let port = self_signed_server();
        let url = format!("https://127.0.0.1:{port}/api/apps");
        let loopback = Reach { this_device: vec!["127.0.0.1".into()], home: vec!["127.0.0.1".into()], ..Reach::default() };

        // Without the flag the certificate is checked like any other and fails.
        let err = Fetcher::guarded(loopback.clone()).fetch(&HttpRequest::get(url.clone()), &|_| true).unwrap_err().to_string();
        assert!(err.to_ascii_lowercase().contains("certificate") || err.contains("Unknown") || err.contains("tls"), "{err}");

        // With it, a server the plugin was given answers.
        let trusting = Fetcher::guarded(Reach { self_signed: true, ..loopback.clone() });
        assert_eq!(trusting.fetch(&HttpRequest::get(url.clone()), &|_| true).unwrap().body, "trusted");
        let dir = tempfile::tempdir().unwrap();
        let download = trusting.download(&url, dir.path(), 1024, Duration::from_secs(5), &|_| true).unwrap();
        assert_eq!(std::fs::read(download.path).unwrap(), b"trusted");

        // By name, the flag covers only servers given or named and home-network names.
        let public = Fetcher::guarded(Reach { self_signed: true, home: vec!["nas.example.org".into()], any_home_name: true, ..Reach::default() });
        assert!(public.trusts_own_certificate("nas.example.org"));
        assert!(public.trusts_own_certificate("192.168.0.20") && public.trusts_own_certificate("gaming-pc") && public.trusts_own_certificate("pc.local"));
        assert!(!public.trusts_own_certificate("api.example.com") && !public.trusts_own_certificate("8.8.8.8"));
        assert!(!Fetcher::guarded(Reach { home: vec!["nas.example.org".into()], ..Reach::default() }).trusts_own_certificate("nas.example.org"));
        assert!(!Fetcher::new().trusts_own_certificate("192.168.0.20"));

        // By address, an unverified connection never leaves the home network, even for a server
        // the plugin was given or names; a verified one to the same address goes through.
        let resolver = GuardedResolver { inner: DefaultResolver::default(), reach: Reach { self_signed: true, home: vec!["8.8.8.8".into(), "192.168.77.1".into()], ..Reach::default() } };
        let timeout = || NextTimeout { after: Duration::from_secs(1).into(), reason: ureq::Timeout::Resolve };
        let unverified = ureq::Agent::config_builder().tls_config(TlsConfig::builder().disable_verification(true).build()).build();
        let verified = ureq::Agent::config_builder().build();
        let public: Uri = "https://8.8.8.8:9/".parse().unwrap();
        let err = resolver.resolve(&public, &unverified, timeout()).unwrap_err().to_string();
        assert!(err.contains("public internet"), "{err}");
        assert!(resolver.resolve(&public, &verified, timeout()).is_ok());
        assert!(resolver.resolve(&"http://8.8.8.8:9/".parse().unwrap(), &unverified, timeout()).is_ok());
        assert!(resolver.resolve(&"https://192.168.77.1:9/".parse().unwrap(), &unverified, timeout()).is_ok());

        // An address literal in the allow list counts as this device's, and is held to the same rule.
        let listed = Reach { self_signed: true, this_device: vec!["8.8.8.8".into(), "127.0.0.1".into()], home: vec!["8.8.8.8".into(), "127.0.0.1".into()], ..Reach::default() };
        let resolver = GuardedResolver { inner: DefaultResolver::default(), reach: listed };
        let err = resolver.resolve(&public, &unverified, timeout()).unwrap_err().to_string();
        assert!(err.contains("public internet"), "{err}");
        assert!(resolver.resolve(&public, &verified, timeout()).is_ok());
        assert!(resolver.resolve(&"https://127.0.0.1:9/".parse().unwrap(), &unverified, timeout()).is_ok());
    }

    #[test]
    fn a_guarded_fetcher_will_not_reach_loopback_by_any_name() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let fetcher = Fetcher::guarded(Reach::default());
        for url in [format!("http://127.0.0.1:{port}/"), format!("http://2130706433:{port}/"), format!("http://localhost:{port}/"), format!("http://[::ffff:127.0.0.1]:{port}/")] {
            let err = fetcher.fetch(&HttpRequest::get(url.clone()), &|_| true).unwrap_err();
            assert!(err.to_string().contains("this device"), "{url}: {err}");
        }
        let named = Fetcher::guarded(Reach { this_device: vec!["127.0.0.1".into()], ..Reach::default() });
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok");
            }
        });
        let r = named.fetch(&HttpRequest::get(format!("http://127.0.0.1:{port}/")), &|_| true).unwrap();
        assert_eq!(r.body, "ok");
    }

    #[test]
    fn a_link_a_person_gave_reaches_the_home_network_but_never_this_device() {
        let dir = tempfile::tempdir().unwrap();
        let fail = |reach: Reach, url: &str| match Fetcher::guarded(reach).download(url, dir.path(), 1024, Duration::from_millis(500), &|_| true) {
            Ok(_) => panic!("{url} was downloaded"),
            Err(e) => e.to_string(),
        };
        let given = Reach { whole_home: true, ..Reach::default() };

        // Loopback is refused by any name, before a request is made.
        let tv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        tv.set_nonblocking(true).unwrap();
        let port = tv.local_addr().unwrap().port();
        for url in [format!("http://127.0.0.1:{port}/a.lgp"), format!("http://localhost:{port}/a.lgp"), format!("http://[::1]:{port}/a.lgp")] {
            let err = fail(given.clone(), &url);
            assert!(err.contains("this device"), "{url}: {err}");
        }

        // A home address is tried and simply does not answer; a link-local one is never tried.
        let err = fail(given.clone(), "http://192.168.77.1:9/a.lgp");
        assert!(!err.contains("home network"), "{err}");
        let err = fail(given.clone(), "http://169.254.77.1:9/a.lgp");
        assert!(err.contains("home network"), "{err}");
        let err = fail(given.clone(), "file:///etc/passwd");
        assert!(err.contains("not an http or https link"), "{err}");

        // Redirects keep to the same rules.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server_port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for location in ["ftp://example.com/a.lgp".to_string(), format!("http://localhost:{port}/a.lgp")] {
                if let Ok((mut s, _)) = server.accept() {
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf);
                    let reply = format!("HTTP/1.1 302 Found\r\nlocation: {location}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                    let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
                }
            }
        });
        let test_server = Reach { this_device: vec!["127.0.0.1".into()], ..given };
        let err = fail(test_server.clone(), &format!("http://127.0.0.1:{server_port}/one"));
        assert!(err.contains("not an http or https link"), "{err}");
        let err = fail(test_server, &format!("http://127.0.0.1:{server_port}/two"));
        assert!(err.contains("this device"), "{err}");
        assert!(tv.accept().is_err(), "a request reached this device");
    }

    #[test]
    fn headers_stay_with_their_origin() {
        // Two servers: the first redirects to the second, which reports what it was sent.
        let second = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let second_port = second.local_addr().unwrap().port();
        let first = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let first_port = first.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = first.accept() {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let reply = format!("HTTP/1.1 302 Found\r\nlocation: http://localhost:{second_port}/next\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
            }
        });
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = second.accept() {
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let seen = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                let body = if seen.contains("x-plex-token") { "leaked" } else { "clean" };
                let reply = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
            }
        });
        let fetcher = Fetcher::new();
        let req = HttpRequest::get(format!("http://127.0.0.1:{first_port}/start")).header("X-Plex-Token", "secret");
        let r = fetcher.fetch(&req, &|_| true).unwrap();
        assert_eq!(r.body, "clean");
    }

    #[test]
    fn a_picture_s_headers_go_with_the_request_and_stay_with_their_origin() {
        // Each server sends /away to the other and answers anything else with the key it was sent.
        let serve = |listener: std::net::TcpListener, other: u16| {
            std::thread::spawn(move || {
                for mut s in listener.incoming().flatten() {
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let asked = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let header = |name: &str| asked.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_string())).unwrap_or_default();
                    let reply = if asked.starts_with("GET /away") {
                        format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{other}/there\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                    } else if asked.starts_with("GET /round") {
                        format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{other}/back\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                    } else if asked.starts_with("GET /back") {
                        format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{other}/home\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                    } else if asked.starts_with("GET /same") {
                        "HTTP/1.1 302 Found\r\nlocation: /there\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string()
                    } else {
                        let body = format!("key={} auth={}", header("x-api-key"), header("authorization"));
                        format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
                    };
                    let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
                }
            });
        };
        let (first, second) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("127.0.0.1:0").unwrap());
        let (first_port, second_port) = (first.local_addr().unwrap().port(), second.local_addr().unwrap().port());
        serve(first, second_port);
        serve(second, first_port);
        let dir = tempfile::tempdir().unwrap();
        let fetcher = Fetcher::new();
        let got = |address: String, headers: &[(&str, &str)]| {
            let headers = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            let fetched = fetcher.download_with(&address, &headers, dir.path(), 1 << 20, Duration::from_secs(5), &|_| true).unwrap();
            std::fs::read_to_string(fetched.path).unwrap()
        };
        let at = |path: &str| format!("http://127.0.0.1:{first_port}{path}");
        assert_eq!(got(at("/poster.jpg"), &[("X-Api-Key", "secret")]), "key=secret auth=");
        // A redirect on the same server keeps them, and one to another server goes without.
        assert_eq!(got(at("/same"), &[("X-Api-Key", "secret")]), "key=secret auth=");
        assert_eq!(got(at("/away"), &[("X-Api-Key", "secret"), ("Authorization", "Bearer t")]), "key= auth=");
        // One that leaves and comes back to the first server arrives there without them too.
        assert_eq!(got(at("/round"), &[("X-Api-Key", "secret")]), "key= auth=");
        // The same host on another port is another server.
        assert_eq!(got(format!("http://127.0.0.1:{second_port}/away"), &[("X-Api-Key", "secret")]), "key= auth=");
        // A sign-in in the address is used where the headers bring none of their own.
        let signed = |path: &str| format!("http://me:pw@127.0.0.1:{first_port}{path}");
        assert_eq!(got(signed("/a.jpg"), &[("X-Api-Key", "secret")]), "key=secret auth=Basic bWU6cHc=");
        assert_eq!(got(signed("/b.jpg"), &[("authorization", "Bearer t")]), "key= auth=Bearer t");
        // With no headers it is the download it always was.
        assert_eq!(std::fs::read_to_string(fetcher.download(&at("/plain.jpg"), dir.path(), 1 << 20, Duration::from_secs(5), &|_| true).unwrap().path).unwrap(), "key= auth=");
    }

    /// Reads one request and returns its request line and body.
    fn read_request(s: &mut std::net::TcpStream) -> (String, String) {
        let (mut buf, mut chunk) = (Vec::new(), [0u8; 2048]);
        let mut more = |buf: &mut Vec<u8>| {
            let n = s.read(&mut chunk).unwrap_or(0);
            buf.extend_from_slice(&chunk[..n]);
            n > 0
        };
        let head_end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            if !more(&mut buf) {
                break buf.len();
            }
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
        let length: usize = head
            .lines()
            .find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok()))
            .unwrap_or(0);
        while buf.len() < head_end + length && more(&mut buf) {}
        (head.lines().next().unwrap_or("").to_string(), String::from_utf8_lossy(&buf[head_end..]).into_owned())
    }

    #[test]
    fn a_body_stays_with_its_origin() {
        // Each server redirects /same to itself and /away to the other, and echoes the rest.
        let serve = |listener: std::net::TcpListener, other: u16| {
            std::thread::spawn(move || {
                for mut s in listener.incoming().flatten() {
                    let (line, body) = read_request(&mut s);
                    let reply = match line.split(' ').nth(1).unwrap_or("") {
                        "/same" => "HTTP/1.1 307 Temporary Redirect\r\nlocation: /echo\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string(),
                        "/away" => format!("HTTP/1.1 307 Temporary Redirect\r\nlocation: http://127.0.0.1:{other}/echo\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"),
                        _ => {
                            let echo = format!("{} {body}", line.split(' ').next().unwrap_or(""));
                            format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{echo}", echo.len())
                        }
                    };
                    let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
                }
            });
        };
        let (first, second) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("127.0.0.1:0").unwrap());
        let (first_port, second_port) = (first.local_addr().unwrap().port(), second.local_addr().unwrap().port());
        serve(first, second_port);
        serve(second, first_port);
        let login = |path: &str| HttpRequest { method: "POST".into(), body: Some("user=me&password=secret".into()), ..HttpRequest::get(format!("http://127.0.0.1:{first_port}{path}")) };
        let fetcher = Fetcher::new();
        assert_eq!(fetcher.fetch(&login("/same"), &|_| true).unwrap().body, "POST user=me&password=secret");
        assert_eq!(fetcher.fetch(&login("/away"), &|_| true).unwrap().body, "POST ");
    }

    #[test]
    fn a_request_carries_bytes_that_are_not_text() {
        // The server answers with the length of the body and its bytes as hex.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let (mut buf, mut chunk) = (Vec::new(), [0u8; 2048]);
                let (head_end, length) = loop {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..at]).to_ascii_lowercase();
                        break (at + 4, head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0));
                    }
                    if n == 0 {
                        break (buf.len(), 0);
                    }
                };
                while buf.len() < head_end + length {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let body = format!("{} {}", length, hex::encode(&buf[head_end..]));
                let reply = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
            }
        });
        let fetcher = Fetcher::new();
        let post = HttpRequest { method: "POST".into(), ..HttpRequest::get(format!("http://127.0.0.1:{port}/upload")) };
        let bytes = [0u8, 0xff, 0x80, b'\n', 0xc3, 0x28];
        assert_eq!(fetcher.fetch(&post.clone().with_bytes(&bytes), &|_| true).unwrap().body, "6 00ff800ac328");
        // Text is sent as it is, and bytes given beside it are what is sent.
        assert_eq!(fetcher.fetch(&HttpRequest { body: Some("hi".into()), ..post.clone() }, &|_| true).unwrap().body, "2 6869");
        let both = HttpRequest { body: Some("text".into()), body_base64: Some(crate::api::base64_encode(&[1, 2])), ..post.clone() };
        assert_eq!(fetcher.fetch(&both, &|_| true).unwrap().body, "2 0102");
        assert_eq!(fetcher.fetch(&post, &|_| true).unwrap().body, "0 ");
    }

    #[test]
    fn a_fragment_tells_two_pictures_at_one_address_apart_and_is_never_sent() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let (line, _) = read_request(&mut s);
                let reply = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{line}", line.len());
                let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let fetcher = Fetcher::new();
        let get = |fragment: &str| fetcher.download(&format!("http://me:pw@127.0.0.1:{port}/api/covers/1#{fragment}"), dir.path(), 1024, Duration::from_secs(5), &|_| true).unwrap();
        let (one, other) = (get("1a2b"), get("3c4d"));
        assert_ne!(one.path, other.path);
        for path in [one.path, other.path] {
            assert_eq!(std::fs::read_to_string(path).unwrap(), "GET /api/covers/1 HTTP/1.1");
        }
    }

    #[test]
    fn a_compressed_body_is_capped_at_its_unpacked_size() {
        // Zeros pack down to far less than the cap, so only the unpacked size can exceed it.
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut gz, &vec![0u8; 1 << 20]).unwrap();
        let packed = gz.finish().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for _ in 0..2 {
                if let Ok((mut s, _)) = listener.accept() {
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf);
                    let head = format!("HTTP/1.1 200 OK\r\ncontent-encoding: gzip\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", packed.len());
                    let _ = std::io::Write::write_all(&mut s, head.as_bytes());
                    let _ = std::io::Write::write_all(&mut s, &packed);
                }
            }
        });
        let mut fetcher = Fetcher::new();
        fetcher.max_body = 64 * 1024;
        let Err(err) = fetcher.fetch(&HttpRequest::get(format!("http://127.0.0.1:{port}/")), &|_| true) else {
            panic!("an oversized body was read");
        };
        assert!(err.to_string().contains("body is larger than"), "{err}");
        let dir = tempfile::tempdir().unwrap();
        let Err(err) = fetcher.download(&format!("http://127.0.0.1:{port}/art"), dir.path(), 64 * 1024, Duration::from_secs(5), &|_| true) else {
            panic!("an oversized download was kept");
        };
        assert!(err.to_string().contains("body is larger than"), "{err}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn the_timeout_covers_every_redirect() {
        // A server that is slow to answer and always redirects back to itself.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf);
                    std::thread::sleep(Duration::from_millis(500));
                    let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 302 Found\r\nlocation: /again\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                });
            }
        });
        let fetcher = Fetcher::new();
        let url = format!("http://127.0.0.1:{port}/start");
        let timeout = Duration::from_millis(800);

        let started = Instant::now();
        let err = fetcher.fetch(&HttpRequest { timeout_ms: timeout.as_millis() as u32, ..HttpRequest::get(url.clone()) }, &|_| true).unwrap_err();
        assert!(err.to_string().contains("took too long to answer. Check that it is on, then try again."), "{err}");
        assert!(started.elapsed() < timeout * 2, "{:?}", started.elapsed());

        let dir = tempfile::tempdir().unwrap();
        let started = Instant::now();
        let Err(err) = fetcher.download(&url, dir.path(), 1024, timeout, &|_| true) else { panic!("the download finished") };
        assert!(err.to_string().contains("took too long to answer. Check that it is on, then try again."), "{err}");
        assert!(started.elapsed() < timeout * 2, "{:?}", started.elapsed());
    }
}
