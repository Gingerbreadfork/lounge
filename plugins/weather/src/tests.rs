use super::*;

const BERLIN: &str = r#"{"latitude":52.512604,"longitude":13.419517,"utc_offset_seconds":3600,"timezone":"Europe/Berlin",
        "current_units":{"time":"iso8601","temperature_2m":"°C"},
        "current":{"time":"2026-11-10T22:15","interval":900,"temperature_2m":3.3,"is_day":0,"weather_code":3},
        "daily":{"time":["2026-11-10","2026-11-11","2026-11-12","2026-11-13","2026-11-14","2026-11-15","2026-11-16"],
            "weather_code":[61,61,3,80,2,2,61],
            "temperature_2m_max":[4.8,4.8,6.4,8.0,7.4,5.8,8.5],
            "daylight_duration":[32400.5,32200.0,32000.0,31800.0,31600.0,31400.0,31200.0]}}"#;

const CODES: [i64; 28] = [0, 1, 2, 3, 45, 48, 51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 71, 73, 75, 77, 80, 81, 82, 85, 86, 95, 96, 99];

/// 22:15 in Berlin on the day the forecast above starts.
const THAT_EVENING_MS: i64 = 1_794_345_300_000;

fn berlin() -> Place {
    Place { asked: "Berlin".into(), town: Some("Berlin".into()), region: Some("State of Berlin, Germany".into()), latitude: 52.52437, longitude: 13.41053 }
}

fn forecast() -> Forecast {
    serde_json::from_str(BERLIN).unwrap()
}

fn lines(items: &[Item]) -> Vec<(&str, &str, &str)> {
    items.iter().map(|i| (i.id.as_str(), i.title.as_str(), i.subtitle.as_deref().unwrap_or(""))).collect()
}

fn symbol(item: &Item) -> &str {
    item.logo.as_deref().and_then(|named| named.strip_prefix("asset:")).map(|file| file.trim_end_matches(".svg")).unwrap_or("")
}

#[test]
fn a_forecast_becomes_the_place_now_and_a_tile_a_day() {
    let forecast = forecast();
    assert_eq!(sdk::epoch_ms(2026, 11, 10, 22, 15, 0, 60), THAT_EVENING_MS);
    let items = tiles(&forecast, &berlin(), false, &Moment::fresh(&forecast, THAT_EVENING_MS));
    assert_eq!(
        lines(&items),
        [
            ("place", "Berlin", "State of Berlin, Germany"),
            ("now", "3°C now", "Cloudy"),
            ("day:0", "5° today", "Light rain"),
            ("day:1", "5° tomorrow", "Light rain"),
            ("day:2", "6° Thursday", "Cloudy"),
            ("day:3", "8° Friday", "Light showers"),
            ("day:4", "7° Saturday", "Partly cloudy"),
            ("day:5", "6° Sunday", "Partly cloudy"),
            ("day:6", "9° Monday", "Light rain"),
        ]
    );
    assert_eq!(items.iter().map(symbol).collect::<Vec<_>>(), ["", "cloudy", "lightrain", "lightrain", "cloudy", "lightrainshowers_day", "partlycloudy_day", "partlycloudy_day", "lightrain"]);
    // In order, in the plugin's one row, and read rather than opened.
    assert!(items.windows(2).all(|pair| pair[0].weight > pair[1].weight));
    let rows: Vec<String> = <Weather as sdk::Plugin>::manifest().rows.into_iter().map(|r| r.id).collect();
    assert!(items.iter().all(|i| i.row.as_ref().is_some_and(|r| rows.contains(r)) && i.action.is_empty()));
}

#[test]
fn a_fresh_forecast_starts_today_whatever_the_clock_says() {
    let forecast = forecast();
    // A TV whose clock runs a day ahead still calls the forecast's first day today.
    let items = tiles(&forecast, &berlin(), false, &Moment::fresh(&forecast, THAT_EVENING_MS + DAY_MS));
    assert_eq!(lines(&items)[2], ("day:0", "5° today", "Light rain"));
}

#[test]
fn a_kept_forecast_is_named_against_the_clock() {
    let forecast = forecast();
    let shown = |after_ms: i64| {
        let items = tiles(&forecast, &berlin(), false, &Moment::later(&forecast, THAT_EVENING_MS + after_ms, after_ms));
        items.iter().skip(1).map(|i| format!("{}: {}", i.id, i.title)).collect::<Vec<_>>()
    };
    // Half an hour on, the reading still stands for now.
    assert_eq!(shown(30 * 60_000)[..2], ["now: 3°C now", "day:0: 5° today"]);
    // Two hours on it is past midnight in Berlin: the reading is old and Wednesday is today.
    assert_eq!(shown(2 * 3_600_000), ["day:0: 5° today", "day:1: 6° tomorrow", "day:2: 8° Friday", "day:3: 7° Saturday", "day:4: 6° Sunday", "day:5: 9° Monday"]);
    assert_eq!(shown(5 * DAY_MS + 2 * 3_600_000), ["day:0: 9° today"]);
    // Once every day has passed only the place is left, and the refresh puts the row away.
    assert!(shown(8 * DAY_MS).is_empty());
    assert_eq!((span(40 * 60_000), span(60 * 60_000), span(5 * 3_600_000), span(3 * DAY_MS), span(0)), ("40 minutes".into(), "1 hour".into(), "5 hours".into(), "3 days".into(), "1 minute".into()));
    // What is kept comes back as it went.
    let kept = Kept { asked: "Berlin".into(), place: Some(berlin()), fahrenheit: false, fetched_ms: THAT_EVENING_MS, forecast };
    let back: Kept = serde_json::from_slice(&serde_json::to_vec(&kept).unwrap()).unwrap();
    assert_eq!((back.asked.as_str(), back.fetched_ms, back.forecast.utc_offset_seconds, back.forecast.daily.time.len()), ("Berlin", THAT_EVENING_MS, 3600, 7));
}

