//! `lgp-tool words`: keeps a plugin's translation catalogs in step with the text in its source.
//! `sync` writes `locales/<tag>.po` from the `t!`, `tc!`, `tn!` and `mark!` calls in `src/`,
//! keeping what is translated, and `check` says what is missing or wrong.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// The languages `sdk::locales!()` carries when it names none.
const LOUNGE_LANGUAGES: [&str; 17] = ["cs", "de", "es", "fil", "fr", "hu", "id", "it", "nl", "pl", "pt-BR", "pt-PT", "ro", "ru", "tr", "zh-CN", "zh-TW"];

/// The plural rule gettext tools expect in a catalog's header, by language.
const PLURAL_HEADERS: [(&str, &str); 18] = [
    ("fr", "nplurals=2; plural=(n > 1);"),
    ("fil", "nplurals=2; plural=(n > 1);"),
    ("pt", "nplurals=2; plural=(n > 1);"),
    ("pt-BR", "nplurals=2; plural=(n > 1);"),
    ("pt-PT", "nplurals=2; plural=(n != 1);"),
    ("id", "nplurals=1; plural=0;"),
    ("ja", "nplurals=1; plural=0;"),
    ("ko", "nplurals=1; plural=0;"),
    ("zh", "nplurals=1; plural=0;"),
    ("ru", "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);"),
    ("uk", "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);"),
    ("pl", "nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);"),
    ("cs", "nplurals=3; plural=(n==1 ? 0 : n>=2 && n<=4 ? 1 : 2);"),
    ("sk", "nplurals=3; plural=(n==1 ? 0 : n>=2 && n<=4 ? 1 : 2);"),
    ("ro", "nplurals=3; plural=(n==1 ? 0 : (n==0 || (n%100>0 && n%100<20)) ? 1 : 2);"),
    ("lt", "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && (n%100<10 || n%100>=20) ? 1 : 2);"),
    ("lv", "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n!=0 ? 1 : 2);"),
    ("sl", "nplurals=4; plural=(n%100==1 ? 0 : n%100==2 ? 1 : n%100==3 || n%100==4 ? 2 : 3);"),
];
const ARABIC_PLURALS: &str = "nplurals=6; plural=(n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5);";
const DEFAULT_PLURALS: &str = "nplurals=2; plural=(n != 1);";

const USAGE: &str = "usage: lgp-tool words sync [folder] [--add tag]... | words check [folder]";

