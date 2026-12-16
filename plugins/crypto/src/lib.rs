//! Crypto prices: what each coin costs now and how far it moved in a day, as a row of small
//! tiles to read. The prices and the coins' pictures come from CoinGecko, which asks for no key
//! or account. The row's title credits it, as its terms ask.
use lounge_plugin_sdk::{self as sdk, host, t, tc, HttpRequest, Item, Kind, Manifest, RefreshContext, RowSpec, RowStyle, SettingKind, SettingOption, SettingSpec};
use serde::{Deserialize, Serialize};

pub struct Crypto;

const SERVICE: &str = "CoinGecko";
const MARKETS: &str = "https://api.coingecko.com/api/v3/coins/markets";
const ROW: &str = "prices";
const FOUND_KEY: &str = "found";
const STABLE_KEY: &str = "stable";
/// How many coins the row holds when none are named.
const TOP: usize = 10;
/// How many of the largest are asked for, so that ten are left without the stablecoins.
const LISTED: usize = 30;
/// The most coins read from the setting.
const MOST: usize = 24;
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;

/// A currency a price can be shown in.
struct Currency {
    /// CoinGecko's name for it.
    code: &'static str,
    sign: &'static str,
    /// Whether the sign follows the number in every language, as a word or a code does.
    after: bool,
}

const fn sign(code: &'static str, sign: &'static str) -> Currency {
    Currency { code, sign, after: false }
}

const fn word(code: &'static str, sign: &'static str) -> Currency {
    Currency { code, sign, after: true }
}

const CURRENCIES: [Currency; 24] = [
    sign("usd", "$"),
    sign("eur", "€"),
    sign("gbp", "£"),
    sign("aud", "A$"),
    sign("cad", "C$"),
    sign("nzd", "NZ$"),
    word("chf", "CHF"),
    sign("jpy", "¥"),
    sign("brl", "R$"),
    sign("mxn", "MX$"),
    word("czk", "Kč"),
    word("huf", "Ft"),
    word("pln", "zł"),
    sign("try", "₺"),
    sign("idr", "Rp"),
    sign("php", "₱"),
    word("sek", "SEK"),
    word("nok", "NOK"),
    word("dkk", "DKK"),
    sign("inr", "₹"),
    sign("zar", "R"),
    sign("sgd", "S$"),
    sign("hkd", "HK$"),
    sign("krw", "₩"),
];

impl sdk::Plugin for Crypto {
    sdk::locales!();

    fn manifest() -> Manifest {
        Manifest {
            id: "tv.lounge.crypto".into(),
            name: t!("Crypto prices"),
            version: env!("CARGO_PKG_VERSION").into(),
            description: t!("What the coins you follow cost now and how each moved in 24 hours, powered by CoinGecko."),
            publisher_name: "Lounge".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["*.coingecko.com".into()],
            refresh_minutes: 5,
            rows: vec![RowSpec { id: ROW.into(), title: t!("Crypto prices from CoinGecko"), style: RowStyle::Compact }],
            settings: vec![
                SettingSpec {
                    key: "coins".into(),
                    label: t!("Coins"),
                    kind: SettingKind::Text,
                    required: false,
                    help: Some(t!("Tickers or names with commas between them, as in BTC, ETH, Dogecoin. Left empty, the ten largest are shown, leaving out stablecoins.")),
                    ..Default::default()
                },
                SettingSpec {
                    key: "currency".into(),
                    label: t!("Currency"),
                    kind: SettingKind::Choice,
                    options: CURRENCIES.iter().map(|currency| SettingOption::new(currency.code, currency.code.to_uppercase())).collect(),
                    default: Some(CURRENCIES[0].code.into()),
                    ..Default::default()
                },
            ],
            homepage: Some("https://www.coingecko.com".into()),
            ..Default::default()
        }
    }

    fn refresh(ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let currency = currency();
        let asked = asked(&host::setting("coins").unwrap_or_default());
        let coins = if asked.is_empty() { largest(currency.code, ctx.now_ms)? } else { named(&asked, currency.code, ctx.now_ms)? };
        let items = tiles(&coins, currency);
        if items.is_empty() {
            sdk::warn!("no coin came with a price in {}", currency.code);
            return Err(sdk::unreadable(SERVICE, MARKETS));
        }
        sdk::info!("{} prices in {}", items.len(), currency.code.to_uppercase());
        Ok(items)
    }
}

