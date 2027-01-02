//! Weather: how it is outside now and the week ahead for one town, as a row of small tiles to
//! read. The forecast and the town's whereabouts come from Open-Meteo, which asks for no key or
//! account. The symbols are those of Yr, the Norwegian weather service, and come in the bundle.
use lounge_plugin_sdk::{self as sdk, host, mark, t, HttpRequest, Item, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingSpec};
use serde::{Deserialize, Serialize};

pub struct Weather;

/// The notice Yr's symbols are licensed under, kept in the module so it goes wherever they do.
#[used]
static SYMBOLS_LICENSE: &str = include_str!("../SYMBOLS-LICENSE");

const SERVICE: &str = "Open-Meteo";
const FORECAST: &str = "https://api.open-meteo.com/v1/forecast";
const GEOCODING: &str = "https://geocoding-api.open-meteo.com/v1/search";
const PLACE_BY_ID: &str = "https://geocoding-api.open-meteo.com/v1/get";
const ROW: &str = "forecast";
const PLACE_KEY: &str = "place";
const FORECAST_KEY: &str = "forecast";
const MISSED_KEY: &str = "missed";
const DAYS: i64 = 7;
const DAY_MS: i64 = 86_400_000;
/// How long a reading is shown as how it is now.
const NOW_LASTS_MS: i64 = 60 * 60_000;
/// A town of this many people is taken as the one meant without asking in another language.
const KNOWN_TOWN: f64 = 1_000.0;
/// A place this large ends the search through the languages.
const CITY: f64 = 100_000.0;
/// Asked after English for a name in Latin letters. Open-Meteo matches a town only under the
/// name it has in the language asked for, so Wien is found in German and Lisboa in Portuguese.
const LATIN: [&str; 16] = ["de", "fr", "es", "it", "pt", "nl", "da", "sv", "no", "fi", "pl", "cs", "hu", "ro", "tr", "vi"];