pub fn words(args: &[String]) -> Result<(), String> {
    let mut add = Vec::new();
    let mut rest = Vec::new();
    let mut given = args.iter();
    while let Some(arg) = given.next() {
        match arg.as_str() {
            "--add" => add.push(given.next().ok_or(USAGE)?.clone()),
            flag if flag.starts_with("--") => return Err(USAGE.into()),
            _ => rest.push(arg.as_str()),
        }
    }
    let folder = Path::new(rest.get(1).copied().unwrap_or("."));
    match rest.first().copied() {
        Some("sync") if rest.len() <= 2 => sync(folder, &add),
        Some("check") if rest.len() <= 2 && add.is_empty() => {
            let checked = check(folder)?;
            for problem in &checked.problems {
                println!("{problem}");
            }
            match (checked.problems.len(), checked.languages.is_empty()) {
                (0, true) => println!("{} texts, and no language to translate them into; lgp-tool words sync --add de starts one", checked.texts),
                (0, false) => println!("{} texts, complete in {}", checked.texts, checked.languages.join(", ")),
                (problems, _) => return Err(format!("\n{problems} problems in the translations")),
            }
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// A text marked for translation: its context, its English, and for a count its English for many.
#[derive(Clone, Debug, PartialEq)]
struct Message {
    context: Option<String>,
    text: String,
    plural: Option<String>,
    files: Vec<String>,
    notes: Vec<String>,
}

type Key = (Option<String>, String);

impl Message {
    fn key(&self) -> Key {
        (self.context.clone(), self.text.clone())
    }
}

/// One entry of a catalog: its forms, whether it needs a look, and the translator's comments.
/// An obsolete one is for text the source no longer holds, kept in case the text comes back.
#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    context: Option<String>,
    id: String,
    plural: Option<String>,
    forms: Vec<String>,
    fuzzy: bool,
    obsolete: bool,
    comments: Vec<String>,
}

fn plural_header(lang: &str) -> &'static str {
    let rule = |tag: &str| if tag == "ar" { Some(ARABIC_PLURALS) } else { PLURAL_HEADERS.iter().find(|(known, _)| *known == tag).map(|(_, rule)| *rule) };
    rule(lang).or_else(|| rule(lang.split('-').next().unwrap_or(lang))).unwrap_or(DEFAULT_PLURALS)
}

fn plural_count(lang: &str) -> usize {
    plural_header(lang).strip_prefix("nplurals=").and_then(|rest| rest[..1].parse().ok()).unwrap_or(2)
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Whether `b` can be part of a Rust name, which may hold letters beyond ASCII.
fn name_byte(b: u8) -> bool {
    word_byte(b) || b >= 0x80
}

/// Where the raw string that opens at `i` has its `r`, and its hashes, if one opens there.
/// A byte string or a C string has a letter before the `r`.
fn raw_opening(src: &[u8], i: usize) -> Option<(usize, usize)> {
    if i > 0 && name_byte(src[i - 1]) {
        return None;
    }
    let r = if matches!(src.get(i), Some(b'b' | b'c')) { i + 1 } else { i };
    raw_string(src, r).map(|hashes| (r, hashes))
}

/// Where the text of the string that opens at `i` ends, and the index after the string. One
/// the file ends inside has its text run to the end.
fn string_span(src: &[u8], i: usize) -> (usize, usize) {
    let end = end_of_string(src, i);
    let closed = end >= i + 2 && src[end - 1] == src[i] && !escaped(src, i, end - 1);
    (if closed { end - 1 } else { src.len() }, end)
}

/// Whether the byte at `at` in the string that opens at `i` is behind a backslash.
fn escaped(src: &[u8], i: usize, at: usize) -> bool {
    let mut j = i + 1;
    while j < at {
        j += if src[j] == b'\\' { 2 } else { 1 };
    }
    j > at
}

/// The index after the string that opens at `i` with the quote found there.
fn end_of_string(src: &[u8], i: usize) -> usize {
    let (quote, mut j) = (src[i], i + 1);
    while j < src.len() && src[j] != quote {
        j += if src[j] == b'\\' { 2 } else { 1 };
    }
    (j + 1).min(src.len())
}

/// The hashes of the raw string that opens at `i`, if one does.
fn raw_string(src: &[u8], i: usize) -> Option<usize> {
    if src.get(i) != Some(&b'r') {
        return None;
    }
    let hashes = src[i + 1..].iter().take_while(|b| **b == b'#').count();
    (hashes <= 255 && src.get(i + 1 + hashes) == Some(&b'"')).then_some(hashes)
}

/// The index after the raw string with `hashes` hashes that opens at `i`, and where its text ends.
fn end_of_raw(src: &[u8], i: usize, hashes: usize) -> (usize, usize) {
    let close: Vec<u8> = std::iter::once(b'"').chain(std::iter::repeat_n(b'#', hashes)).collect();
    let from = i + 2 + hashes;
    match src.get(from..).and_then(|rest| rest.windows(close.len()).position(|w| w == close)) {
        Some(at) => (from + at + close.len(), from + at),
        None => (src.len(), src.len()),
    }
}

/// The length of the char literal that opens at `i`, or nothing for a lifetime's quote.
fn char_literal(src: &str, i: usize) -> Option<usize> {
    let window: Vec<(usize, char)> = src[i..].char_indices().take(12).collect();
    let at = |n: usize| window.get(n).map(|(_, c)| *c);
    let end = |n: usize| window.get(n).map(|(at, c)| at + c.len_utf8());
    if at(1)? == '\\' {
        if at(2)? == '\n' {
            return None;
        }
        (3..window.len()).find(|n| at(*n) == Some('\'')).and_then(end)
    } else if at(1)? != '\'' && at(2)? == '\'' {
        end(2)
    } else {
        None
    }
}

/// `src` with its comments turned to spaces, so text inside one is never taken for a call,
/// and for each byte whether it is inside a string or a char.
fn blank_comments(src: &str) -> (String, Vec<bool>) {
    let bytes = src.as_bytes();
    let mut out = bytes.to_vec();
    let mut quoted = vec![false; bytes.len()];
    let mut blank = |from: usize, to: usize| {
        for b in &mut out[from..to] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    let find = |needle: &[u8], from: usize| bytes[from..].windows(needle.len()).position(|w| w == needle).map(|at| from + at);
    let (mut i, n) = (0, bytes.len());
    while i < n {
        let c = bytes[i];
        if bytes[i..].starts_with(b"//") {
            let j = find(b"\n", i).unwrap_or(n);
            blank(i, j);
            i = j;
        } else if bytes[i..].starts_with(b"/*") {
            // A block comment may hold others.
            let (mut j, mut depth) = (i + 2, 1);
            while j < n && depth > 0 {
                let step = if bytes[j..].starts_with(b"/*") { 1 } else if bytes[j..].starts_with(b"*/") { -1 } else { 0 };
                depth += step;
                j += if step == 0 { 1 } else { 2 };
            }
            blank(i, j);
            i = j;
        } else if let Some((r, hashes)) = raw_opening(bytes, i) {
            let end = end_of_raw(bytes, r, hashes).0;
            quoted[i + 1..end].fill(true);
            i = end;
        } else if c == b'"' {
            let end = end_of_string(bytes, i);
            quoted[i + 1..end].fill(true);
            i = end;
        } else if c == b'\'' {
            let end = i + char_literal(src, i).unwrap_or(1);
            quoted[i + 1..end].fill(true);
            i = end;
        } else {
            i += 1;
        }
    }
    (String::from_utf8(out).unwrap_or_else(|_| src.to_string()), quoted)
}

/// A file's source as the text in it is looked for: comments and test modules blanked, and
/// which bytes are inside a string or a char.
fn scanned(raw: &str) -> (String, Vec<bool>) {
    let (blanked, quoted) = blank_comments(raw);
    (without_test_modules(&blanked, &quoted), quoted)
}

/// Rust source with each `#[cfg(test)] mod` turned to spaces, its comments blanked already
/// and `quoted` saying which bytes are inside a string. Tests are written in English and never shown.
fn without_test_modules(src: &str, quoted: &[bool]) -> String {
    let bytes = src.as_bytes();
    let mut out = bytes.to_vec();
    let space = |at: usize| bytes[at..].iter().take_while(|b| b.is_ascii_whitespace()).count();
    const MARK: &[u8] = b"#[cfg(test)]";
    let mut from = 0;
    while let Some(start) = bytes[from..].windows(MARK.len()).position(|w| w == MARK).map(|at| from + at) {
        from = start + MARK.len();
        if quoted[start] {
            continue;
        }
        let mut i = from + space(from);
        if bytes[i..].starts_with(b"pub") && !bytes.get(i + 3).is_some_and(|b| name_byte(*b)) {
            i += 3 + space(i + 3);
            if bytes.get(i) == Some(&b'(') {
                i += bytes[i..].iter().position(|b| *b == b')').map_or(0, |at| at + 1);
                i += space(i);
            }
        }
        if !bytes[i..].starts_with(b"mod") || space(i + 3) == 0 {
            continue;
        }
        i += 3 + space(i + 3);
        let name = bytes[i..].iter().take_while(|b| name_byte(**b)).count();
        i += name + space(i + name);
        if name == 0 || bytes.get(i) != Some(&b'{') {
            continue;
        }
        i += 1;
        let mut depth = 1;
        while i < bytes.len() && depth > 0 {
            let c = bytes[i];
            if let Some((r, hashes)) = raw_opening(bytes, i) {
                i = end_of_raw(bytes, r, hashes).0;
            } else if c == b'"' {
                i = end_of_string(bytes, i);
            } else if c == b'\'' {
                i += char_literal(src, i).unwrap_or(1);
            } else {
                depth += (c == b'{') as i32 - (c == b'}') as i32;
                i += 1;
            }
        }
        for b in &mut out[start..i] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
        from = i;
    }
    String::from_utf8(out).unwrap_or_else(|_| src.to_string())
}

/// The string literal at `i`, past any space, and the index after it. `Ok(None)` is no literal.
fn read_literal(src: &str, mut i: usize, at: &str) -> Result<Option<(String, usize)>, String> {
    let bytes = src.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if let Some(hashes) = raw_string(bytes, i) {
        let (end, close) = end_of_raw(bytes, i, hashes);
        return Ok(Some((src[i + 2 + hashes..close].to_string(), end)));
    }
    if bytes.get(i) != Some(&b'"') {
        return Ok(None);
    }
    let (close, end) = string_span(bytes, i);
    let body: Vec<char> = src[i + 1..close].chars().collect();
    let no_such = || format!("{at}: an escape that names no character");
    let (mut out, mut k) = (String::new(), 0);
    while k < body.len() {
        if body[k] != '\\' {
            out.push(body[k]);
            k += 1;
            continue;
        }
        let escape = *body.get(k + 1).ok_or_else(no_such)?;
        match escape {
            'u' | 'x' => {
                let braced = escape == 'u' && body.get(k + 2) == Some(&'{');
                let digits: String = if braced {
                    body[k + 3..].iter().take_while(|c| **c != '}').collect()
                } else {
                    body[k + 2..].iter().take(if escape == 'u' { 4 } else { 2 }).collect()
                };
                // Rust lets underscores stand between the digits of a named character.
                let hex = if braced { digits.replace('_', "") } else { digits.clone() };
                let named = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).filter(|_| !hex.is_empty() && !digits.starts_with('_'));
                out.push(named.ok_or_else(no_such)?);
                k += 2 + digits.chars().count() + if braced { 2 } else { 0 };
            }
            // A backslash at the end of a line joins it to the next, without the indent.
            '\n' => {
                k += 2;
                while k < body.len() && body[k].is_whitespace() {
                    k += 1;
                }
            }
            other => {
                out.push(match other {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    '0' => '\0',
                    same => same,
                });
                k += 2;
            }
        }
    }
    Ok(Some((out, end)))
}

/// Whether the quote at `i` opens a lifetime and not a char.
fn lifetime(src: &[u8], i: usize) -> bool {
    let window = &src[i + 1..src.len().min(i + 20)];
    let name = window.iter().take_while(|b| b.is_ascii_lowercase() || **b == b'_').count();
    name > 0 && !window.get(name).is_some_and(|b| word_byte(*b) || *b == b'\'')
}

/// The index after the comma that ends the expression starting at `i`.
fn skip_argument(src: &[u8], mut i: usize) -> usize {
    let mut depth = 0;
    while i < src.len() {
        if let Some((r, hashes)) = raw_opening(src, i) {
            i = end_of_raw(src, r, hashes).0;
            continue;
        }
        match src[i] {
            b'\'' if lifetime(src, i) => i += 1,
            b'"' | b'\'' | b'`' => i = end_of_string(src, i),
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' | b'}' => {
                depth -= 1;
                i += 1;
            }
            b',' if depth == 0 => return i + 1,
            _ => i += 1,
        }
    }
    i
}

/// Each place a macro named in `names` is called outside a string: the name, where it starts
/// and the index after its opening bracket.
fn calls<'a>(src: &'a str, quoted: &'a [bool], names: &'a [&'a str]) -> impl Iterator<Item = (&'a str, usize, usize)> + 'a {
    let bytes = src.as_bytes();
    (0..bytes.len()).filter_map(move |start| {
        if quoted[start] || (start > 0 && name_byte(bytes[start - 1])) {
            return None;
        }
        let name = names.iter().find(|name| bytes[start..].starts_with(name.as_bytes()) && bytes.get(start + name.len()) == Some(&b'!'))?;
        let mut i = start + name.len() + 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        matches!(bytes.get(i), Some(b'(' | b'[' | b'{')).then_some((*name, start, i + 1))
    })
}

/// The comment lines above line `line` that open with "Translators:", as notes for a translator.
fn notes_above(lines: &[&str], line: usize) -> Vec<String> {
    let note = |text: &str| {
        let said = text.trim_start().strip_prefix("//")?.trim_start().strip_prefix("Translators:")?.trim_start();
        Some(said.trim_end().strip_suffix("-->").map_or(said, str::trim_end).to_string())
    };
    let mut notes: Vec<String> = lines[..line].iter().rev().map_while(|text| note(text)).collect();
    notes.reverse();
    notes
}

