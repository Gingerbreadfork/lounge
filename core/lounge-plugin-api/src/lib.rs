//! The `lounge:plugin@1.0` interface: the manifest, items, refresh context, HTTP messages and the
//! core-wasm ABI, shared by the host (`lounge-plugins`) and the SDK (`plugins/sdk`).
//!
//! A plugin exports `memory`, `lg_alloc`, `lg_free`, `lg_manifest`, `lg_refresh` and optionally
//! `lg_search`, `lg_resolve`, `lg_sheet`, `lg_chat` and `lg_told`. Strings cross as UTF-8 JSON in linear memory, a `(ptr, len)` pair
//! packed into one `i64` as `ptr << 32 | len`. The host writes into memory from the plugin's
//! `lg_alloc`; memory the plugin returns is freed with `lg_free`. Host functions live in the
//! `lounge` import module.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::IpAddr;

pub const ABI_VERSION: u32 = 1;
pub const HOST_MODULE: &str = "lounge";

/// The allow-list entry for a plugin that finds devices on the home network itself, such as a
/// tuner: it may reach home-network IP literals and `.local` names it was not given.
pub const LOCAL_NETWORK: &str = "local-network";

/// The host of a URL, lowercased, without user name, port or brackets. The scheme is what
/// stands before the first `://`, so a link carried in another's path or query is not read.
pub fn host_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.contains(['/', '?', '#']) {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    // An IPv6 literal keeps its brackets' contents whole; anything else stops at the port.
    let host = if let Some(inner) = host.strip_prefix('[') {
        inner.split(']').next()?
    } else {
        host.split(':').next()?
    };
    if host.is_empty() { None } else { Some(host.to_ascii_lowercase()) }
}

/// Private, shared, link-local and unique local addresses: a home network's, not the internet's.
pub fn is_local_network(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_private() || v4.is_link_local() || (o[0] == 100 && (o[1] & 0xc0) == 64)
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_local_network(IpAddr::V4(v4)),
            None => {
                let first = v6.segments()[0];
                (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
            }
        },
    }
}

/// A name only the home network answers for: one label, or a suffix the internet does not delegate.
fn local_style(host: &str) -> bool {
    !host.contains('.') || [".local", ".lan", ".home.arpa", ".internal"].iter().any(|suffix| host.ends_with(suffix))
}

/// A home-network IP literal or a local-style name, which [LOCAL_NETWORK] covers.
pub fn is_home_name(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match host.parse::<IpAddr>() {
        Ok(ip) => is_local_network(ip),
        Err(_) => local_style(host),
    }
}

/// The host a setting's value names, with or without its scheme.
pub fn host_in_setting(value: &str) -> Option<String> {
    let value = value.trim();
    host_of(value).or_else(|| host_of(&format!("http://{value}")))
}

/// Every host a setting's value names: one address, or several separated by spaces, commas or
/// semicolons, each with or without its scheme.
pub fn hosts_in_setting(value: &str) -> Vec<String> {
    let mut hosts: Vec<String> = value.split(|c| matches!(c, ' ' | '\n' | '\t') || lounge_words::is_comma(c) || lounge_words::is_semicolon(c)).filter(|t| !t.trim().is_empty()).filter_map(host_in_setting).collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

pub mod exports {
    pub const MEMORY: &str = "memory";
    pub const ALLOC: &str = "lg_alloc";
    pub const FREE: &str = "lg_free";
    pub const MANIFEST: &str = "lg_manifest";
    pub const REFRESH: &str = "lg_refresh";
    pub const SEARCH: &str = "lg_search";
    pub const RESOLVE: &str = "lg_resolve";
    pub const SHEET: &str = "lg_sheet";
    pub const CHAT: &str = "lg_chat";
    pub const TOLD: &str = "lg_told";
}

pub mod imports {
    pub const FETCH: &str = "fetch";
    pub const KV_GET: &str = "kv_get";
    pub const KV_SET: &str = "kv_set";
    pub const KV_DELETE: &str = "kv_delete";
    pub const NOW: &str = "now";
    pub const LOG: &str = "log";
    pub const SECRET: &str = "secret";
    pub const SETTING: &str = "setting";
}

pub const LOG_DEBUG: i32 = 0;
pub const LOG_INFO: i32 = 1;
pub const LOG_WARN: i32 = 2;
pub const LOG_ERROR: i32 = 3;

pub fn pack(ptr: u32, len: u32) -> i64 {
    (((ptr as u64) << 32) | len as u64) as i64
}

pub fn unpack(v: i64) -> (u32, u32) {
    let u = v as u64;
    ((u >> 32) as u32, (u & 0xffff_ffff) as u32)
}

/// What a plugin is and what it needs. Shipped as `manifest.json` in the bundle and also
/// returned by `lg_manifest`; the two must agree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// Stable identifier, lowercase, dots and dashes allowed ("tv.lounge.iptv").
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub publisher_name: String,
    #[serde(default)]
    pub kinds: Vec<Kind>,
    /// Hosts the plugin may fetch from; `*` means any host and is shown to the user as such.
    #[serde(default)]
    pub fetch_hosts: Vec<String>,
    /// How often `refresh` runs while the screen is on; 0 means the host default.
    #[serde(default)]
    pub refresh_minutes: u32,
    /// A shorter interval in seconds, for a plugin that shows the state of things at home. It
    /// holds only while every host the plugin may reach is on the home network; otherwise
    /// `refresh_minutes` does. 0 means none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub refresh_seconds: u32,
    /// Rows the plugin publishes items into, in order.
    #[serde(default)]
    pub rows: Vec<RowSpec>,
    #[serde(default)]
    pub settings: Vec<SettingSpec>,
    #[serde(default)]
    pub homepage: Option<String>,
    /// Whether a server the plugin is given or names, or a home-network device it may reach,
    /// may present a certificate of its own instead of one a public authority signed, as home
    /// servers such as Sunshine do. Only to a home-network address; one on the public internet
    /// is always verified.
    #[serde(default, skip_serializing_if = "is_false")]
    pub self_signed_servers: bool,
    /// Packages of the apps whose watching this plugin brings to the home. While one is on the
    /// TV and the plugin is off, the home suggests setting the plugin up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub for_apps: Vec<String>,
    /// For a plugin with more than one server: the address setting each secret is sent to, by
    /// key. A secret named here is forgotten only when that address moves to another host; one
    /// not named is forgotten when any address does.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sent_to: BTreeMap<String, String>,
    /// The manifest's own text in other languages: for each language tag, the English text of a
    /// name, description, row title, label or help, and how that language says it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locales: BTreeMap<String, BTreeMap<String, String>>,
    /// For an assistant that is a whole service of its own, such as a home's own voice
    /// assistant: `chat` is given only what the person and the assistant have said, in the
    /// person's own words. Nothing of the TV is sent with it and no tools are offered.
    #[serde(default, skip_serializing_if = "is_false")]
    pub answers_alone: bool,
    /// The pictures the bundle carries, each by its file name with the SHA-256 of its bytes as
    /// hex. `lgp-tool` fills it in from the plugin's `assets` folder, and an item shows one by
    /// naming it as `asset:<name>` where a picture's address goes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub assets: BTreeMap<String, String>,
    /// Whether the plugin is told what the person marks as watched or hides among its items,
    /// to pass on to its service. The plugin's page says so.
    #[serde(default, skip_serializing_if = "is_false")]
    pub told: bool,
    /// The keys of the plugin's store that hold its sign-in, such as a token and what was read
    /// with it. While one of them holds a value the plugin's page offers Sign out, which deletes
    /// them all and refreshes the plugin. Empty means there is nothing to sign out of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sign_in_keys: Vec<String>,
    /// The oldest Lounge the plugin runs on, such as "1.2". A TV with an older one refuses to
    /// install it and says which version it needs. None means any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_lounge: Option<String>,
    /// The plugin's own icon: a square PNG in base64, shown beside its name. [Manifest::icon_png]
    /// has the limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !b
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The shortest interval `refresh_seconds` may ask for.
pub const MIN_REFRESH_SECONDS: u32 = 15;

/// How an item names a picture its plugin's bundle carries, in place of an address.
pub const ASSET_SCHEME: &str = "asset:";
/// Most pictures a bundle may carry, the most bytes of one, and of all of them together.
pub const MAX_ASSETS: usize = 64;
pub const MAX_ASSET_BYTES: usize = 512 * 1024;
pub const MAX_ASSETS_BYTES: usize = 4 * 1024 * 1024;

/// Most keys a manifest may name as holding its sign-in, and the most bytes of one.
pub const MAX_SIGN_IN_KEYS: usize = 32;
pub const MAX_SIGN_IN_KEY_BYTES: usize = 256;

/// The most bytes a carried picture may have when it is an SVG.
pub const MAX_VECTOR_BYTES: usize = 64 * 1024;

/// Whether `bytes` are an SVG the TV draws: no larger than [MAX_VECTOR_BYTES], opening with a tag
/// and naming `<svg` early on, and with no document type, which is where text that grows without
/// end can be declared.
pub fn drawable_vector(bytes: &[u8]) -> bool {
    let has = |hay: &[u8], word: &[u8]| hay.windows(word.len()).any(|at| at.eq_ignore_ascii_case(word));
    bytes.len() <= MAX_VECTOR_BYTES
        && bytes.first() == Some(&b'<')
        && std::str::from_utf8(bytes).is_ok()
        && has(&bytes[..bytes.len().min(1024)], b"<svg")
        && !has(bytes, b"<!doctype")
        && !has(bytes, b"<!entity")
}

/// Whether `name` can name a carried picture: up to 64 lowercase letters, digits, dots, dashes
/// and underscores, opening with a letter or a digit.
pub fn valid_asset_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.len() <= 64 && name.starts_with(plain) && name.chars().all(|c| plain(c) || matches!(c, '.' | '-' | '_')) && !name.contains("..")
}

/// Whether `hash` is a SHA-256 as a manifest lists it: 64 lowercase hex digits. It is also a
/// file's name on the TV.
pub fn valid_asset_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// What an item puts where a picture's address goes to show the carried picture `name`.
pub fn asset(name: &str) -> String {
    format!("{ASSET_SCHEME}{name}")
}

/// The name of the carried picture `picture` asks for, when it names one and not an address.
pub fn asset_named(picture: &str) -> Option<&str> {
    picture.strip_prefix(ASSET_SCHEME)
}

/// The most bytes a plugin's icon may be as a PNG file.
pub const MAX_ICON_BYTES: usize = 64 * 1024;
/// The fewest and the most pixels along each side of a plugin's icon.
pub const ICON_PIXELS: std::ops::RangeInclusive<u32> = 64..=512;

/// Whether `version` reads as one of Lounge's: up to four numbers of up to six digits, joined
/// by dots, such as 1.2 or 0.9.10.
pub fn is_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() <= 4 && parts.iter().all(|part| (1..=6).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether version `a` is older than `b`, by dot-separated numbers. A version that is not made
/// of numbers is never older.
pub fn version_older(a: &str, b: &str) -> bool {
    let parse = |v: &str| v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok()).collect::<Option<Vec<u64>>>();
    let (Some(mut x), Some(mut y)) = (parse(a), parse(b)) else { return false };
    let len = x.len().max(y.len());
    x.resize(len, 0);
    y.resize(len, 0);
    x < y
}

/// What is wrong with `icon` as a plugin's icon, or its bytes as a PNG file.
fn icon_bytes(icon: &str) -> Result<Vec<u8>, String> {
    let too_large = || format!("icon is larger than {} KB", MAX_ICON_BYTES / 1024);
    // Four characters hold three bytes, so text that is far too long is never decoded.
    if icon.len() > MAX_ICON_BYTES.div_ceil(3) * 4 {
        return Err(too_large());
    }
    let png = base64_decode(icon);
    if png.len() > MAX_ICON_BYTES {
        return Err(too_large());
    }
    if icon.is_empty() || png.len() != icon.trim_end_matches('=').len() * 3 / 4 {
        return Err("icon is not base64".into());
    }
    // A PNG opens with its signature and a header that says how wide and tall it is.
    if png.len() < 24 || png[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] || &png[12..16] != b"IHDR" {
        return Err("icon is not a PNG picture".into());
    }
    let side = |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
    let (width, height) = (side(16), side(20));
    if width != height || !ICON_PIXELS.contains(&width) {
        return Err(format!("icon is {width} by {height} pixels; it must be square, from {} to {} pixels a side", ICON_PIXELS.start(), ICON_PIXELS.end()));
    }
    Ok(png)
}