impl sdk::Plugin for Weather {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.weather".into(),
            name: t!("Weather"),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("Now and the week ahead for the town you name, with weather data by Open-Meteo.com."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["api.open-meteo.com".into(), "geocoding-api.open-meteo.com".into()],
            refresh_minutes: 30,
            refresh_seconds: 0,
            rows: vec![RowSpec { id: ROW.into(), title: t!("Weather"), style: RowStyle::Compact }],
            settings: vec![
                SettingSpec {
                    key: "place".into(),
                    label: t!("Town or city"),
                    kind: SettingKind::Text,
                    required: true,
                    help: Some(t!("Add the region after a comma when the name is shared, as in Portland, Maine. Coordinates work too, as in 45.76, 4.84.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec {
                    key: "shown_as".into(),
                    label: t!("Name to show"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("Your own name for the place, as in Home. Without one, coordinates are shown as numbers.")),
                    default: None,
                    ..Default::default()
                },
                SettingSpec { key: "fahrenheit".into(), label: t!("Temperatures in Fahrenheit"), kind: SettingKind::Toggle, required: false, help: None, default: Some("false".into()), ..Default::default() },
                SettingSpec {
                    key: "beside_clock".into(),
                    label: t!("Show beside the clock"),
                    kind: SettingKind::Toggle,
                    required: false,
                    // Translators: "Weather" is the name of this plugin's row, as it is translated here.
                    help: Some(t!("The temperature and the sky now, beside the time at the top of the home screen. They stay there when the Weather row is hidden.")),
                    default: Some("false".into()),
                    ..Default::default()
                },
            ],
            homepage: Some("https://open-meteo.com".into()),
            self_signed_servers: false,
            for_apps: Vec::new(),
            sent_to: Default::default(),
            locales: Default::default(),
            answers_alone: false,
            min_lounge: None,
            icon: None,
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        // Translators: names the setting inside "Add the {label} in the plugin's settings."
        let asked = host::required_setting("place", &t!("town or city"))?;
        let fahrenheit = host::setting("fahrenheit").is_some_and(|v| v == "true");
        let place = match locate(&asked) {
            Ok(place) => place,
            Err(Failure::Passing(why)) => return kept_forecast(asked.trim(), None, fahrenheit, ctx.now_ms, why),
            Err(Failure::Lasting(why)) => return Err(why),
        };
        let url = forecast_url(&place, fahrenheit);
        match get_json::<Forecast>(&url) {
            Ok(forecast) => {
                let items = beside_clock(tiles(&forecast, &place.called(shown_as()), fahrenheit, &Moment::fresh(&forecast, ctx.now_ms)), &forecast.current, fahrenheit);
                if !items.iter().any(|item| item.id.starts_with("day:")) {
                    sdk::warn!("the forecast held no day with a temperature");
                    return Err(sdk::unreadable(SERVICE, &url));
                }
                sdk::info!("{}", summary(&place, &forecast.current, fahrenheit));
                let kept = Kept { asked: place.asked.clone(), place: Some(place), fahrenheit, fetched_ms: ctx.now_ms, forecast };
                if let Ok(json) = serde_json::to_vec(&kept) {
                    host::kv_set(FORECAST_KEY, &json);
                }
                Ok(items)
            }
            Err(Failure::Passing(why)) => kept_forecast(asked.trim(), Some(place), fahrenheit, ctx.now_ms, why),
            Err(Failure::Lasting(why)) => Err(why),
        }
    }
}

sdk::export_plugin!(Weather);

/// While the network is away the last forecast for the town still says what the coming days
/// hold, under the place found now or the one kept with it.
fn kept_forecast(asked: &str, place: Option<Place>, fahrenheit: bool, now_ms: i64, why: String) -> Result<Vec<Item>, String> {
    let kept = host::kv_get(FORECAST_KEY).and_then(|v| serde_json::from_slice::<Kept>(&v).ok());
    let Some(kept) = kept.filter(|k| k.asked == asked && k.fahrenheit == fahrenheit) else { return Err(why) };
    let Some(place) = place.or(kept.place) else { return Err(why) };
    let age = now_ms - kept.fetched_ms;
    let items = beside_clock(tiles(&kept.forecast, &place.called(shown_as()), fahrenheit, &Moment::later(&kept.forecast, now_ms, age)), &kept.forecast.current, fahrenheit);
    sdk::warn!("{why}");
    if !items.iter().any(|item| item.id.starts_with("day:")) {
        // Every day of it has passed, so the row is put away and the next failure shows.
        host::kv_delete(FORECAST_KEY);
        return Ok(Vec::new());
    }
    sdk::info!("Showing the forecast from {} ago", span(age));
    Ok(items)
}

/// Why a request failed: for now, as when the network is away, or until something is changed.
#[derive(Debug, PartialEq)]
enum Failure {
    Passing(String),
    Lasting(String),
}

impl From<Failure> for String {
    fn from(failure: Failure) -> String {
        match failure {
            Failure::Passing(why) | Failure::Lasting(why) => why,
        }
    }
}

/// A busy or broken server may be well again by the next refresh; a refused request will not be.
fn failed_with(status: u16) -> Failure {
    let why = sdk::online_error(SERVICE, status);
    if status == 429 || status >= 500 { Failure::Passing(why) } else { Failure::Lasting(why) }
}

/// Where the forecast is for, kept between refreshes so a town is looked up once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Place {
    /// The setting's value this was found for.
    asked: String,
    /// "Portland", or nothing for coordinates typed in.
    town: Option<String>,
    /// "Oregon, United States".
    region: Option<String>,
    latitude: f64,
    longitude: f64,
}

impl Place {
    /// "Portland, Oregon, United States", or the coordinates to the kilometre.
    fn name(&self) -> String {
        match &self.town {
            Some(town) => [Some(town), self.region.as_ref()].into_iter().flatten().cloned().collect::<Vec<_>>().join(sdk::words::comma()),
            None => format!("{:.2}, {:.2}", self.latitude, self.longitude),
        }
    }

