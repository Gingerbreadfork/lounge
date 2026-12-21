//! Catalogs read at compile time, so that a plugin reads no PO text while it runs. [`packed!`]
//! turns a PO catalog into a NUL byte and the entries [`crate::parse`] would keep, each text led
//! by its length in two bytes of seven bits, which keeps it valid UTF-8. A catalog that cannot
//! be packed so stays the PO text it was.
//!
//! [`packed!`]: crate::packed

/// The byte a packed catalog starts with, which no PO text does.
pub(crate) const MARK: u8 = 0;

/// The longest text a packed length can give.
const LONGEST: usize = (1 << 14) - 1;
/// The most quoted pieces one entry may have, and the most plural forms it may have.
const MOST_PIECES: usize = 64;
const MOST_FORMS: usize = 8;

const CONTEXT: u8 = 1;
const ID: u8 = 2;
const ID_PLURAL: u8 = 3;
const FORM: u8 = 4;

#[derive(Clone, Copy)]
struct Piece {
    field: u8,
    form: usize,
    start: usize,
    end: usize,
}

const NO_PIECE: Piece = Piece { field: 0, form: 0, start: 0, end: 0 };

/// A catalog packed at compile time into room for the longest it can be.
#[doc(hidden)]
pub struct Packing<const N: usize> {
    bytes: [u8; N],
    /// How much of `bytes` it took, or nothing when it could not be packed.
    len: Option<usize>,
}

impl<const N: usize> Packing<N> {
    /// Packs `po` into `N` bytes, one more than its length, which packing never exceeds.
    pub const fn new(po: &str) -> Packing<N> {
        let mut bytes = [0; N];
        let len = try_pack(po.as_bytes(), &mut bytes);
        Packing { bytes, len }
    }

    /// The length of the catalog as it is kept: packed, or the PO text itself.
    pub const fn len(&self, po: &str) -> usize {
        match self.len {
            Some(len) => len,
            None => po.len(),
        }
    }

    /// The catalog as it is kept, where `M` is its [`Packing::len`].
    pub const fn kept<const M: usize>(&self, po: &str) -> [u8; M] {
        let from: &[u8] = match self.len {
            Some(_) => &self.bytes,
            None => po.as_bytes(),
        };
        let mut out = [0; M];
        out.copy_from_slice(from.split_at(M).0);
        out
    }
}

/// Reads `po` as [`crate::parse`] does, line by line, writing each entry it would keep.
const fn try_pack(po: &[u8], out: &mut [u8]) -> Option<usize> {
    if out.is_empty() {
        return None;
    }
    out[0] = MARK;
    let mut len = 1;
    let mut pieces = [NO_PIECE; MOST_PIECES];
    let mut count = 0;
    let (mut field, mut form) = (0, 0);
    let (mut started, mut fuzzy) = (false, false);
    let mut at = 0;
    while at <= po.len() {
        if at == po.len() || po[at] == b'\n' || po[at] == b'\r' {
            if started {
                len = match entry(po, &pieces, count, fuzzy, out, len) {
                    Some(len) => len,
                    None => return None,
                };
            }
            (count, field, started, fuzzy) = (0, 0, false, false);
            at += 1;
            continue;
        }
        if po[at] == b'#' {
            let end = line_end(po, at);
            if at + 1 < po.len() && po[at + 1] == b',' && holds(po, at, end, b"fuzzy") {
                fuzzy = true;
            }
            at = end + 1;
            continue;
        }
        if po[at] != b'"' {
            let mut keyword_end = at;
            while keyword_end < po.len() && po[keyword_end] != b' ' && po[keyword_end] != b'\n' {
                keyword_end += 1;
            }
            (field, form) = match keyword(po, at, keyword_end) {
                Some(said) => said,
                None => return None,
            };
            started |= field != 0;
            at = keyword_end;
            while at < po.len() && po[at] == b' ' {
                at += 1;
            }
            if at == po.len() || po[at] != b'"' {
                at = line_end(po, at) + 1;
                continue;
            }
        }
        let open = at + 1;
        let mut close = open;
        while close < po.len() {
            match po[close] {
                b'\\' => close += 2,
                b'"' | b'\n' => break,
                _ => close += 1,
            }
        }
        if close > po.len() {
            close = po.len();
        }
        if field != 0 {
            if count == MOST_PIECES {
                return None;
            }
            pieces[count] = Piece { field, form, start: open, end: close };
            count += 1;
        }
        at = line_end(po, close) + 1;
    }
    if started {
        len = match entry(po, &pieces, count, fuzzy, out, len) {
            Some(len) => len,
            None => return None,
        };
    }
    Some(len)
}