sdk::export_plugin!(Crypto);

/// The currency chosen. One the plugin does not know is read as the first.
fn currency() -> &'static Currency {
    let chosen = host::setting("currency").unwrap_or_default();
    CURRENCIES.iter().find(|currency| currency.code == chosen.trim()).unwrap_or(&CURRENCIES[0])
}

/// The coins the setting names, in its order, each once.
fn asked(setting: &str) -> Vec<String> {
    let mut coins: Vec<String> = Vec::new();
    for name in setting.split([',', ';', '\n']).map(str::trim).filter(|name| !name.is_empty()) {
        if coins.len() < MOST && !coins.iter().any(|kept| kept.eq_ignore_ascii_case(name)) {
            coins.push(name.to_string());
        }
    }
    coins
}

/// One coin as CoinGecko's market list gives it. A coin it has no trade for has no price.
#[derive(Deserialize, Clone, Debug)]
struct Coin {
    id: String,
    #[serde(default)]
    symbol: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    current_price: Option<f64>,
    #[serde(default)]
    market_cap: Option<f64>,
    #[serde(default)]
    price_change_percentage_24h: Option<f64>,
}

/// Which coins the names in the setting turned out to be, so they are looked up once.
#[derive(Serialize, Deserialize, Default)]
struct Found {
    /// The names this was found for.
    asked: Vec<String>,
    /// CoinGecko's ids for those it knew, in the order they were named.
    ids: Vec<String>,
    /// The names CoinGecko knew no coin by.
    missed: Vec<String>,
    at_ms: i64,
}

/// CoinGecko's ids for the stablecoins, and when they are next asked for.
#[derive(Serialize, Deserialize)]
struct Stable {
    ids: Vec<String>,
    until_ms: i64,
}

/// Why CoinGecko refused a request, in its own words.
#[derive(Deserialize)]
struct Refusal {
    status: Status,
}

#[derive(Deserialize)]
struct Status {
    error_message: String,
}

/// One page of the market list, filtered by `filter`.
fn markets(currency: &str, filter: &str) -> Result<Vec<Coin>, String> {
    let url = format!("{MARKETS}?vs_currency={currency}&{filter}");
    let response = sdk::fetch_online(SERVICE, &HttpRequest::get(&url).header("Accept", "application/json"))?;
    if !response.ok() {
        if let Ok(refusal) = serde_json::from_str::<Refusal>(&response.body) {
            sdk::warn!("{}", refusal.status.error_message);
        }
        return Err(sdk::online_error(SERVICE, response.status));
    }
    serde_json::from_str(&response.body).map_err(|e| {
        sdk::warn!("{e}");
        sdk::unreadable(SERVICE, &url)
    })
}

/// The largest coins as CoinGecko ranks them. Stablecoins are left out, since their price is
/// the currency's.
fn largest(currency: &str, now_ms: i64) -> Result<Vec<Coin>, String> {
    let stable = stablecoins(now_ms);
    let mut coins = markets(currency, &format!("order=market_cap_desc&per_page={LISTED}&page=1"))?;
    coins.retain(|coin| !stable.contains(&coin.id));
    coins.truncate(TOP);
    Ok(coins)
}

/// CoinGecko's ids for the stablecoins, asked for once a day. When the list does not come, the
/// one kept before stands for an hour, and with none the row keeps those coins.
fn stablecoins(now_ms: i64) -> Vec<String> {
    let kept = host::kv_get(STABLE_KEY).and_then(|v| serde_json::from_slice::<Stable>(&v).ok());
    if let Some(kept) = kept.as_ref().filter(|kept| (0..=DAY_MS).contains(&(kept.until_ms - now_ms))) {
        return kept.ids.clone();
    }
    let (ids, lasts_ms) = match markets(CURRENCIES[0].code, "category=stablecoins&order=market_cap_desc&per_page=50&page=1") {
        Ok(coins) => (coins.into_iter().map(|coin| coin.id).collect(), DAY_MS),
        Err(why) => {
            sdk::warn!("the list of stablecoins did not come: {why}");
            (kept.map(|kept| kept.ids).unwrap_or_default(), HOUR_MS)
        }
    };
    if let Ok(json) = serde_json::to_vec(&Stable { ids: ids.clone(), until_ms: now_ms + lasts_ms }) {
        host::kv_set(STABLE_KEY, &json);
    }
    ids
}