    /// The place as the row shows it, under the name the person gave it when there is one.
    fn called(&self, name: Option<String>) -> Place {
        Place { town: name.or_else(|| self.town.clone()), ..self.clone() }
    }
}

/// Gives the tile for now its reading for beside the clock, where the settings ask for one. A
/// kept forecast too old to say how it is now has no such tile, and so no reading.
fn beside_clock(mut items: Vec<Item>, now: &Current, fahrenheit: bool) -> Vec<Item> {
    if host::setting("beside_clock").is_some_and(|v| v == "true")
        && let Some(tile) = items.iter_mut().find(|item| item.id == "now")
    {
        tile.beside_clock = Some(reading(now, fahrenheit));
    }
    items
}

/// The name the person chose for the place. One left empty is none.
fn shown_as() -> Option<String> {
    host::setting("shown_as").map(|name| name.trim().to_string()).filter(|name| !name.is_empty())
}

#[derive(Deserialize, Default)]
struct Geocoding {
    #[serde(default)]
    results: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    id: Option<i64>,
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    admin1: Option<String>,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    country_code: Option<String>,
    #[serde(default)]
    population: Option<f64>,
    /// GeoNames' kind of place. Towns and cities start with "PPL".
    #[serde(default)]
    feature_code: Option<String>,
}

impl Found {
    /// How many people live there. A country, a mountain or a town of unknown size counts none.
    fn size(&self) -> f64 {
        if self.is_town() { self.population.unwrap_or(0.0) } else { 0.0 }
    }

    fn is_town(&self) -> bool {
        // Hong Kong and Macau are listed under their Chinese names as regions, not as towns.
        self.feature_code.as_deref().is_some_and(|code| code.starts_with("PPL") || code == "PCLS" && sdk::words::in_chinese())
    }

    /// Its [`Standing`] when found under a name in `language`. Japanese has districts of its own
    /// under the names of Taiwan's, so a city known only by a Japanese name is a town like any other.
    fn standing(&self, language: &str) -> Standing {
        let at_home = self.writes_traditional();
        match self.is_town() {
            false => Standing::NoTown,
            true if at_home && self.size() > 0.0 || self.size() >= CITY && language != "ja" => Standing::Wanted,
            true if at_home => Standing::AtHome,
            true => Standing::Town,
        }
    }

    /// Whether it is where traditional characters are written.
    fn writes_traditional(&self) -> bool {
        self.country_code.as_deref().is_some_and(|code| ["TW", "HK", "MO"].contains(&code))
    }

    /// Its region in Chinese, without the parts that have only an English name, or none when both do.
    fn chinese_region(&self) -> Option<(Option<String>, Option<String>)> {
        let chinese = |part: &Option<String>| part.clone().filter(|part| in_chinese(part));
        Some((chinese(&self.admin1), chinese(&self.country))).filter(|(admin1, country)| admin1.is_some() || country.is_some())
    }

