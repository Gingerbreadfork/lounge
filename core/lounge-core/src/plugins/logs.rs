//! Each plugin's log, kept short and with addresses cut down to where they lead.

use super::PluginManager;
use crate::now_ms;
use lounge_plugins::http::redact;
use parking_lot::Mutex;
use std::collections::{BTreeSet, HashMap, VecDeque};

const LOG_LINES: usize = 200;
const LOG_LINE_BYTES: usize = 4096;

/// `text` cut to at most `max` bytes on a character boundary.
pub(crate) fn clip_bytes(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The first `max` characters of `text`, for words a person reads.
pub(super) fn clip_chars(text: &str, max: usize) -> &str {
    text.char_indices().nth(max).map_or(text, |(end, _)| &text[..end])
}

/// `text` with each URL in it cut down to where it leads, so a plugin's log and errors, which
/// every paired phone can read, never carry a password or token it fetched with.
pub(super) fn redact_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let start = rest[..at]
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            .last()
            .map_or(at, |(i, _)| i);
        out.push_str(&rest[..start]);
        if start == at {
            out.push_str("://");
            rest = &rest[at + 3..];
            continue;
        }
        let end = rest[at..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`')).map_or(rest.len(), |i| at + i);
        out.push_str(&redact(&rest[start..end]));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// `text` with nothing after the server and its port in each address on one of `servers`.
fn cut_to_server(text: &str, servers: &BTreeSet<String>) -> String {
    let mut text = text.to_string();
    for server in servers {
        let mut from = 0;
        // Only ASCII letters change, so a place in the lower-case copy is the same in the text.
        while let Some(at) = text[from..].to_ascii_lowercase().find(server.as_str()) {
            let after = from + at + server.len();
            let port = text[after..].strip_prefix(':').map_or(0, |rest| 1 + rest.bytes().take_while(u8::is_ascii_digit).count());
            from = after + port;
            if text[from..].starts_with(['/', '?', '#']) {
                let end = text[from..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`')).map_or(text.len(), |i| from + i);
                text.replace_range(from..end, "");
            }
        }
    }
    text
}

/// The server in an address, in lower case and without its port, or nothing when the value is not one.
pub(super) fn server_of(value: &str) -> Option<String> {
    let value = value.trim();
    let (scheme, rest) = value.split_once("://").map_or((None, value), |(scheme, rest)| (Some(scheme), rest));
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    if scheme.is_none() && (authority.len() == rest.len() || !authority.contains(['.', ':'])) {
        return None;
    }
    let server = match authority.find(']') {
        Some(end) => &authority[..=end],
        None => authority.split(':').next()?,
    };
    Some(server.to_ascii_lowercase()).filter(|s| !s.is_empty() && !s.contains(char::is_whitespace))
}

/// Every plugin's log, and the servers its secret settings lead to. An address given as a secret
/// often has the account in its path, so what is kept or shown names no more than its server. A
/// secret that is no address, such as a password, is left out of what is kept altogether.
#[derive(Default)]
pub(crate) struct Logs {
    pub(super) lines: Mutex<HashMap<String, VecDeque<String>>>,
    secret_servers: Mutex<HashMap<String, BTreeSet<String>>>,
    secret_words: Mutex<HashMap<String, BTreeSet<String>>>,
}

/// The shortest secret that is cut from a log. A shorter one is too likely to be part of other words.
const SHORTEST_CUT: usize = 6;

impl Logs {
    /// Notes where a secret handed to a plugin leads. One setting may hold several addresses. Those
    /// set apart by a semicolon or a Chinese comma are noted too, but a password may hold such a mark,
    /// so a value that is no address without splitting there is still left out as a word.
    pub(super) fn note_secret(&self, plugin: &str, value: &str) {
        let plain = |c: char| c.is_whitespace() || c == ',';
        let named = value.split(plain).filter_map(server_of).next().is_some();
        let servers: Vec<String> = value.split(plain).chain(value.split(|c: char| plain(c) || matches!(c, ';' | '，' | '、' | '；'))).filter_map(server_of).collect();
        if !servers.is_empty() {
            self.secret_servers.lock().entry(plugin.to_string()).or_default().extend(servers);
        }
        if !named && value.trim().len() >= SHORTEST_CUT {
            self.secret_words.lock().entry(plugin.to_string()).or_default().insert(value.trim().to_string());
        }
    }

    pub(super) fn forget(&self, plugin: &str) {
        self.lines.lock().remove(plugin);
        self.secret_servers.lock().remove(plugin);
        self.secret_words.lock().remove(plugin);
    }

    /// A plugin's words as they may be kept and shown.
    pub(super) fn cut(&self, plugin: &str, text: &str) -> String {
        let mut text = redact_urls(text);
        if let Some(words) = self.secret_words.lock().get(plugin) {
            for word in words {
                text = text.replace(word.as_str(), "…");
            }
        }
        match self.secret_servers.lock().get(plugin) {
            Some(servers) => cut_to_server(&text, servers),
            None => text,
        }
    }
}

pub(super) fn push_log(logs: &Logs, plugin: &str, level: i32, message: &str) {
    let tag = ["debug", "info", "warn", "error"].get(level as usize).copied().unwrap_or("log");
    let line = format!("{} {tag}: {}", now_ms(), clip_bytes(&logs.cut(plugin, message), LOG_LINE_BYTES));
    let mut logs = logs.lines.lock();
    let q = logs.entry(plugin.to_string()).or_default();
    if q.len() >= LOG_LINES {
        q.pop_front();
    }
    q.push_back(line);
}

impl PluginManager {
    pub fn logs(&self, plugin: &str) -> Vec<String> {
        self.logs.lines.lock().get(plugin).map(|q| q.iter().cloned().collect()).unwrap_or_default()
    }
}