/// The coins the person named, in their order. The names are looked up as tickers and as names
/// the first time, and by the ids kept from then on.
fn named(asked: &[String], currency: &str, now_ms: i64) -> Result<Vec<Coin>, String> {
    let kept = host::kv_get(FOUND_KEY).and_then(|v| serde_json::from_slice::<Found>(&v).ok());
    // A name CoinGecko did not know is asked for again once a day has passed.
    let kept = kept.filter(|found| found.asked == asked && (found.missed.is_empty() || (0..DAY_MS).contains(&(now_ms - found.at_ms))));
    if let Some(found) = kept {
        if found.ids.is_empty() {
            return Err(none_known());
        }
        let coins = markets(currency, &format!("ids={}", joined(&found.ids)))?;
        if coins.len() < found.ids.len() {
            // A coin that no longer answers to its id is looked up by name again.
            host::kv_delete(FOUND_KEY);
        }
        if !coins.is_empty() {
            return Ok(in_order(coins, &found.ids));
        }
    }
    let (found, coins) = look_up(asked, currency, now_ms)?;
    if let Ok(json) = serde_json::to_vec(&found) {
        host::kv_set(FOUND_KEY, &json);
    }
    if found.ids.is_empty() { Err(none_known()) } else { Ok(in_order(coins, &found.ids)) }
}

fn none_known() -> String {
    t!("{service} knows none of the coins named in this plugin's settings. Use tickers with commas between them, as in BTC, ETH.", service = SERVICE)
}

/// The coins that go by `ids`, in that order. An answer comes largest first.
fn in_order(mut coins: Vec<Coin>, ids: &[String]) -> Vec<Coin> {
    let place = |coin: &Coin| ids.iter().position(|id| *id == coin.id);
    coins.retain(|coin| place(coin).is_some());
    coins.sort_by_key(place);
    coins
}

/// Finds each name among the tickers and the names CoinGecko knows. Where a ticker and a name
/// lead to different coins, the larger one is meant.
fn look_up(asked: &[String], currency: &str, now_ms: i64) -> Result<(Found, Vec<Coin>), String> {
    let tickers: Vec<&String> = asked.iter().filter(|name| !name.contains(char::is_whitespace)).collect();
    let by_ticker = if tickers.is_empty() { Vec::new() } else { markets(currency, &format!("symbols={}", joined(&tickers)))? };
    let by_name = markets(currency, &format!("names={}", joined(asked)))?;
    let worth = |coin: &Coin| coin.market_cap.unwrap_or(0.0);
    let mut found = Found { asked: asked.to_vec(), at_ms: now_ms, ..Default::default() };
    let mut coins: Vec<Coin> = Vec::new();
    for name in asked {
        let ticker = by_ticker.iter().filter(|coin| coin.symbol.eq_ignore_ascii_case(name));
        let called = by_name.iter().filter(|coin| coin.name.to_lowercase() == name.to_lowercase());
        match ticker.chain(called).max_by(|a, b| worth(a).total_cmp(&worth(b))) {
            Some(coin) if !found.ids.contains(&coin.id) => {
                found.ids.push(coin.id.clone());
                coins.push(coin.clone());
            }
            Some(_) => {}
            None => {
                sdk::warn!("CoinGecko knows no coin called \"{name}\"");
                found.missed.push(name.clone());
            }
        }
    }
    Ok((found, coins))
}

/// Values for one filter of a request, with commas between them.
fn joined<S: AsRef<str>>(values: &[S]) -> String {
    values.iter().map(|value| encode_query(&value.as_ref().to_lowercase())).collect::<Vec<_>>().join(",")
}