/// The texts marked for translation in one file's source, in the order they stand.
fn messages_in(raw: &str, shown: &str) -> Result<Vec<Message>, String> {
    let (src, quoted) = scanned(raw);
    let bytes = src.as_bytes();
    let lines: Vec<&str> = raw.split('\n').collect();
    let mut found = Vec::new();
    for (kind, start, mut i) in calls(&src, &quoted, &["t", "tc", "tn", "mark"]) {
        let line = bytes[..start].iter().filter(|b| **b == b'\n').count();
        let at = format!("{shown}:{}", line + 1);
        let mut context = None;
        if kind == "tc" {
            let Some((said, after)) = read_literal(&src, i, &at)? else { continue };
            context = Some(said);
            i = skip_argument(bytes, after);
        }
        if kind == "tn" {
            i = skip_argument(bytes, i);
        }
        let (text, after) = read_literal(&src, i, &at)?.ok_or_else(|| format!("{at}: {kind}! needs its text written out, so translators can see it"))?;
        let plural = match kind {
            "tn" => Some(read_literal(&src, skip_argument(bytes, after), &at)?.ok_or_else(|| format!("{at}: tn! needs the wording for one and for many"))?.0),
            _ => None,
        };
        found.push(Message { context, text, plural, files: vec![shown.to_string()], notes: notes_above(&lines, line) });
    }
    Ok(found)
}

/// The languages a plugin's `sdk::locales!` names, or nothing where it has none.
fn declared(sources: &[(String, String)]) -> Result<Option<Vec<String>>, String> {
    for (shown, raw) in sources {
        let (src, quoted) = scanned(raw);
        let Some((_, start, mut i)) = calls(&src, &quoted, &["locales"]).next() else { continue };
        let at = format!("{shown}:{}", src[..start].matches('\n').count() + 1);
        let mut tags = Vec::new();
        while let Some((tag, after)) = read_literal(&src, i, &at)? {
            if !valid_tag(&tag) {
                return Err(format!("{at}: sdk::locales! names {tag:?}, and a language is named by its tag, such as de or pt-BR"));
            }
            tags.push(tag);
            // The tags end at the first thing after one that is not a comma.
            let next = after + src.as_bytes()[after..].iter().take_while(|b| b.is_ascii_whitespace()).count();
            if src.as_bytes().get(next) != Some(&b',') {
                break;
            }
            i = next + 1;
        }
        return Ok(Some(if tags.is_empty() { LOUNGE_LANGUAGES.iter().map(|tag| tag.to_string()).collect() } else { tags }));
    }
    Ok(None)
}

/// Every text in `sources`, each once, with the files and notes of every place it stands.
fn source_messages(sources: &[(String, String)]) -> Result<Vec<Message>, String> {
    let mut merged: Vec<Message> = Vec::new();
    for (shown, raw) in sources {
        for message in messages_in(raw, shown)? {
            match merged.iter_mut().find(|have| have.key() == message.key()) {
                Some(have) => {
                    if have.plural != message.plural {
                        return Err(format!("{}: \"{}\" is counted in one place and not in another, or with other words; give one a context", message.files[0], message.text));
                    }
                    have.files.extend(message.files.into_iter().filter(|file| !have.files.contains(file)).collect::<Vec<_>>());
                    have.notes.extend(message.notes.into_iter().filter(|note| !have.notes.contains(note)).collect::<Vec<_>>());
                }
                None => merged.push(message),
            }
        }
    }
    Ok(merged)
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\t', "\\t"))
}

fn unquote(quoted: &str) -> String {
    let inner: Vec<char> = quoted.chars().collect();
    let inner = &inner[1.min(inner.len())..inner.len().saturating_sub(1).max(1.min(inner.len()))];
    let (mut out, mut k) = (String::new(), 0);
    while k < inner.len() {
        if inner[k] == '\\' && k + 1 < inner.len() {
            out.push(match inner[k + 1] {
                'n' => '\n',
                't' => '\t',
                other => other,
            });
            k += 2;
        } else {
            out.push(inner[k]);
            k += 1;
        }
    }
    out
}

/// Whether an entry holds a translation in the forms it is written with: a plain one has one.
fn translated(entry: &Entry) -> bool {
    entry.forms.iter().take(if counted(entry) { usize::MAX } else { 1 }).any(|form| !form.is_empty())
}

/// Whether an entry is for a counted text, which has its forms in another shape than a plain one.
fn counted(entry: &Entry) -> bool {
    entry.plural.is_some()
}

/// A catalog's entries, each under its context and English, in the order they first stand.
/// A text has at most one entry in use and one obsolete entry. The obsolete one is kept beside
/// the one in use only when it holds a translation of the other shape.
fn read_po(text: &str) -> Vec<(Key, Entry)> {
    let mut slots: Vec<(Key, Option<Entry>, Option<Entry>)> = Vec::new();
    for entry in read_entries(text) {
        let key = (entry.context.clone(), entry.id.clone());
        let at = slots.iter().position(|(have, ..)| *have == key).unwrap_or_else(|| {
            slots.push((key, None, None));
            slots.len() - 1
        });
        let (_, live, kept) = &mut slots[at];
        if !entry.obsolete {
            *live = Some(entry);
        } else if !kept.as_ref().is_some_and(translated) {
            *kept = Some(entry);
        }
    }
    let mut entries = Vec::new();
    for (key, live, kept) in slots {
        let (live, kept) = match (live, kept) {
            (Some(live), Some(kept)) => (live, kept),
            (live, kept) => {
                entries.extend(live.or(kept).map(|entry| (key, entry)));
                continue;
            }
        };
        let twin = translated(&kept) && counted(&kept) != counted(&live);
        // An entry in use with no translation takes the obsolete one's, to be looked at.
        let live = if translated(&live) || !translated(&kept) {
            live
        } else {
            let comments = live.comments.iter().chain(kept.comments.iter().filter(|said| !live.comments.contains(said))).cloned().collect();
            Entry { forms: kept.forms.clone(), fuzzy: true, comments, ..live }
        };
        entries.push((key.clone(), live));
        if twin {
            entries.push((key, kept));
        }
    }
    entries
}

/// A catalog's entries as the file has them, in the order they stand.
fn read_entries(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut entry: Option<Entry> = None;
    let mut field = String::new();
    let mut close = |entry: &mut Option<Entry>, field: &mut String| {
        entries.extend(entry.take().filter(|done| !done.id.is_empty()));
        field.clear();
    };
    for line in text.split('\n').chain([""]) {
        let mut line = line.trim();
        if line.is_empty() {
            close(&mut entry, &mut field);
            continue;
        }
        // Each line of an obsolete entry stands behind this mark. Anything else behind it is a note.
        let kept = line.strip_prefix("#~").map(str::trim).filter(|kept| kept.starts_with('"') || kept.starts_with("msg"));
        if kept.is_none() && line.starts_with('#') {
            // A comment after an entry's lines opens the next entry, except one inside an
            // obsolete entry before its msgstr.
            if entry.as_ref().is_some_and(|open| !field.is_empty() && !(open.obsolete && !field.starts_with("msgstr"))) {
                close(&mut entry, &mut field);
            }
            let entry = entry.get_or_insert_with(Entry::default);
            if line.starts_with("#,") && line.contains("fuzzy") {
                entry.fuzzy = true;
            } else if line == "#" || line.starts_with("# ") {
                entry.comments.push(line.to_string());
            }
            continue;
        }
        line = kept.unwrap_or(line);
        let keyword = (!line.starts_with('"')).then(|| line.split_once(' ').map_or(line, |(keyword, _)| keyword));
        // An entry in use and an obsolete one with no line between them are still two, and so
        // is a new msgctxt or msgid after a msgstr.
        let switched = entry.as_ref().is_some_and(|open| open.obsolete != kept.is_some()) && !field.is_empty();
        if switched || (field.starts_with("msgstr") && matches!(keyword, Some("msgctxt" | "msgid"))) {
            close(&mut entry, &mut field);
        }
        let entry = entry.get_or_insert_with(Entry::default);
        entry.obsolete = kept.is_some();
        if let Some(keyword) = keyword {
            field = keyword.to_string();
            line = line[keyword.len()..].trim();
        }
        let piece = unquote(line);
        match field.as_str() {
            "msgctxt" => entry.context.get_or_insert_with(String::new).push_str(&piece),
            "msgid" => entry.id.push_str(&piece),
            "msgid_plural" => entry.plural.get_or_insert_with(String::new).push_str(&piece),
            form if form.starts_with("msgstr") => {
                let index = form.strip_prefix("msgstr[").and_then(|rest| rest.strip_suffix(']')).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0).min(8);
                if entry.forms.len() <= index {
                    entry.forms.resize(index + 1, String::new());
                }
                entry.forms[index].push_str(&piece);
            }
            _ => {}
        }
    }
    entries
}

