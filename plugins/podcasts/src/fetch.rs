//! Reading a feed: only what changed, and only the start of one too big.

use super::*;

/// Why a feed did not come: it is gone, it is too big even in part, the refresh's fetches are
/// used up, its certificate is not trusted, the server did not answer, or it answered with an
/// error.
pub(crate) enum FeedError {
    Gone,
    TooLarge,
    Budget,
    Untrusted,
    Unanswered,
    Status(u16),
}

/// Where the person added a feed, which is where a message sends them to mend it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Added {
    InSettings,
    OnTheTv,
    /// A press on a tile or a sheet, which names no place.
    Pressed,
}

/// A feed as a message names it: by its podcast's title when known and by its host otherwise.
/// An address can carry a key of the person's, so its path is never shown or logged.
pub(crate) struct Named {
    pub(crate) title: String,
    pub(crate) host: String,
}

impl Named {
    pub(crate) fn of(url: &str, title: &str) -> Named {
        Named { title: title.trim().to_string(), host: host_name(url) }
    }

    /// What is said of a feed too big for the host, when it is read and while it is left alone.
    pub(crate) fn too_large(&self) -> String {
        if self.title.is_empty() {
            t!("The feed at {address} is too big to read, even in part. Only its newest episodes are needed; the publisher's other links may give a smaller feed.", address = self.host)
        } else {
            // Translators: {title} is a podcast's name.
            t!("The feed of {title} is too big to read, even in part. Only its newest episodes are needed; the publisher's other links may give a smaller feed.", title = self.title)
        }
    }

    /// What is said of a feed that is not there, or that holds no podcast.
    pub(crate) fn gone(&self, added: Added) -> String {
        match (added, self.title.is_empty()) {
            (Added::InSettings, true) => t!("There is no feed at {address} any more. Check the link in the plugin's settings.", address = self.host),
            // Translators: {title} is a podcast's name.
            (Added::InSettings, false) => t!("The feed of {title} is gone. Check the link in the plugin's settings.", title = self.title),
            (Added::OnTheTv, true) => t!("There is no podcast feed at {address} any more. Stop following it from its tile on the home.", address = self.host),
            // Translators: {title} is a podcast's name.
            (Added::OnTheTv, false) => t!("The feed of {title} is gone. Stop following it from its tile on the home.", title = self.title),
            // The show may have no link in the settings to check.
            (Added::Pressed, true) => t!("There is no feed at {address} any more.", address = self.host),
            // Translators: {title} is a podcast's name.
            (Added::Pressed, false) => t!("The feed of {title} is gone.", title = self.title),
        }
    }

    fn unanswered(&self, added: Added) -> String {
        match (added, self.title.is_empty()) {
            (Added::OnTheTv, true) => t!("The feed at {address} didn't answer. Check the TV's connection, or stop following the podcast from its tile on the home.", address = self.host),
            // Translators: {title} is a podcast's name.
            (Added::OnTheTv, false) => t!("The feed of {title} didn't answer. Check the TV's connection, or stop following the podcast from its tile on the home.", title = self.title),
            (_, true) => t!("The feed at {address} didn't answer. Check the link in the plugin's settings and the TV's connection.", address = self.host),
            // Translators: {title} is a podcast's name.
            (_, false) => t!("The feed of {title} didn't answer. Check the link in the plugin's settings and the TV's connection.", title = self.title),
        }
    }

    /// The sentence for a feed that did not come.
    pub(crate) fn say(&self, error: &FeedError, added: Added) -> String {
        match error {
            FeedError::Gone => self.gone(added),
            FeedError::TooLarge => self.too_large(),
            FeedError::Budget => host::BUDGET_SPENT.into(),
            FeedError::Untrusted => sdk::untrusted(&self.host),
            FeedError::Unanswered => self.unanswered(added),
            FeedError::Status(status) if self.title.is_empty() => t!("The feed at {address} answered with error {status}. Try again later.", address = self.host, status = status),
            // Translators: {title} is a podcast's name.
            FeedError::Status(status) => t!("The feed of {title} answered with error {status}. Try again later.", title = self.title, status = status),
        }
    }
}

