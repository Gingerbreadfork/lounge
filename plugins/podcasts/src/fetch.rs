//! Reading a feed: only what changed, and only the start of one too big.

use super::*;

/// Why a feed did not come: it is gone, it is too big even in part, the refresh's fetches are
/// used up, the server did not answer, or something else said in a sentence.
pub(crate) enum FeedError {
    Gone(String),
    TooLarge(String),
    Budget,
    Unanswered(String),
    Other(String),
}

/// A feed's text with what the server said about it, or that nothing has changed.
pub(crate) enum Fetched {
    Unchanged,
    Body(FeedBody),
}

pub(crate) struct FeedBody {
    pub(crate) text: String,
    pub(crate) etag: Option<String>,
    pub(crate) last_modified: Option<String>,
    /// Only the start of the feed was asked for.
    pub(crate) partial: bool,
    /// What the answer cost to read, in bytes, with the slow kind counted several times over.
    pub(crate) weight: usize,
}

/// The feed at `url`. With what was kept from last time, the server is asked only for what
/// changed; a feed the host finds too big is asked for again from its start.
pub(crate) fn fetch_feed(url: &str, cached: Option<&Show>, timeout_ms: u32) -> Result<Fetched, FeedError> {
    let partial = cached.is_some_and(|s| s.partial);
    match fetch_feed_once(url, cached, partial.then_some(PARTIAL_BYTES), timeout_ms) {
        Err(FeedError::TooLarge(_)) if !partial => fetch_feed_once(url, None, Some(PARTIAL_BYTES), timeout_ms),
        other => other,
    }
}

/// What is said of a feed too big for the host, when it is read and while it is left alone.
pub(crate) fn too_large(url: &str) -> String {
    t!("The feed at {address} is too big to read, even in part. Only its newest episodes are needed; the publisher's other links may give a smaller feed.", address = sdk::address(url))
}

/// One request for the feed at `url`, or for only its first bytes when `first_bytes` is set.
pub(crate) fn fetch_feed_once(url: &str, cached: Option<&Show>, first_bytes: Option<usize>, timeout_ms: u32) -> Result<Fetched, FeedError> {
    let mut req = HttpRequest::get(url).header("Accept", "application/rss+xml, application/atom+xml, application/xml, text/xml, */*").header("User-Agent", concat!("Lounge/", env!("CARGO_PKG_VERSION"), " (Android TV podcast reader)"));
    req.timeout_ms = timeout_ms;
    if let Some(bytes) = first_bytes {
        req = req.header("Range", &format!("bytes=0-{}", bytes - 1)).header("Accept-Encoding", "identity");
    } else if let Some(c) = cached {
        if let Some(etag) = &c.etag {
            req = req.header("If-None-Match", etag);
        }
        if let Some(when) = &c.last_modified {
            req = req.header("If-Modified-Since", when);
        }
    }
    let r = host::fetch(&req).map_err(|e| {
        if e == host::TOO_LARGE {
            FeedError::TooLarge(too_large(url))
        } else if e == host::BUDGET_SPENT {
            FeedError::Budget
        } else {
            sdk::warn!("{e}");
            if host::is_untrusted(&e) {
                return FeedError::Other(sdk::untrusted(url));
            }
            FeedError::Unanswered(t!("The feed at {address} didn't answer. Check the link in the plugin's settings and the TV's connection.", address = sdk::address(url)))
        }
    })?;
    match r.status {
        304 => Ok(Fetched::Unchanged),
        404 | 410 => Err(FeedError::Gone(t!("There is no feed at {address} any more. Check the link in the plugin's settings.", address = sdk::address(url)))),
        s if !(200..300).contains(&s) => Err(FeedError::Other(t!("The feed at {address} answered with error {status}. Try again later.", address = sdk::address(url), status = s))),
        s => {
            let header = |name: &str| r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()).filter(|v| !v.is_empty());
            let etag = header("etag");
            let last_modified = header("last-modified");
            let (text, weight) = feed_text(r);
            Ok(Fetched::Body(FeedBody { text, etag, last_modified, partial: first_bytes.is_some() && s == 206, weight }))
        }
    }
}

/// A feed's text from the answer. Text that is not UTF-8 is read as Latin-1, which is what a
/// feed that says so, or says nothing, almost always is; it costs the host several times the
/// fuel, and weighs accordingly. UTF-8 cut off inside its last character, as the start of a
/// feed often is, is read as UTF-8 without that character.
pub(crate) fn feed_text(r: HttpResponse) -> (String, usize) {
    if r.body_base64.is_none() {
        let weight = r.body.len();
        return (r.body, weight);
    }
    let mut bytes = sdk::body_bytes(r);
    if let Err(e) = std::str::from_utf8(&bytes)
        && e.error_len().is_none()
    {
        bytes.truncate(e.valid_up_to());
        let weight = bytes.len() * UTF8_FROM_BYTES;
        return (String::from_utf8(bytes).unwrap_or_default(), weight);
    }
    let weight = bytes.len() * 6;
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_ascii_lowercase();
    let text = if head.contains("iso-8859-1") || head.contains("windows-1252") || head.contains("latin1") || !head.contains("utf-8") {
        bytes.iter().map(|&b| b as char).collect()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    (text, weight)
}