#[test]
fn the_manifest_is_sound() {
    let manifest = <Weather as sdk::Plugin>::manifest();
    manifest.validate().unwrap();
    for url in [FORECAST, GEOCODING, PLACE_BY_ID] {
        assert!(manifest.allows_host(&sdk::host_of(url).unwrap()), "{url}");
    }
}

#[test]
fn every_code_has_words_that_fit_and_a_symbol_the_bundle_carries() {
    let carried = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    for code in CODES {
        for lit in [true, false] {
            let (words, symbol) = sky(code as f64, lit).unwrap_or_else(|| panic!("no words for {code}"));
            let drawn = std::fs::read(carried.join(format!("{symbol}.svg"))).unwrap_or_default();
            assert!(sdk::drawable_vector(&drawn), "{symbol} for {code}");
            // A compact tile's second line fits about this much.
            assert!(words.len() <= 18, "{words}");
        }
    }
    assert_eq!(sky(0.0, true).unwrap(), ("Sunny", "clearsky_day".to_string()));
    assert_eq!(sky(0.0, false).unwrap(), ("Clear", "clearsky_night".to_string()));
    assert!(sky(4.0, true).is_none() && sky(-1.0, true).is_none() && sky(100.0, false).is_none());
}

#[test]
fn now_names_its_scale_and_follows_the_light() {
    let said = |temperature, is_day, code, fahrenheit| {
        let forecast = Forecast { utc_offset_seconds: 0, current: Current { temperature_2m: temperature, is_day, weather_code: code }, daily: Daily::default() };
        let now = tiles(&forecast, &berlin(), fahrenheit, &Moment { today: 0, now: true }).remove(1);
        (now.title.clone(), now.subtitle.clone().unwrap_or_default(), symbol(&now).to_string())
    };
    assert_eq!(said(21.4, Some(1.0), Some(0.0), false), ("21°C now".into(), "Sunny".into(), "clearsky_day".into()));
    assert_eq!(said(69.5, Some(0.0), Some(1.0), true), ("70°F now".into(), "Mostly clear".into(), "fair_night".into()));
    // Without word of the light it is taken for day, and below zero wears a true minus.
    assert_eq!(said(-12.6, None, Some(80.0), false), ("\u{2212}13°C now".into(), "Light showers".into(), "lightrainshowers_day".into()));
    // A code this plugin does not know leaves the words and the symbol out.
    assert_eq!(said(-0.4, Some(1.0), Some(42.0), false), ("0°C now".into(), String::new(), String::new()));
    assert_eq!(said(104.0, Some(1.0), None, true), ("104°F now".into(), String::new(), String::new()));
}