/// What is wrong with an allow-list entry that is neither `*`, [LOCAL_NETWORK] nor `$key`: it
/// must be a host name or an IP literal, with no scheme, port or path, and a wildcard must sit
/// above at least two labels of a name, so `*.com` and `*.1` cannot stand in for `*`.
fn fetch_host_problem(entry: &str) -> Option<&'static str> {
    let (wild, name) = match entry.strip_prefix("*.") {
        Some(rest) => (true, rest),
        None => (false, entry),
    };
    let literal = name.trim_start_matches('[').trim_end_matches(']');
    if !wild && literal.parse::<IpAddr>().is_ok() {
        return None;
    }
    let labels: Vec<&str> = name.split('.').collect();
    let label_ok = |l: &&str| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if name.len() > 253 || !labels.iter().all(label_ok) {
        return Some("is not a host name or an IP address; leave out the scheme, port and path");
    }
    if labels.last().is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit())) {
        return Some("is not a host name or an IP address");
    }
    if wild && labels.len() < 2 {
        return Some("is too wide; a wildcard needs a name of two labels or more under it, such as *.example.com");
    }
    None
}

/// A plugin id is a reverse-domain name: labels of `[a-z0-9]` joined by `.` or `-`, at least
/// two of them, no label empty. It is also a directory name, so `.` and `..` can never pass.
pub fn valid_plugin_id(id: &str) -> bool {
    let labels: Vec<&str> = id.split(['.', '-']).collect();
    labels.len() >= 2 && labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
}

impl Manifest {
    /// This manifest with its text as the language in use says it.
    pub fn spoken(&self) -> Manifest {
        self.spoken_in(&lounge_words::language())
    }

    /// This manifest with its text as the language `tag` says it. Text the plugin has no
    /// translation for stays as written.
    pub fn spoken_in(&self, tag: &str) -> Manifest {
        let mut spoken = self.clone();
        spoken.locales.clear();
        let Some(said) = lounge_words::best(tag, self.locales.keys().map(String::as_str)).map(|found| &self.locales[found]) else {
            return spoken;
        };
        let say = |text: &mut String| {
            if let Some(theirs) = said.get(text.as_str()).filter(|theirs| !theirs.trim().is_empty()) {
                text.clone_from(theirs);
            }
        };
        say(&mut spoken.name);
        say(&mut spoken.description);
        spoken.rows.iter_mut().for_each(|row| {
            say(&mut row.title);
            row.title = heading(&row.title);
        });
        for setting in &mut spoken.settings {
            say(&mut setting.label);
            setting.help.iter_mut().for_each(say);
            // A translation is held to one line of plain text, as the label it stands for was.
            setting.options.iter_mut().for_each(|option| {
                say(&mut option.label);
                option.label = heading(&option.label);
            });
        }
        spoken
    }

    /// Every text of this manifest that people read, in the order it is declared.
    pub fn shown_texts(&self) -> Vec<&str> {
        let mut texts = vec![self.name.as_str(), self.description.as_str()];
        texts.extend(self.rows.iter().map(|row| row.title.as_str()));
        for setting in &self.settings {
            texts.push(&setting.label);
            texts.extend(setting.help.as_deref());
            texts.extend(setting.options.iter().map(|option| option.label.as_str()));
        }
        texts.retain(|text| !text.is_empty());
        texts
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_plugin_id(&self.id) {
            return Err(format!("invalid plugin id {:?}", self.id));
        }
        if self.name.trim().is_empty() {
            return Err("name is required".into());
        }
        if self.version.trim().is_empty() {
            return Err("version is required".into());
        }
        let mut keys = std::collections::HashSet::new();
        for s in &self.settings {
            if s.key.is_empty() || !keys.insert(&s.key) {
                return Err(format!("duplicate or empty setting key {:?}", s.key));
            }
            // Keys that open with a dollar sign are the host's own, such as the one for its version.
            if s.key.starts_with('$') {
                return Err(format!("setting key {:?} opens with $, which only Lounge's own keys do", s.key));
            }
            if let Some(problem) = s.problem() {
                return Err(problem);
            }
        }
        let mut rows = std::collections::HashSet::new();
        for r in &self.rows {
            if r.id.is_empty() || !rows.insert(&r.id) {
                return Err(format!("duplicate or empty row id {:?}", r.id));
            }
            if heading(&r.title) != r.title.trim() {
                return Err(format!("the title of row {:?} holds a line break, a doubled space or a character that steers how text is drawn", r.id));
            }
        }
        for (secret, address) in &self.sent_to {
            if !self.settings.iter().any(|s| &s.key == secret && s.kind.is_secret()) {
                return Err(format!("sent_to names {secret:?}, which is not a password setting"));
            }
            if !self.decides_origin(address) {
                return Err(format!("sent_to sends {secret:?} to {address:?}, which is not an address setting"));
            }
        }
        let shown = self.shown_texts();
        for (tag, said) in &self.locales {
            if tag.is_empty() || !tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return Err(format!("{tag:?} is not a language tag"));
            }
            if let Some(stray) = said.keys().find(|text| !shown.contains(&text.as_str())) {
                return Err(format!("locales translates {stray:?} for {tag:?}, which the manifest does not say"));
            }
        }
        if self.sign_in_keys.len() > MAX_SIGN_IN_KEYS {
            return Err(format!("sign_in_keys names {} keys, and at most {MAX_SIGN_IN_KEYS} may be named", self.sign_in_keys.len()));
        }
        let mut sign_in = std::collections::HashSet::new();
        for key in &self.sign_in_keys {
            if key.is_empty() || key.len() > MAX_SIGN_IN_KEY_BYTES || !sign_in.insert(key) {
                return Err(format!("sign_in_keys names {key:?}, which is empty, named twice or longer than {MAX_SIGN_IN_KEY_BYTES} bytes"));
            }
        }
        if let Some(version) = &self.min_lounge
            && !is_version(version)
        {
            return Err(format!("min_lounge {version:?} is not a version of Lounge, such as 1.2"));
        }
        if let Some(icon) = &self.icon {
            icon_bytes(icon)?;
        }
        if self.assets.len() > MAX_ASSETS {
            return Err(format!("the bundle carries {} pictures, and at most {MAX_ASSETS} may be carried", self.assets.len()));
        }
        for (name, hash) in &self.assets {
            if !valid_asset_name(name) {
                return Err(format!("{name:?} can't name a carried picture: use lowercase letters, digits, dots, dashes and underscores, opening with a letter or a digit"));
            }
            if !valid_asset_hash(hash) {
                return Err(format!("the carried picture {name:?} is listed without the SHA-256 of its bytes"));
            }
        }
        for app in &self.for_apps {
            if !app.contains('.') || !app.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
                return Err(format!("{app:?} is not an app's package name"));
            }
        }
        for h in &self.fetch_hosts {
            match h.strip_prefix('$') {
                Some(key) if !self.settings.iter().any(|s| s.key == key) => return Err(format!("fetch host {h:?} names no setting")),
                Some(_) => {}
                None if h == "*" || h.eq_ignore_ascii_case(LOCAL_NETWORK) => {}
                None => {
                    if let Some(problem) = fetch_host_problem(h) {
                        return Err(format!("fetch host {h:?} {problem}"));
                    }
                }
            }
        }
        Ok(())
    }

    /// The plugin's icon as a PNG file, when it has one that passed [Manifest::validate]: square,
    /// from 64 to 512 pixels a side and at most 64 KB.
    pub fn icon_png(&self) -> Option<Vec<u8>> {
        self.icon.as_deref().and_then(|icon| icon_bytes(icon).ok())
    }

    /// The version this plugin needs when the Lounge at version `lounge` is too old to run it.
    /// A setting of a kind that Lounge does not know needs a newer one too, whichever that is.
    pub fn needs_newer_than(&self, lounge: &str) -> Option<NeedsNewer> {
        match self.min_lounge.as_deref() {
            Some(needed) if version_older(lounge, needed) => Some(NeedsNewer::Version(needed.to_string())),
            _ if self.settings.iter().any(|s| s.kind == SettingKind::Unknown) => Some(NeedsNewer::Unnamed),
            _ => None,
        }
    }

    /// Whether the allow list names `host`. `$key` stands for the host in the plugin's setting
    /// `key`, which `setting` looks up, and [LOCAL_NETWORK] for home-network literals and names.
    pub fn allows_host_with(&self, host: &str, setting: &dyn Fn(&str) -> Option<String>) -> bool {
        let host = host.to_ascii_lowercase();
        self.fetch_hosts.iter().any(|h| {
            // A setting's key is looked up as it is written, and a host in any case.
            if let Some(key) = h.strip_prefix('$') {
                return setting(key).is_some_and(|v| hosts_in_setting(&v).contains(&host));
            }
            let h = h.to_ascii_lowercase();
            if h == LOCAL_NETWORK { is_home_name(&host) } else { h == "*" || h == host || (h.starts_with("*.") && host.ends_with(&h[1..])) }
        })
    }

    /// As [Manifest::allows_host_with] for a plugin with no settings filled in.
    pub fn allows_host(&self, host: &str) -> bool {
        self.allows_host_with(host, &|_| None)
    }

    /// The hosts this plugin may follow into the home network: those its `$key` settings hold, and
    /// the IP literals and local-style names its allow list names exactly. A public name gets public
    /// addresses alone, so its owner cannot point it at a router.
    pub fn home_hosts(&self, setting: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
        let mut hosts: Vec<String> = self
            .fetch_hosts
            .iter()
            .flat_map(|h| match h.strip_prefix('$') {
                Some(key) => setting(key).map(|v| hosts_in_setting(&v)).unwrap_or_default(),
                None if h == "*" || h.starts_with("*.") || h.eq_ignore_ascii_case(LOCAL_NETWORK) => Vec::new(),
                None => {
                    let h = h.trim().trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
                    (h.parse::<IpAddr>().is_ok() || local_style(&h)).then_some(h).into_iter().collect()
                }
            })
            .collect();
        hosts.sort();
        hosts.dedup();
        hosts
    }

    /// Whether changing setting `key` can move where the plugin connects: an address setting, or
    /// one the allow list names with `$key`.
    pub fn decides_origin(&self, key: &str) -> bool {
        self.settings.iter().any(|s| s.key == key && s.kind == SettingKind::Url) || self.fetch_hosts.iter().any(|h| h.strip_prefix('$') == Some(key))
    }

    /// Whether the allow list has [LOCAL_NETWORK].
    pub fn reaches_local_network(&self) -> bool {
        self.fetch_hosts.iter().any(|h| h.eq_ignore_ascii_case(LOCAL_NETWORK))
    }

    pub fn refresh_minutes_or_default(&self) -> u32 {
        if self.refresh_minutes == 0 { 60 } else { self.refresh_minutes.max(5) }
    }

    /// Whether everything the allow list names is on the home network, with the settings as
    /// they stand: home-network addresses and local-style names only, and no wildcard.
    pub fn home_only(&self, setting: &dyn Fn(&str) -> Option<String>) -> bool {
        let home = |h: &str| is_home_name(h) || h.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
        !self.fetch_hosts.is_empty()
            && self.fetch_hosts.iter().all(|h| match h.strip_prefix('$') {
                Some(key) => setting(key).map(|v| hosts_in_setting(&v)).is_some_and(|hosts| !hosts.is_empty() && hosts.iter().all(|h| home(h))),
                None if h == "*" || h.starts_with("*.") => false,
                None => h.eq_ignore_ascii_case(LOCAL_NETWORK) || home(&h.to_ascii_lowercase()),
            })
    }

    /// How long to leave between refreshes, in milliseconds: `refresh_seconds` while the plugin
    /// reaches only the home network, `refresh_minutes` otherwise.
    pub fn refresh_every_ms(&self, setting: &dyn Fn(&str) -> Option<String>) -> i64 {
        if self.refresh_seconds > 0 && self.home_only(setting) {
            i64::from(self.refresh_seconds.clamp(MIN_REFRESH_SECONDS, 3600)) * 1000
        } else {
            i64::from(self.refresh_minutes_or_default()) * 60_000
        }
    }
}