fn encode_query(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The row: a tile for each coin that has a price, in the order given. Each carries no action,
/// which makes it a tile to read.
fn tiles(coins: &[Coin], currency: &Currency) -> Vec<Item> {
    let priced: Vec<(&Coin, f64)> = coins.iter().filter_map(|coin| Some((coin, coin.current_price.filter(|cost| cost.is_finite() && *cost >= 0.0)?))).collect();
    let count = priced.len();
    priced
        .into_iter()
        .enumerate()
        .map(|(i, (coin, cost))| Item {
            id: format!("coin:{}", coin.id),
            title: if coin.name.trim().is_empty() { coin.symbol.to_uppercase() } else { coin.name.clone() },
            subtitle: Some(reading(cost, coin.price_change_percentage_24h, currency)),
            logo: coin.image.clone().filter(|address| address.starts_with("https://")),
            row: Some(ROW.into()),
            weight: (count - i) as i32,
            ..Default::default()
        })
        .collect()
}

/// A tile's second line: the price, then how far it moved in a day when CoinGecko says.
fn reading(cost: f64, moved: Option<f64>, currency: &Currency) -> String {
    let price = price(cost, currency);
    let Some(moved) = moved.filter(|moved| moved.is_finite()) else { return price };
    let tenths = (moved * 10.0).round() / 10.0;
    let direction = if tenths > 0.0 {
        "+"
    } else if tenths < 0.0 {
        "\u{2212}"
    } else {
        ""
    };
    // Translators: a coin's price and its change over a day, as in "$44,168, −3.6%". {direction} is a plus or minus sign, or nothing.
    t!("{price}, {direction}{change}%", price = price, direction = direction, change = sdk::words::decimal(tenths.abs(), 1))
}

/// A price with its currency's sign, as in "$44,168" or "44,168 Kč".
fn price(cost: f64, currency: &Currency) -> String {
    let amount = amount(cost);
    if currency.after {
        return format!("{amount}\u{a0}{}", currency.sign);
    }
    // Translators: how a price is written, as in $44,168. {sign} is the currency's sign and {amount} the number.
    tc!("price", "{sign}{amount}", sign = currency.sign, amount = amount)
}

/// A price's number. From a million up it is cut to three figures, so it fits the tile.
fn amount(cost: f64) -> String {
    if cost >= 999_500_000.0 {
        // Translators: a price in billions, kept short, as in $1.70B. {number} is the number.
        return tc!("billions", "{number}B", number = grouped(cost / 1e9, three_figures(cost / 1e9)));
    }
    if cost >= 999_999.5 {
        // Translators: a price in millions, kept short, as in $6.90M. {number} is the number.
        return tc!("millions", "{number}M", number = grouped(cost / 1e6, three_figures(cost / 1e6)));
    }
    grouped(cost, places(cost))
}

/// The decimals that leave a number of one or more with three figures.
fn three_figures(number: f64) -> usize {
    if number >= 99.95 {
        0
    } else if number >= 9.995 {
        1
    } else {
        2
    }
}

/// A number with `places` decimals, its thousands set off as the language does.
fn grouped(number: f64, places: usize) -> String {
    let written = sdk::words::decimal(number, places);
    let whole = written.find(|c: char| !c.is_ascii_digit()).unwrap_or(written.len());
    let (digits, rest) = written.split_at(whole);
    // Translators: one thousand as the language writes it, such as 1.000 or 1 000. Prices set off their thousands the same way.
    let mark: String = tc!("a number", "1,000").chars().filter(|c| !c.is_ascii_digit()).collect();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(&mark);
        }
        out.push(digit);
    }
    out + rest
}

