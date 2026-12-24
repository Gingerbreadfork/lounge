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
    for word in query.split_whitespace() {
        match years_named(word) {
            Some(named) => years.extend(named),
            None => other.push(word),
        }
    }
    let mut parts = Vec::new();
    if !other.is_empty() {
        let asked = genre_words(&other.join(" "));
        let named: Vec<String> = genres().iter().filter(|genre| genre_fits(genre, &asked)).map(|genre| sdk::url_encode_plus(genre)).collect();
        if !named.is_empty() {
            parts.push(format!("Genres={}", named.join("%7C")));
        }
    }
    if !years.is_empty() {
        parts.push(format!("Years={}", years.iter().map(u32::to_string).collect::<Vec<_>>().join(",")));
    }
    (!parts.is_empty()).then(|| parts.join("&"))
}

/// The years a word names: itself when it is a year, or the ten of a decade such as "1990s" or
/// "90s". A decade said without its century is the last one of that name.
pub fn years_named(word: &str) -> Option<std::ops::Range<u32>> {
    let word = word.replace(APOSTROPHES, "");
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if word.len() == 4 && all_digits(&word) {
        return word.parse().ok().filter(|year| (1900..2100).contains(year)).map(|year| year..year + 1);
    }
    let tens = word.strip_suffix(['s', 'S']).and_then(|decade| decade.strip_suffix('0')).filter(|tens| all_digits(tens))?;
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

/// A word without its plural ending, so "comedies" is "comedy" and "westerns" is "western".
fn singular(word: &str) -> String {
    let letters = word.chars().count();
    match word.strip_suffix("ies") {
        Some(stem) if letters > 4 => format!("{stem}y"),
        _ if letters > 4 && word.ends_with('s') && !word.ends_with("ss") => word[..word.len() - 1].to_string(),
        _ => word.to_string(),
    }
}

/// Whether `genre` is among the words asked for. A genre that joins two, as "Action &
/// Adventure" does, is each of them.
pub fn genre_fits(genre: &str, asked: &[String]) -> bool {
    let joined = genre.replace(['&', '/', ',', '+'], " and ");
    let words: Vec<&str> = joined.split_whitespace().collect();
    words.split(|word| word.eq_ignore_ascii_case("and")).any(|part| {
        let part = genre_words(&part.join(" "));
        !part.is_empty() && part.iter().all(|word| asked.contains(word))
    })
}