    fn into_place(self, asked: &str) -> Place {
        // A city state is its own region and country, and says so once.
        let mut around: Vec<String> = [self.admin1, self.country].into_iter().flatten().filter(|part| !part.trim().is_empty() && *part != self.name).collect();
        around.dedup();
        Place { asked: asked.to_string(), town: Some(self.name), region: (!around.is_empty()).then(|| around.join(sdk::words::comma())), latitude: self.latitude, longitude: self.longitude }
    }
}

/// The size of the first place found, with nothing found below a place of no size.
fn size(found: &[Found]) -> f64 {
    found.first().map_or(-1.0, Found::size)
}

/// One answer from the forecast API. The offset is the place's own, in seconds east of UTC.
#[derive(Serialize, Deserialize)]
struct Forecast {
    #[serde(default)]
    utc_offset_seconds: i64,
    current: Current,
    #[serde(default)]
    daily: Daily,
}

#[derive(Serialize, Deserialize)]
struct Current {
    temperature_2m: f64,
    #[serde(default)]
    is_day: Option<f64>,
    #[serde(default)]
    weather_code: Option<f64>,
}

/// One list per fact, a day to each place. A day the model does not reach is `null`.
#[derive(Serialize, Deserialize, Default)]
struct Daily {
    #[serde(default)]
    time: Vec<String>,
    #[serde(default)]
    weather_code: Vec<Option<f64>>,
    #[serde(default)]
    temperature_2m_max: Vec<Option<f64>>,
    /// Seconds of daylight, which is none at all in a polar winter.
    #[serde(default)]
    daylight_duration: Vec<Option<f64>>,
}

/// A name Open-Meteo found nothing for, so a typo is not searched for at every refresh. The
/// search does not depend on the row's language, so one is kept for all of them.
#[derive(Serialize, Deserialize)]
struct Missed {
    asked: String,
    at_ms: i64,
}

/// The last forecast that came through, to show its days while the network is away.
#[derive(Serialize, Deserialize)]
struct Kept {
    asked: String,
    #[serde(default)]
    place: Option<Place>,
    fahrenheit: bool,
    fetched_ms: i64,
    forecast: Forecast,
}

/// Why Open-Meteo refused a request, in its own words.
#[derive(Deserialize)]
struct Refusal {
    reason: String,
}

fn get_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, Failure> {
    let response = sdk::fetch_online(SERVICE, &HttpRequest::get(url)).map_err(Failure::Passing)?;
    if !response.ok() {
        if let Ok(refusal) = serde_json::from_str::<Refusal>(&response.body) {
            sdk::warn!("{}", refusal.reason);
        }
        return Err(failed_with(response.status));
    }
    serde_json::from_str(&response.body).map_err(|e| {
        sdk::warn!("{e}");
        Failure::Lasting(sdk::unreadable(SERVICE, url))
    })
}

/// The place the setting names: coordinates as typed, or a town looked up by name and remembered.
fn locate(asked: &str) -> Result<Place, Failure> {
    let asked = asked.trim();
    if let Some((latitude, longitude)) = coordinates(asked) {
        return Ok(Place { asked: asked.to_string(), town: None, region: None, latitude, longitude });
    }
    let spoken = spoken();
    let key = place_key(&spoken);
    let known = host::kv_get(&key).and_then(|v| serde_json::from_slice::<Place>(&v).ok());
    if let Some(place) = known.filter(|p| p.asked == asked) {
        return Ok(place);
    }
    let now_ms = host::now_ms();
    let missed_key = missed_key(&spoken);
    let missed = host::kv_get(&missed_key).and_then(|v| serde_json::from_slice::<Missed>(&v).ok());
    if let Some(missed) = missed.filter(|m| m.asked == asked && (0..DAY_MS).contains(&(now_ms - m.at_ms))) {
        sdk::info!("Open-Meteo found nothing for \"{asked}\" {} ago and is asked again once a day has passed", span(now_ms - missed.at_ms));
        return Err(Failure::Lasting(unknown_place(asked)));
    }
    let (found, language) = find(asked)?;
    let Some(found) = found.into_iter().next() else {
        if let Ok(json) = serde_json::to_vec(&Missed { asked: asked.to_string(), at_ms: now_ms }) {
            host::kv_set(&missed_key, &json);
        }
        return Err(Failure::Lasting(unknown_place(asked)));
    };
    // A town found under another language's name is named in the language the row is in.
    let named = if language == spoken { None } else { named_in(&found, &spoken) };
    let named = if spoken == TRADITIONAL { in_traditional(asked, found, named) } else { named.unwrap_or(found) };
    let place = named.into_place(asked);
    if let Ok(json) = serde_json::to_vec(&place) {
        host::kv_set(&key, &json);
    }
    Ok(place)
}

/// What Open-Meteo finds for a name, and the language it was found in. A name that is nothing
/// much in English is asked for in other languages too, and the largest town any of them knows
/// by it is taken.
fn find(asked: &str) -> Result<(Vec<Found>, &'static str), Failure> {
    if spoken() == TRADITIONAL && in_chinese(asked) {
        return find_in_traditional(asked);
    }
    let mut best = (search(asked, "en")?, "en");
    if size(&best.0) < KNOWN_TOWN {
        for language in languages_for(asked) {
            let found = search(asked, language)?;
            if size(&found) > size(&best.0) {
                best = (found, language);
            }
            if size(&best.0) >= CITY {
                break;
            }
        }
    }
    Ok(best)
}

/// [`find`] for a name in Chinese characters when Lounge is in traditional ones. The name is asked
/// for in each language, and then with the word for a city, under which Open-Meteo lists most of
/// Taiwan's, until a place of the first [`Standing`] is found. That is at most three requests for
/// each of [`also_called`].
fn find_in_traditional(asked: &str) -> Result<(Vec<Found>, &'static str), Failure> {
    let mut best: Option<((Standing, f64), Found, &'static str)> = None;
    'asking: for name in also_called(asked) {
        for language in [TRADITIONAL, "zh", "ja"] {
            for found in search_for(&name, language, 10)? {
                let rank = (found.standing(language), found.size());
                if best.as_ref().is_none_or(|(before, ..)| rank > *before) {
                    best = Some((rank, found, language));
                }
            }
            if best.as_ref().is_some_and(|((standing, _), ..)| *standing == Standing::Wanted) {
                break 'asking;
            }
        }
    }
    Ok(best.map_or((Vec::new(), TRADITIONAL), |(_, found, language)| (vec![found], language)))
}

/// How likely a place is the one meant by a name in traditional characters, the least first.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Standing {
    /// A mountain, an island or anything else that is no town.
    NoTown,
    Town,
    /// A town in Taiwan, Hong Kong or Macau whose size is not known, which may be a hamlet.
    AtHome,
    /// A town there of a known size, or a city anywhere.
    Wanted,
}