/// How alike two texts are, from 0 to 1: twice the letters their matching runs share, over
/// the letters of both.
fn alike(a: &str, b: &str) -> f64 {
    fn shared(a: &[char], b: &[char]) -> usize {
        let (mut best, mut at_a, mut at_b) = (0, 0, 0);
        let mut runs = vec![0usize; b.len() + 1];
        for i in 0..a.len() {
            let mut next = vec![0usize; b.len() + 1];
            for j in 0..b.len() {
                if a[i] == b[j] {
                    next[j + 1] = runs[j] + 1;
                    if next[j + 1] > best {
                        (best, at_a, at_b) = (next[j + 1], i + 1 - next[j + 1], j + 1 - next[j + 1]);
                    }
                }
            }
            runs = next;
        }
        if best == 0 {
            return 0;
        }
        best + shared(&a[..at_a], &b[..at_b]) + shared(&a[at_a + best..], &b[at_b + best..])
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    2.0 * shared(&a, &b) as f64 / (a.len() + b.len()) as f64
}

/// The dropped entry whose English is closest to `message`, if any is close: its wording
/// before an edit.
fn nearest(message: &Message, gone: &[(Key, Entry)]) -> Option<usize> {
    let mut best = (None, 0.6);
    for (at, (key, entry)) in gone.iter().enumerate() {
        if key.0 != message.context || entry.plural.is_none() != message.plural.is_none() || !translated(entry) {
            continue;
        }
        let ratio = alike(&key.1, &message.text);
        if ratio > best.1 {
            best = (Some(at), ratio);
        }
    }
    best.0
}

/// A catalog for `lang` with every text of `messages`, keeping the translations in `old`.
fn write_po(title: &str, lang: &str, messages: &[Message], old: &[(Key, Entry)]) -> String {
    let mut out = vec![
        title.to_string(),
        "msgid \"\"".into(),
        "msgstr \"\"".into(),
        quote(&format!("Language: {lang}\n")),
        quote("Content-Type: text/plain; charset=UTF-8\n"),
        quote(&format!("Plural-Forms: {}\n", plural_header(lang))),
        String::new(),
    ];
    let mut gone: Vec<(Key, Entry)> = old.iter().filter(|(key, _)| !messages.iter().any(|message| message.key() == *key)).cloned().collect();
    let mut other_shape = Vec::new();
    for message in messages {
        let same: Vec<&Entry> = old.iter().filter(|(key, _)| *key == message.key()).map(|(_, entry)| entry).collect();
        let shaped = |entry: &&&Entry| translated(entry) && counted(entry) == message.plural.is_some();
        // A translation made for the text's other shape is kept whole as an obsolete entry,
        // so its forms come back when the shape does.
        other_shape.extend(same.iter().find(|entry| translated(entry) && !shaped(entry)).map(|entry| Entry { obsolete: true, ..(*entry).clone() }));
        let had = match same.iter().find(shaped).or(same.first()) {
            Some(entry) => (*entry).clone(),
            // The English was edited: its old translation comes along, marked as needing a look.
            None => match nearest(message, &gone) {
                Some(was) => Entry { fuzzy: true, ..gone.remove(was).1 },
                None => Entry::default(),
            },
        };
        out.extend(had.comments.iter().cloned());
        out.extend(message.notes.iter().map(|note| format!("#. {note}")));
        out.push(format!("#: {}", message.files.join(" ")));
        let mut forms = had.forms.clone();
        // Translated from other English than this, so it needs looking at again.
        if had.fuzzy || (forms.iter().any(|form| !form.is_empty()) && had.plural != message.plural) {
            out.push("#, fuzzy".into());
        }
        if let Some(context) = &message.context {
            out.push(format!("msgctxt {}", quote(context)));
        }
        out.push(format!("msgid {}", quote(&message.text)));
        match &message.plural {
            None => out.push(format!("msgstr {}", quote(forms.first().map_or("", String::as_str)))),
            Some(plural) => {
                out.push(format!("msgid_plural {}", quote(plural)));
                forms.resize(plural_count(lang), String::new());
                out.extend(forms.iter().enumerate().map(|(i, form)| format!("msgstr[{i}] {}", quote(form))));
            }
        }
        out.push(String::new());
    }
    // A translation whose text is gone is kept as an obsolete entry, for the text coming back.
    // Of a text kept in both shapes, the first that needs no look is kept.
    let mut kept: Vec<&Entry> = Vec::new();
    for (key, _) in &gone {
        let best = gone.iter().filter(|(have, entry)| have == key && translated(entry)).map(|(_, entry)| entry).min_by_key(|entry| entry.fuzzy);
        if let Some(best) = best.filter(|best| !kept.iter().any(|entry| std::ptr::eq(*entry, *best))) {
            kept.push(best);
        }
    }
    for entry in kept.into_iter().chain(&other_shape) {
        out.extend(entry.comments.iter().cloned());
        if entry.fuzzy {
            out.push("#, fuzzy".into());
        }
        if let Some(context) = &entry.context {
            out.push(format!("#~ msgctxt {}", quote(context)));
        }
        out.push(format!("#~ msgid {}", quote(&entry.id)));
        match &entry.plural {
            None => out.push(format!("#~ msgstr {}", quote(entry.forms.first().map_or("", String::as_str)))),
            Some(plural) => {
                out.push(format!("#~ msgid_plural {}", quote(plural)));
                out.extend(entry.forms.iter().enumerate().map(|(i, form)| format!("#~ msgstr[{i}] {}", quote(form))));
            }
        }
        out.push(String::new());
    }
    out.join("\n")
}

/// The `{name}` places in `text`.
fn places(text: &str) -> BTreeSet<String> {
    let bytes = text.as_bytes();
    let mut found = BTreeSet::new();
    for (start, _) in text.match_indices('{') {
        let name = bytes[start + 1..].iter().take_while(|b| word_byte(**b)).count();
        let opens_plainly = bytes.get(start + 1).is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_');
        if opens_plainly && bytes.get(start + 1 + name) == Some(&b'}') {
            found.insert(text[start..start + name + 2].to_string());
        }
    }
    found
}

/// A plugin's crate as the commands see it: its source, its catalogs and the languages it names.
struct Crate {
    name: String,
    locales: PathBuf,
    messages: Vec<Message>,
    declared: Option<Vec<String>>,
    catalogs: Vec<String>,
}

/// The Rust files under `dir`. A hidden file or folder is passed over, and so is a link to a
/// folder, which may lead back up.
fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = file.path();
        let Ok(kind) = file.file_type() else { continue };
        if file.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if kind.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") && path.is_file() {
            found.push(path);
        }
    }
}

fn open(folder: &Path) -> Result<Crate, String> {
    if !folder.join("Cargo.toml").is_file() {
        return Err(format!("{} has no Cargo.toml, so it is not a plugin's crate", folder.display()));
    }
    let mut files = Vec::new();
    rust_files(&folder.join("src"), &mut files);
    let mut sources = Vec::new();
    for path in files {
        let shown = path.strip_prefix(folder).unwrap_or(&path).components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        // The compiler reads a line that ends the Windows way as one that ends the plain way.
        sources.push((shown, std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?.replace("\r\n", "\n")));
    }
    sources.sort();
    let locales = folder.join("locales");
    let mut catalogs: Vec<String> = std::fs::read_dir(&locales).into_iter().flatten().flatten().filter_map(|file| file.file_name().to_string_lossy().strip_suffix(".po").map(str::to_string)).collect();
    catalogs.sort();
    if let Some(odd) = catalogs.iter().find(|tag| !valid_tag(tag)) {
        return Err(format!("locales/{odd}.po: a catalog is named by its language's tag, such as de.po or pt-BR.po"));
    }
    let name = std::fs::canonicalize(folder).ok().and_then(|full| full.file_name().map(|name| name.to_string_lossy().into_owned())).unwrap_or_else(|| "plugin".into());
    Ok(Crate { name, locales, messages: source_messages(&sources)?, declared: declared(&sources)?, catalogs })
}

