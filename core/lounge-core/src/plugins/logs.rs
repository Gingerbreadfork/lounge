//! Each plugin's log, kept short and with addresses cut down to where they lead.

use super::PluginManager;
use crate::now_ms;
use lounge_plugins::http::redact;
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};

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

pub(super) fn push_log(logs: &Mutex<HashMap<String, VecDeque<String>>>, plugin: &str, level: i32, message: &str) {
    let tag = ["debug", "info", "warn", "error"].get(level as usize).copied().unwrap_or("log");
    let line = format!("{} {tag}: {}", now_ms(), clip_bytes(&redact_urls(message), LOG_LINE_BYTES));
    let mut logs = logs.lock();
    let q = logs.entry(plugin.to_string()).or_default();
    if q.len() >= LOG_LINES {
        q.pop_front();
    }
    q.push_back(line);
}

impl PluginManager {
    pub fn logs(&self, plugin: &str) -> Vec<String> {
        self.logs.lock().get(plugin).map(|q| q.iter().cloned().collect()).unwrap_or_default()
    }
}