/// The names to look a place up by: as typed, then as a city. A county goes by the city it is named after.
fn also_called(asked: &str) -> Vec<String> {
    let mut names = vec![asked.to_string()];
    if asked.chars().all(sdk::words::is_han) {
        match asked.strip_suffix('縣') {
            Some(county) => names.extend([format!("{county}市"), county.to_string()]),
            None if asked.ends_with(['市', '區', '鎮', '鄉']) => {}
            None => names.push(format!("{asked}市")),
        }
    }
    names
}

/// `found` as it is `named` in traditional characters. Open-Meteo has only an English name there for
/// many places, and then the name it was found under is kept, or else the one `asked` for, with
/// what the region is called in Chinese.
fn in_traditional(asked: &str, found: Found, named: Option<Found>) -> Found {
    let region = named.as_ref().and_then(Found::chinese_region).or_else(|| found.chinese_region());
    let typed = asked.split([',', '，']).next().unwrap_or(asked).trim();
    let names = [named.as_ref().map_or("", |named| &named.name), &found.name, typed];
    let Some(name) = names.into_iter().find(|name| in_chinese(name)).map(str::to_string) else { return named.unwrap_or(found) };
    let place = named.unwrap_or(found);
    let (admin1, country) = region.unwrap_or_else(|| (place.admin1.clone(), place.country.clone()));
    Found { name, admin1, country, ..place }
}

/// Chinese in traditional characters, as Open-Meteo names it.
const TRADITIONAL: &str = "zh-TW";

fn in_chinese(name: &str) -> bool {
    name.contains(sdk::words::is_han)
}

/// The same place under its names in `language`, when Open-Meteo will say them.
fn named_in(found: &Found, language: &str) -> Option<Found> {
    get_json(&format!("{PLACE_BY_ID}?id={}&language={language}&format=json", found.id?)).ok()
}

/// The language the row is written in, as Open-Meteo names languages.
fn spoken() -> String {
    if sdk::words::language() == TRADITIONAL {
        return TRADITIONAL.to_string();
    }
    sdk::words::language().split('-').next().unwrap_or("en").to_string()
}