#[test]
fn days_the_forecast_does_not_reach_are_left_out() {
    let forecast: Forecast = serde_json::from_str(
        r#"{"current":{"temperature_2m":30.0},
                "daily":{"time":["2026-02-28","2026-03-01","2026-03-02","soon","2026-03-04","2026-03-04"],
                    "weather_code":[null,95,0],
                    "temperature_2m_max":[31.2,null,28.5,27.0,26.0,25.0]}}"#,
    )
    .unwrap();
    let items = tiles(&forecast, &berlin(), false, &Moment::fresh(&forecast, 0));
    assert_eq!(lines(&items)[1..], [("now", "30°C now", ""), ("day:0", "31° today", ""), ("day:2", "29° Monday", "Sunny"), ("day:4", "26° Wednesday", "")]);
    // Without a day there is no week to show, and an error body is not a forecast.
    let bare: Forecast = serde_json::from_str(r#"{"current":{"temperature_2m":30.0}}"#).unwrap();
    assert!(!tiles(&bare, &berlin(), false, &Moment::fresh(&bare, 0)).iter().any(|i| i.id.starts_with("day:")));
    assert!(serde_json::from_str::<Forecast>(r#"{"error":true,"reason":"Latitude must be in range of -90 to 90°. Given: 999.0."}"#).is_err());
}

#[test]
fn a_day_without_daylight_is_clear_not_sunny() {
    let forecast: Forecast = serde_json::from_str(
        r#"{"current":{"temperature_2m":-21.0,"is_day":0,"weather_code":0},
                "daily":{"time":["2026-12-20","2026-12-21","2026-12-22"],"weather_code":[0,1,2],
                    "temperature_2m_max":[-20.6,-22.0,-19.0],"daylight_duration":[0.0,0,null]}}"#,
    )
    .unwrap();
    let items = tiles(&forecast, &berlin(), false, &Moment::fresh(&forecast, 0));
    assert_eq!(lines(&items)[2..], [("day:0", "\u{2212}21° today", "Clear"), ("day:1", "\u{2212}22° tomorrow", "Mostly clear"), ("day:2", "\u{2212}19° Tuesday", "Partly cloudy")]);
    assert_eq!(items[2..].iter().map(symbol).collect::<Vec<_>>(), ["clearsky_night", "fair_night", "partlycloudy_day"]);
}

#[test]
fn dates_fall_on_their_days() {
    let named = |date: &str| day_number(date).map(|day| day_title("6°", 2, day));
    assert_eq!(day_number("1970-01-01"), Some(0));
    assert_eq!(named("1970-01-01"), Some("6° Thursday".to_string()));
    assert_eq!(named("2026-11-11"), Some("6° Wednesday".to_string()));
    assert_eq!(named("2024-02-29"), Some("6° Thursday".to_string()));
    assert_eq!(named("2027-01-01"), Some("6° Friday".to_string()));
    for bad in ["", "2026", "2026-11", "2026-13-01", "2026-11-00", "2026-11-12T00:00", "tomorrow"] {
        assert_eq!(day_number(bad), None, "{bad}");
    }
    assert_eq!((day_title("5°", 0, 0), day_title("5°", 1, 0)), ("5° today".to_string(), "5° tomorrow".to_string()));
}

#[test]
fn coordinates_are_told_from_names_and_postcodes() {
    for (typed, read) in [
        ("45.76, 4.84", (45.76, 4.84)),
        ("45.76,4.84", (45.76, 4.84)),
        ("-37.81 144.96", (-37.81, 144.96)),
        ("64.15;-21.94", (64.15, -21.94)),
        ("45,76; 4,84", (45.76, 4.84)),
        ("45,76 4,84", (45.76, 4.84)),
        ("45, 4", (45.0, 4.0)),
        ("52 13.4", (52.0, 13.4)),
        ("39.90，116.40", (39.9, 116.4)),
    ] {
        assert_eq!(coordinates(typed), Some(read), "{typed}");
    }
    for name in ["Lyon", "90210", "040 01", "10 115", "Portland, Oregon", "100 Mile House", "91.0, 4.0", "45.0, 181.0", "45.76, 4.84, 3", "nan, 4", "Paris, 75", "4,", ""] {
        assert_eq!(coordinates(name), None, "{name}");
    }
}

#[test]
fn a_place_found_is_named_by_town_and_region() {
    let found: Geocoding = serde_json::from_str(
        r#"{"results":[{"id":5746545,"name":"Portland","latitude":45.52345,"longitude":-122.67621,"feature_code":"PPLA2","country_code":"US","population":652503,"country":"United States","admin1":"Oregon","admin2":"Multnomah"}],"generationtime_ms":0.6}"#,
    )
    .unwrap();
    assert_eq!(size(&found.results), 652_503.0);
    let place = found.results.into_iter().next().unwrap().into_place("Portland, Oregon");
    assert_eq!((place.town.as_deref(), place.region.as_deref(), place.name().as_str()), (Some("Portland"), Some("Oregon, United States"), "Portland, Oregon, United States"));
    assert_eq!(serde_json::from_slice::<Place>(&serde_json::to_vec(&place).unwrap()).unwrap(), place);
    assert_eq!(lines(&[place_tile(&place)]), [("place", "Portland", "Oregon, United States")]);

    let found = |name: &str, admin1: Option<&str>, country: Option<&str>, population: Option<f64>, code: Option<&str>| Found {
        country_code: None,
        id: None,
        name: name.into(),
        latitude: 1.0,
        longitude: 2.0,
        admin1: admin1.map(Into::into),
        country: country.map(Into::into),
        population,
        feature_code: code.map(Into::into),
    };
    let city_state = found("Singapore", Some("Singapore"), Some("Singapore"), Some(3_547_809.0), Some("PPLC")).into_place("singapore");
    assert_eq!((city_state.region.as_deref(), city_state.name().as_str()), (None, "Singapore"));
    assert_eq!(found("São Paulo", Some("São Paulo"), Some("Brazil"), None, None).into_place("x").region.as_deref(), Some("Brazil"));
    // Coordinates typed in have no town, so the tile shows them to the kilometre.
    let typed = Place { asked: "-37.813611, 144.963056".into(), town: None, region: None, latitude: -37.813_611, longitude: 144.963_056 };
    assert_eq!(lines(&[place_tile(&typed)]), [("place", "-37.81, 144.96", "")]);
    // A name of the person's own stands for the coordinates, or for the town over its region.
    assert_eq!(lines(&[place_tile(&typed.called(Some("Home".into())))]), [("place", "Home", "")]);
    assert_eq!(lines(&[place_tile(&berlin().called(Some("Home".into())))]), [("place", "Home", "State of Berlin, Germany")]);
    assert_eq!(typed.called(None), typed);
}

#[test]
fn a_name_that_is_nothing_much_in_english_is_asked_for_in_other_languages() {
    let found = |population: Option<f64>, code: &str| vec![Found { id: None, name: "Wien".into(), latitude: 0.0, longitude: 0.0, admin1: None, country: None, country_code: None, population, feature_code: Some(code.into()) }];
    // Vienna under its own name outweighs a hamlet in Missouri, and a country is no town.
    assert!(size(&found(None, "PPL")) < KNOWN_TOWN && size(&found(Some(421.0), "PPL")) < KNOWN_TOWN);
    assert!(size(&found(Some(1_691_468.0), "PPLC")) >= CITY);
    assert_eq!(size(&found(Some(19_020_271.0), "PCLI")), 0.0);
    assert!(size(&[]) < size(&found(None, "PPL")));
    assert_eq!(languages_for("Wien"), LATIN);
    assert_eq!(languages_for("København"), LATIN);
    assert_eq!(languages_for("Hà Nội"), LATIN);
    assert_eq!(languages_for("Москва"), ["ru", "uk", "bg"]);
    assert_eq!(languages_for("Αθήνα"), ["el"]);
    assert_eq!(languages_for("תל אביב"), ["he"]);
    assert_eq!(languages_for("القاهرة"), ["ar"]);
    assert_eq!(languages_for("กรุงเทพ"), ["th"]);
    assert_eq!(languages_for("東京"), ["zh", "ja"]);
    assert!(languages_for("서울").is_empty());
    // Found as Wien in German, the place is asked for again by its id and named in English.
    let vienna: Found = serde_json::from_str(
        r#"{"id":2761369,"name":"Vienna","latitude":48.20849,"longitude":16.37208,"feature_code":"PPLC","country_code":"AT","population":1691468,"postcodes":["1010"],"country":"Austria","admin1":"State of Vienna","admin2":"Vienna"}"#,
    )
    .unwrap();
    assert_eq!((vienna.id, vienna.into_place("Wien").name().as_str()), (Some(2_761_369), "Vienna, State of Vienna, Austria"));
    // A name nobody knows comes back with no list at all.
    assert!(serde_json::from_str::<Geocoding>(r#"{"generationtime_ms":0.11}"#).unwrap().results.is_empty());
    assert_eq!(unknown_place("Portland Maine"), "Open-Meteo couldn't find \"Portland Maine\". Check the spelling, try the name in English, or put a comma before the region, as in Portland, Maine.");
}

#[test]
fn a_failure_that_may_pass_is_told_from_one_that_will_not() {
    assert_eq!(failed_with(503), Failure::Passing("Open-Meteo answered with error 503. Try again later.".into()));
    assert!(matches!(failed_with(429), Failure::Passing(_)));
    assert!(matches!(failed_with(400), Failure::Lasting(_)));
    assert_eq!(String::from(failed_with(404)), "Open-Meteo answered with error 404. Try again later.");
    // Off the TV there is no network, which is a failure that may pass.
    assert!(matches!(get_json::<Forecast>(FORECAST), Err(Failure::Passing(_))));
}

#[test]
fn the_request_names_the_place_to_the_kilometre_and_the_unit() {
    let place = Place { asked: "home".into(), town: None, region: None, latitude: -37.813_611, longitude: 144.963_056 };
    let url = forecast_url(&place, false);
    assert!(url.starts_with("https://api.open-meteo.com/v1/forecast?latitude=-37.81&longitude=144.96&current="), "{url}");
    assert!(url.ends_with("&timezone=auto&forecast_days=7"), "{url}");
    assert!(forecast_url(&place, true).ends_with("&forecast_days=7&temperature_unit=fahrenheit"));
    assert_eq!(sdk::url_encode("São Paulo, SP"), "S%C3%A3o%20Paulo%2C%20SP");
}

/// Has Open-Meteo find nothing for `name` in any language it is asked in.
fn nowhere(tv: &sdk::testing::Host, name: &str) {
    for language in std::iter::once(&"en").chain(&LATIN) {
        tv.answer(&format!("{GEOCODING}?name={}&count=1&language={language}&format=json", sdk::url_encode(name)), r#"{"generationtime_ms":0.1}"#);
    }
}

fn refresh() -> Result<Vec<Item>, String> {
    <Weather as sdk::Plugin>::refresh(&RefreshContext::default())
}

#[test]
fn a_full_width_comma_sets_the_region_apart_too() {
    let tv = sdk::testing::Host::of::<Weather>();
    let _ = search("朝阳，北京", "zh");
    assert!(tv.requests()[0].url.contains(&format!("name={}&", sdk::url_encode("朝阳, 北京"))), "{}", tv.requests()[0].url);
}

/// Answers a lookup of `name` in `language` with what Open-Meteo has: a place's id, name, region,
/// country, that country's code, its size where one is given and its kind.
fn listed(tv: &sdk::testing::Host, name: &str, language: &str, most: u32, places: &[(i64, &str, &str, &str, &str, u32, &str)]) {
    let place = |&(id, name, admin1, country, code, people, kind): &(i64, &str, &str, &str, &str, u32, &str)| {
        let mut place = serde_json::json!({"id": id, "name": name, "latitude": 22.5, "longitude": 120.5, "admin1": admin1, "country": country, "country_code": code, "feature_code": kind});
        if people > 0 {
            place["population"] = people.into();
        }
        place
    };
    let places: Vec<_> = places.iter().map(place).collect();
    tv.answer(&format!("{GEOCODING}?name={}&count={most}&language={language}&format=json", sdk::url_encode(name)), &serde_json::json!({ "results": places }).to_string());
    for one in places {
        tv.answer(&format!("{PLACE_BY_ID}?id={}&language={language}&format=json", one["id"]), &one.to_string());
    }
}

/// Looks `place` up in `tag`, and says what the row would call it and the requests that took.
fn looked_up(tv: &sdk::testing::Host, tag: &str, place: &str) -> (Option<String>, Vec<String>) {
    const SHIPPED: sdk::words::Catalogs = &[("de", ""), ("zh-CN", ""), ("zh-TW", "")];
    let before = tv.requests().len();
    let found = sdk::words::in_language(tag, &[SHIPPED], || locate(place).ok().map(|found| found.name()));
    let shown = |url: &str| url.split_once("v1/").unwrap().1.replace(&sdk::url_encode(place), place).replace("&format=json", "");
    (found, tv.requests()[before..].iter().map(|request| shown(&request.url)).collect())
}

#[test]
fn a_place_in_taiwan_or_hong_kong_is_found_in_traditional_characters() {
    let tv = sdk::testing::Host::of::<Weather>();
    let nothing = |name: &str, languages: &[&str]| languages.iter().for_each(|language| listed(&tv, name, language, 10, &[]));
    let find = |place: &str| {
        let (found, asked) = looked_up(&tv, "zh-TW", place);
        (found.unwrap_or_default(), asked.len())
    };
    // A village on the mainland gives way to the city, whose English names are left out.
    nothing("高雄", &["zh-TW"]);
    listed(&tv, "高雄", "zh", 10, &[(1, "高雄", "四川", "中国", "CN", 0, "PPL")]);
    listed(&tv, "高雄", "ja", 10, &[(2, "高雄", "福岡県", "日本", "JP", 0, "PPL")]);
    nothing("高雄市", &["zh-TW"]);
    listed(&tv, "高雄市", "zh", 10, &[(3, "高雄市", "高雄市", "台湾", "TW", 2_737_660, "PPLA")]);
    listed(&tv, "Kaohsiung", "zh-TW", 10, &[(3, "Kaohsiung", "Kaohsiung", "台灣", "TW", 2_737_660, "PPLA")]);
    assert_eq!(find("高雄"), ("高雄市，台灣".to_string(), 6));
    // A city whose size is not known is still the one.
    nothing("屏東", &["zh-TW", "zh", "ja"]);
    nothing("屏東市", &["zh-TW", "ja"]);
    listed(&tv, "屏東市", "zh", 10, &[(4, "屏東市", "臺灣省", "台湾", "TW", 0, "PPLA2")]);
    listed(&tv, "Pingtung", "zh-TW", 10, &[(4, "Pingtung City", "台灣", "台灣", "TW", 0, "PPLA2")]);
    assert_eq!(find("屏東"), ("屏東市，台灣".to_string(), 7));
    // Of several under one name, the one at home comes before a small one abroad.
    nothing("東港", &["zh-TW"]);
    listed(&tv, "東港", "zh", 10, &[(5, "東港", "缅因州", "美国", "US", 1_266, "PPL"), (6, "東港", "臺灣省", "台湾", "TW", 47_746, "PPL")]);
    listed(&tv, "Donggang", "zh-TW", 10, &[(6, "Donggang", "台灣", "台灣", "TW", 47_746, "PPL")]);
    assert_eq!(find("東港"), ("東港，台灣".to_string(), 3));
    // A village whose size is not known gives way to a city of its name, in Taiwan and abroad.
    nothing("新竹", &["zh-TW", "ja"]);
    listed(&tv, "新竹", "zh", 10, &[(10, "新竹", "臺灣省", "台湾", "TW", 0, "PPL")]);
    nothing("新竹市", &["zh-TW"]);
    listed(&tv, "新竹市", "zh", 10, &[(11, "新竹市", "臺灣省", "台湾", "TW", 453_536, "PPLA2")]);
    listed(&tv, "Hsinchu", "zh-TW", 10, &[(11, "Hsinchu", "台灣", "台灣", "TW", 453_536, "PPLA2")]);
    assert_eq!(find("新竹"), ("新竹市，台灣".to_string(), 6));
    nothing("福岡", &["zh-TW"]);
    listed(&tv, "福岡", "zh", 10, &[(12, "福岡", "臺灣省", "台湾", "TW", 0, "PPL")]);
    listed(&tv, "福岡", "ja", 10, &[(13, "福岡", "岐阜県", "日本", "JP", 0, "PPL")]);
    nothing("福岡市", &["zh-TW"]);
    listed(&tv, "福岡市", "zh", 10, &[(14, "福岡市", "福冈县", "日本", "JP", 1_392_289, "PPLA")]);
    listed(&tv, "Fukuoka", "zh-TW", 10, &[(14, "Fukuoka", "Fukuoka", "Japan", "JP", 1_392_289, "PPLA")]);
    assert_eq!(find("福岡"), ("福岡市，福冈县，日本".to_string(), 6));
    // With no such city the village stands, and before a mountain or a district of Tokyo.
    nothing("板橋", &["zh-TW"]);
    listed(&tv, "板橋", "zh", 10, &[(15, "板橋", "", "台湾", "TW", 9_000, "PK"), (16, "板橋", "", "台湾", "TW", 0, "PPL")]);
    listed(&tv, "板橋", "ja", 10, &[(17, "板橋", "東京都", "日本", "JP", 584_483, "PPLX")]);
    nothing("板橋市", &["zh-TW", "zh", "ja"]);
    listed(&tv, "Banqiao", "zh-TW", 10, &[(16, "Banqiao", "", "台灣", "TW", 0, "PPL")]);
    assert_eq!(find("板橋"), ("板橋，台灣".to_string(), 7));
    // One with only an English name goes by what was typed.
    listed(&tv, "奈良", "zh-TW", 10, &[(18, "Nara-shi", "Nara", "日本", "JP", 367_353, "PPLA")]);
    assert_eq!(find("奈良"), ("奈良，日本".to_string(), 1));
    // A county goes by its city.
    nothing("花蓮縣", &["zh-TW", "zh", "ja"]);
    nothing("花蓮市", &["zh-TW"]);
    listed(&tv, "花蓮市", "zh", 10, &[(7, "花蓮市", "臺灣省", "台湾", "TW", 99_458, "PPLA2")]);
    assert_eq!(find("花蓮縣"), ("花蓮市，臺灣省，台湾".to_string(), 6));
    // Hong Kong is a region of its own, and has no other around it.
    nothing("香港", &["zh-TW"]);
    listed(&tv, "香港", "zh", 10, &[(8, "香港", "", "", "HK", 7_498_900, "PCLS")]);
    assert_eq!(find("香港"), ("香港".to_string(), 3));
    // A city abroad is one request, and says where it is even where that has no Chinese name.
    listed(&tv, "東京", "zh-TW", 10, &[(9, "東京", "Tokyo Prefecture", "Japan", "JP", 9_733_276, "PPLC")]);
    assert_eq!(find("東京"), ("東京，Tokyo Prefecture，Japan".to_string(), 1));
}

#[test]
fn a_name_in_traditional_characters_is_asked_for_a_few_times_and_no_more() {
    let tv = sdk::testing::Host::of::<Weather>();
    for (place, names) in [("雲林縣", vec!["雲林縣", "雲林市", "雲林"]), ("雲林", vec!["雲林", "雲林市"]), ("斗南鎮", vec!["斗南鎮"]), ("雲林市", vec!["雲林市"]), ("淡水區", vec!["淡水區"]), ("朝陽, 北京", vec!["朝陽, 北京"])] {
        assert_eq!(also_called(place), names);
        for name in &names {
            for language in ["zh-TW", "zh", "ja"] {
                listed(&tv, name, language, 10, &[]);
            }
        }
        let (found, asked) = looked_up(&tv, "zh-TW", place);
        assert_eq!((found, asked.len()), (None, 3 * names.len()), "{place}");
        assert!(asked.len() <= 9);
    }
}

#[test]
fn other_languages_ask_what_they_asked_before() {
    let tv = sdk::testing::Host::of::<Weather>();
    for name in ["香港", "高雄"] {
        listed(&tv, name, "en", 1, &[]);
        listed(&tv, name, "ja", 1, &[]);
    }
    listed(&tv, "香港", "zh", 1, &[(8, "香港", "", "", "HK", 7_498_900, "PCLS")]);
    listed(&tv, "高雄", "zh", 1, &[(1, "高雄", "四川", "中国", "CN", 0, "PPL")]);
    listed(&tv, "Hong Kong", "en", 1, &[(8, "Hong Kong", "", "", "HK", 7_498_900, "PCLS")]);
    let all = |place: &str| ["en", "zh", "ja"].map(|language| format!("search?name={place}&count=1&language={language}")).to_vec();
    assert_eq!(looked_up(&tv, "en", "高雄").1[..3], all("高雄"));
    // English counts Hong Kong as no town, and Chinese stops once it is found.
    assert_eq!(looked_up(&tv, "en", "香港"), (Some("Hong Kong".into()), [all("香港"), vec!["get?id=8&language=en".into()]].concat()));
    assert_eq!(looked_up(&tv, "zh-CN", "高雄"), (Some("高雄，四川，中国".into()), all("高雄")));
    assert_eq!(looked_up(&tv, "zh-CN", "香港"), (Some("香港".into()), all("香港")[..2].to_vec()));
}

#[test]
fn a_miss_in_another_language_does_not_stand_in_the_way_in_chinese() {
    let tv = sdk::testing::Host::of::<Weather>();
    for language in ["en", "zh", "ja"] {
        listed(&tv, "屏東", language, 1, &[]);
        listed(&tv, "屏東", language, 10, &[]);
    }
    listed(&tv, "屏東", "zh-TW", 10, &[]);
    listed(&tv, "屏東市", "zh-TW", 10, &[(4, "屏東市", "", "台灣", "TW", 0, "PPLA2")]);
    listed(&tv, "屏東市", "zh", 10, &[]);
    listed(&tv, "屏東市", "ja", 10, &[]);
    assert_eq!(looked_up(&tv, "en", "屏東").0, None);
    assert_eq!(looked_up(&tv, "de", "屏東"), (None, Vec::new()), "the languages that ask alike share a miss");
    assert_eq!(looked_up(&tv, "zh-TW", "屏東").0.as_deref(), Some("屏東市，台灣"));
}

#[test]
fn a_town_not_found_is_not_looked_up_again_for_a_day() {
    let tv = sdk::testing::Host::of::<Weather>();
    tv.at(THAT_EVENING_MS).set("place", "Xyzzyville");
    nowhere(&tv, "Xyzzyville");
    let not_found = unknown_place("Xyzzyville");
    assert_eq!(refresh().unwrap_err(), not_found);
    assert_eq!(tv.requests().len(), 1 + LATIN.len());
    // Every refresh within the day says the same and asks nothing.
    for later_ms in [5 * 60_000, 30 * 60_000, DAY_MS - 1] {
        tv.at(THAT_EVENING_MS + later_ms);
        assert_eq!(refresh().unwrap_err(), not_found);
        assert_eq!(tv.requests().len(), 1 + LATIN.len());
    }
    // So does a refresh in another language, since the search does not depend on it.
    let in_german = sdk::words::in_language("de", &[<Weather as sdk::Plugin>::locales()], || (refresh(), unknown_place("Xyzzyville")));
    assert!(in_german.1.contains("nicht gefunden"));
    assert_eq!(in_german.0.unwrap_err(), in_german.1);
    assert_eq!(tv.requests().len(), 1 + LATIN.len());
    // Once the day has passed it is looked up again.
    tv.at(THAT_EVENING_MS + DAY_MS);
    assert_eq!(refresh().unwrap_err(), not_found);
    assert_eq!(tv.requests().len(), 2 * (1 + LATIN.len()));
    // A clock set back does not keep the miss for longer.
    tv.at(THAT_EVENING_MS);
    assert_eq!(refresh().unwrap_err(), not_found);
    assert_eq!(tv.requests().len(), 3 * (1 + LATIN.len()));
}

#[test]
fn a_town_typed_again_is_looked_up_at_once() {
    let tv = sdk::testing::Host::of::<Weather>();
    tv.at(THAT_EVENING_MS).set("place", "Xyzzyville");
    nowhere(&tv, "Xyzzyville");
    nowhere(&tv, "Xyzzyburg");
    assert!(refresh().is_err());
    let asked = tv.requests().len();
    tv.set("place", "Xyzzyburg");
    assert_eq!(refresh().unwrap_err(), unknown_place("Xyzzyburg"));
    assert_eq!(tv.requests().len(), 2 * asked);
    assert!(tv.requests()[asked..].iter().all(|request| request.url.contains("name=Xyzzyburg&")));
    // The town found once typed right is shown, and the miss before it is not in the way.
    let found = r#"{"results":[{"id":2950159,"name":"Berlin","latitude":52.52437,"longitude":13.41053,"feature_code":"PPLC","population":3426354,"country":"Germany","admin1":"State of Berlin"}]}"#;
    tv.set("place", "Berlin").answer(&format!("{GEOCODING}?name=Berlin&count=1&language=en&format=json"), found).answer(&forecast_url(&berlin(), false), BERLIN);
    assert_eq!(lines(&refresh().unwrap())[0], ("place", "Berlin", "State of Berlin, Germany"));
}

#[test]
fn a_lookup_that_failed_on_the_way_is_tried_again_at_the_next_refresh() {
    let tv = sdk::testing::Host::of::<Weather>();
    let english = format!("{GEOCODING}?name=Xyzzyville&count=1&language=en&format=json");
    let german = format!("{GEOCODING}?name=Xyzzyville&count=1&language=de&format=json");
    tv.at(THAT_EVENING_MS).set("place", "Xyzzyville");
    tv.fail("GET", &english, "no network").answer_with("GET", &english, sdk::HttpResponse { status: 503, ..Default::default() });
    tv.answer(&english, r#"{"generationtime_ms":0.1}"#).fail("GET", &german, "no network");
    assert_ne!(refresh().unwrap_err(), unknown_place("Xyzzyville"));
    assert_eq!(refresh().unwrap_err(), "Open-Meteo answered with error 503. Try again later.");
    assert_eq!(tv.requests().len(), 2);
    // A service that is down part way through the languages is no answer either.
    assert_ne!(refresh().unwrap_err(), unknown_place("Xyzzyville"));
    assert_eq!(tv.requests().len(), 4);
    tv.at(THAT_EVENING_MS + 5 * 60_000);
    assert!(refresh().is_err());
    assert_eq!(tv.requests()[4].url, english);
}

#[test]
fn how_it_is_now_stands_beside_the_clock_when_asked_and_while_it_is_still_now() {
    let tv = sdk::testing::Host::of::<Weather>();
    let found = r#"{"results":[{"id":2950159,"name":"Berlin","latitude":52.52437,"longitude":13.41053,"feature_code":"PPLC","population":3426354,"country":"Germany","admin1":"State of Berlin"}]}"#;
    let english = format!("{GEOCODING}?name=Berlin&count=1&language=en&format=json");
    let (celsius, fahrenheit) = (forecast_url(&berlin(), false), forecast_url(&berlin(), true));
    tv.at(THAT_EVENING_MS).set("place", "Berlin");
    tv.answer(&english, found).answer(&celsius, BERLIN).answer(&celsius, BERLIN).fail("GET", &celsius, "no network").answer(&fahrenheit, BERLIN);
    let at = |ms: i64| <Weather as sdk::Plugin>::refresh(&RefreshContext { now_ms: ms, ..Default::default() }).unwrap();
    let readings = |items: &[Item]| items.iter().filter_map(|item| item.beside_clock.clone().map(|text| (item.id.clone(), text))).collect::<Vec<_>>();
    // Nothing until it is asked for.
    assert!(readings(&at(THAT_EVENING_MS)).is_empty());
    tv.set("beside_clock", "true");
    let shown = at(THAT_EVENING_MS);
    assert_eq!(readings(&shown), [("now".to_string(), "3°C".to_string())]);
    assert_eq!(symbol(shown.iter().find(|item| item.id == "now").unwrap()), "cloudy");
    // With the network away the kept reading stands for half an hour and is then taken down.
    assert_eq!(readings(&at(THAT_EVENING_MS + 30 * 60_000)), [("now".to_string(), "3°C".to_string())]);
    let old = at(THAT_EVENING_MS + 2 * 3_600_000);
    assert!(readings(&old).is_empty() && old.iter().any(|item| item.id == "day:0"));
    // It is in the scale the tiles are in.
    tv.set("fahrenheit", "true");
    assert_eq!(readings(&at(THAT_EVENING_MS + 2 * 3_600_000)), [("now".to_string(), "3°F".to_string())]);
    let manifest = <Weather as sdk::Plugin>::manifest();
    let switch = manifest.settings.iter().find(|s| s.key == "beside_clock").unwrap();
    assert_eq!((switch.kind, switch.default.as_deref()), (SettingKind::Toggle, Some("false")));
}

#[test]
fn the_kept_forecast_shows_when_the_town_cannot_be_looked_up() {
    let tv = sdk::testing::Host::of::<Weather>();
    let found = r#"{"results":[{"id":2950159,"name":"Berlin","latitude":52.52437,"longitude":13.41053,"feature_code":"PPLC","population":3426354,"country":"Germany","admin1":"State of Berlin"}]}"#;
    let english = format!("{GEOCODING}?name=Berlin&count=1&language=en&format=json");
    tv.at(THAT_EVENING_MS).set("place", "Berlin");
    tv.answer(&english, found).fail("GET", &english, "no network");
    tv.answer(&forecast_url(&berlin(), false), BERLIN).fail("GET", &forecast_url(&berlin(), false), "no network");
    let at = |ms: i64| <Weather as sdk::Plugin>::refresh(&RefreshContext { now_ms: ms, ..Default::default() });
    assert!(at(THAT_EVENING_MS).is_ok());
    // In German the town was never looked up, and with the network away it cannot be.
    let shown = sdk::words::in_language("de", &[<Weather as sdk::Plugin>::locales()], || at(THAT_EVENING_MS + 3_600_000)).unwrap();
    assert_eq!(shown[0].title, "Berlin");
    assert!(shown.iter().any(|item| item.id == "day:0"));
    // A kept forecast for another town is not shown.
    tv.set("place", "Paris").fail("GET", &format!("{GEOCODING}?name=Paris&count=1&language=en&format=json"), "no network");
    assert!(at(THAT_EVENING_MS + 3_600_000).is_err());
}

#[test]
fn coordinates_go_under_the_name_given_them() {
    let tv = sdk::testing::Host::of::<Weather>();
    let typed = Place { asked: "52.33, 7.21".into(), town: None, region: None, latitude: 52.33, longitude: 7.21 };
    let url = forecast_url(&typed, false);
    tv.at(THAT_EVENING_MS).set("place", "52.33, 7.21").answer(&url, BERLIN).answer(&url, BERLIN).answer(&url, BERLIN).fail("GET", &url, "no network");
    let at = |ms: i64| <Weather as sdk::Plugin>::refresh(&RefreshContext { now_ms: ms, ..Default::default() });
    assert_eq!(lines(&at(THAT_EVENING_MS).unwrap())[0], ("place", "52.33, 7.21", ""));
    tv.set("shown_as", " Schüttorf ");
    assert_eq!(lines(&at(THAT_EVENING_MS).unwrap())[0], ("place", "Schüttorf", ""));
    // A name of nothing but spaces is no name.
    tv.set("shown_as", "  ");
    assert_eq!(lines(&at(THAT_EVENING_MS).unwrap())[0], ("place", "52.33, 7.21", ""));
    // The kept forecast takes the name as it is now, and only the forecast is asked for.
    tv.set("shown_as", "Home");
    assert_eq!(lines(&at(THAT_EVENING_MS + 3_600_000).unwrap())[0], ("place", "Home", ""));
    assert!(tv.requests().iter().all(|request| request.url == url));
}

#[test]
fn a_name_given_to_a_town_is_for_the_row_alone() {
    let tv = sdk::testing::Host::of::<Weather>();
    let found = r#"{"results":[{"id":2950159,"name":"Berlin","latitude":52.52437,"longitude":13.41053,"feature_code":"PPLC","population":3426354,"country":"Germany","admin1":"State of Berlin"}]}"#;
    let english = format!("{GEOCODING}?name=Berlin&count=1&language=en&format=json");
    tv.at(THAT_EVENING_MS).set("place", "Berlin").set("shown_as", "Home");
    tv.answer(&english, found).fail("GET", &english, "no network");
    tv.answer(&forecast_url(&berlin(), false), BERLIN).fail("GET", &forecast_url(&berlin(), false), "no network");
    let at = |ms: i64| <Weather as sdk::Plugin>::refresh(&RefreshContext { now_ms: ms, ..Default::default() });
    assert_eq!(lines(&at(THAT_EVENING_MS).unwrap())[0], ("place", "Home", "State of Berlin, Germany"));
    // The log and the forecast kept still name the town.
    assert!(tv.logs().iter().any(|line| line.ends_with("in Berlin, State of Berlin, Germany")), "{:?}", tv.logs());
    let kept: Kept = serde_json::from_slice(&tv.kept(FORECAST_KEY).unwrap()).unwrap();
    assert_eq!(kept.place, Some(berlin()));
    // The kept forecast goes under the name too, with the town looked up before or not.
    assert_eq!(lines(&at(THAT_EVENING_MS + 3_600_000).unwrap())[0], ("place", "Home", "State of Berlin, Germany"));
    let in_german = sdk::words::in_language("de", &[<Weather as sdk::Plugin>::locales()], || at(THAT_EVENING_MS + 3_600_000)).unwrap();
    assert_eq!(lines(&in_german)[0], ("place", "Home", "State of Berlin, Germany"));
    // With the name taken away the town is back.
    tv.set("shown_as", "");
    assert_eq!(lines(&at(THAT_EVENING_MS + 3_600_000).unwrap())[0], ("place", "Berlin", "State of Berlin, Germany"));
}

#[test]
fn the_log_says_where_and_how_it_is() {
    let forecast = forecast();
    assert_eq!(summary(&berlin(), &forecast.current, false), "3°C and cloudy in Berlin, State of Berlin, Germany");
    let typed = Place { asked: "52.52, 13.41".into(), town: None, region: None, latitude: 52.52, longitude: 13.41 };
    assert_eq!(summary(&typed, &Current { temperature_2m: 38.0, is_day: None, weather_code: None }, true), "38°F in 52.52, 13.41");
}
