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
mod tests;