/// Where the place is remembered. Each language keeps its own, since the names differ.
fn place_key(language: &str) -> String {
    if language == "en" { PLACE_KEY.to_string() } else { format!("{PLACE_KEY}:{language}") }
}

/// Where a name Open-Meteo did not know is remembered. What Chinese finds differs from the rest.
fn missed_key(language: &str) -> String {
    if sdk::words::in_chinese() { format!("{MISSED_KEY}:{language}") } else { MISSED_KEY.to_string() }
}

fn search(asked: &str, language: &str) -> Result<Vec<Found>, Failure> {
    search_for(asked, language, 1)
}

fn search_for(asked: &str, language: &str, most: u32) -> Result<Vec<Found>, Failure> {
    let found: Geocoding = get_json(&format!("{GEOCODING}?name={}&count={most}&language={language}&format=json", sdk::url_encode(&asked.replace('，', ", "))))?;
    Ok(found.results)
}

/// The languages worth asking in for a name, going by the script of its first letter outside
/// plain Latin. A script Open-Meteo has no names in gets none.
fn languages_for(name: &str) -> &'static [&'static str] {
    match name.chars().find(|c| !c.is_ascii() && c.is_alphabetic()).map(u32::from) {
        None | Some(0x00C0..=0x024F | 0x1E00..=0x1EFF) => &LATIN,
        Some(0x0370..=0x03FF) => &["el"],
        Some(0x0400..=0x052F) => &["ru", "uk", "bg"],
        Some(0x0590..=0x05FF) => &["he"],
        Some(0x0600..=0x06FF) => &["ar"],
        Some(0x0E00..=0x0E7F) => &["th"],
        Some(0x3040..=0x30FF | 0x4E00..=0x9FFF) => &["zh", "ja"],
        Some(_) => &[],
    }
}

fn unknown_place(asked: &str) -> String {
    t!("{service} couldn't find \"{asked}\". Check the spelling, try the name in English, or put a comma before the region, as in Portland, Maine.", service = SERVICE, asked = asked)
}

/// A latitude and a longitude typed as two numbers. They are told from a postcode such as
/// "040 01" by a comma or semicolon between them, or by a decimal in either.
fn coordinates(text: &str) -> Option<(f64, f64)> {
    let text = sdk::words::usual_width(text);
    let parts: Vec<&str> = text.split_whitespace().collect();
    let (first, second, marked) = match parts[..] {
        [first, second] => (first, second, first.ends_with([',', ';']) || text.contains('.') || (first.contains(',') && second.contains(','))),
        [both] => {
            let (first, second) = both.split_once(';').or_else(|| both.split_once(','))?;
            (first, second, true)
        }
        _ => return None,
    };
    // A comma left inside a number is a decimal comma.
    let number = |part: &str| part.trim_end_matches([',', ';']).replace(',', ".").parse::<f64>().ok();
    let (latitude, longitude) = (number(first)?, number(second)?);
    (marked && (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude)).then_some((latitude, longitude))
}

/// The forecast for a place, in its own time zone. Two decimals is about a kilometre, which is all
/// a forecast needs and less than a home's address.
fn forecast_url(place: &Place, fahrenheit: bool) -> String {
    let unit = if fahrenheit { "&temperature_unit=fahrenheit" } else { "" };
    format!(
        "{FORECAST}?latitude={:.2}&longitude={:.2}&current=temperature_2m,is_day,weather_code&daily=weather_code,temperature_2m_max,daylight_duration&timezone=auto&forecast_days={DAYS}{unit}",
        place.latitude, place.longitude
    )
}