/// Whether `tag` can name a language and a catalog file: letters, digits and dashes.
fn valid_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 35 && tag.split('-').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn sync(folder: &Path, add: &[String]) -> Result<(), String> {
    if let Some(tag) = add.iter().find(|tag| !valid_tag(tag)) {
        return Err(format!("--add {tag}: a language is named by its tag, such as de or pt-BR"));
    }
    let found = open(folder)?;
    let languages: BTreeSet<&String> = found.catalogs.iter().chain(found.declared.iter().flatten()).chain(add).collect();
    if languages.is_empty() {
        println!("{}: {} texts, and no language to write them for; name one with --add, as in lgp-tool words sync --add de", found.name, found.messages.len());
        return Ok(());
    }
    std::fs::create_dir_all(&found.locales).map_err(|e| format!("{}: {e}", found.locales.display()))?;
    for lang in &languages {
        let path = found.locales.join(format!("{lang}.po"));
        let old = catalog(&path)?.unwrap_or_default();
        // A catalog keeps the comment lines over its header: its title and any credits. A
        // flag or a blank line may stand between them and the header.
        let comment = |line: &&str| *line == "#" || line.starts_with("# ");
        let top: Vec<&str> = old.lines().map(str::trim).take_while(|line| line.is_empty() || comment(line) || line.starts_with("#,")).collect();
        let mut title: Vec<&str> = top.iter().copied().filter(comment).collect();
        let fresh = format!("# {}: {lang}", found.name);
        // Comment lines over the first text are that text's, and no title.
        let headed = old.lines().map(str::trim).nth(top.len()) == Some("msgid \"\"");
        if title.is_empty() || !headed {
            title = vec![&fresh, "#"];
        }
        std::fs::write(&path, write_po(&title.join("\n"), lang, &found.messages, &read_po(&old))).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    println!("{}: {} texts in {} languages", found.name, found.messages.len(), languages.len());
    let all: Vec<&str> = languages.iter().map(|lang| lang.as_str()).collect();
    if let Some(said) = not_carried(&all, found.declared.as_deref()) {
        println!("{said}");
    }
    Ok(())
}

/// A catalog's text, or nothing where there is no such file. One that cannot be read is an
/// error, so it is never taken for an empty one and written over.
fn catalog(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        // A mark of byte order before the first line is no part of it.
        Ok(text) => Ok(Some(text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// A text as a problem names it, with its context where it has one.
fn named(message: &Message) -> String {
    match &message.context {
        Some(context) => format!("\"{}\" in the context \"{context}\"", message.text),
        None => format!("\"{}\"", message.text),
    }
}

/// What to say when some of the catalogs in `all` are for languages `sdk::locales!` does not name.
fn not_carried(all: &[&str], declared: Option<&[String]>) -> Option<String> {
    let unnamed: Vec<&str> = all.iter().filter(|lang| !declared.unwrap_or_default().iter().any(|named| named == *lang)).copied().collect();
    let every = all.iter().map(|tag| format!("\"{tag}\"")).collect::<Vec<_>>().join(", ");
    (!unnamed.is_empty()).then(|| format!("not carried by the plugin yet: {}. Name every language in its impl: sdk::locales!({every});", unnamed.join(", ")))
}

#[derive(Debug)]
pub struct Checked {
    pub problems: Vec<String>,
    pub texts: usize,
    pub languages: Vec<String>,
}

/// What is missing, left over, untranslated or filled differently in a plugin's catalogs.
pub fn check(folder: &Path) -> Result<Checked, String> {
    let found = open(folder)?;
    let mut problems = Vec::new();
    for message in &found.messages {
        for text in [Some(&message.text), message.plural.as_ref()].into_iter().flatten() {
            if text != text.trim() {
                problems.push(format!("{}: \"{text}\" starts or ends with a space; put the space in the code", message.files[0]));
            }
        }
    }
    let languages: Vec<String> = found.catalogs.iter().chain(found.declared.iter().flatten()).collect::<BTreeSet<_>>().into_iter().cloned().collect();
    problems.extend(not_carried(&languages.iter().map(String::as_str).collect::<Vec<_>>(), found.declared.as_deref()));
    for lang in &languages {
        let path = format!("locales/{lang}.po");
        let Some(text) = catalog(&found.locales.join(format!("{lang}.po")))? else {
            problems.push(format!("{path}: sdk::locales! names it and it is not there; run lgp-tool words sync"));
            continue;
        };
        // Entries as the file has them, with no translation taken from an obsolete one.
        let all = read_entries(&text);
        let entries: Vec<(Key, Entry)> = all.iter().filter(|entry| !entry.obsolete).map(|entry| ((entry.context.clone(), entry.id.clone()), entry.clone())).collect();
        for (key, _) in entries.iter().filter(|(key, _)| !found.messages.iter().any(|message| message.key() == *key)) {
            problems.push(format!("{path}: \"{}\" is no longer in the source; run lgp-tool words sync", key.1));
        }
        let old: HashMap<Key, Entry> = entries.into_iter().collect();
        for message in &found.messages {
            let Some(entry) = old.get(&message.key()) else {
                problems.push(format!("{path}: {} is missing; run lgp-tool words sync", named(message)));
                continue;
            };
            if entry.plural != message.plural {
                problems.push(format!("{path}: {} changed its plural wording; run lgp-tool words sync", named(message)));
            }
            let count = if message.plural.is_some() { plural_count(lang) } else { 1 };
            if entry.forms.len() != count || entry.forms.iter().any(String::is_empty) {
                let kept = !translated(entry) && all.iter().any(|old| old.obsolete && old.context == message.context && old.id == message.text && translated(old));
                let hint = if kept { "; lgp-tool words sync brings back its old translation to look at" } else { "" };
                problems.push(format!("{path}: {} is not translated{hint}", named(message)));
                continue;
            }
            if entry.fuzzy {
                problems.push(format!("{path}: {} was translated from other English; look at it, then take out its \"#, fuzzy\" line", named(message)));
                continue;
            }
            let wanted = places(&format!("{}{}", message.text, message.plural.as_deref().unwrap_or("")));
            for (index, form) in entry.forms.iter().enumerate() {
                let said = places(form);
                // A form for exactly one may spell the number out.
                let spelt = message.plural.is_some() && index == 0 && count > 1;
                let missing = wanted.iter().any(|place| !said.contains(place) && !(spelt && place == "{n}"));
                if missing || said.iter().any(|place| !wanted.contains(place)) {
                    problems.push(format!("{path}: \"{form}\" should fill the same places as \"{}\": {}", message.text, wanted.iter().cloned().collect::<Vec<_>>().join(" ")));
                }
                if form != form.trim() {
                    problems.push(format!("{path}: \"{form}\" starts or ends with a space"));
                }
            }
        }
    }
    Ok(Checked { problems, texts: found.messages.len(), languages })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(src: &str) -> Vec<(Option<String>, String, Option<String>)> {
        messages_in(src, "src/lib.rs").unwrap().into_iter().map(|m| (m.context, m.text, m.plural)).collect()
    }

    fn plain(text: &str) -> (Option<String>, String, Option<String>) {
        (None, text.to_string(), None)
    }

    #[test]
    fn text_is_found_where_it_is_marked_and_nowhere_else() {
        let src = r##"
            fn f(n: usize) -> Vec<String> {
                // t!("in a line comment")
                /* t!("in a block comment") */
                let not_ours = format!("t!(\"in a string\")");
                let raw = r#"t!("in a raw string")"#;
                let quote = '"';
                vec![
                    t!("Recently added"),
                    sdk::t!("{service} couldn't find \"{asked}\".", service = SERVICE, asked = asked),
                    tn!(left(n, ','), "{n} episode left", "{n} episodes left"),
                    tc!("cover", "Open"),
                    t!(r#"A "raw" one"#),
                    t!("joined \
                        up \u{2603}\n"),
                    t! ( "spaced" , a = f::<'static>(1) ),
                    mark!("Sunny").to_string(),
                    format!("not marked"), nott!("nor this"),
                ]
            }
            #[cfg(test)]
            mod tests {
                fn g() { t!("in a test"); let brace = '}'; }
            }
            fn after() -> String { t!("after the tests") }
        "##;
        assert_eq!(
            texts(src),
            [
                plain("Recently added"),
                plain("{service} couldn't find \"{asked}\"."),
                (None, "{n} episode left".into(), Some("{n} episodes left".into())),
                (Some("cover".into()), "Open".into(), None),
                plain("A \"raw\" one"),
                plain("joined up \u{2603}\n"),
                plain("spaced"),
                plain("Sunny"),
                plain("after the tests"),
            ]
        );
        // Text that is not written out cannot be shown to a translator.
        assert!(messages_in("fn f() { t!(WORDS); }", "src/lib.rs").unwrap_err().starts_with("src/lib.rs:1: t! needs its text written out"));
        assert!(messages_in("fn f() {\n tn!(n, \"{n} day\");\n}", "src/lib.rs").unwrap_err().starts_with("src/lib.rs:2: tn! needs the wording for one and for many"));
    }

    #[test]
    fn odd_strings_and_comments_do_not_hide_the_text_after_them() {
        let src = "fn f() {\n let a = br\"C:\\\"; let b = br#\"say \"hi\"#; let c = cr\"x\\\";\n /* a /* b */ don\"t */\n t!(\"After\"); größt!(\"Not ours\");\n}\n#[cfg(test)]\nmod tëst { fn g() { t!(\"in a test\"); } }";
        assert_eq!(texts(src), [plain("After")]);
        // A file that ends inside a string is read to its end, whatever its last letter.
        assert_eq!(texts("fn f() { t!(\"é"), [plain("é")]);
        assert!(messages_in("fn f() { t!(\"caf\\", "src/lib.rs").unwrap_err().contains("an escape that names no character"));
        assert!(declared(&[("src/lib.rs".into(), "impl P for M { sdk::locales!(\"é".into())]).is_err());
        // A raw string may have many hashes, and the text after it is still found.
        let hashes = "#".repeat(40);
        assert_eq!(texts(&format!("fn f() {{ let s = r{hashes}\"a\"b\"{hashes}; t!(\"After many\"); }}")), [plain("After many")]);
        // A macro may be called with any of the three brackets.
        assert_eq!(texts("fn f() { t![\"Square\"]; t!{\"Curly\"}; }"), [plain("Square"), plain("Curly")]);
        // A raw byte or C string ends at its first quote, whatever stands before it.
        for prefix in ["br", "cr"] {
            assert_eq!(texts(&format!("fn f() {{ let a = {prefix}\"\\\"; t!(\"After\"); }}")), [plain("After")], "{prefix}");
        }
        // A raw string in the count of tn! is passed over like any other.
        assert_eq!(texts("fn f() { tn!(count(r\"\\\"), \"{n} a\", \"{n} as\"); }"), [(None, "{n} a".into(), Some("{n} as".into()))]);
        // A test module's mark written inside a string marks nothing.
        assert_eq!(texts("fn f() { let s = \"#[cfg(test)] mod x {\"; t!(\"A\"); } fn g() { t!(\"B\"); }"), [plain("A"), plain("B")]);
        // A public test module is a test module too.
        for vis in ["pub ", "pub(crate) ", "pub(super)"] {
            assert_eq!(texts(&format!("#[cfg(test)] {vis}mod tests {{ fn g() {{ t!(\"in a test\"); }} }} fn h() {{ t!(\"After\"); }}")), [plain("After")], "{vis}");
        }
        // Digits in a named character may be split by underscores.
        assert_eq!(texts("fn f() { t!(\"\\u{1_F600}\"); }"), [plain("\u{1F600}")]);
    }

    #[test]
    fn a_catalog_is_read_as_gettext_reads_it() {
        let read = |text: &str| read_po(text).into_iter().map(|(key, entry)| (key.1, entry.forms.join("|"), entry.fuzzy, entry.obsolete, entry.comments)).collect::<Vec<_>>();
        let row = |id: &str, forms: &str, fuzzy: bool, obsolete: bool, comments: &[&str]| (id.to_string(), forms.to_string(), fuzzy, obsolete, comments.iter().map(|said| said.to_string()).collect::<Vec<_>>());
        // Comments under an obsolete entry belong to the entry in use below it.
        let shared = "#~ msgid \"Gone\"\n#~ msgstr \"weg\"\n# Olga: check with marketing\n#, fuzzy\n#: src/lib.rs\nmsgid \"B\"\nmsgstr \"b\"\n";
        assert_eq!(read(shared), [row("Gone", "weg", false, true, &[]), row("B", "b", true, false, &["# Olga: check with marketing"])]);
        let message = Message { context: None, text: "B".into(), plural: None, files: vec!["src/lib.rs".into()], notes: vec![] };
        assert!(write_po("# t\n#", "de", &[message], &read_po(shared)).contains("# Olga: check with marketing\n#: src/lib.rs\n#, fuzzy\nmsgid \"B\"\n"));
        // A comment between an obsolete entry's own lines stays with it.
        assert_eq!(read("#~ msgid \"Old\"\n# note\n#~ msgstr \"Alt\"\n"), [row("Old", "Alt", false, true, &["# note"])]);
        // Entries with no blank line between them are still two.
        assert_eq!(read("msgid \"C\"\nmsgstr \"c\"\nmsgid \"D\"\nmsgstr \"d\"\n"), [row("C", "c", false, false, &[]), row("D", "d", false, false, &[])]);
        assert_eq!(read("#~ msgid \"C\"\n#~ msgstr \"c\"\n#~ msgid \"D\"\n#~ msgstr \"d\"\n"), [row("C", "c", false, true, &[]), row("D", "d", false, true, &[])]);
        let contexts = read_po("msgid \"C\"\nmsgstr \"c\"\nmsgctxt \"x\"\nmsgid \"D\"\nmsgstr \"d\"\n");
        assert_eq!(contexts.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(), [(None, "C".to_string()), (Some("x".to_string()), "D".to_string())]);
        // Of two obsolete entries for one text, the first with a translation is kept.
        assert_eq!(read("# first\n#~ msgid \"X\"\n#~ msgstr \"Ix\"\n\n#~ msgid \"X\"\n#~ msgstr \"\"\n"), [row("X", "Ix", false, true, &["# first"])]);
        assert_eq!(read("#~ msgid \"X\"\n#~ msgstr \"\"\n\n#~ msgid \"X\"\n#~ msgstr \"Ix\"\n"), [row("X", "Ix", false, true, &[])]);
        // A note behind the obsolete mark is no line of an obsolete entry.
        assert_eq!(read("# note\n#, fuzzy\n#~ todo\nmsgid \"C\"\nmsgstr \"c\"\n"), [row("C", "c", true, false, &["# note"])]);
        // An obsolete entry is written back with its comments and its flag.
        let kept = "# c\n#, fuzzy\n#~ msgid \"Old\"\n#~ msgstr \"Alt\"\n";
        assert!(write_po("# t\n#", "de", &[], &read_po(kept)).ends_with(&format!("\n\n{kept}")));
        // A plain entry with a stray second form has no translation, so nothing is kept for it.
        let stray = write_po("# t\n#", "de", &[], &read_po("#~ msgid \"S\"\n#~ msgstr \"\"\n#~ msgstr[1] \"x\"\n"));
        assert!(!stray.contains("#~"), "{stray}");
    }

    #[test]
    fn a_text_switched_between_counted_and_plain_keeps_its_forms() {
        let message = |plural: Option<&str>| Message { context: None, text: "{n} day".into(), plural: plural.map(str::to_string), files: vec!["src/lib.rs".into()], notes: vec![] };
        let (counted, plain) = (message(Some("{n} days")), message(None));
        let filled = write_po("# t\n#", "de", std::slice::from_ref(&counted), &[]).replace("msgstr[0] \"\"\nmsgstr[1] \"\"", "msgstr[0] \"Ein Tag\"\nmsgstr[1] \"{n} Tage\"");
        let sync = |was: &str, now: &Message| {
            let synced = write_po("# t\n#", "de", std::slice::from_ref(now), &read_po(was));
            assert!(synced.matches("#~ msgid \"{n} day\"").count() <= 1, "{synced}");
            assert_eq!(write_po("# t\n#", "de", std::slice::from_ref(now), &read_po(&synced)), synced, "a second sync changed it");
            synced
        };
        let made_plain = sync(&filled, &plain);
        assert!(made_plain.contains("#, fuzzy\nmsgid \"{n} day\"\nmsgstr \"Ein Tag\"\n"), "{made_plain}");
        let back = sync(&made_plain, &counted);
        assert!(back.contains("msgid_plural \"{n} days\"\nmsgstr[0] \"Ein Tag\"\nmsgstr[1] \"{n} Tage\"\n"), "{back}");
        let again = sync(&back, &plain);
        assert!(again.contains("msgstr \"Ein Tag\"\n"), "{again}");
        // A text that leaves the source with its two shapes kept is kept once, counted.
        let dropped = write_po("# t\n#", "de", &[], &read_po(&again));
        assert_eq!(dropped.matches("#~ msgid \"{n} day\"").count(), 1, "{dropped}");
        assert!(dropped.contains("#~ msgstr[1] \"{n} Tage\""), "{dropped}");
        assert_eq!(write_po("# t\n#", "de", &[], &read_po(&dropped)), dropped);
    }

    #[test]
    fn a_text_in_two_places_is_one_entry_with_the_notes_of_both() {
        let a = "// Translators: a button.\n// Translators: Keep it short.\nfn a() { t!(\"Open\"); }";
        let b = "/// Translators: not a note\nfn b() { t!(\"Open\"); }\n// Translators: a count of days.\nfn c() { tn!(n, \"{n} day\", \"{n} days\"); }";
        let merged = source_messages(&[("src/a.rs".into(), a.into()), ("src/b.rs".into(), b.into())]).unwrap();
        assert_eq!(merged.len(), 2);
        assert_eq!((merged[0].files.clone(), merged[0].notes.clone()), (vec!["src/a.rs".to_string(), "src/b.rs".to_string()], vec!["a button.".to_string(), "Keep it short.".to_string()]));
        assert_eq!(merged[1].notes, ["a count of days."]);
        // One text counted in one place and not in another cannot share a translation.
        let clash = source_messages(&[("src/a.rs".into(), "fn a() { t!(\"{n} day\"); tn!(n, \"{n} day\", \"{n} days\"); }".into())]).unwrap_err();
        assert!(clash.contains("give one a context"), "{clash}");
    }

    #[test]
    fn the_languages_a_plugin_names_are_read_from_its_source() {
        let named = |src: &str| declared(&[("src/lib.rs".into(), src.into())]).unwrap();
        assert_eq!(named("impl sdk::Plugin for Mine {\n    sdk::locales!(\"de\", \"pt-BR\",);\n}"), Some(vec!["de".to_string(), "pt-BR".to_string()]));
        assert_eq!(named("impl Plugin for Mine { locales!(); }").map(|tags| tags.len()), Some(LOUNGE_LANGUAGES.len()));
        assert_eq!(named("// sdk::locales!(\"de\");\nimpl Plugin for Mine {}"), None);
        assert_eq!(named("impl Plugin for Mine { sdk::locales!{\"de\"} }"), Some(vec!["de".to_string()]));
        // A tag is also a file's name, so one that could name a file elsewhere is refused.
        for tag in ["/abs/path", "../up", "de.po", ""] {
            let refused = declared(&[("src/lib.rs".into(), format!("impl Plugin for Mine {{\n sdk::locales!(\"de\", \"{tag}\");\n}}"))]).unwrap_err();
            assert!(refused.starts_with("src/lib.rs:2: sdk::locales! names"), "{refused}");
        }
    }

    #[test]
    fn a_catalog_keeps_its_translations_through_a_sync() {
        let message = |text: &str, plural: Option<&str>| Message { context: None, text: text.into(), plural: plural.map(str::to_string), files: vec!["src/lib.rs".into()], notes: vec![] };
        let first = [message("Recently added", None), message("{n} episode left", Some("{n} episodes left")), message("Dropped later", None)];
        let empty = write_po("# mine: ru\n#", "ru", &first, &[]);
        assert!(empty.starts_with("# mine: ru\n#\nmsgid \"\"\nmsgstr \"\"\n\"Language: ru\\n\"\n"), "{empty}");
        assert!(empty.contains("msgid_plural \"{n} episodes left\"\nmsgstr[0] \"\"\nmsgstr[1] \"\"\nmsgstr[2] \"\"\n"), "{empty}");
        // A translator fills it in, with a comment of their own and a line break in a text.
        let filled = empty
            .replace("msgid \"Recently added\"\nmsgstr \"\"", "# checked with Olga\nmsgid \"Recently added\"\nmsgstr \"\"\n\"Недавно \"\n\"добавлено\\n\"")
            .replace("msgstr[0] \"\"", "msgstr[0] \"Остался {n} эпизод\"")
            .replace("msgid \"Dropped later\"\nmsgstr \"\"", "msgid \"Dropped later\"\nmsgstr \"Потом\"");
        let old = read_po(&filled);
        assert_eq!(old[0].1.forms, ["Недавно добавлено\n"]);
        assert_eq!(old[1].1.forms, ["Остался {n} эпизод", "", ""]);
        // The English of one is edited, one is dropped and one is new.
        let second = [message("Recently added here", None), message("{n} episode left", Some("{n} episodes left")), message("Brand new", None)];
        let synced = write_po("# mine: ru\n#", "ru", &second, &old);
        assert!(synced.contains("# checked with Olga\n#: src/lib.rs\n#, fuzzy\nmsgid \"Recently added here\"\nmsgstr \"Недавно добавлено\\n\"\n"), "{synced}");
        assert!(synced.contains("msgstr[0] \"Остался {n} эпизод\"\nmsgstr[1] \"\""), "{synced}");
        assert!(synced.contains("msgid \"Brand new\"\nmsgstr \"\"\n"), "{synced}");
        // The dropped one is kept at the end as an obsolete entry, which no text is read from.
        assert!(synced.ends_with("\n#~ msgid \"Dropped later\"\n#~ msgstr \"Потом\"\n"), "{synced}");
        assert!(read_po(&synced).iter().any(|(key, entry)| key.1 == "Dropped later" && entry.obsolete));
        // What a sync wrote reads back as it was, and a second sync changes nothing.
        assert_eq!(write_po("# mine: ru\n#", "ru", &second, &read_po(&synced)), synced);
        // When the text comes back its translation does too, and is obsolete no longer.
        let third = [message("Dropped later", None), message("Brand new", None)];
        let back = write_po("# mine: ru\n#", "ru", &third, &read_po(&synced));
        assert!(back.contains("\nmsgid \"Dropped later\"\nmsgstr \"Потом\"\n") && !back.contains("#~ msgid \"Dropped later\""), "{back}");
        // The counted text left the source with one form translated, so it is kept with its forms.
        assert!(back.contains("#~ msgid \"{n} episode left\"\n#~ msgid_plural \"{n} episodes left\"\n#~ msgstr[0] \"Остался {n} эпизод\"\n#~ msgstr[1] \"\"\n#~ msgstr[2] \"\"\n"), "{back}");
        // An entry in use with no translation takes the one an obsolete entry for the same
        // text holds, wherever the two stand, and a catalog that opens with one keeps it once.
        for both in ["msgid \"X\"\nmsgstr \"\"\n\n#~ msgid \"X\"\n#~ msgstr \"Ix\"\n", "#~ msgid \"X\"\n#~ msgstr \"Ix\"\n\nmsgid \"X\"\nmsgstr \"\"\n"] {
            let read = read_po(both);
            assert_eq!((read.len(), read[0].1.forms.clone(), read[0].1.fuzzy, read[0].1.obsolete), (1, vec!["Ix".to_string()], true, false), "{both}");
        }
        // It stays plain or counted as it was, and has the comments of both.
        let read = read_po("# of the one in use\nmsgid \"X\"\nmsgstr \"\"\n\n# of the old one\n#~ msgid \"X\"\n#~ msgid_plural \"Xs\"\n#~ msgstr[0] \"Ix\"\n#~ msgstr[1] \"Ixe\"\n");
        assert_eq!((read[0].1.plural.clone(), read[0].1.comments.clone()), (None, vec!["# of the one in use".to_string(), "# of the old one".to_string()]));
        // An entry that was never translated is not worth keeping.
        assert!(!write_po("# mine: ru\n#", "ru", &[], &read_po(&empty)).contains("#~"));
    }

    #[test]
    fn a_check_says_what_is_missing_left_over_or_filled_differently() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("mine");
        std::fs::create_dir_all(folder.join("src")).unwrap();
        std::fs::write(folder.join("Cargo.toml"), "[package]\nname = \"mine\"\n").unwrap();
        let source = |locales: &str| {
            format!("impl Plugin for Mine {{\n    {locales}\n}}\nfn f(n: usize) {{ t!(\"Hello {{name}}\"); tn!(n, \"{{n}} day\", \"{{n}} days\"); t!(\"Sunny\"); t!(\"New \"); }}")
        };
        std::fs::write(folder.join("src/lib.rs"), source("")).unwrap();
        // With no language named there is nothing to check the texts against.
        let none = check(&folder).unwrap();
        assert_eq!((none.problems.len(), none.texts, none.languages.len()), (1, 4, 0));
        assert!(none.problems[0].contains("starts or ends with a space"));

        sync(&folder, &["de".to_string()]).unwrap();
        let path = folder.join("locales/de.po");
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("# mine: de\n"));
        let filled = std::fs::read_to_string(&path)
            .unwrap()
            .replace("msgid \"Hello {name}\"\nmsgstr \"\"", "msgid \"Hello {name}\"\nmsgstr \"Hallo {wer}\"")
            .replace("msgstr[0] \"\"\nmsgstr[1] \"\"", "msgstr[0] \"Ein Tag\"\nmsgstr[1] \"{n} Tage\"")
            + "\n#: src/lib.rs\nmsgid \"Gone\"\nmsgstr \"Weg\"\n";
        std::fs::write(&path, filled).unwrap();
        let said = check(&folder).unwrap().problems.join("\n");
        for expected in [
            "not carried by the plugin yet: de. Name every language in its impl: sdk::locales!(\"de\");",
            "locales/de.po: \"Gone\" is no longer in the source; run lgp-tool words sync",
            "locales/de.po: \"Hallo {wer}\" should fill the same places as \"Hello {name}\": {name}",
            "locales/de.po: \"Sunny\" is not translated",
        ] {
            assert!(said.contains(expected), "{expected}\nin\n{said}");
        }
        // A form for one may spell the number out, so the count's own entry is sound.
        assert!(!said.contains("Ein Tag"), "{said}");

        // A language the plugin names with no catalog is one line, and a sync writes it.
        std::fs::write(folder.join("src/lib.rs"), source("sdk::locales!(\"de\", \"fr\");")).unwrap();
        let said = check(&folder).unwrap();
        assert_eq!(said.languages, ["de", "fr"]);
        assert!(said.problems.contains(&"locales/fr.po: sdk::locales! names it and it is not there; run lgp-tool words sync".to_string()), "{:?}", said.problems);
        assert!(!said.problems.iter().any(|problem| problem.contains("not carried")));
        sync(&folder, &[]).unwrap();
        assert!(folder.join("locales/fr.po").is_file());
        // A sync keeps what was translated and drops what is gone.
        let kept = std::fs::read_to_string(&path).unwrap();
        assert!(kept.contains("msgstr \"Hallo {wer}\"") && kept.contains("#~ msgid \"Gone\"\n#~ msgstr \"Weg\"\n"), "{kept}");
        // An obsolete entry is no problem, and does not stand in for a text that is in use.
        let said = check(&folder).unwrap().problems.join("\n");
        assert!(!said.contains("Gone") && said.contains("\"Sunny\" is not translated"), "{said}");
        assert!(sync(&folder, &["../up".to_string()]).unwrap_err().contains("named by its tag"));

        // A catalog that cannot be read is left as it is, and said to be unreadable.
        let before = std::fs::read(&path).unwrap();
        let latin = [before.as_slice(), &[0xff]].concat();
        std::fs::write(&path, &latin).unwrap();
        assert!(sync(&folder, &[]).unwrap_err().contains("de.po"));
        assert!(check(&folder).unwrap_err().contains("de.po"));
        assert_eq!(std::fs::read(&path).unwrap(), latin);
        std::fs::write(&path, &before).unwrap();
        // An entry in use straight after an obsolete one is read as itself, and a note behind
        // the mark on an entry in use leaves it in use.
        let read = read_po("#~ msgid \"A\"\n#~ msgstr \"a\"\nmsgid \"B\"\nmsgstr \"b\"\n\n#~ todo\nmsgid \"C\"\nmsgstr \"c\"\n");
        assert_eq!(read.iter().map(|(key, entry)| (key.1.as_str(), entry.forms[0].as_str(), entry.obsolete)).collect::<Vec<_>>(), [("A", "a", true), ("B", "b", false), ("C", "c", false)]);
        // A translator's comment over the first text of a catalog with no title stays that text's.
        let commented = format!("# checked by Olga\n{}", std::fs::read_to_string(&path).unwrap().split_once("\n\n").unwrap().1);
        std::fs::write(&path, commented).unwrap();
        sync(&folder, &[]).unwrap();
        let titled = std::fs::read_to_string(&path).unwrap();
        assert!(titled.starts_with("# mine: de\n#\nmsgid \"\"\n") && titled.matches("# checked by Olga").count() == 1, "{titled}");
        // A catalog with no title that opens with an obsolete entry gets one, and the entry once.
        let headless = format!("#~ msgid \"Old\"\n#~ msgstr \"Alt\"\n\n{}", std::fs::read_to_string(&path).unwrap().split_once("\n\n").unwrap().1);
        std::fs::write(&path, headless).unwrap();
        sync(&folder, &[]).unwrap();
        let titled = std::fs::read_to_string(&path).unwrap();
        assert!(titled.starts_with("# mine: de\n#\nmsgid \"\"\n") && titled.matches("#~ msgid \"Old\"").count() == 1, "{titled}");
        // Credits a translator wrote at the top stay through a sync.
        let credited = String::from_utf8(before).unwrap().replacen("# mine: de\n#\n", "# mine: de\n# Translated by Olga.\n#\n", 1);
        std::fs::write(&path, &credited).unwrap();
        sync(&folder, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), credited);
        // So do they over a header that needs a look, or with a blank line under them.
        for over in ["#, fuzzy\n", "\n"] {
            std::fs::write(&path, credited.replacen("#\nmsgid \"\"", &format!("#\n{over}msgid \"\""), 1)).unwrap();
            sync(&folder, &[]).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), credited, "{over:?}");
        }
        // A mark of byte order before the first line is no part of it.
        std::fs::write(&path, format!("\u{feff}{credited}")).unwrap();
        sync(&folder, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), credited);
        std::fs::write(&path, "\u{feff}msgid \"Sunny\"\nmsgstr \"Sonnig\"\n").unwrap();
        sync(&folder, &[]).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("msgid \"Sunny\"\nmsgstr \"Sonnig\"\n"));
        // An untranslated text with an old translation kept is said to be untranslated, as the
        // file has it.
        std::fs::write(&path, credited.replace("msgid \"Sunny\"\nmsgstr \"\"\n", "msgid \"Sunny\"\nmsgstr \"\"\n\n#~ msgid \"Sunny\"\n#~ msgstr \"Sonnig\"\n")).unwrap();
        let said = check(&folder).unwrap().problems.join("\n");
        assert!(said.contains("locales/de.po: \"Sunny\" is not translated; lgp-tool words sync brings back its old translation to look at") && !said.contains("fuzzy"), "{said}");
        std::fs::write(&path, &credited).unwrap();

        // Lines that end the Windows way give the same texts, and files are taken in the
        // order of their paths.
        std::fs::create_dir_all(folder.join("src/lib")).unwrap();
        std::fs::write(folder.join("src/lib/deep.rs"), "fn d() { t!(\"Deep\"); }").unwrap();
        std::fs::write(folder.join("src/lib.rs"), "impl Plugin for Mine { sdk::locales!(\"de\"); }\r\n// Translators: a note.\r\nfn f() { t!(\"two\r\nlines \\\r\n    joined\"); }\r\n").unwrap();
        let found = open(&folder).unwrap();
        assert_eq!(found.messages.iter().map(|m| (m.text.as_str(), m.files[0].as_str())).collect::<Vec<_>>(), [("two\nlines joined", "src/lib.rs"), ("Deep", "src/lib/deep.rs")]);
        assert_eq!(found.messages[0].notes, ["a note."]);
        // A hidden file, a link that leads nowhere and a link back up are all passed over.
        std::fs::write(folder.join("src/.hidden.rs"), "fn h() { t!(\"Hidden\"); }").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("nowhere", folder.join("src/.#lib.rs")).unwrap();
            std::os::unix::fs::symlink("..", folder.join("src/up")).unwrap();
        }
        let found = open(&folder).unwrap();
        assert_eq!(found.messages.iter().map(|m| (m.text.as_str(), m.files.clone())).collect::<Vec<_>>(), [("two\nlines joined", vec!["src/lib.rs".to_string()]), ("Deep", vec!["src/lib/deep.rs".to_string()])]);
        // A catalog under a name that is no language's tag stops the run.
        std::fs::write(folder.join("locales/not a tag.po"), "").unwrap();
        assert!(check(&folder).unwrap_err().contains("named by its language's tag"));
    }

    #[test]
    fn the_built_in_plugins_catalogs_are_complete() {
        let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut seen = 0;
        for folder in std::fs::read_dir(plugins).unwrap().flatten().map(|entry| entry.path()) {
            let name = folder.file_name().unwrap().to_string_lossy().into_owned();
            if !folder.join("locales").is_dir() || name == "sdk" {
                continue;
            }
            let checked = check(&folder).unwrap();
            assert!(checked.problems.is_empty(), "{name}: {:?}", checked.problems);
            assert_eq!(checked.languages.len(), LOUNGE_LANGUAGES.len(), "{name}");
            seen += 1;
        }
        assert!(seen > 20, "{seen}");
    }
}