/// Why a plugin cannot run on the Lounge it was offered to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NeedsNewer {
    /// The plugin's `min_lounge`.
    Version(String),
    /// Something in the manifest that this Lounge does not know.
    Unnamed,
}

/// What a plugin does. A kind this Lounge does not know is kept as [Kind::Unknown] and brings
/// nothing, so the rest of the plugin still works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Content,
    Epg,
    Wallpaper,
    Search,
    Screensaver,
    /// Answers questions with a language model, through `chat`.
    Assistant,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RowSpec {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub style: RowStyle,
}

/// How a row's tiles are drawn. A style this Lounge does not know is drawn as landscape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowStyle {
    Poster,
    Compact,
    #[default]
    #[serde(other)]
    Landscape,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SettingSpec {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub kind: SettingKind,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub help: Option<String>,
    #[serde(default)]
    pub default: Option<String>,
    /// What a `choice` offers, in the order shown. Its `default` is one of their values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SettingOption>,
    /// The least and the most a `number` may be. A value outside them is saved as the nearer one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

/// One thing a `choice` setting offers: the `value` the plugin reads and the `label` people see.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SettingOption {
    pub value: String,
    pub label: String,
}

impl SettingOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> SettingOption {
        SettingOption { value: value.into(), label: label.into() }
    }
}

/// Most options a `choice` setting may offer.
pub const MAX_SETTING_OPTIONS: usize = 24;
/// Most characters of an option's value, and of its label.
pub const MAX_OPTION_CHARS: usize = 32;

impl SettingSpec {
    /// What the plugin reads of this setting when `stored` is what the TV holds for it: that
    /// value as the setting keeps it now, else its default.
    pub fn read(&self, stored: Option<&str>) -> Option<String> {
        stored.and_then(|value| self.kept(value)).or_else(|| self.default.clone())
    }

    /// `value` as this setting keeps it, or nothing when it is not a value the setting can
    /// take: a `choice` keeps one of its options, and a `number` with bounds a number within them.
    pub fn kept(&self, value: &str) -> Option<String> {
        match self.kind {
            SettingKind::Choice => self.options.iter().any(|option| option.value == value).then(|| value.to_string()),
            SettingKind::Number if self.min.is_some() || self.max.is_some() => {
                let number = value.trim().parse::<f64>().ok().filter(|n| n.is_finite())?;
                let within = number.max(self.min.unwrap_or(f64::NEG_INFINITY)).min(self.max.unwrap_or(f64::INFINITY));
                // Written plainly, so 7.0 and 1e1 reach the plugin as 7 and 10. Adding zero makes minus zero plain zero.
                Some((within + 0.0).to_string())
            }
            _ => Some(value.to_string()),
        }
    }

    /// What is wrong with the options or the bounds this setting declares.
    fn problem(&self) -> Option<String> {
        let key = &self.key;
        if self.kind == SettingKind::Choice {
            let mut values = std::collections::HashSet::new();
            let plain = |text: &str, most: usize| !text.is_empty() && text.chars().count() <= most && heading(text) == text;
            let sound = |option: &SettingOption| plain(&option.value, MAX_OPTION_CHARS) && plain(option.label.trim(), MAX_OPTION_CHARS);
            if !(2..=MAX_SETTING_OPTIONS).contains(&self.options.len()) {
                return Some(format!("setting {key:?} is a choice, which offers from 2 to {MAX_SETTING_OPTIONS} options"));
            }
            if !self.options.iter().all(|option| sound(option) && values.insert(&option.value)) {
                return Some(format!("setting {key:?} has an option whose value or label is empty, longer than {MAX_OPTION_CHARS} characters or not one line of plain text, or two options with one value"));
            }
            if !self.default.as_deref().is_some_and(|default| values.contains(&default.to_string())) {
                return Some(format!("setting {key:?} is a choice, so its default is the value of one of its options"));
            }
            if self.required {
                return Some(format!("setting {key:?} is a choice, which always has a value, so it is not marked required"));
            }
        } else if !self.options.is_empty() {
            return Some(format!("setting {key:?} has options, which only a choice takes"));
        }
        let bounds = [self.min, self.max];
        if self.kind != SettingKind::Number && bounds.iter().any(Option::is_some) {
            return Some(format!("setting {key:?} has a min or a max, which only a number takes"));
        }
        if bounds.iter().flatten().any(|n| !n.is_finite()) || matches!((self.min, self.max), (Some(min), Some(max)) if min > max) {
            return Some(format!("setting {key:?} has a min above its max, or one that is not a number"));
        }
        let bounded = bounds.iter().any(Option::is_some);
        if bounded && self.default.as_deref().is_some_and(|default| self.kept(default).as_deref() != Some(default)) {
            return Some(format!("setting {key:?} has a default that is not a plain number within its min and max, such as 7 or 0.5"));
        }
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    #[default]
    Text,
    Url,
    Password,
    Number,
    Toggle,
    /// An address that carries credentials, such as an IPTV provider's playlist link.
    #[serde(rename = "secret_url")]
    SecretUrl,
    /// Several entries, such as links to follow. The phone gives it room for many lines, and
    /// the value keeps the line breaks it was given.
    List,
    /// One of the setting's `options`, which always has a value: its default until another is chosen.
    Choice,
    /// A kind this Lounge does not know. A plugin with one needs a newer Lounge.
    #[serde(other)]
    Unknown,
}

impl SettingKind {
    /// Read only through `secret`, never shown back or written into a backup.
    pub fn is_secret(self) -> bool {
        matches!(self, SettingKind::Password | SettingKind::SecretUrl)
    }
}

/// What the host tells a plugin when asking it to refresh.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RefreshContext {
    pub now_ms: i64,
    pub utc_offset_minutes: i32,
    /// a, b or c; plugins may fetch less on smaller tiers.
    pub tier: String,
    /// When the previous successful refresh finished, if any.
    pub since_ms: Option<i64>,
    /// How far ahead schedule data is wanted.
    pub window_hours: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchQuery {
    pub query: String,
    pub limit: u32,
}

/// One turn asked of an assistant plugin: the conversation so far and what the model may call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatRequest {
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub tools: Vec<ChatTool>,
    /// The tag of the language on screen, such as "de" or "pt-BR", for a service that asks for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// Who said a message in a conversation with a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    /// Lounge's instructions to the model.
    System,
    #[default]
    User,
    Assistant,
    /// The answer to a call the model made.
    Tool,
    /// A role from a later Lounge that this build does not know. Treat it as the user's.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    #[serde(default)]
    pub role: ChatRole,
    #[serde(default)]
    pub text: String,
    /// What an assistant message asked Lounge to run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<ChatCall>,
    /// On a tool message, the id of the call it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
}

/// A tool the model asks Lounge to run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatCall {
    pub id: String,
    pub name: String,
    /// The arguments as the text of a JSON object.
    #[serde(default)]
    pub arguments: String,
}

/// A tool Lounge offers the model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatTool {
    pub name: String,
    pub description: String,
    /// A JSON Schema object for the arguments.
    #[serde(default)]
    pub parameters: serde_json::Value,
}

/// What the model said: words, calls for Lounge to run, or both.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatReply {
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<ChatCall>,
    /// The model that answered, as its server names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// One thing a plugin publishes. The host turns it into a tile, a Stage spotlight, a channel
/// in the guide or a wallpaper, and fetches the artwork URLs itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    #[serde(default)]
    pub kind: ItemKind,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub season: Option<String>,
    #[serde(default)]
    pub episode: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    #[serde(default)]
    pub position_ms: Option<i64>,
    #[serde(default)]
    pub progress: Option<f32>,
    #[serde(default)]
    pub last_used_ms: Option<i64>,
    #[serde(default)]
    pub added_ms: Option<i64>,
    /// Portrait key art.
    #[serde(default)]
    pub poster: Option<String>,
    /// 16:9 art.
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    /// Row id from the manifest; items without one go only where the host puts them
    /// (Continue watching for resume points, Live now and the guide for channels).
    #[serde(default)]
    pub row: Option<String>,
    #[serde(default)]
    pub action: Action,
    /// Channel this item is or belongs to (channels and schedule entries).
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub channel_name: Option<String>,
    #[serde(default)]
    pub channel_number: Option<String>,
    #[serde(default)]
    pub start_ms: Option<i64>,
    #[serde(default)]
    pub end_ms: Option<i64>,
    #[serde(default)]
    pub is_new: bool,
    #[serde(default)]
    pub weight: i32,
    /// A `wallpaper` shown whole, with the room around it, rather than filling the screen: paintings.
    #[serde(default)]
    pub framed: bool,
    /// The program a `screensaver` item draws.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<Shader>,
    /// One of [GLYPHS], Lounge's own set, drawn where a compact tile's picture goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyph: Option<String>,
    /// Whether the thing is on, for something that can be on or off: the tile is lit or at rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// The item's own light as "#RRGGBB", such as a lamp's colour, in place of its pictures'.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<String>,
    /// Names and values the TV sends when it fetches this item's `poster`, `thumbnail` and
    /// `logo`, for a server that serves its pictures only to a request that carries a key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub picture_headers: BTreeMap<String, String>,
    /// On an item of the `row` kind, how the row's tiles are drawn. Without one a row of the
    /// manifest keeps its style and a new row is landscape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_style: Option<RowStyle>,
    /// The id of a sheet with more to do with this item, offered as Adjust in its menu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    /// A title to be read whole, such as a headline: a landscape tile gives it two lines.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wrap_title: bool,
    /// The year it came out, and for an episode the year its show did. Like `genres` and
    /// `summary` it is never drawn: Ask AI reads it, and it tells two films or shows of one
    /// name apart in Continue watching and when a mark is passed on to a plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// Up to [FACT_GENRES] genres, the main one first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    /// What it is about, in a sentence or two. The host keeps the first [FACT_SUMMARY] characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// A reading to keep beside the clock, such as "18°C", with the item's `glyph` or `logo`
    /// before it. At most [BESIDE_CLOCK_CHARS] characters, and shown whether or not the item's
    /// row is. One item at a time is shown there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside_clock: Option<String>,
}

/// How many characters a reading beside the clock may have.
pub const BESIDE_CLOCK_CHARS: usize = 12;
/// How many of an item's genres the host keeps.
pub const FACT_GENRES: usize = 4;
/// How many characters of an item's summary the host keeps.
pub const FACT_SUMMARY: usize = 320;

/// The glyphs an item or a sheet row may name. A name this Lounge does not know draws a plain ring.
pub const GLYPHS: [&str; 28] = [
    "battery", "blind", "bolt", "camera", "clock", "door", "drop", "fan", "garage", "gauge", "home", "humidity", "light", "lock", "motion", "person", "plug", "scene", "script",
    "shield", "smoke", "speaker", "sun", "thermostat", "toggle", "tv", "vacuum", "window",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    #[default]
    Program,
    Resume,
    Channel,
    Schedule,
    Wallpaper,
    Screensaver,
    /// A row to put items in: its `id` is the row's and its `title` the row's heading. See
    /// [Item::new_row].
    Row,
    /// A kind this Lounge does not know. The item is left out and the rest are kept.
    #[serde(other)]
    Unknown,
}

/// An abstract screensaver: an AGSL program the TV runs on its GPU, and values for the
/// uniforms it declares beyond the ones Lounge provides (PLUGINS.md, Screensavers).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shader {
    pub source: String,
    #[serde(default, deserialize_with = "known_uniforms")]
    pub uniforms: BTreeMap<String, Uniform>,
}

/// The uniforms whose values are of a kind this build knows. One that is not is left out, so
/// the scene draws with that uniform at rest instead of the whole answer being refused.
fn known_uniforms<'de, D: serde::Deserializer<'de>>(from: D) -> Result<BTreeMap<String, Uniform>, D::Error> {
    let given = BTreeMap::<String, serde_json::Value>::deserialize(from)?;
    Ok(given.into_iter().filter_map(|(name, value)| Some((name, serde_json::from_value(value).ok()?))).collect())
}