/// A WMO weather code in a tile's words, with the name of the symbol drawn for it. A sky that
/// shows the sun or the moon has a symbol for each, and `lit` says which is up.
fn sky(code: f64, lit: bool) -> Option<(&'static str, String)> {
    let by_light = |name: &str| format!("{name}_{}", if lit { "day" } else { "night" });
    Some(match code as i64 {
        0 => (if lit { mark!("Sunny") } else { mark!("Clear") }, by_light("clearsky")),
        1 => (if lit { mark!("Mostly sunny") } else { mark!("Mostly clear") }, by_light("fair")),
        2 => (mark!("Partly cloudy"), by_light("partlycloudy")),
        3 => (mark!("Cloudy"), "cloudy".into()),
        45 | 48 => (mark!("Fog"), "fog".into()),
        51 => (mark!("Light drizzle"), "lightrain".into()),
        53 | 55 => (mark!("Drizzle"), "rain".into()),
        56 | 57 => (mark!("Freezing drizzle"), "lightsleet".into()),
        61 => (mark!("Light rain"), "lightrain".into()),
        63 => (mark!("Rain"), "rain".into()),
        65 => (mark!("Heavy rain"), "heavyrain".into()),
        66 | 67 => (mark!("Freezing rain"), "sleet".into()),
        71 | 77 => (mark!("Light snow"), "lightsnow".into()),
        73 => (mark!("Snow"), "snow".into()),
        75 => (mark!("Heavy snow"), "heavysnow".into()),
        80 => (mark!("Light showers"), by_light("lightrainshowers")),
        81 => (mark!("Showers"), by_light("rainshowers")),
        82 => (mark!("Heavy showers"), by_light("heavyrainshowers")),
        85 => (mark!("Light snow showers"), by_light("lightsnowshowers")),
        86 => (mark!("Heavy snow showers"), by_light("heavysnowshowers")),
        95 => (mark!("Thunderstorm"), "rainandthunder".into()),
        96 | 99 => (mark!("Thunder and hail"), "heavyrainandthunder".into()),
        _ => return None,
    })
}

/// A temperature in whole degrees with a true minus sign. Just under zero is "0°", never "−0°".
fn degrees(temperature: f64) -> String {
    let whole = temperature.round() as i64;
    if whole < 0 { format!("\u{2212}{}°", -whole) } else { format!("{whole}°") }
}

/// The reading for now, which alone names its scale, so the row says once which one it is in.
fn reading(now: &Current, fahrenheit: bool) -> String {
    format!("{}{}", degrees(now.temperature_2m), if fahrenheit { "F" } else { "C" })
}

/// When the tiles are made, which decides what a forecast's days are called.
struct Moment {
    /// Today at the place, in days since 1970.
    today: i64,
    /// Whether the reading is recent enough to be how it is now.
    now: bool,
}

impl Moment {
    /// A forecast just fetched starts today, whatever the TV's clock makes of the date.
    fn fresh(forecast: &Forecast, now_ms: i64) -> Moment {
        let today = forecast.daily.time.first().and_then(|date| day_number(date)).unwrap_or_else(|| day_at(forecast, now_ms));
        Moment { today, now: true }
    }

    /// A forecast kept for `age_ms` is named against the clock, and its reading may be too old.
    fn later(forecast: &Forecast, now_ms: i64, age_ms: i64) -> Moment {
        Moment { today: day_at(forecast, now_ms), now: (0..NOW_LASTS_MS).contains(&age_ms) }
    }
}

/// The day it is at the forecast's place at `now_ms`, in days since 1970.
fn day_at(forecast: &Forecast, now_ms: i64) -> i64 {
    (now_ms + forecast.utc_offset_seconds * 1000).div_euclid(DAY_MS)
}