/// How many decimals a price is written with: none from a thousand up, two from one up, and
/// below that enough for three figures after the zeros. A price that rounds up into the next
/// of these is written as that one is.
fn places(cost: f64) -> usize {
    let band = |cost: f64| {
        if cost >= 1000.0 {
            0
        } else if cost >= 1.0 || cost <= 0.0 {
            2
        } else {
            (((-cost.log10()).ceil() as usize).saturating_sub(1) + 3).min(20)
        }
    };
    let first = band(cost);
    let rounded = format!("{cost:.first$}").parse().unwrap_or(cost);
    band(rounded).min(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::testing::Host;
    use sdk::Plugin;

    const LARGEST: &str = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&order=market_cap_desc&per_page=30&page=1";
    const STABLE: &str = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&category=stablecoins&order=market_cap_desc&per_page=50&page=1";

    /// Lounge's own words for a few languages, which hold the decimal mark the TV writes.
    const LOUNGE: sdk::words::Catalogs = &[
        ("de", include_str!("../../sdk/locales/de.po")),
        ("fr", include_str!("../../sdk/locales/fr.po")),
        ("id", include_str!("../../sdk/locales/id.po")),
        ("tr", include_str!("../../sdk/locales/tr.po")),
    ];

    fn coin(id: &str, symbol: &str, name: &str, cost: &str, worth: u64, moved: &str) -> String {
        format!(
            r#"{{"id":"{id}","symbol":"{symbol}","name":"{name}","image":"https://coin-images.coingecko.com/coins/images/1/large/{id}.png?1","current_price":{cost},"market_cap":{worth},"price_change_percentage_24h":{moved}}}"#
        )
    }

    fn list(coins: &[String]) -> String {
        format!("[{}]", coins.join(","))
    }

    fn bitcoin() -> String {
        coin("bitcoin", "btc", "Bitcoin", "44168", 888_847_366_225, "-3.55328")
    }

    fn ethereum() -> String {
        coin("ethereum", "eth", "Ethereum", "1375.53", 168_039_211_612, "1.85216")
    }

    fn tether() -> String {
        coin("tether", "usdt", "Tether", "0.999048", 180_000_000_000, "-0.02002")
    }

    fn money(code: &str) -> &'static Currency {
        CURRENCIES.iter().find(|currency| currency.code == code).unwrap()
    }

    fn lines(items: &[Item]) -> Vec<(&str, &str, &str)> {
        items.iter().map(|i| (i.id.as_str(), i.title.as_str(), i.subtitle.as_deref().unwrap_or(""))).collect()
    }

    fn at(now_ms: i64) -> Result<Vec<Item>, String> {
        Crypto::refresh(&RefreshContext { now_ms, ..Default::default() })
    }

    fn asked_for(tv: &Host) -> Vec<String> {
        tv.requests().into_iter().map(|r| r.url).collect()
    }

    #[test]
    fn with_no_coins_named_the_row_holds_the_largest_without_stablecoins() {
        let tv = Host::of::<Crypto>();
        let unmoved = coin("figure-heloc", "figr_heloc", "Figure Heloc", "1.005", 16_000_000_000, "null");
        let unpriced = coin("ghost", "gho", "Ghost", "null", 1_000, "null");
        tv.answer(STABLE, &list(&[tether()])).answer(LARGEST, &list(&[bitcoin(), tether(), ethereum(), unmoved, unpriced]));
        let items = at(1_000).unwrap();
        assert_eq!(
            lines(&items),
            [
                ("coin:bitcoin", "Bitcoin", "$44,168, \u{2212}3.6%"),
                ("coin:ethereum", "Ethereum", "$1,376, +1.9%"),
                // A coin CoinGecko gives no change for shows its price alone.
                ("coin:figure-heloc", "Figure Heloc", "$1.00"),
            ]
        );
        // In order, in the plugin's one row, each with its picture, and read rather than opened.
        assert!(items.windows(2).all(|pair| pair[0].weight > pair[1].weight));
        assert!(items.iter().all(|i| i.row.as_deref() == Some(ROW) && i.action.is_empty()));
        assert_eq!(items[0].logo.as_deref(), Some("https://coin-images.coingecko.com/coins/images/1/large/bitcoin.png?1"));
        // The stablecoins are asked for once a day.
        at(DAY_MS).unwrap();
        assert_eq!(asked_for(&tv), [STABLE, LARGEST, LARGEST]);
        at(DAY_MS + 2_000).unwrap();
        assert_eq!(asked_for(&tv)[3..], [STABLE, LARGEST]);
    }

    #[test]
    fn when_the_stablecoins_do_not_come_the_row_keeps_them_and_asks_again_in_an_hour() {
        let tv = Host::of::<Crypto>();
        let many: Vec<String> = [tether()].into_iter().chain((0..14).map(|n| coin(&format!("c{n}"), "c", &format!("Coin {n}"), "2", 1_000, "0.5"))).collect();
        tv.fail("GET", STABLE, "timed out").answer(LARGEST, &list(&many));
        let items = at(0).unwrap();
        assert_eq!(items.len(), TOP);
        assert_eq!((items[0].id.as_str(), items[9].id.as_str()), ("coin:tether", "coin:c8"));
        assert!(tv.logs().iter().any(|line| line.contains("stablecoins did not come")), "{:?}", tv.logs());
        at(HOUR_MS).unwrap();
        assert_eq!(asked_for(&tv), [STABLE, LARGEST, LARGEST]);
        at(HOUR_MS + 1_000).unwrap();
        assert_eq!(asked_for(&tv)[3..], [STABLE, LARGEST]);
    }

    #[test]
    fn a_list_of_stablecoins_kept_before_stands_while_a_new_one_does_not_come() {
        let tv = Host::of::<Crypto>();
        tv.keep(STABLE_KEY, serde_json::to_vec(&Stable { ids: vec!["tether".into()], until_ms: 5_000 }).unwrap());
        tv.fail("GET", STABLE, "timed out").answer(LARGEST, &list(&[bitcoin(), tether()]));
        assert_eq!(lines(&at(6_000).unwrap()).len(), 1);
        assert_eq!(asked_for(&tv), [STABLE, LARGEST]);
        // A clock set back does not make the list last longer than a day.
        assert_eq!(lines(&at(5_000 - DAY_MS - 1).unwrap()).len(), 1);
        assert_eq!(asked_for(&tv).len(), 4);
    }

    #[test]
    fn named_coins_are_looked_up_once_and_keep_their_order() {
        let tv = Host::of::<Crypto>();
        tv.set("coins", "ETH, Shiba Inu; btc\nETH").set("currency", "aud");
        let shiba = coin("shiba-inu", "shib", "Shiba Inu", "0.0000029", 1_827_870_905, "-12.34");
        let by_ticker = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=aud&symbols=eth,btc";
        let by_name = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=aud&names=eth,shiba%20inu,btc";
        let by_id = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=aud&ids=ethereum,shiba-inu,bitcoin";
        tv.answer(by_ticker, &list(&[bitcoin(), ethereum()])).answer(by_name, &list(std::slice::from_ref(&shiba))).answer(by_id, &list(&[bitcoin(), ethereum(), shiba]));
        let first = at(0).unwrap();
        assert_eq!(
            lines(&first),
            [("coin:ethereum", "Ethereum", "A$1,376, +1.9%"), ("coin:shiba-inu", "Shiba Inu", "A$0.00000290, \u{2212}12.3%"), ("coin:bitcoin", "Bitcoin", "A$44,168, \u{2212}3.6%")]
        );
        // From then on one request by id brings the same row.
        assert_eq!(lines(&at(0).unwrap()), lines(&first));
        assert_eq!(asked_for(&tv), [by_ticker, by_name, by_id]);
        // Other names are looked up afresh.
        tv.set("coins", "btc");
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=aud&symbols=btc", &list(&[bitcoin()]));
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=aud&names=btc", "[]");
        assert_eq!(lines(&at(0).unwrap()).len(), 1);
        assert_eq!(asked_for(&tv).len(), 5);
    }

    #[test]
    fn a_word_that_is_a_small_coin_s_ticker_means_the_large_coin_of_that_name() {
        let tv = Host::of::<Crypto>();
        tv.set("coins", "bitcoin");
        let namesake = coin("harrypotterobamasonic10in", "bitcoin", "HarryPotterObamaSonic10Inu (ETH)", "0.0071", 7_114_795, "2.0");
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&symbols=bitcoin", &list(&[namesake]));
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&names=bitcoin", &list(&[bitcoin()]));
        assert_eq!(lines(&at(0).unwrap()), [("coin:bitcoin", "Bitcoin", "$44,168, \u{2212}3.6%")]);
    }

    #[test]
    fn a_name_no_coin_goes_by_is_left_out_and_asked_for_again_a_day_later() {
        let tv = Host::of::<Crypto>();
        tv.set("coins", "BTC, btcc");
        let by_ticker = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&symbols=btc,btcc";
        let by_name = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&names=btc,btcc";
        let by_id = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&ids=bitcoin";
        tv.answer(by_ticker, &list(&[bitcoin()])).answer(by_name, "[]").answer(by_id, &list(&[bitcoin()]));
        assert_eq!(lines(&at(1_000).unwrap()).len(), 1);
        assert!(tv.logs().iter().any(|line| line.contains("no coin called \"btcc\"")), "{:?}", tv.logs());
        assert_eq!(lines(&at(DAY_MS).unwrap()).len(), 1);
        assert_eq!(asked_for(&tv), [by_ticker, by_name, by_id]);
        // A day on, the names are looked up afresh.
        assert_eq!(lines(&at(DAY_MS + 1_000).unwrap()).len(), 1);
        assert_eq!(asked_for(&tv)[3..], [by_ticker, by_name]);
    }

    #[test]
    fn a_coin_that_left_its_id_is_looked_up_by_name_again() {
        let tv = Host::of::<Crypto>();
        tv.set("coins", "BTC, ETH");
        let kept = Found { asked: vec!["BTC".into(), "ETH".into()], ids: vec!["bitcoin".into(), "ether-old".into()], ..Default::default() };
        tv.keep(FOUND_KEY, serde_json::to_vec(&kept).unwrap());
        let by_id = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&ids=bitcoin,ether-old";
        let by_ticker = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&symbols=btc,eth";
        let by_name = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&names=btc,eth";
        tv.answer(by_id, &list(&[bitcoin()])).answer(by_ticker, &list(&[bitcoin(), ethereum()])).answer(by_name, "[]");
        assert_eq!(lines(&at(0).unwrap()).len(), 1);
        let again = at(0).unwrap();
        assert_eq!(again.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["coin:bitcoin", "coin:ethereum"]);
        assert_eq!(asked_for(&tv), [by_id, by_ticker, by_name]);
    }

    #[test]
    fn when_every_kept_id_is_gone_the_names_are_looked_up_in_the_same_refresh() {
        let tv = Host::of::<Crypto>();
        tv.set("coins", "ETH");
        tv.keep(FOUND_KEY, serde_json::to_vec(&Found { asked: vec!["ETH".into()], ids: vec!["ether-old".into()], ..Default::default() }).unwrap());
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&ids=ether-old", "[]");
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&symbols=eth", &list(&[ethereum()]));
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&names=eth", "[]");
        assert_eq!(lines(&at(0).unwrap()), [("coin:ethereum", "Ethereum", "$1,376, +1.9%")]);
    }

    #[test]
    fn names_that_find_nothing_say_what_to_type_and_are_tried_again_a_day_later() {
        let tv = Host::of::<Crypto>();
        tv.set("coins", "nosuchcoin");
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&symbols=nosuchcoin", "[]");
        tv.answer("https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&names=nosuchcoin", "[]");
        let why = at(0).unwrap_err();
        assert_eq!(why, "CoinGecko knows none of the coins named in this plugin's settings. Use tickers with commas between them, as in BTC, ETH.");
        // The next refresh says the same without asking again, and a day on it asks.
        assert_eq!(at(DAY_MS - 1).unwrap_err(), why);
        assert_eq!(tv.requests().len(), 2);
        assert_eq!(at(DAY_MS).unwrap_err(), why);
        assert_eq!(tv.requests().len(), 4);
    }

    #[test]
    fn a_refusal_is_said_in_a_sentence_and_logged_in_coingecko_s_words() {
        let tv = Host::of::<Crypto>();
        let busy = sdk::HttpResponse { status: 429, body: r#"{"status":{"error_code":429,"error_message":"You've exceeded the Rate Limit."}}"#.into(), ..Default::default() };
        tv.answer(STABLE, "[]").answer_with("GET", LARGEST, busy);
        assert_eq!(at(0).unwrap_err(), "CoinGecko answered with error 429. Try again later.");
        assert!(tv.logs().iter().any(|line| line.contains("exceeded the Rate Limit")));
    }

    #[test]
    fn a_list_with_no_price_in_it_is_one_the_plugin_cannot_read() {
        let tv = Host::of::<Crypto>();
        tv.answer(STABLE, "[]").answer(LARGEST, &list(&[coin("ghost", "gho", "Ghost", "null", 1_000, "null")]));
        assert_eq!(at(0).unwrap_err(), sdk::unreadable(SERVICE, MARKETS));
    }

    #[test]
    fn prices_are_written_to_fit_their_size() {
        let said = |cost: f64| price(cost, money("usd"));
        assert_eq!(said(44168.4), "$44,168");
        assert_eq!(said(999_999.4), "$999,999");
        assert_eq!(said(1375.53), "$1,376");
        assert_eq!(said(999.996), "$1,000");
        assert_eq!(said(427.69), "$427.69");
        assert_eq!(said(1.0), "$1.00");
        assert_eq!(said(0.9995), "$1.00");
        assert_eq!(said(0.999048), "$0.999");
        assert_eq!(said(0.734227), "$0.734");
        assert_eq!(said(0.09996), "$0.100");
        assert_eq!(said(0.068107), "$0.0681");
        assert_eq!(said(0.0000029), "$0.00000290");
        assert_eq!(said(4e-13), "$0.000000000000400");
        assert_eq!(said(0.0), "$0.00");
        // From a million up a price keeps three figures.
        assert_eq!(said(999_999.5), "$1.00M");
        assert_eq!(said(6_904_321.0), "$6.90M");
        assert_eq!(said(60_449_000.0), "$60.4M");
        assert_eq!(said(712_345_678.0), "$712M");
        assert_eq!(said(999_600_000.0), "$1.00B");
        assert_eq!(said(1_700_000_000.0), "$1.70B");
        assert_eq!(said(2_345_000_000_000.0), "$2,345B");
        let euro = money("eur");
        assert_eq!(reading(55.36, Some(-0.04), euro), "€55.36, 0.0%");
        assert_eq!(reading(55.36, Some(12.349), euro), "€55.36, +12.3%");
        assert_eq!(reading(55.36, Some(f64::NAN), euro), "€55.36");
    }

    #[test]
    fn a_currency_written_as_a_word_follows_the_number_in_every_language() {
        for (code, written) in [("czk", "44,168\u{a0}Kč"), ("huf", "44,168\u{a0}Ft"), ("pln", "44,168\u{a0}zł"), ("chf", "44,168\u{a0}CHF"), ("sek", "44,168\u{a0}SEK")] {
            assert_eq!(price(44168.0, money(code)), written);
        }
        let shipped = [Crypto::locales(), LOUNGE];
        assert_eq!(sdk::words::in_language("id", &shipped, || price(16_200_000.0, money("huf"))), "16,2\u{a0}jt\u{a0}Ft");
    }

    #[test]
    fn each_language_writes_a_price_its_own_way() {
        let shipped = [Crypto::locales(), LOUNGE];
        let said = |tag: &str, cost: f64, moved: f64, code: &str| sdk::words::in_language(tag, &shipped, || reading(cost, Some(moved), money(code)));
        assert_eq!(said("en", 44168.0, -3.55, "usd"), "$44,168, \u{2212}3.6%");
        assert_eq!(said("de", 427.69, 1.9, "eur"), "427,69\u{a0}€, +1,9\u{a0}%");
        assert_eq!(said("fr", 44168.0, -3.55, "eur"), "44\u{202f}168\u{a0}€, \u{2212}3,6\u{a0}%");
        // Turkish puts the percent sign first.
        assert_eq!(said("tr", 2.0, -3.0, "try"), "₺2,00, \u{2212}%3,0");
        assert_eq!(said("id", 712_345_678.0, -12.3, "idr"), "Rp712\u{a0}jt, \u{2212}12,3%");
        assert_eq!(said("de", 1_700_000_000.0, 0.5, "idr"), "1,70\u{a0}Mrd.\u{a0}Rp, +0,5\u{a0}%");
        for (tag, _) in Crypto::locales() {
            let own = [Crypto::locales()];
            // Every language writes its thousand as the digits with at most one mark between them.
            let sample = sdk::words::in_language(tag, &own, || tc!("a number", "1,000"));
            assert!(sample.starts_with('1') && sample.ends_with("000") && sample.chars().count() <= 5, "{tag}: {sample:?}");
            // A compact tile's second line fits about this much, whatever the currency.
            for (cost, code) in [(44168.0, "aud"), (712_345_678.0, "idr"), (60_449_000.0, "krw"), (16_200_000.0, "huf"), (0.0436, "usd")] {
                let line = sdk::words::in_language(tag, &own, || reading(cost, Some(-12.3), money(code)));
                assert!(line.chars().count() <= 22, "{tag}: {line}");
            }
        }
    }

    #[test]
    fn the_settings_are_read_forgivingly() {
        assert_eq!(asked(" BTC, eth ;Shiba Inu\n\nbtc,, "), ["BTC", "eth", "Shiba Inu"]);
        assert!(asked("  ").is_empty());
        let many: Vec<String> = (0..40).map(|n| format!("c{n}")).collect();
        assert_eq!(asked(&many.join(",")).len(), MOST);
        assert_eq!(joined(&["Shiba Inu", "a&b=c", "Æther+"]), "shiba%20inu,a%26b%3Dc,%C3%A6ther%2B");
        let tv = Host::of::<Crypto>();
        assert_eq!(currency().code, "usd");
        tv.set("currency", " eur ");
        assert_eq!(currency().code, "eur");
        tv.set("currency", "doubloons");
        assert_eq!(currency().code, "usd");
    }

    #[test]
    fn the_manifest_is_sound() {
        let manifest = Crypto::manifest();
        manifest.validate().unwrap();
        assert!(manifest.allows_host(&sdk::host_of(MARKETS).unwrap()));
        assert!(manifest.allows_host("coin-images.coingecko.com"));
        let currency = manifest.settings.iter().find(|s| s.key == "currency").unwrap();
        assert_eq!(currency.options.len(), CURRENCIES.len());
        assert!(currency.options.iter().any(|option| Some(&option.value) == currency.default.as_ref()));
    }
}
