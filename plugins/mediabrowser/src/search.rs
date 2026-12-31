//! A search that names a genre or a year, as in "90s comedies", read as a filter on the library.

use lounge_plugin_sdk as sdk;
use serde::{Deserialize, Serialize};

/// Where the server's genre names are kept, with when they were read and for whom.
pub const GENRES_KEY: &str = "genres";
pub const GENRES_KEPT_MS: i64 = 24 * 60 * 60 * 1000;
/// How long after two reads of the genres in a row have failed the next one is made.
pub const GENRES_RETRY_MS: i64 = 15 * 60 * 1000;
pub const KEPT_GENRES: usize = 200;
/// How long the list of genres and a search by kind may each take, and how long a search by
/// name may have taken for them still to be asked. Together they stay inside a search's time.
pub const GENRES_WAIT_MS: u32 = 3_000;
pub const KIND_WAIT_MS: u32 = 4_000;
pub const NAMES_SLOW_MS: i64 = 4_000;

#[derive(Deserialize, Default)]
pub struct GenresResponse {
    #[serde(rename = "Items", default)]
    pub items: Vec<Genre>,
}

#[derive(Deserialize, Default)]
pub struct Genre {
    #[serde(rename = "Name", default)]
    pub name: String,
}

/// The server's genre names as they are kept between searches.
#[derive(Serialize, Deserialize, Default)]
pub struct KeptGenres {
    pub owner: String,
    pub at_ms: i64,
    pub names: Vec<String>,
    /// Whether the last read of them failed.
    #[serde(default)]
    pub failed: bool,
}

/// The filter for what a search names as a kind of thing: its years and decades, and the
/// server's genres that its other words name. `genres` lists the server's genres and is asked
/// only when there are such words.
pub fn kind_filter(query: &str, genres: impl FnOnce() -> Vec<String>) -> Option<String> {
    let mut years: Vec<u32> = Vec::new();
    let mut other: Vec<&str> = Vec::new();
    let query = years_apart(query);
    for word in query.split_whitespace() {
        match years_named(word) {
            Some(named) => years.extend(named),
            None => other.push(word),
        }
    }
    let mut parts = Vec::new();
    if !other.is_empty() {
        let named: Vec<String> = genres_named(&other.join(" "), &genres()).into_iter().map(sdk::url_encode_plus).collect();
        if !named.is_empty() {
            parts.push(format!("Genres={}", named.join("%7C")));
        }
    }
    if !years.is_empty() {
        parts.push(format!("Years={}", years.iter().map(u32::to_string).collect::<Vec<_>>().join(",")));
    }
    (!parts.is_empty()).then(|| parts.join("&"))
}

/// `query` with a year or decade as Chinese writes it, as in "90年代的喜剧片", set apart from what
/// follows and written as "90s" or as the year alone.
fn years_apart(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    let mut rest = query;
    while let Some(at) = rest.find('年') {
        let after = &rest[at + '年'.len_utf8()..];
        out.push_str(&rest[..at]);
        rest = if rest[..at].ends_with(|c: char| c.is_ascii_digit()) {
            let decade = after.strip_prefix('代');
            out.push_str(if decade.is_some() { "s " } else { " " });
            let after = decade.unwrap_or(after);
            after.strip_prefix('的').unwrap_or(after)
        } else {
            out.push('年');
            after
        };
    }
    out + rest
}

/// The years a word names: itself when it is a year, or the ten of a decade such as "1990s",
/// "90s" or the Russian "90-х". A decade said without its century is the last one of that name.
pub fn years_named(word: &str) -> Option<std::ops::Range<u32>> {
    let word = word.to_lowercase().replace(APOSTROPHES, "");
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if word.len() == 4 && all_digits(&word) {
        return word.parse().ok().filter(|year| (1900..2100).contains(year)).map(|year| year..year + 1);
    }
    let russian = || word.strip_suffix(['е', 'х']).map(|decade| decade.trim_end_matches(['ы', '-']));
    let tens = word.strip_suffix('s').or_else(russian).and_then(|decade| decade.strip_suffix('0')).filter(|tens| all_digits(tens))?;
    let first = match (tens.len(), tens.parse::<u32>().ok()?) {
        (3, tens) if (190..210).contains(&tens) => tens * 10,
        (1, tens) if tens >= 3 => 1900 + tens * 10,
        (1, tens) => 2000 + tens * 10,
        _ => return None,
    };
    Some(first..first + 10)
}

const APOSTROPHES: [char; 2] = ['\'', '\u{2019}'];

/// The words genres are compared by: lower case, in the singular, with sci-fi as science fiction.
pub fn genre_words(text: &str) -> Vec<String> {
    let plain = text.to_lowercase().replace(APOSTROPHES, "");
    let mut words: Vec<String> = plain.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(singular).collect();
    let before = words.len();
    words.retain(|word| word != "scifi" && word != "sci" && word != "fi");
    if words.len() != before {
        words.extend(["science".to_string(), "fiction".to_string()]);
    }
    words
}

/// A word without its plural ending, so "comedies" is "comedy" and "westerns" is "western". A
/// Russian word goes without its last а, я, и, ы, ь or й, which makes "комедия" and "комедии" one.
/// A Chinese one goes without its word for a film, so "科幻片" is "科幻".
fn singular(word: &str) -> String {
    let letters = word.chars().count();
    if let Some(kind) = word.strip_suffix("电影").or_else(|| word.strip_suffix("電影")).or_else(|| word.strip_suffix('片')).filter(|kind| kind.chars().count() > 1) {
        return kind.to_string();
    }
    match word.strip_suffix("ies") {
        Some(stem) if letters > 4 => format!("{stem}y"),
        _ if letters > 4 && word.ends_with('s') && !word.ends_with("ss") => word[..word.len() - 1].to_string(),
        _ if letters > 4 => word.strip_suffix(['а', 'я', 'и', 'ы', 'ь', 'й']).unwrap_or(word).to_string(),
        _ => word.to_string(),
    }
}

/// What Russian may put beside its genres, as in "комедии и драмы 90-х годов".
const BESIDE_GENRES: [&str; 5] = ["и", "год", "года", "годы", "годов"];

/// Those of `genres` that `text` names. Russian words name genres only when each of them does,
/// since "Звёздные войны" is a title and no war film.
fn genres_named<'a>(text: &str, genres: &'a [String]) -> Vec<&'a str> {
    let asked = genre_words(text);
    let (mut named, mut used) = (Vec::new(), Vec::new());
    for genre in genres {
        let words = words_naming(genre, &asked);
        if !words.is_empty() {
            named.push(genre.as_str());
            used.extend(words);
        }
    }
    let russian = |word: &str| word.starts_with(|c| matches!(c, 'а'..='я' | 'ё')) && !BESIDE_GENRES.contains(&word);
    let ordinary = asked.iter().any(|word| russian(word) && !used.contains(word));
    if ordinary { Vec::new() } else { named }
}

/// Those of the words `asked` for that name `genre`. A genre that joins two, as "Action &
/// Adventure" does, is each of them.
fn words_naming(genre: &str, asked: &[String]) -> Vec<String> {
    let joined = genre.replace(['&', '/', ',', '+'], " and ");
    let words: Vec<&str> = joined.split_whitespace().collect();
    words
        .split(|word| word.eq_ignore_ascii_case("and") || matches!(*word, "и" | "И"))
        .map(|part| genre_words(&part.join(" ")))
        .filter(|part| part.iter().all(|word| asked.contains(word)))
        .flatten()
        .collect()
}