/// The row: where it is for, how it is now, then a tile for each day from today. The ids name
/// places in the row rather than dates, so a tile someone hides stays hidden as the days pass.
fn tiles(forecast: &Forecast, place: &Place, fahrenheit: bool, moment: &Moment) -> Vec<Item> {
    let mut tiles = vec![place_tile(place)];
    if moment.now {
        let now = &forecast.current;
        // Translators: {reading} is a temperature with its scale, such as 3°C.
        tiles.push(tile("now".into(), t!("{reading} now", reading = reading(now, fahrenheit)), sky_now(now)));
    }
    let daily = &forecast.daily;
    for (n, date) in daily.time.iter().enumerate() {
        let at = |list: &[Option<f64>]| list.get(n).copied().flatten();
        let Some(day) = day_number(date) else { continue };
        let (ahead, Some(high)) = (day - moment.today, at(&daily.temperature_2m_max)) else { continue };
        if !(0..DAYS).contains(&ahead) || tiles.iter().any(|tile| tile.id == format!("day:{ahead}")) {
            continue;
        }
        // A day the sun never rises on is clear, not sunny.
        let lit = at(&daily.daylight_duration) != Some(0.0);
        tiles.push(tile(format!("day:{ahead}"), day_title(&degrees(high), ahead, day), at(&daily.weather_code).and_then(|code| sky(code, lit))));
    }
    let count = tiles.len();
    for (i, tile) in tiles.iter_mut().enumerate() {
        tile.weight = (count - i) as i32;
    }
    tiles
}

fn sky_now(now: &Current) -> Option<(&'static str, String)> {
    now.weather_code.and_then(|code| sky(code, now.is_day != Some(0.0)))
}

/// The town the forecast is for over its region, so a namesake picked by mistake shows at once.
fn place_tile(place: &Place) -> Item {
    Item { id: "place".into(), title: place.town.clone().unwrap_or_else(|| place.name()), subtitle: place.region.clone(), row: Some(ROW.into()), ..Default::default() }
}

/// One tile: how warm and when, with the sky in words under it and as the symbol beside it. It
/// carries no action, which makes it a tile to read.
fn tile(id: String, title: String, sky: Option<(&'static str, String)>) -> Item {
    let (words, symbol) = sky.unzip();
    Item { id, title, subtitle: words.map(sdk::tr), logo: symbol.map(|symbol| sdk::asset(&format!("{symbol}.png"))), row: Some(ROW.into()), ..Default::default() }
}

/// A day's tile title: how warm it gets and which day, as in "5° today" and "6° Thursday".
fn day_title(degrees: &str, ahead: i64, day: i64) -> String {
    // The first day of 1970 was a Thursday.
    const DAYS_FROM_THURSDAY: [&str; 7] = [mark!("Thursday"), mark!("Friday"), mark!("Saturday"), mark!("Sunday"), mark!("Monday"), mark!("Tuesday"), mark!("Wednesday")];
    match ahead {
        // Translators: {degrees} is a day's high, such as 5°.
        0 => t!("{degrees} today", degrees = degrees),
        1 => t!("{degrees} tomorrow", degrees = degrees),
        // Translators: {day} is a weekday's name, as in "6° Thursday".
        _ => t!("{degrees} {day}", degrees = degrees, day = sdk::tr(DAYS_FROM_THURSDAY[day.rem_euclid(7) as usize])),
    }
}

/// A date such as "2026-11-13" in days since 1970.
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.trim().splitn(3, '-').map(|p| p.parse::<u32>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(sdk::epoch_ms(i64::from(year), month, day, 0, 0, 0, 0).div_euclid(DAY_MS))
}

/// The line for the plugin's log: "4°C and light rain in Berlin, State of Berlin, Germany".
fn summary(place: &Place, now: &Current, fahrenheit: bool) -> String {
    let (reading, at) = (reading(now, fahrenheit), place.name());
    match sky_now(now) {
        Some((words, _)) => format!("{reading} and {} in {at}", words.to_lowercase()),
        None => format!("{reading} in {at}"),
    }
}

/// A length of time in the largest unit that fits: "40 minutes", "1 hour", "3 days".
fn span(ms: i64) -> String {
    let minutes = (ms / 60_000).max(1);
    let (count, unit) = match minutes {
        ..60 => (minutes, "minute"),
        60..2_880 => (minutes / 60, "hour"),
        _ => (minutes / 1_440, "day"),
    };
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests;