/// A uniform's value: a number, up to sixteen numbers, or a colour such as "#FFA86B".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Uniform {
    Number(f32),
    Numbers(Vec<f32>),
    Color(String),
}

impl Shader {
    pub fn new(source: impl Into<String>) -> Shader {
        Shader { source: source.into(), uniforms: BTreeMap::new() }
    }
    pub fn float(mut self, name: &str, value: f32) -> Shader {
        self.uniforms.insert(name.to_string(), Uniform::Number(value));
        self
    }
    pub fn floats(mut self, name: &str, values: &[f32]) -> Shader {
        self.uniforms.insert(name.to_string(), Uniform::Numbers(values.to_vec()));
        self
    }
    pub fn color(mut self, name: &str, hex: &str) -> Shader {
        self.uniforms.insert(name.to_string(), Uniform::Color(hex.to_string()));
        self
    }
}

/// What a `play` stream is, so the TV offers it to the right kind of player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Media {
    /// Sound alone, such as a radio station or a book: offered to audio players first.
    Audio,
    /// Also what a kind this Lounge does not know is read as, so the rest of a plugin's answer still reads.
    #[default]
    #[serde(other)]
    Video,
}

fn is_video(media: &Media) -> bool {
    *media == Media::Video
}

/// Most headers a `play` action may hand the player, and the longest a name and its value may be together.
pub const MAX_PLAY_HEADERS: usize = 16;
pub const MAX_PLAY_HEADER_BYTES: usize = 4096;

/// What selecting an item does. The first field that is set wins, in this order: `play`,
/// `view`, `launch`, `resolve`, `search`, `sheet`, `live`. `fallback_launch` runs if `view`
/// finds no handler. An action `resolve` hands back with none of those set means the plugin
/// has done the work itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Action {
    #[serde(default)]
    pub play: Option<String>,
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub launch: Option<String>,
    #[serde(default)]
    pub resolve: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub fallback_launch: Option<String>,
    /// Title handed to the player.
    #[serde(default)]
    pub title: Option<String>,
    /// Where `play` starts, in milliseconds into the stream, for a resume point.
    #[serde(default)]
    pub start_ms: Option<i64>,
    /// Headers for the player to send when it asks for `play`, or for the TV to send each time
    /// it fetches `live`: a user agent, a referrer, a token.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// What `play` is; video unless it says otherwise.
    #[serde(default, skip_serializing_if = "is_video")]
    pub media: Media,
    /// The id of a sheet to open, which the plugin describes when asked through `lg_sheet`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The address of a still picture to show full screen and fetch again about once a
    /// second, such as a camera's. `title` names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<String>,
    /// A sentence to show once the press has worked, for something with nothing to see.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
}

/// Something the person did in Lounge to one of the plugin's items, which the plugin may want
/// its service to know.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub what: Deed,
    /// The item's `id`, as the plugin published it.
    pub item: String,
}

/// What was done to an item. One this SDK does not know reads as [Deed::Unknown].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Deed {
    /// Marked as watched, which takes it out of Continue watching until it is watched some more.
    Watched,
    /// The mark taken off again.
    Unwatched,
    /// Hidden from every row.
    Hidden,
    /// Shown again after being hidden.
    Shown,
    #[default]
    #[serde(other)]
    Unknown,
}

/// The headers of `given` that are sent on: those with a name of plain token characters and a
/// value of printable ASCII on one line, the first [MAX_PLAY_HEADERS] of them by name. A name
/// is one header however its letters are cased, and the first spelling of it is the one kept.
pub fn sound_headers(given: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
    let printable = |b: u8| b == b'\t' || (0x20..=0x7e).contains(&b);
    let mut kept: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in given {
        let sound = !name.is_empty() && name.chars().all(token) && value.bytes().all(printable) && name.len() + value.len() <= MAX_PLAY_HEADER_BYTES;
        if !sound || kept.keys().any(|k| k.eq_ignore_ascii_case(name)) {
            continue;
        }
        if kept.len() == MAX_PLAY_HEADERS {
            break;
        }
        kept.insert(name.clone(), value.clone());
    }
    kept
}

/// The headers of `given` the TV sends when it fetches a picture itself, as [sound_headers]
/// keeps them. Those that say how the request is framed or routed are the TV's own to send.
pub fn picture_headers(given: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    const OWN: [&str; 11] = ["host", "content-length", "transfer-encoding", "te", "trailer", "connection", "keep-alive", "upgrade", "expect", "range", "if-range"];
    let own = |name: &str| OWN.iter().any(|own| name.eq_ignore_ascii_case(own)) || name.to_ascii_lowercase().starts_with("proxy-");
    sound_headers(&given.iter().filter(|(name, _)| !own(name)).map(|(name, value)| (name.clone(), value.clone())).collect())
}

impl Item {
    /// The headers the TV sends when it fetches this item's pictures.
    pub fn sent_with_pictures(&self) -> BTreeMap<String, String> {
        picture_headers(&self.picture_headers)
    }

    /// A row made at a refresh, for a list only the refresh knows of: items name it in `row`
    /// by this id. With the id of a row in the manifest it gives that row this title.
    pub fn new_row(id: impl Into<String>, title: impl Into<String>) -> Item {
        Item { id: id.into(), kind: ItemKind::Row, title: title.into(), ..Default::default() }
    }

    /// This row with its tiles drawn in `style`. It says nothing on an item of another kind.
    pub fn styled(self, style: RowStyle) -> Item {
        Item { row_style: Some(style), ..self }
    }
}

/// A heading as it is shown: on one line, without characters that steer how text is drawn,
/// and with each run of spaces as one.
pub fn heading(text: &str) -> String {
    let steers = |c: char| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let shown: String = text.chars().map(|c| if steers(c) { ' ' } else { c }).collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A row as a refresh published it: one of its own making, or one of the manifest's under
/// another title or style.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PublishedRow {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<RowStyle>,
}

impl Manifest {
    /// The plugin's rows in order: the manifest's, each as `published` retitles or restyles
    /// it, then the rows `published` adds.
    pub fn rows_with(&self, published: &[PublishedRow]) -> Vec<RowSpec> {
        let named = |id: &str| published.iter().find(|row| row.id == id);
        let mut rows: Vec<RowSpec> = self
            .rows
            .iter()
            .map(|row| match named(&row.id) {
                Some(said) => RowSpec { id: row.id.clone(), title: said.title.clone(), style: said.style.unwrap_or(row.style) },
                None => row.clone(),
            })
            .collect();
        let added = published.iter().filter(|row| !self.rows.iter().any(|known| known.id == row.id));
        rows.extend(added.map(|row| RowSpec { id: row.id.clone(), title: row.title.clone(), style: row.style.unwrap_or_default() }));
        rows
    }
}

impl Action {
    pub fn play(url: impl Into<String>, title: impl Into<String>) -> Action {
        Action { play: Some(url.into()), title: Some(title.into()), ..Default::default() }
    }
    pub fn view(uri: impl Into<String>) -> Action {
        Action { view: Some(uri.into()), ..Default::default() }
    }
    pub fn launch(package: impl Into<String>) -> Action {
        Action { launch: Some(package.into()), ..Default::default() }
    }
    /// Hand `what` back to the plugin's `resolve` when the item is pressed.
    pub fn resolve(what: impl Into<String>) -> Action {
        Action { resolve: Some(what.into()), ..Default::default() }
    }
    /// Opens the app `package` when nothing on the TV handles the `view` link.
    pub fn or_launch(mut self, package: impl Into<String>) -> Action {
        self.fallback_launch = Some(package.into());
        self
    }
    /// Starts the `play` stream `ms` milliseconds in, for a resume point.
    pub fn starting_at(mut self, ms: i64) -> Action {
        self.start_ms = Some(ms);
        self
    }
    /// Adds a header to send when the stream or the live picture is asked for.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Action {
        self.headers.insert(name.into(), value.into());
        self
    }
    /// Says the stream is sound alone, so audio players are offered it first.
    pub fn audio(mut self) -> Action {
        self.media = Media::Audio;
        self
    }
    /// The headers the TV hands the player, as [sound_headers] keeps them.
    pub fn play_headers(&self) -> BTreeMap<String, String> {
        sound_headers(&self.headers)
    }
    /// The headers the TV sends when it fetches the `live` picture.
    pub fn sent_with_live(&self) -> BTreeMap<String, String> {
        picture_headers(&self.headers)
    }
    /// Open Lounge's search with `query`: for things that live in some app the plugin cannot name.
    pub fn search(query: impl Into<String>) -> Action {
        Action { search: Some(query.into()), ..Default::default() }
    }
    /// Open the sheet the plugin describes under `id`.
    pub fn sheet(id: impl Into<String>) -> Action {
        Action { sheet: Some(id.into()), ..Default::default() }
    }
    /// Show the still picture at `url` full screen, renewed about once a second.
    pub fn live(url: impl Into<String>, title: impl Into<String>) -> Action {
        Action { live: Some(url.into()), title: Some(title.into()), ..Default::default() }
    }
    /// Adds a sentence to show once the press has worked.
    pub fn said(mut self, words: impl Into<String>) -> Action {
        self.say = Some(words.into());
        self
    }
    pub fn is_empty(&self) -> bool {
        self.play.is_none() && self.view.is_none() && self.launch.is_none() && self.resolve.is_none() && self.search.is_none()
    }
    /// Whether the plugin did the work itself: there is nothing to open, here or anywhere else.
    pub fn did_the_work(&self) -> bool {
        self.is_empty() && self.sheet.is_none() && self.live.is_none()
    }
}

/// A sheet a plugin describes: a panel at the side of the screen with rows to press or step.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// A quiet note under the rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footnote: Option<String>,
    #[serde(default)]
    pub rows: Vec<SheetRow>,
}

/// What a sheet row is. A kind this Lounge does not know reads as text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SheetRowKind {
    /// OK hands `resolve` to the plugin.
    Press,
    /// Left and Right hand `down` and `up` to the plugin; OK hands `resolve`, when there is one.
    Step,
    /// OK opens the sheet named in `sheet`; Back returns.
    Open,
    /// OK turns the title into `ask`; a second OK hands `resolve` to the plugin.
    Confirm,
    /// A label over the rows that follow, with nothing to press.
    Group,
    /// Words to read.
    #[default]
    #[serde(other)]
    Text,
}

/// One row of a [Sheet]. Its `id` stays the same from one answer to the next, so focus stays on it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SheetRow {
    pub id: String,
    #[serde(default)]
    pub kind: SheetRowKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyph: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// A short value at the row's end: "60%", "On", "21°".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolve: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// What a confirm row asks before it acts: "Yes, unlock the front door".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
}