/// The field a keyword opens with the plural form it is for, nothing for a word that opens
/// none, or `None` for a form past the ones packed.
const fn keyword(po: &[u8], start: usize, end: usize) -> Option<(u8, usize)> {
    let word = po.split_at(end).0.split_at(start).1;
    Some(match word {
        b"msgctxt" => (CONTEXT, 0),
        b"msgid" => (ID, 0),
        b"msgid_plural" => (ID_PLURAL, 0),
        b"msgstr" => (FORM, 0),
        [b'm', b's', b'g', b's', b't', b'r', b'[', index @ .., b']'] => match number(index) {
            Some(form) if form < MOST_FORMS => (FORM, form),
            Some(_) => return None,
            None => (0, 0),
        },
        _ => (0, 0),
    })
}

/// `digits` read as `str::parse::<usize>` reads them.
const fn number(digits: &[u8]) -> Option<usize> {
    let digits = match digits {
        [b'+', rest @ ..] => rest,
        _ => digits,
    };
    if digits.is_empty() {
        return None;
    }
    let mut value: usize = 0;
    let mut at = 0;
    while at < digits.len() {
        if !digits[at].is_ascii_digit() {
            return None;
        }
        value = match value.checked_mul(10) {
            Some(tens) => match tens.checked_add((digits[at] - b'0') as usize) {
                Some(value) => value,
                None => return None,
            },
            None => return None,
        };
        at += 1;
    }
    Some(value)
}

/// Writes one entry unless it is fuzzy, has no text or lacks a form, as [`crate::Words`] skips
/// those. `None` when a text is too long to pack or `out` is too short.
const fn entry(po: &[u8], pieces: &[Piece; MOST_PIECES], count: usize, fuzzy: bool, out: &mut [u8], start: usize) -> Option<usize> {
    if fuzzy {
        return Some(start);
    }
    let mut context = false;
    let mut forms = 0;
    let mut at = 0;
    while at < count {
        context |= pieces[at].field == CONTEXT;
        if pieces[at].field == FORM && pieces[at].form + 1 > forms {
            forms = pieces[at].form + 1;
        }
        at += 1;
    }
    let mut len = start + 2;
    if context {
        len = match put_joined(po, pieces, count, CONTEXT, 0, out, len) {
            Some(len) if len < out.len() => len,
            _ => return None,
        };
        out[len] = 4;
        len += 1;
    }
    let id_at = len;
    len = match put_joined(po, pieces, count, ID, 0, out, len) {
        Some(len) => len,
        None => return None,
    };
    if len == id_at {
        return Some(start);
    }
    if !put_len(out, start, len - start - 2) {
        return None;
    }
    let forms_at = len;
    len += 2;
    let mut form = 0;
    while form < forms {
        let form_at = len;
        len = match put_joined(po, pieces, count, FORM, form, out, len + 2) {
            Some(len) => len,
            None => return None,
        };
        if len == form_at + 2 {
            return Some(start);
        }
        if !put_len(out, form_at, len - form_at - 2) {
            return None;
        }
        form += 1;
    }
    if !put_len(out, forms_at, len - forms_at - 2) {
        return None;
    }
    Some(len)
}

/// Writes a field's pieces joined from `len` on, with their escapes read, as [`crate::parse`]
/// reads them. Returns the length after them, or `None` when `out` is too short.
const fn put_joined(po: &[u8], pieces: &[Piece; MOST_PIECES], count: usize, field: u8, form: usize, out: &mut [u8], mut len: usize) -> Option<usize> {
    let mut at = 0;
    while at < count {
        let piece = pieces[at];
        if piece.field == field && (field != FORM || piece.form == form) {
            let mut byte = piece.start;
            while byte < piece.end {
                let mut said = po[byte];
                if said == b'\\' {
                    byte += 1;
                    if byte == piece.end {
                        break;
                    }
                    said = match po[byte] {
                        b'n' => b'\n',
                        b't' => b'\t',
                        other => other,
                    };
                }
                if len >= out.len() {
                    return None;
                }
                out[len] = said;
                len += 1;
                byte += 1;
            }
        }
        at += 1;
    }
    Some(len)
}

/// Writes `value` at `at` in two bytes of seven bits, unless it is too large for them.
const fn put_len(out: &mut [u8], at: usize, value: usize) -> bool {
    if value > LONGEST || at + 1 >= out.len() {
        return false;
    }
    out[at] = (value >> 7) as u8;
    out[at + 1] = (value & 0x7f) as u8;
    true
}

const fn line_end(po: &[u8], mut at: usize) -> usize {
    while at < po.len() && po[at] != b'\n' {
        at += 1;
    }
    if at > po.len() { po.len() } else { at }
}

/// Whether `po[start..end]` holds `word`.
const fn holds(po: &[u8], start: usize, end: usize, word: &[u8]) -> bool {
    let mut at = start;
    while at + word.len() <= end {
        let mut same = 0;
        while same < word.len() && po[at + same] == word[same] {
            same += 1;
        }
        if same == word.len() {
            return true;
        }
        at += 1;
    }
    false
}