/// The host in `url`, with its port where it names one.
pub(crate) fn host_name(url: &str) -> String {
    let address = sdk::address(url);
    address.split('/').next().unwrap_or_default().to_string()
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
/// changed, whether the feed is read whole or from its start; a feed the host finds too big is
/// asked for again from its start.
pub(crate) fn fetch_feed(url: &str, cached: Option<&Show>, timeout_ms: u32) -> Result<Fetched, FeedError> {
    let partial = cached.is_some_and(|s| s.partial);
    match fetch_feed_once(url, cached, partial.then_some(PARTIAL_BYTES), timeout_ms) {
        Err(FeedError::TooLarge) if !partial => fetch_feed_once(url, None, Some(PARTIAL_BYTES), timeout_ms),
        other => other,
    }
}

/// One request for the feed at `url`, or for only its first bytes when `first_bytes` is set.
pub(crate) fn fetch_feed_once(url: &str, cached: Option<&Show>, first_bytes: Option<usize>, timeout_ms: u32) -> Result<Fetched, FeedError> {
    let mut req = HttpRequest::get(url).header("Accept", "application/rss+xml, application/atom+xml, application/xml, text/xml, */*").header("User-Agent", concat!("Lounge/", env!("CARGO_PKG_VERSION"), " (Android TV podcast reader)"));
    req.timeout_ms = timeout_ms;
    if let Some(bytes) = first_bytes {
        req = req.header("Range", &format!("bytes=0-{}", bytes - 1)).header("Accept-Encoding", "identity");
    }
    if let Some(c) = cached {
        if let Some(etag) = &c.etag {
            req = req.header("If-None-Match", etag);
        }
        if let Some(when) = &c.last_modified {
            req = req.header("If-Modified-Since", when);
        }
    }
    let r = host::fetch(&req).map_err(|e| {
        if e == host::TOO_LARGE {
            FeedError::TooLarge
        } else if e == host::BUDGET_SPENT {
            FeedError::Budget
        } else if host::is_untrusted(&e) {
            sdk::warn!("the certificate of {} is not one the TV trusts", host_name(url));
            FeedError::Untrusted
        } else {
            // The TV's own words name the whole address, so only their kind is logged.
            sdk::warn!("{} {}", host_name(url), if host::is_slow(&e) { "took too long to answer" } else { "could not be reached" });
            FeedError::Unanswered
        }
    })?;
    match r.status {
        304 => Ok(Fetched::Unchanged),
        404 | 410 => Err(FeedError::Gone),
        s if !(200..300).contains(&s) => Err(FeedError::Status(s)),
        s => {
            let header = |name: &str| r.header(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
            let etag = header("etag");
            let last_modified = header("last-modified");
            let (text, weight) = feed_text(r);
            Ok(Fetched::Body(FeedBody { text, etag, last_modified, partial: first_bytes.is_some() && s == 206, weight }))
        }
    }
}

/// What the upper half of each older encoding stands for, byte by byte.
const WINDOWS_1252: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}Ž\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}žŸ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const WINDOWS_1250: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const LATIN_2: &str = "\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";

/// A feed's text from the answer. Text that is not UTF-8 is read in the encoding the feed names,
/// or its server, or as Windows-1252 where neither does; it costs the host several times the
/// fuel, and weighs accordingly. UTF-8 cut off inside its last character, as the start of a
/// feed often is, is read as UTF-8 without that character.
pub(crate) fn feed_text(r: HttpResponse) -> (String, usize) {
    if r.body_base64.is_none() {
        let weight = r.body.len();
        return (r.body, weight);
    }
    let named = r.header("content-type").map(str::to_ascii_lowercase);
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
    let declared = head.split_once("encoding=").map(|(_, value)| value.trim_start_matches(['"', '\'']).split(['"', '\'', ' ', '?']).next().unwrap_or("").to_string());
    let upper = match declared.as_deref().or(named.as_deref()).unwrap_or("") {
        e if e.contains("utf-8") || e.contains("utf8") => return (String::from_utf8_lossy(&bytes).into_owned(), weight),
        e if e.contains("8859-2") => LATIN_2,
        e if e.contains("1250") => WINDOWS_1250,
        _ => WINDOWS_1252,
    };
    let upper: Vec<char> = upper.chars().collect();
    (bytes.iter().map(|&byte| if byte < 0x80 { byte as char } else { upper[usize::from(byte) - 0x80] }).collect(), weight)
}