impl SheetRow {
    fn of(kind: SheetRowKind, id: impl Into<String>, title: impl Into<String>) -> SheetRow {
        SheetRow { id: id.into(), kind, title: title.into(), ..Default::default() }
    }
    pub fn press(id: impl Into<String>, title: impl Into<String>, resolve: impl Into<String>) -> SheetRow {
        SheetRow { resolve: Some(resolve.into()), ..SheetRow::of(SheetRowKind::Press, id, title) }
    }
    pub fn step(id: impl Into<String>, title: impl Into<String>, down: impl Into<String>, up: impl Into<String>) -> SheetRow {
        SheetRow { down: Some(down.into()), up: Some(up.into()), ..SheetRow::of(SheetRowKind::Step, id, title) }
    }
    pub fn open(id: impl Into<String>, title: impl Into<String>, sheet: impl Into<String>) -> SheetRow {
        SheetRow { sheet: Some(sheet.into()), ..SheetRow::of(SheetRowKind::Open, id, title) }
    }
    pub fn confirm(id: impl Into<String>, title: impl Into<String>, ask: impl Into<String>, resolve: impl Into<String>) -> SheetRow {
        SheetRow { ask: Some(ask.into()), resolve: Some(resolve.into()), ..SheetRow::of(SheetRowKind::Confirm, id, title) }
    }
    pub fn text(id: impl Into<String>, title: impl Into<String>) -> SheetRow {
        SheetRow::of(SheetRowKind::Text, id, title)
    }
    pub fn group(id: impl Into<String>, title: impl Into<String>) -> SheetRow {
        SheetRow::of(SheetRowKind::Group, id, title)
    }
    pub fn glyph(mut self, name: &str) -> SheetRow {
        self.glyph = Some(name.to_string());
        self
    }
    pub fn subtitle(mut self, words: impl Into<String>) -> SheetRow {
        self.subtitle = Some(words.into());
        self
    }
    pub fn value(mut self, words: impl Into<String>) -> SheetRow {
        self.value = Some(words.into());
        self
    }
    pub fn on(mut self, on: bool) -> SheetRow {
        self.on = Some(on);
        self
    }
    /// What OK does on a step row, such as switching the thing on or off.
    pub fn pressing(mut self, resolve: impl Into<String>) -> SheetRow {
        self.resolve = Some(resolve.into());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpRequest {
    #[serde(default = "default_method")]
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
    /// A body that is not text, as base64 with its padding. It is sent in place of `body`.
    /// Lounge 0.9.8 and older do not know it and would send nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_base64: Option<String>,
    /// 0 means the host default.
    #[serde(default)]
    pub timeout_ms: u32,
}

impl Default for HttpRequest {
    fn default() -> HttpRequest {
        HttpRequest::get("")
    }
}

fn default_method() -> String {
    "GET".to_string()
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> HttpRequest {
        HttpRequest { method: "GET".into(), url: url.into(), headers: BTreeMap::new(), body: None, body_base64: None, timeout_ms: 0 }
    }
    /// This request carrying `bytes` as its body, for a body that is not text. Lounge 0.9.8 and
    /// older cannot send one.
    pub fn with_bytes(mut self, bytes: &[u8]) -> HttpRequest {
        self.body = None;
        self.body_base64 = Some(base64_encode(bytes));
        self
    }
    /// The body as the bytes that are sent.
    pub fn body_bytes(&self) -> Vec<u8> {
        match &self.body_base64 {
            Some(b64) => base64_decode(b64),
            None => self.body.clone().unwrap_or_default().into_bytes(),
        }
    }
    pub fn header(mut self, k: &str, v: &str) -> HttpRequest {
        self.headers.insert(k.to_string(), v.to_string());
        self
    }
}

/// A response body is text when it is valid UTF-8, otherwise base64 in `body_base64`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub body_base64: Option<String>,
}

impl HttpResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The value of a response header, whatever case its name is written in. The TV hands
    /// header names over in lower case, and one sent more than once with its values joined.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    pub fn bytes(&self) -> Vec<u8> {
        match &self.body_base64 {
            Some(b64) => base64_decode(b64),
            None => self.body.clone().into_bytes(),
        }
    }
}

/// What a request may ask beside what [HttpRequest] holds, as two more fields of its JSON.
/// Lounge 1.1.1 and older read past both and answer with the whole body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InPieces {
    /// The answer's body is not sent with it. It is read a piece at a time with
    /// [PIECE_SETTING], and the answer says so with `"in_pieces": true`.
    #[serde(default)]
    pub in_pieces: bool,
    /// A body that is a gzip file is handed over unpacked.
    #[serde(default)]
    pub unpacked: bool,
    /// Each piece is handed over as soon as the server has sent some of it, for an answer that
    /// is read while it is written. Lounge 1.2.5 and older read past it and fill every piece.
    #[serde(default, skip_serializing_if = "is_false")]
    pub as_it_comes: bool,
}

/// The setting key that returns the next piece of the answer the call is reading in pieces.
/// The first byte says what follows: [PIECE_MORE], [PIECE_END] or [PIECE_FAILED].
pub const PIECE_SETTING: &str = "$piece";

/// Leads a piece of the body, of up to [PIECE_BYTES].
pub const PIECE_MORE: u8 = b'+';
/// Stands alone once the whole body has been handed over.
pub const PIECE_END: u8 = b'.';
/// Leads the reason the body stopped short, in English.
pub const PIECE_FAILED: u8 = b'!';
/// The most bytes of the body one piece holds.
pub const PIECE_BYTES: usize = 64 * 1024;
/// What a piece's failure says, in English, once a call has been handed all the bytes it may
/// read in pieces. A plugin may look for it.
pub const PIECES_SPENT: &str = "all it may read in pieces in one call";

/// The setting a plugin reads for the address of its sign-in landing page on the TV. A phone on
/// the TV's network sent there lands on a page that says the sign-in is done. There is no address
/// while the phone companion is off.
pub const CALLBACK_SETTING: &str = "$callback";

/// The setting key that returns the tag of the language Lounge is shown in, such as `de` or
/// `pt-BR`. Nothing on a TV whose Lounge predates translations, which means English.
pub const LOCALE_SETTING: &str = "$locale";

/// The setting key that returns the version of the Lounge the plugin runs on, such as `1.2.0`.
/// Nothing on Lounge 0.9.8 and older.
pub const LOUNGE_SETTING: &str = "$lounge";

/// The setting key that returns how far the TV's clock is from UTC now, in minutes, such as
/// `600` or `-300`. Nothing on Lounge 0.9.8 and older.
pub const UTC_OFFSET_SETTING: &str = "$utc_offset";

/// The setting key that returns when the TV's clock next changes for daylight saving and how
/// far it is from UTC from then on, as epoch milliseconds and minutes with a space between,
/// such as `1767456000000 600`. Nothing where the clock never changes, and on Lounge 1.0.1 and
/// older.
pub const NEXT_UTC_OFFSET_SETTING: &str = "$utc_offset_next";

/// The setting key that returns which clock the TV shows, `24` or `12`. Nothing until the TV
/// has said, and on Lounge 1.0.1 and older.
pub const CLOCK_SETTING: &str = "$clock";

/// The setting key that returns the device's tier, `a`, `b` or `c`, where `c` is the least
/// able. Nothing on Lounge 0.9.8 and older.
pub const TIER_SETTING: &str = "$tier";

/// The setting key that returns the ids of the plugin's own rows the person keeps off the home,
/// as a JSON array of strings, such as `["room:kitchen"]`. Nothing on Lounge 0.9.8 and older.
pub const HIDDEN_ROWS_SETTING: &str = "$hidden_rows";

/// The setting key that returns 32 bytes of chance as 64 hex characters, new at every read.
/// Nothing on Lounge 0.9.8 and older.
pub const RANDOM_SETTING: &str = "$random";

/// The setting key that returns which of the manifest's first sixteen `for_apps` are on the TV,
/// as a JSON array of package names in the manifest's order, such as
/// `["org.jellyfin.androidtv"]`. Nothing is said of any other app. Nothing on Lounge 1.0.3 and older.
pub const APPS_SETTING: &str = "$apps";

/// The setting key a plugin reads to tell the TV the words of the answer it is writing, which
/// follow the key, as in `$said:It is 14 degrees`: all of them so far each time, and none to
/// take them back. It returns nothing. Lounge 1.2.5 and older take no notice.
pub const SAID_SETTING: &str = "$said:";

/// The most bytes of words that may follow [SAID_SETTING], which keeps the key within the
/// longest the TV reads.
pub const SAID_BYTES: usize = 250;

mod zone;
pub use zone::{is_zone_name, zone_span, ZoneClock, ZONE_ASKS, ZONE_CHANGES, ZONE_NAME_BYTES, ZONE_SETTING};

/// What a fetch's error says, in English, when the server took too long. A plugin may look for it.
pub const TOO_SLOW: &str = "took too long to answer";

/// What a failure to read a body says, in English, of a gzip file that does not unpack. A
/// plugin may look for it.
pub const NOT_UNPACKED: &str = "sent a file that could not be unpacked";

/// What a fetch's error says, in English, of a host the manifest does not let the plugin reach.
pub const OFF_THE_LIST: &str = "isn't on its allow list";

/// The key the query of that landing page is kept under, for the plugin to read and delete.
pub const CALLBACK_KEY: &str = "callback";

/// The key of a plugin's store under which it keeps a sentence for its page, for something the
/// person should know though the refresh worked. Lounge 1.0.6 and older show nothing of it.
pub const NOTE_KEY: &str = "$note";

/// The most of a landing page's query that is kept.
pub const MAX_CALLBACK_BYTES: usize = 2048;

/// Something a plugin waits on the person for before it can go on, such as a sign-in on their
/// phone. The TV shows it as a step to take, not as a failure.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    /// The whole instruction as one sentence, for the log and for a surface that shows only text.
    pub say: String,
    /// The address to open on a phone, with or without its scheme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The code to enter there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// What to do once the page is open, when it is more than entering the code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Whether the step finishes somewhere else, as a sign-in does. The TV then refreshes the
    /// plugin every few seconds for a while, to notice by itself when it is done.
    #[serde(default, skip_serializing_if = "is_false")]
    pub watch: bool,
    /// The key in the plugin's store that holds the code. With it the person can ask for a new
    /// code: the TV deletes the key and refreshes the plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_key: Option<String>,
}

/// Result of a plugin call, as JSON: `{"ok": ...}`, `{"err": "..."}`, or from a refresh
/// `{"ask": {...}}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Outcome<T> {
    #[serde(rename = "ok")]
    Ok(T),
    #[serde(rename = "err")]
    Err(String),
    #[serde(rename = "ask")]
    Ask(Ask),
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// What a plugin is told of a request too large for the host to read.
pub const REQUEST_TOO_LARGE: &str = "The request is larger than the 1 MB a plugin may send.";

/// Stands in what a plugin is told of any fetch that failed over the server's certificate. It is
/// how the TLS library words it, so a Lounge that says nothing else of certificates has it too.
pub const UNTRUSTED_CERTIFICATE: &str = "invalid peer certificate";