/// The entries of a packed catalog, each as its key and its forms still packed, or `None` when
/// the lengths do not use up the text exactly, as in a PO text that happens to start with NUL.
pub(crate) fn entries(packed: &'static str) -> Option<Vec<(&'static str, &'static str)>> {
    let mut entries = Vec::new();
    let mut rest = packed;
    while !rest.is_empty() {
        let (key, forms);
        (key, rest) = text(rest)?;
        (forms, rest) = text(rest)?;
        entries.push((key, forms));
    }
    Some(entries)
}

/// The `index`th of packed forms, or the last when there are fewer.
pub(crate) fn form(mut forms: &str, index: usize) -> Option<&str> {
    let mut found = None;
    for _ in 0..=index {
        let Some((form, rest)) = text(forms) else { break };
        (found, forms) = (Some(form), rest);
    }
    found
}

/// The text a packed length leads, and what follows it.
fn text(packed: &str) -> Option<(&str, &str)> {
    let &[high, low, ..] = packed.as_bytes() else { return None };
    let len = (high as usize) << 7 | low as usize;
    let text = packed.get(2..2 + len)?;
    Some((text, &packed[2 + len..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Forms, Words};

    /// `po` packed at run time, as `packed!` packs it at compile time.
    fn packed(po: &str) -> &'static str {
        let mut out = vec![0; po.len() + 1];
        match try_pack(po.as_bytes(), &mut out) {
            Some(len) => String::from_utf8(out[..len].to_vec()).unwrap().leak(),
            None => po.to_string().leak(),
        }
    }

    /// Every entry as its key and all its forms, in the order a lookup meets them.
    fn read(source: &'static str) -> Vec<(String, Vec<String>)> {
        let words = Words::read("xx", &[source]);
        words
            .entries()
            .iter()
            .map(|(key, forms)| {
                let forms = match forms {
                    Forms::Read(forms) => forms.iter().map(|form| form.to_string()).collect(),
                    Forms::Packed(packed) => std::iter::successors(text(packed), |(_, rest)| text(rest)).map(|(form, _)| form.to_string()).collect(),
                };
                (key.to_string(), forms)
            })
            .collect()
    }

    /// What [`crate::parse`] reads in `po`, keeping what `Words` keeps.
    fn parsed(po: &str) -> Vec<(String, Vec<String>)> {
        crate::parse(po)
            .into_iter()
            .filter(|entry| !entry.fuzzy && !entry.id.is_empty() && !entry.forms.iter().any(|form| form.is_empty()))
            .map(|entry| (crate::key(entry.context.as_deref(), &entry.id).into_owned(), entry.forms.iter().map(|form| form.to_string()).collect()))
            .collect()
    }

    fn same_when_packed(po: &'static str) -> bool {
        let packed = packed(po);
        assert_eq!(read(po), parsed(po), "{po}");
        assert_eq!(read(po), read(packed), "{po}");
        packed != po
    }

    #[test]
    fn every_catalog_in_the_repository_reads_the_same_packed() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut catalogs = 0;
        for crates in ["core", "companion", "plugins"] {
            let folders = std::fs::read_dir(root.join(crates)).into_iter().flatten().flatten().map(|e| e.path().join("locales"));
            for folder in [root.join(crates).join("locales")].into_iter().chain(folders) {
                for file in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                    let po: &'static str = std::fs::read_to_string(file.path()).unwrap().leak();
                    assert!(same_when_packed(po), "{} was not packed", file.path().display());
                    catalogs += 1;
                }
            }
        }
        assert!(catalogs > 400, "only {catalogs} catalogs were found");
    }

    #[test]
    fn whatever_a_catalog_holds_reads_the_same_packed() {
        for po in [
            "",
            "msgid \"Open\"\nmsgstr \"Öffnen\"",
            "msgid \"Open\"\r\nmsgstr \"Öffnen\"\r\n\r\nmsgid \"Hide\"\r\nmsgstr \"\"\r\n\"Aus\"\r\n\"blenden\"\r\n",
            "# A note\nmsgid \"\"\nmsgstr \"\"\n\"Language: de\\n\"\n\n#: src/lib.rs:4\nmsgctxt \"games\"\nmsgid \"Play\"\nmsgstr \"Spielen\"\n\nmsgid \"Play\"\nmsgstr \"Abspielen\"\n",
            "msgctxt \"\"\nmsgid \"Play\"\nmsgstr \"Leer\"\n\nmsgctxt \"a\"\n\"b\"\nmsgid \"\"\n\"Pl\"\n\"ay\"\nmsgstr \"Lang\"\n",
            "#, fuzzy\nmsgid \"Hide\"\nmsgstr \"Verstecken\"\n\n#, c-format, fuzzy\nmsgid \"Show\"\nmsgstr \"Zeigen\"\n\nmsgid \"Watch\"\nmsgstr \"\"\n",
            "msgid \"A \\\"long\\\" \"\n\"line\\\\ \\t\\q\"\nmsgstr \"Eine \\\"lange\\\" \\nZeile\\\"\n\nmsgid \"Cut \\\nshort\"\nmsgstr \"Kurz\\",
            "msgid \"{n} app\"\nmsgid_plural \"{n} apps\"\nmsgstr[1] \"{n} Apps\"\nmsgstr[0] \"{n} App\"\n\nmsgid \"{n} row\"\nmsgid_plural \"{n} rows\"\nmsgstr[0] \"{n} Zeile\"\nmsgstr[2] \"{n} Zeilen\"\n",
            "msgid \"x\"\nmsgstr[+1] \"one\"\nmsgstr[0] \"zero\"\n\nmsgid \"y\"\nmsgstr[] \"none\"\nmsgstr[z] \"none\"\n\nmsgid \"z\"\n\nmsgid\tother\nmsgstr \"t\"\n",
            "msgid \"No forms\"\n\nmsgid \"No forms\"\nmsgstr \"Später\"\n\n  msgid \"Indented\"\nmsgstr \"Eingerückt\"\n\nmsgid \"Twice\"\nmsgstr \"Ein\"\nmsgstr \"mal\"\n\nmsgid \"Unknown\"\nmsgfoo \"bar\"\n\"baz\"\nmsgstr \"Unbekannt\"\n",
            "#~ msgid \"Gone\"\n#~ msgstr \"Weg\"\n\nmsgid \"日本\"\nmsgstr \"\\日本語\"\n",
        ] {
            assert!(same_when_packed(po));
        }
    }

    #[test]
    fn a_catalog_that_starts_with_nul_is_read_as_po_text() {
        let unpackable = "\0\nmsgid \"Open\"\nmsgstr \"Öffnen\"\n\nmsgid \"Many\"\nmsgstr[9] \"nine\"\n";
        assert!(!same_when_packed(unpackable));
        assert_eq!(packed(unpackable), unpackable);
        assert!(same_when_packed("\0\nmsgid \"Open\"\nmsgstr \"Öffnen\"\n"));
        // Lengths that run past the end, or stop short of it, are not taken for a packed table.
        for po in ["\0", "\0\0\u{5}Open", "\0\0\u{4}Open\0\u{1}", "\0\0\u{4}Open\0\0x"] {
            assert_eq!(read(po), parsed(po), "{po:?}");
        }
        assert_eq!(read("\0\0\u{4}Open\0\u{9}\0\u{7}Öffnen"), [("Open".to_string(), vec!["Öffnen".to_string()])]);
    }

    #[test]
    fn a_large_catalog_is_packed_whole() {
        let po: String = (0..30_000).map(|n| format!("#: src/lib.rs\nmsgid \"Text number {n} in a large catalog\"\nmsgstr \"Text Nummer {n} in einem großen Katalog\"\n\n")).collect();
        assert!(po.len() > 2_000_000);
        assert!(same_when_packed(po.leak()));
    }

    #[test]
    fn a_catalog_that_cannot_be_packed_stays_as_it_was() {
        let long = format!("msgid \"Long\"\nmsgstr \"{}\"\n", "x".repeat(LONGEST + 1));
        let many_forms = "msgid \"Many\"\nmsgstr[9] \"nine\"\n";
        let many_pieces = format!("msgid \"Pieces\"\nmsgstr \"\"\n{}", "\"x\"\n".repeat(MOST_PIECES));
        for po in [long, many_forms.to_string(), many_pieces] {
            let po: &'static str = po.leak();
            assert!(!same_when_packed(po));
            assert_eq!(packed(po), po);
        }
    }

    #[test]
    fn a_packed_catalog_is_a_constant_and_is_translated_from() {
        const GERMAN: &str = crate::packed!("msgid \"Open\"\nmsgstr \"Öffnen\"\n\nmsgid \"{n} app\"\nmsgid_plural \"{n} apps\"\nmsgstr[0] \"{n} App\"\nmsgstr[1] \"{n} Apps\"\n");
        assert!(GERMAN.starts_with('\0') && !GERMAN.contains("msgid"));
        const SDK: &str = crate::packed!(include_str!("../../../plugins/sdk/locales/de.po"));
        assert_eq!(SDK, packed(include_str!("../../../plugins/sdk/locales/de.po")));
        crate::in_language("de", &[&[("de", GERMAN)]], || {
            assert_eq!((crate::t!("Open"), crate::tn!(1, "{n} app", "{n} apps"), crate::tn!(4, "{n} app", "{n} apps")), ("Öffnen".to_string(), "1 App".to_string(), "4 Apps".to_string()));
        });
    }
}