/// Whether `text` is base64 as [base64_encode] writes it: its own alphabet in fours, padded
/// at the end and nowhere else.
pub fn is_base64(text: &str) -> bool {
    let data = text.trim_end_matches('=');
    text.len() % 4 == 0 && text.len() - data.len() <= 2 && data.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn base64_decode(s: &str) -> Vec<u8> {
    fn val(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let Some(v) = val(c) else { continue };
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_later_lounge_sends_is_read_and_not_refused() {
        // A role this build has no name for, and a uniform of a kind it does not know.
        let message: ChatMessage = serde_json::from_str(r#"{"role":"developer","text":"Be brief."}"#).unwrap();
        assert_eq!(message.role, ChatRole::Other);
        let shader: Shader = serde_json::from_str(r##"{"source":"half4 main(float2 p){return half4(0);}","uniforms":{"speed":1.5,"on":true,"tint":"#FFA86B","at":[1,2]}}"##).unwrap();
        assert_eq!(shader.uniforms.keys().collect::<Vec<_>>(), ["at", "speed", "tint"]);
        let answer = HttpResponse { status: 200, headers: [("etag".to_string(), "v1".to_string())].into_iter().collect(), ..Default::default() };
        assert_eq!((answer.header("ETag"), answer.header("Etag"), answer.header("age")), (Some("v1"), Some("v1"), None));
    }

    #[test]
    fn allow_list_entries_must_be_hosts() {
        let check = |h: &str| Manifest { id: "tv.example.p".into(), name: "P".into(), version: "1".into(), fetch_hosts: vec![h.into()], ..Default::default() }.validate();
        for good in ["*", "local-network", "localhost", "127.0.0.1", "[::1]", "api.example.com", "*.example.com", "*.ytimg.com"] {
            assert!(check(good).is_ok(), "{good}");
        }
        for bad in ["*.", "*.com", "*.1", "*.0.1", "http://a.example", "a.example:8080", "a.example/path", "a..example", "example.", "-a.example", "10.0.0"] {
            assert!(check(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_secret_url_is_kept_like_a_password() {
        let k: SettingKind = serde_json::from_str("\"secret_url\"").unwrap();
        assert_eq!(k, SettingKind::SecretUrl);
        assert_eq!(serde_json::to_string(&k).unwrap(), "\"secret_url\"");
        assert!(k.is_secret() && SettingKind::Password.is_secret() && !SettingKind::Url.is_secret());
    }

    #[test]
    fn pack_roundtrip() {
        let v = pack(0xdead_beef, 42);
        assert_eq!(unpack(v), (0xdead_beef, 42));
        assert_eq!(unpack(0), (0, 0));
    }

    #[test]
    fn base64_roundtrip() {
        for s in ["", "a", "ab", "abc", "hello, world"] {
            assert_eq!(base64_decode(&base64_encode(s.as_bytes())), s.as_bytes());
        }
        assert_eq!(base64_encode(b"abc"), "YWJj");
        for (text, sound) in [("", true), ("YWJj", true), ("YWI=", true), ("YQ==", true), ("YQ=", false), ("YWJ", false), ("YW-_", false), ("Y Q==", false), ("=YWJ", false), ("YQ===", false)] {
            assert_eq!(is_base64(text), sound, "{text:?}");
        }
    }

    #[test]
    fn manifest_hosts() {
        let m = Manifest { fetch_hosts: vec!["api.example.com".into(), "*.cdn.net".into()], ..Default::default() };
        assert!(m.allows_host("api.example.com"));
        assert!(m.allows_host("img.cdn.net"));
        assert!(!m.allows_host("evil.com"));
        assert!(Manifest { fetch_hosts: vec!["*".into()], ..Default::default() }.allows_host("anything"));
    }

    #[test]
    fn settings_and_the_home_network_in_the_allow_list() {
        let m = Manifest { fetch_hosts: vec!["$server".into(), "*".into(), "*.cdn.net".into(), "api.example.com".into(), "nas.local".into(), "10.0.0.9".into()], ..Default::default() };
        let setting = |k: &str| (k == "server").then(|| "http://jf.example.org:8096/".to_string());
        assert!(m.allows_host_with("jf.example.org", &setting));
        // A link pasted without its scheme is read by its own host, not by one further along.
        for carried in ["provider.example/list?u=http://127.0.0.1/", "provider.example/a/http://127.0.0.1/", "provider.example#http://127.0.0.1/"] {
            assert_eq!(host_in_setting(carried).as_deref(), Some("provider.example"), "{carried}");
        }
        assert_eq!(host_of("HTTP://User:p@[::1]:8096/a?b=http://x/"), Some("::1".into()));
        // A key is looked up as it is written, capitals and all.
        let cased = Manifest { fetch_hosts: vec!["$plexServer".into()], ..Default::default() };
        assert!(cased.allows_host_with("NAS.lan", &|k| (k == "plexServer").then(|| "http://nas.lan:32400".to_string())));
        // The server the person gave may be anywhere; of the plugin's own names, only local ones.
        assert_eq!(m.home_hosts(&setting), vec!["10.0.0.9", "jf.example.org", "nas.local"]);
        // A server typed without its scheme names its host all the same.
        assert_eq!(m.home_hosts(&|_| Some("192.168.0.10:8096".into())), vec!["10.0.0.9", "192.168.0.10", "nas.local"]);
        // A setting that lists several servers names each of them.
        let pcs = |_: &str| Some("gaming-pc, 192.168.0.50:47989 http://[fd00::5]/".to_string());
        assert_eq!(m.home_hosts(&pcs), vec!["10.0.0.9", "192.168.0.50", "fd00::5", "gaming-pc", "nas.local"]);
        let listed = Manifest { fetch_hosts: vec!["$server".into()], ..Default::default() };
        assert!(listed.allows_host_with("fd00::5", &pcs) && listed.allows_host_with("gaming-pc", &pcs) && !listed.allows_host_with("other", &pcs));
        assert_eq!(hosts_in_setting("  "), Vec::<String>::new());
        assert_eq!(hosts_in_setting("nas.local，192.168.0.50"), ["192.168.0.50", "nas.local"]);
        assert!(m.home_hosts(&|_| None).iter().all(|h| h != "*"));

        let tuner = Manifest { fetch_hosts: vec![LOCAL_NETWORK.into()], ..Default::default() };
        assert!(tuner.allows_host("192.168.0.20") && tuner.allows_host("hdhr.local") && tuner.allows_host("fd00::5") && tuner.allows_host("tuner"));
        assert!(!tuner.allows_host("8.8.8.8") && !tuner.allows_host("evil.example"));
        assert!(tuner.reaches_local_network() && !m.reaches_local_network());
    }

    #[test]
    fn home_network_addresses() {
        for ip in ["10.1.2.3", "172.16.0.1", "192.168.1.1", "100.64.0.1", "169.254.1.1", "fd12::1", "fe80::1", "::ffff:192.168.1.1"] {
            assert!(is_local_network(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.128.0.1", "172.32.0.1", "2001:4860::8888"] {
            assert!(!is_local_network(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn manifest_validation() {
        let mut m = Manifest { id: "tv.lounge.iptv".into(), name: "IPTV".into(), version: "1.0".into(), ..Default::default() };
        assert!(m.validate().is_ok());
        m.id = "Bad Id".into();
        assert!(m.validate().is_err());
        let unknown = Manifest { id: "tv.lounge.iptv".into(), name: "IPTV".into(), version: "1.0".into(), fetch_hosts: vec!["$server".into()], ..Default::default() };
        assert!(unknown.validate().is_err());
        // An app is named by its package.
        let with_apps = |apps: &[&str]| Manifest { id: "tv.lounge.plex".into(), name: "Plex".into(), version: "1.0".into(), for_apps: apps.iter().map(|a| a.to_string()).collect(), ..Default::default() };
        assert!(with_apps(&["com.plexapp.android", "tv.emby_two.app"]).validate().is_ok());
        assert!(with_apps(&["Plex"]).validate().is_err());
        assert!(with_apps(&["com.plex app"]).validate().is_err());
        // A secret is sent to an address setting, and both must be settings of those kinds.
        let two = |secret: &str, address: &str| {
            let setting = |key: &str, kind| SettingSpec { key: key.into(), label: key.into(), kind, ..Default::default() };
            Manifest {
                id: "tv.lounge.arr".into(),
                name: "Arr".into(),
                version: "1.0".into(),
                settings: vec![setting("sonarr", SettingKind::Url), setting("sonarr_key", SettingKind::Password), setting("days", SettingKind::Number)],
                sent_to: [(secret.to_string(), address.to_string())].into_iter().collect(),
                ..Default::default()
            }
        };
        assert!(two("sonarr_key", "sonarr").validate().is_ok());
        assert!(two("days", "sonarr").validate().is_err());
        assert!(two("sonarr_key", "days").validate().is_err());
        assert!(two("sonarr_key", "missing").validate().is_err());
    }
}

#[cfg(test)]
mod play_tests {
    use super::*;

    #[test]
    fn a_play_action_says_its_headers_and_kind_only_when_it_has_them() {
        let plain = Action::play("http://a/1", "A film");
        assert_eq!(serde_json::to_value(&plain).unwrap().as_object().unwrap().get("headers"), None);
        assert_eq!(serde_json::to_value(&plain).unwrap().as_object().unwrap().get("media"), None);
        let radio = Action::play("http://a/live", "A station").header("User-Agent", "Lounge").audio();
        let json = serde_json::to_string(&radio).unwrap();
        assert!(json.contains(r#""headers":{"User-Agent":"Lounge"}"#) && json.contains(r#""media":"audio""#), "{json}");
        assert_eq!(serde_json::from_str::<Action>(&json).unwrap(), radio);
        // An action written before either existed reads as video with no headers.
        let old: Action = serde_json::from_str(r#"{"play":"http://a/1","title":"A film"}"#).unwrap();
        assert_eq!((old.media, old.headers.len()), (Media::Video, 0));
        // A kind this Lounge does not know, or one in another case, reads as video and fails nothing.
        for kind in ["hologram", "Audio", ""] {
            let newer: Action = serde_json::from_str(&format!(r#"{{"play":"http://a/1","media":"{kind}"}}"#)).unwrap();
            assert_eq!(newer.media, Media::Video, "{kind}");
        }
    }

    #[test]
    fn a_picture_s_headers_leave_the_request_s_own_to_the_tv() {
        let named = |names: &[&str]| Item { picture_headers: names.iter().map(|name| (name.to_string(), "v".to_string())).collect(), ..Default::default() };
        let item = named(&["X-Api-Key", "Authorization", "Host", "content-length", "Transfer-Encoding", "Range", "Connection", "Proxy-Authorization", "Bad name"]);
        assert_eq!(item.sent_with_pictures().into_keys().collect::<Vec<_>>(), ["Authorization", "X-Api-Key"]);
        assert!(Item::default().sent_with_pictures().is_empty());
    }

    #[test]
    fn only_well_formed_headers_reach_the_player() {
        let action = Action::play("http://a/1", "A")
            .header("User-Agent", "Lounge/1.0 (TV)")
            .header("Referer", "https://example.com/watch?v=1")
            .header("X-Token", "")
            .header("Bad name", "x")
            .header("", "x")
            .header("X-Split", "one\r\nInjected: two")
            .header("X-Accent", "caf\u{e9}")
            .header("X-Break", "a\u{2028}b")
            .header("X-Long", "v".repeat(MAX_PLAY_HEADER_BYTES));
        let kept: Vec<String> = action.play_headers().into_keys().collect();
        assert_eq!(kept, ["Referer", "User-Agent", "X-Token"]);
        let many = (0..40).fold(Action::play("http://a/1", "A"), |a, n| a.header(format!("X-{n:02}"), "v"));
        assert_eq!(many.play_headers().len(), MAX_PLAY_HEADERS);
        // The same header in two cases is sent once.
        let twice = Action::play("http://a/1", "A").header("User-Agent", "One").header("user-agent", "Two").header("REFERER", "https://a/");
        let sent: Vec<(String, String)> = twice.play_headers().into_iter().collect();
        assert_eq!(sent, [("REFERER".to_string(), "https://a/".to_string()), ("User-Agent".to_string(), "One".to_string())]);
    }
}

#[cfg(test)]
mod shader_tests {
    use super::*;

    #[test]
    fn uniforms_take_numbers_lists_and_colours() {
        let item: Item = serde_json::from_str(r##"{"id": "smoke", "kind": "screensaver", "title": "Smoke",
            "shader": {"source": "half4 main(float2 p) { return half4(1); }", "uniforms": {"speed": 0.5, "drift": [0.1, 0.2], "smoke": "#C8B8A0"}}}"##).unwrap();
        assert_eq!(item.kind, ItemKind::Screensaver);
        let shader = item.shader.unwrap();
        assert_eq!(shader.uniforms["speed"], Uniform::Number(0.5));
        assert_eq!(shader.uniforms["drift"], Uniform::Numbers(vec![0.1, 0.2]));
        assert_eq!(shader.uniforms["smoke"], Uniform::Color("#C8B8A0".into()));
        let built = Shader::new("x").float("speed", 0.5).floats("drift", &[0.1, 0.2]).color("smoke", "#C8B8A0");
        assert_eq!(serde_json::to_value(&built).unwrap()["uniforms"]["drift"], serde_json::json!([0.1f32, 0.2f32]));
        assert!(serde_json::to_string(&Item::default()).unwrap().find("shader").is_none());
    }
}

#[cfg(test)]
mod id_tests {
    use super::valid_plugin_id;

    #[test]
    fn plugin_ids_are_directory_safe() {
        assert!(valid_plugin_id("tv.lounge.iptv"));
        assert!(valid_plugin_id("acme-media.jellyfin2"));
        for bad in ["", ".", "..", "a", "tv..lounge", ".lounge", "lounge.", "Tv.lounge", "tv/lounge", "tv.lou nge"] {
            assert!(!valid_plugin_id(bad), "{bad:?} accepted");
        }
    }
}

#[cfg(test)]
mod control_tests {
    use super::*;

    /// A glyph named here and drawn nowhere would show as a plain ring, and one the two
    /// screens drew differently would not be one glyph.
    #[test]
    fn every_glyph_is_drawn_the_same_on_the_tv_and_on_the_phone() {
        let read = |path: &str| std::fs::read_to_string(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap_or_else(|e| panic!("{path}: {e}"));
        let tv = read("android/core/design/src/main/kotlin/tv/lounge/design/Glyphs.kt");
        let phone = read("companion/src/lib/Icon.svelte");
        for name in GLYPHS {
            let drawn = tv.lines().find(|line| line.contains(&format!("\"{name}\" to listOf("))).unwrap_or_else(|| panic!("the TV does not draw {name}"));
            let on_phone = phone.lines().find(|line| line.starts_with(&format!("    {name}: ["))).unwrap_or_else(|| panic!("the phone does not draw {name}"));
            let paths: Vec<&str> = drawn.split("Shape(\"").skip(1).filter_map(|shape| shape.split('"').next()).collect();
            assert!(!paths.is_empty(), "{name} has no shapes");
            for path in paths {
                assert!(on_phone.contains(&format!("d: '{path}'")), "the phone draws {name} differently: {path}");
            }
        }
    }

    fn manifest(hosts: &[&str], seconds: u32) -> Manifest {
        Manifest {
            id: "tv.example.home".into(),
            name: "Home".into(),
            version: "1".into(),
            fetch_hosts: hosts.iter().map(|h| h.to_string()).collect(),
            refresh_minutes: 5,
            refresh_seconds: seconds,
            settings: vec![SettingSpec { key: "server".into(), label: "Server".into(), kind: SettingKind::Url, required: true, help: None, default: None, ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn an_svg_is_drawn_when_it_is_small_and_declares_nothing() {
        let svg = r#"<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg"><circle r="4"/></svg>"#;
        assert!(drawable_vector(svg.as_bytes()));
        assert!(drawable_vector(format!(r#"<?xml version="1.0"?>{svg}"#).as_bytes()));
        // What grows without end is declared in a document type, whatever its case.
        assert!(!drawable_vector(format!(r#"<!DOCTYPE svg [<!ENTITY a "aa">]>{svg}"#).as_bytes()));
        assert!(!drawable_vector(format!(r#"<?xml version="1.0"?><!doctype svg>{svg}"#).as_bytes()));
        // Nor is a page, a picture of another kind, one too large or one whose tag comes late.
        assert!(!drawable_vector(b"<html><body></body></html>"));
        assert!(!drawable_vector(b"\x89PNG\r\n"));
        assert!(!drawable_vector(format!(" {svg}").as_bytes()));
        assert!(!drawable_vector(format!("{svg}{}", " ".repeat(MAX_VECTOR_BYTES)).as_bytes()));
        assert!(!drawable_vector(format!("<!--{}-->{svg}", "-".repeat(1024)).as_bytes()));
    }

    #[test]
    fn an_older_answer_reads_without_the_new_fields() {
        let item: Item = serde_json::from_str(r#"{"id": "a", "title": "A"}"#).unwrap();
        assert_eq!((item.glyph, item.on, item.tint, item.row_style, item.more, item.wrap_title, item.beside_clock), (None, None, None, None, None, false, None));
        let written = serde_json::to_string(&Item::default()).unwrap();
        for field in ["glyph", "\"on\"", "tint", "row_style", "more", "wrap_title", "beside_clock"] {
            assert!(!written.contains(field), "{field} is written when unset");
        }
        let action: Action = serde_json::from_str(r#"{"resolve": "x"}"#).unwrap();
        assert_eq!((action.sheet, action.live, action.say), (None, None, None));
        assert!(serde_json::from_str::<Manifest>(r#"{"id": "tv.example.a", "name": "A", "version": "1"}"#).unwrap().refresh_seconds == 0);
    }

    #[test]
    fn a_press_that_opens_a_sheet_or_a_picture_is_not_done() {
        assert!(Action::default().did_the_work());
        assert!(Action::default().said("Movie time set").did_the_work());
        assert!(!Action::sheet("room:kitchen").did_the_work());
        assert!(!Action::live("http://ha/camera.jpg", "Porch").did_the_work());
        assert!(!Action::launch("org.example").did_the_work());
    }

    #[test]
    fn the_builders_set_their_fields_and_nothing_else() {
        let handed_back = Action::resolve("station:42");
        assert_eq!(handed_back, Action { resolve: Some("station:42".into()), ..Default::default() });
        assert_eq!(handed_back.resolve.as_deref(), Some("station:42"));
        let deep = Action::view("app://film/42").or_launch("com.example.app");
        assert_eq!(deep, Action { view: Some("app://film/42".into()), fallback_launch: Some("com.example.app".into()), ..Default::default() });
        let resumed = Action::play("http://a/1", "A").starting_at(540_000);
        assert_eq!(resumed, Action { start_ms: Some(540_000), ..Action::play("http://a/1", "A") });
    }

    #[test]
    fn seconds_hold_only_on_the_home_network() {
        let at = |value: &'static str| move |key: &str| (key == "server").then(|| value.to_string());
        let m = manifest(&["$server"], 30);
        assert_eq!(m.refresh_every_ms(&at("http://192.168.0.20:8123")), 30_000);
        assert_eq!(m.refresh_every_ms(&at("homeassistant.local:8123")), 30_000);
        assert_eq!(m.refresh_every_ms(&at("http://nas:8123")), 30_000);
        // A public name, an unset address and a wildcard all fall back to the minutes.
        assert_eq!(m.refresh_every_ms(&at("https://example.ui.nabu.casa")), 300_000);
        assert_eq!(m.refresh_every_ms(&|_| None), 300_000);
        assert_eq!(manifest(&["$server", "*"], 30).refresh_every_ms(&at("http://192.168.0.20")), 300_000);
        assert_eq!(manifest(&["$server", "image.tmdb.org"], 30).refresh_every_ms(&at("http://192.168.0.20")), 300_000);
        assert_eq!(manifest(&["$server", "127.0.0.1", LOCAL_NETWORK], 30).refresh_every_ms(&at("http://192.168.0.20")), 30_000);
        // The floor is fifteen seconds, and no seconds means the minutes.
        assert_eq!(manifest(&["$server"], 2).refresh_every_ms(&at("http://192.168.0.20")), 15_000);
        assert_eq!(manifest(&["$server"], 0).refresh_every_ms(&at("http://192.168.0.20")), 300_000);
    }

    #[test]
    fn a_sheet_row_of_an_unknown_kind_reads_as_text() {
        let sheet: Sheet = serde_json::from_str(r#"{"title": "Kitchen", "rows": [
            {"id": "a", "kind": "step", "title": "Lamp", "value": "60%", "down": "d", "up": "u", "resolve": "t"},
            {"id": "b", "kind": "dial", "title": "Oven"},
            {"id": "c", "title": "Plain"}]}"#).unwrap();
        assert_eq!(sheet.rows.iter().map(|r| r.kind).collect::<Vec<_>>(), [SheetRowKind::Step, SheetRowKind::Text, SheetRowKind::Text]);
        let built = SheetRow::step("a", "Lamp", "d", "u").pressing("t").value("60%");
        assert_eq!(built, sheet.rows[0]);
        let confirm = SheetRow::confirm("u", "Unlock", "Yes, unlock the front door", "unlock:lock.front");
        assert_eq!((confirm.kind, confirm.ask.as_deref(), confirm.resolve.as_deref()), (SheetRowKind::Confirm, Some("Yes, unlock the front door"), Some("unlock:lock.front")));
    }

    #[test]
    fn the_glyph_names_are_in_order_and_once_each() {
        let mut sorted = GLYPHS.to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted, GLYPHS);
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    fn manifest(json: &str) -> Manifest {
        serde_json::from_str(json).unwrap()
    }

    /// A PNG's opening bytes for a picture of this size, which is all the check reads.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0]);
        bytes
    }

    #[test]
    fn versions_compare_number_by_number() {
        assert!(version_older("0.9.8", "0.9.10"));
        assert!(version_older("0.9", "0.9.1"));
        assert!(!version_older("1.0", "1.0.0"));
        assert!(!version_older("1.2.0", "1.1.9"));
        assert!(!version_older("nightly", "1.0"));
    }

    #[test]
    fn a_plugin_says_the_oldest_lounge_it_runs_on() {
        let plugin = manifest(r#"{"id":"tv.example.new","name":"New","version":"1","min_lounge":"1.2"}"#);
        assert_eq!(plugin.validate(), Ok(()));
        assert_eq!(plugin.needs_newer_than("1.1.9"), Some(NeedsNewer::Version("1.2".into())));
        assert_eq!(plugin.needs_newer_than("1.2.0"), None);
        assert_eq!(plugin.needs_newer_than("2.0"), None);
        assert_eq!(manifest(r#"{"id":"tv.example.any","name":"Any","version":"1"}"#).needs_newer_than("0.1"), None);
        for bad in ["", "1.x", "v1.2", "1..2", "latest", "1.2.3.4.5", "99999999999999999999", "1.2-beta"] {
            let plugin = Manifest { min_lounge: Some(bad.into()), ..plugin.clone() };
            assert!(plugin.validate().is_err(), "{bad}");
        }
    }

    #[test]
    fn a_plugin_names_the_keys_that_hold_its_sign_in() {
        let plain = manifest(r#"{"id":"tv.example.new","name":"New","version":"1"}"#);
        assert!(plain.sign_in_keys.is_empty() && !serde_json::to_string(&plain).unwrap().contains("sign_in_keys"));
        let plugin = manifest(r#"{"id":"tv.example.new","name":"New","version":"1","sign_in_keys":["token","servers"]}"#);
        assert_eq!((plugin.validate(), plugin.sign_in_keys.len()), (Ok(()), 2));
        assert!(serde_json::to_string(&plugin).unwrap().contains(r#""sign_in_keys":["token","servers"]"#));
        let naming = |keys: Vec<String>| Manifest { sign_in_keys: keys, ..plain.clone() }.validate();
        assert_eq!(naming((0..MAX_SIGN_IN_KEYS).map(|n| format!("key{n}")).collect()), Ok(()));
        assert!(naming((0..=MAX_SIGN_IN_KEYS).map(|n| format!("key{n}")).collect()).is_err());
        for bad in [vec![String::new()], vec!["token".into(), "token".into()], vec!["k".repeat(MAX_SIGN_IN_KEY_BYTES + 1)]] {
            assert!(naming(bad.clone()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn what_a_later_lounge_added_is_read_without_failing() {
        let plugin = manifest(
            r#"{"id":"tv.example.new","name":"New","version":"1","kinds":["content","hologram"],
                "rows":[{"id":"r","title":"Row","style":"carousel"}],"some_later_field":true}"#,
        );
        assert_eq!(plugin.kinds, [Kind::Content, Kind::Unknown]);
        assert_eq!(plugin.rows[0].style, RowStyle::Landscape);
        assert_eq!(plugin.needs_newer_than("0.1"), None);
        let items: Vec<Item> = serde_json::from_str(r#"[{"id":"a","kind":"hologram","title":"A"},{"id":"b","title":"B"}]"#).unwrap();
        assert_eq!((items[0].kind, items[1].kind), (ItemKind::Unknown, ItemKind::Program));
        // A setting it cannot draw is one the person cannot fill in, so the plugin waits for a newer Lounge.
        let plugin = manifest(r#"{"id":"tv.example.new","name":"New","version":"1","settings":[{"key":"k","label":"L","kind":"colour"}]}"#);
        assert_eq!(plugin.settings[0].kind, SettingKind::Unknown);
        assert_eq!(plugin.needs_newer_than("99.0"), Some(NeedsNewer::Unnamed));
    }

    #[test]
    fn a_refresh_s_rows_follow_the_manifest_s_and_may_retitle_them() {
        let plugin = manifest(r#"{"id":"tv.example.lists","name":"Lists","version":"1","rows":[{"id":"here","title":"This room","style":"compact"},{"id":"new","title":"New"}]}"#);
        assert_eq!(plugin.rows_with(&[]), plugin.rows);
        let row: Item = serde_json::from_str(r#"{"id":"list:7","kind":"row","title":"Noir","row_style":"poster"}"#).unwrap();
        assert_eq!(row, Item::new_row("list:7", "Noir").styled(RowStyle::Poster));
        let published = [
            PublishedRow { id: "list:7".into(), title: "Noir".into(), style: Some(RowStyle::Poster) },
            PublishedRow { id: "here".into(), title: "Den".into(), style: None },
            PublishedRow { id: "list:9".into(), title: "Westerns".into(), style: None },
        ];
        let rows: Vec<(String, String, RowStyle)> = plugin.rows_with(&published).into_iter().map(|r| (r.id, r.title, r.style)).collect();
        let row = |id: &str, title: &str, style| (id.to_string(), title.to_string(), style);
        assert_eq!(rows, [row("here", "Den", RowStyle::Compact), row("new", "New", RowStyle::Landscape), row("list:7", "Noir", RowStyle::Poster), row("list:9", "Westerns", RowStyle::Landscape)]);
    }

    #[test]
    fn a_choice_offers_options_and_a_number_may_have_bounds() {
        let with = |setting: serde_json::Value| manifest(&serde_json::json!({"id": "tv.example.set", "name": "Set", "version": "1", "settings": [setting]}).to_string());
        let units = serde_json::json!({"key": "units", "label": "Units", "kind": "choice", "default": "c", "options": [{"value": "c", "label": "Celsius"}, {"value": "f", "label": "Fahrenheit"}]});
        let plugin = with(units.clone());
        assert_eq!(plugin.validate(), Ok(()));
        let spec = &plugin.settings[0];
        assert_eq!((spec.kept("f"), spec.kept("k"), spec.kept("")), (Some("f".into()), None, None));
        assert!(plugin.shown_texts().ends_with(&["Units", "Celsius", "Fahrenheit"]));
        let changed = |field: &str, value: serde_json::Value| {
            let mut setting = units.clone();
            setting[field] = value;
            with(setting).validate()
        };
        assert!(changed("default", serde_json::json!("k")).unwrap_err().contains("its default is the value of one of its options"));
        assert!(changed("default", serde_json::Value::Null).is_err());
        assert!(changed("options", serde_json::json!([{"value": "c", "label": "Celsius"}])).unwrap_err().contains("from 2 to 24"));
        assert!(changed("options", serde_json::json!([{"value": "c", "label": "Celsius"}, {"value": "c", "label": "Again"}])).is_err());
        assert!(changed("options", serde_json::json!([{"value": "c", "label": "Celsius"}, {"value": "f", "label": " "}])).is_err());
        assert!(changed("kind", serde_json::json!("text")).unwrap_err().contains("only a choice takes"));
        assert!(changed("required", serde_json::json!(true)).unwrap_err().contains("not marked required"));
        // A value the TV could never store, or a label too long for its row, is turned away.
        for (value, label) in [(" c", "Celsius"), ("c\n", "Celsius"), ("c", "Two\nlines"), ("c", "A label that runs on far past the width of a row")] {
            let options = serde_json::json!([{"value": value, "label": label}, {"value": "f", "label": "Fahrenheit"}]);
            let mut setting = units.clone();
            setting["options"] = options;
            setting["default"] = serde_json::json!("f");
            assert!(with(setting).validate().unwrap_err().contains("not one line of plain text"), "{value:?} {label:?}");
        }
        assert!(changed("min", serde_json::json!(1)).unwrap_err().contains("only a number takes"));

        let days = |more: serde_json::Value| {
            let mut setting = serde_json::json!({"key": "days", "label": "Days", "kind": "number"});
            setting.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            with(setting)
        };
        let bounded = days(serde_json::json!({"min": 1, "max": 14, "default": "7"}));
        assert_eq!(bounded.validate(), Ok(()));
        let spec = &bounded.settings[0];
        assert_eq!((spec.kept(" 10 "), spec.kept("0"), spec.kept("99.5"), spec.kept("soon"), spec.kept("NaN")), (Some("10".into()), Some("1".into()), Some("14".into()), None, None));
        // However it was written, it is kept as a plain number, and keeping it again changes nothing.
        for (written, kept) in [("7.0", "7"), ("1e1", "10"), ("+5", "5"), ("007", "7"), ("2.50", "2.5"), ("1e400", ""), ("5d", "")] {
            assert_eq!(spec.kept(written), Some(kept.to_string()).filter(|k| !k.is_empty()), "{written}");
            assert_eq!(spec.kept(kept), Some(kept.to_string()).filter(|k| !k.is_empty()));
        }
        assert_eq!(days(serde_json::json!({"min": -5, "max": 5})).settings[0].kept("-0"), Some("0".into()));
        // A number with no bounds is kept as it always was.
        let free = days(serde_json::json!({"default": " 7 "}));
        assert_eq!((free.validate(), free.settings[0].kept("soon")), (Ok(()), Some("soon".into())));
        assert_eq!(days(serde_json::json!({"min": 0.5})).settings[0].kept("0.25"), Some("0.5".into()));
        // What the plugin reads is what the setting would keep now, else its default.
        assert_eq!((spec.read(Some("30")), spec.read(Some("soon")), spec.read(None)), (Some("14".into()), Some("7".into()), Some("7".into())));
        assert_eq!((plugin.settings[0].read(Some("kelvin")), plugin.settings[0].read(Some("f"))), (Some("c".into()), Some("f".into())));
        assert!(days(serde_json::json!({"min": 5, "max": 1})).validate().unwrap_err().contains("min above its max"));
        assert!(days(serde_json::json!({"min": 1, "max": 14, "default": "30"})).validate().unwrap_err().contains("within its min and max"));
        assert!(days(serde_json::json!({"min": 1, "max": 14, "default": "7.0"})).validate().is_err());
    }

    #[test]
    fn a_bundle_s_pictures_are_listed_by_name_with_what_they_hash_to() {
        let hash = "a".repeat(64);
        let carrying = |name: &str, hash: &str| manifest(&serde_json::json!({"id": "tv.example.art", "name": "Art", "version": "1", "assets": {name: hash}}).to_string()).validate();
        assert_eq!(carrying("sun.png", &hash), Ok(()));
        assert_eq!(carrying("clear-day_2x.webp", &hash), Ok(()));
        for name in ["", "Sun.png", "../sun.png", "a/b.png", ".hidden", "sun..png", "sun png", &"x".repeat(65)] {
            assert!(carrying(name, &hash).is_err(), "{name:?}");
        }
        for bad in ["", "abc", &"A".repeat(64), &"g".repeat(64)] {
            assert!(carrying("sun.png", bad).unwrap_err().contains("SHA-256"), "{bad:?}");
        }
        let many: BTreeMap<String, String> = (0..=MAX_ASSETS).map(|n| (format!("p{n}.png"), hash.clone())).collect();
        assert!(Manifest { id: "tv.example.art".into(), name: "Art".into(), version: "1".into(), assets: many, ..Default::default() }.validate().unwrap_err().contains("at most 64"));
        assert_eq!((asset_named(&asset("sun.png")), asset_named("https://a/sun.png")), (Some("sun.png"), None));
    }

    #[test]
    fn what_the_person_did_is_told_in_a_word_and_an_id() {
        let told = Told { what: Deed::Watched, item: "ep:42".into() };
        assert_eq!(serde_json::to_string(&told).unwrap(), r#"{"what":"watched","item":"ep:42"}"#);
        let later: Told = serde_json::from_str(r#"{"what":"rated","item":"ep:42","stars":4}"#).unwrap();
        assert_eq!(later, Told { what: Deed::Unknown, item: "ep:42".into() });
    }

    #[test]
    fn a_heading_is_one_line_of_plain_text() {
        assert_eq!(heading("  Line one\nline  two \u{202e}evil\u{7} "), "Line one line two evil");
        assert_eq!(heading("Watchlist on Trakt"), "Watchlist on Trakt");
        assert_eq!(heading("\u{2066}\t"), "");
        let titled = |title: &str| manifest(&serde_json::json!({"id": "tv.example.rows", "name": "Rows", "version": "1", "rows": [{"id": "r", "title": title}]}).to_string());
        assert_eq!(titled("Recently added").validate(), Ok(()));
        assert!(titled("Two\nlines").validate().unwrap_err().contains("row \"r\""));
    }

    #[test]
    fn a_plugin_cannot_declare_a_setting_under_one_of_lounge_s_own_keys() {
        for key in [CALLBACK_SETTING, LOCALE_SETTING, LOUNGE_SETTING, RANDOM_SETTING, HIDDEN_ROWS_SETTING, "$anything"] {
            let plugin = manifest(&format!(r#"{{"id":"tv.example.own","name":"Own","version":"1","settings":[{{"key":"{key}","label":"L"}}],"fetch_hosts":["${key}"]}}"#));
            assert!(plugin.validate().unwrap_err().contains("opens with $"), "{key}");
        }
    }

    #[test]
    fn an_icon_is_a_small_square_png() {
        let with = |icon: String| Manifest { id: "tv.example.icon".into(), name: "Icon".into(), version: "1".into(), icon: Some(icon), ..Default::default() };
        let good = with(base64_encode(&png(128, 128)));
        assert_eq!(good.validate(), Ok(()));
        assert_eq!(good.icon_png(), Some(png(128, 128)));
        assert!(with(base64_encode(&png(128, 96))).validate().unwrap_err().contains("square"));
        assert!(with(base64_encode(&png(32, 32))).validate().unwrap_err().contains("64 to 512"));
        assert!(with(base64_encode(&png(1024, 1024))).validate().is_err());
        assert!(with(base64_encode(b"GIF89a, and then some more bytes")).validate().unwrap_err().contains("PNG"));
        assert!(with("not base64 at all!".into()).validate().unwrap_err().contains("base64"));
        assert!(with(String::new()).validate().is_err());
        let mut large = png(256, 256);
        large.resize(MAX_ICON_BYTES + 1, 0);
        assert!(with(base64_encode(&large)).validate().unwrap_err().contains("64 KB"));
        assert_eq!(with("junk".into()).icon_png(), None);
    }
}

#[cfg(test)]
mod locale_tests {
    use super::*;

    fn weather() -> Manifest {
        let said = |pairs: &[(&str, &str)]| pairs.iter().map(|(english, theirs)| (english.to_string(), theirs.to_string())).collect::<BTreeMap<_, _>>();
        Manifest {
            id: "tv.example.weather".into(),
            name: "Weather".into(),
            version: "1".into(),
            description: "Now and the week ahead.".into(),
            rows: vec![RowSpec { id: "forecast".into(), title: "Weather".into(), style: RowStyle::Compact }],
            settings: vec![SettingSpec { key: "place".into(), label: "Town or city".into(), kind: SettingKind::Text, required: true, help: Some("As in Portland, Maine.".into()), default: None, ..Default::default() }],
            locales: [
                ("de".to_string(), said(&[("Weather", "Wetter"), ("Town or city", "Ort"), ("As in Portland, Maine.", "Zum Beispiel Portland, Maine."), ("Now and the week ahead.", " ")])),
                ("pt-PT".to_string(), said(&[("Weather", "Meteorologia")])),
            ]
            .into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_manifest_is_spoken_in_the_nearest_language_it_has() {
        let german = weather().spoken_in("de-AT");
        assert_eq!((german.name.as_str(), german.rows[0].title.as_str(), german.settings[0].label.as_str()), ("Wetter", "Wetter", "Ort"));
        assert_eq!(german.settings[0].help.as_deref(), Some("Zum Beispiel Portland, Maine."));
        // A blank translation is none at all.
        assert_eq!(german.description, "Now and the week ahead.");
        assert!(german.locales.is_empty());
        assert_eq!(weather().spoken_in("pt-AO").name, "Meteorologia");
        // Another country's Portuguese is closer than English; a language the plugin lacks is English.
        assert_eq!((weather().spoken_in("pt-BR").name, weather().spoken_in("fr").name, weather().spoken_in("en").name), ("Meteorologia".to_string(), "Weather".to_string(), "Weather".to_string()));
    }

    #[test]
    fn translations_must_be_of_the_manifests_own_text() {
        assert_eq!(weather().validate(), Ok(()));
        let mut stray = weather();
        stray.locales.get_mut("de").unwrap().insert("Something else".into(), "Etwas anderes".into());
        assert!(stray.validate().unwrap_err().contains("Something else"));
        let mut odd = weather();
        odd.locales.insert("de DE".into(), Default::default());
        assert!(odd.validate().is_err());
        // A manifest from before translations reads as one with none.
        let old: Manifest = serde_json::from_str(r#"{"id":"tv.example.old","name":"Old","version":"1"}"#).unwrap();
        assert!(old.locales.is_empty() && !serde_json::to_string(&old).unwrap().contains("locales"));
    }
}
