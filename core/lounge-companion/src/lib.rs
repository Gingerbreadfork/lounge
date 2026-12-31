//! The companion server: serves the Svelte app and a small JSON API on the LAN, pushes snapshots
//! over a WebSocket, and pairs phones with a code or a QR link. The core implements
//! [`CompanionActions`]; this crate knows nothing about Android or the graph.

mod auth;
mod server;

pub use auth::{PairingInfo, TokenStore};

/// A value nobody can guess that is safe inside an address, or nothing when the system has no
/// randomness to give.
pub fn unguessable() -> Option<String> {
    auth::random_token()
}
pub use server::Companion;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

/// What a paired phone asks of Kids mode. Each part left out stays as it is.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsChange {
    /// Turns the mode on or off.
    #[serde(default)]
    pub on: Option<bool>,
    /// The packages of the apps children may open.
    #[serde(default)]
    pub apps: Option<Vec<String>>,
    /// A new code: four arrow presses, each written U, D, L or R.
    #[serde(default)]
    pub code: Option<String>,
    /// Stops a reset started on the TV by "Forgot the code?".
    #[serde(default)]
    pub cancel_reset: bool,
    /// How many minutes may be watched each day; 0 takes the limit away.
    #[serde(default)]
    pub daily_minutes: Option<u32>,
    /// A new bedtime, or null to take it away.
    #[serde(default, deserialize_with = "given")]
    pub bedtime: Option<Option<KidsBedtime>>,
    /// More minutes for today, or bedtime put off by as long when it is in the way.
    #[serde(default)]
    pub more_minutes: Option<u32>,
}

/// Bedtime as a phone sets it, each end in minutes after midnight.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsBedtime {
    pub from_minute: u32,
    pub to_minute: u32,
}

/// A field that is there, even as null, so null can say "none" and a missing field "unchanged".
fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub name: String,
    pub model: String,
    pub version: String,
    pub tier: String,
    /// The tag of the language the TV shows Lounge in, which the phone follows.
    #[serde(default)]
    pub lang: String,
    /// Whether Ask AI is on and can answer, so the phone offers to ask it.
    #[serde(default)]
    pub ask: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowRef {
    pub id: String,
    pub title: String,
    /// Whether the row is on the home screen now, by the user's choice or its default.
    #[serde(default = "shown_by_default")]
    pub shown: bool,
    /// Whether the user chose that, rather than the row following its default.
    #[serde(default)]
    pub chosen: bool,
    /// Tiles the row would carry now.
    #[serde(default)]
    pub count: u32,
    /// One short line under the title: "14 apps", "Jellyfin · 30 titles".
    #[serde(default)]
    pub detail: String,
}

fn shown_by_default() -> bool {
    true
}

/// An item named for an editor list: something hidden or pinned to the Stage.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedRef {
    pub id: String,
    pub title: String,
    pub icon_path: Option<String>,
}

/// An app or plugin Continue watching draws on, for showing and hiding from the phone.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRef {
    pub id: String,
    pub title: String,
    pub icon_path: Option<String>,
    pub count: u32,
    pub shown: bool,
}

/// An installed app, for pinning from the phone.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRef {
    pub package: String,
    pub title: String,
    pub icon_path: Option<String>,
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutDoc {
    pub row_order: Vec<String>,
    pub available_rows: Vec<RowRef>,
    pub hidden: Vec<String>,
    pub pinned_apps: Vec<String>,
    pub stage_pins: Vec<String>,
    pub enabled_channels: Vec<i64>,
    /// Rows the user showed or hid by hand; a row not listed follows its default.
    #[serde(default)]
    pub row_visibility: HashMap<String, bool>,
    /// Every app on the TV, A to Z, so any of them can be pinned from the phone.
    #[serde(default)]
    pub apps: Vec<AppRef>,
    /// The hidden items with their names, by title.
    #[serde(default)]
    pub hidden_items: Vec<NamedRef>,
    /// The Stage pins with their names, in pin order.
    #[serde(default)]
    pub stage_items: Vec<NamedRef>,
    /// How many recently opened apps follow the pins in Your apps; zero keeps the row to pins.
    #[serde(default)]
    pub recent_apps: u32,
    /// Apps and plugins left out of Continue watching, each as a tile's `provider`.
    #[serde(default)]
    pub muted_providers: Vec<String>,
    /// Every app and plugin Continue watching draws on, by name, with what each brings and
    /// whether it is shown; each id is the provider.
    #[serde(default)]
    pub continue_sources: Vec<SourceRef>,
    /// Notice tiles the person chose not to see again, by id.
    #[serde(default)]
    pub dismissed_notices: Vec<String>,
    /// The groups of apps the person made, in the order they were made.
    #[serde(default)]
    pub groups: Vec<GroupRef>,
    /// The apps that go by a name the person gave them, each by its package with its own name.
    #[serde(default)]
    pub renamed_apps: HashMap<String, String>,
}

/// A group of apps: a row of its own, `group:<id>`, holding these packages in this order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GroupRef {
    pub id: String,
    pub name: String,
    pub apps: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutPatch {
    pub row_order: Option<Vec<String>>,
    /// Items to hide and items to show again, each by id. An item named in neither is left as
    /// it is, so a page that is behind neither hides nor shows what it did not touch.
    pub hide: Option<Vec<String>>,
    pub show: Option<Vec<String>>,
    /// The whole list of hidden items, which a page from before `hide` and `show` sends. It
    /// is refused, since acting on part of such a patch would look like all of it was saved.
    pub hidden: Option<Vec<String>>,
    pub pinned_apps: Option<Vec<String>>,
    pub stage_pins: Option<Vec<String>>,
    pub enabled_channels: Option<Vec<i64>>,
    pub row_visibility: Option<HashMap<String, bool>>,
    pub recent_apps: Option<u32>,
    pub muted_providers: Option<Vec<String>>,
    pub dismissed_notices: Option<Vec<String>>,
    /// Groups to change, each by id. A group not named here is left as it is, and one that
    /// is no longer there is not made again, so a page that is behind neither deletes a group
    /// nor brings one back.
    pub groups: Option<Vec<GroupRef>>,
    /// Groups to make.
    pub new_groups: Option<Vec<GroupRef>>,
    /// Groups to delete, by id.
    pub deleted_groups: Option<Vec<String>>,
    /// Apps to name, each by its package. An empty name gives an app its own back, and an app
    /// not named here is left as it is.
    pub app_names: Option<HashMap<String, String>>,
}

/// What came of a question a phone put to Ask AI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asked {
    /// The TV's answer as JSON, or nothing when none came in time.
    pub answer: Option<String>,
    /// Something to know beside the answer, as a sentence.
    pub note: Option<String>,
}

/// What a press from the phone did: words to show, or something for the phone itself to open.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Pressed {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<SheetRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<LiveRef>,
}

/// A plugin's sheet by name.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SheetRef {
    pub plugin: String,
    pub id: String,
}

/// A picture a plugin keeps renewing, and where it is now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LiveRef {
    pub plugin: String,
    pub title: String,
    pub url: String,
}

/// Something the home wants said on the TV now, such as a ring at the door: a pop-up over
/// whatever is on screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The address of a picture to show and keep fetching, such as a camera's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// How long the pop-up stays up.
    pub seconds: u32,
    /// Whether the sender asked for a chime, which the TV may still keep quiet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sound: bool,
}

impl Alert {
    pub const DEFAULT_SECONDS: u32 = 20;
    pub const MAX_SECONDS: u32 = 120;
    const MAX_TITLE: usize = 120;
    const MAX_MESSAGE: usize = 240;
    const MAX_ADDRESS: usize = 2048;

    /// The alert as it will be shown: text on one line and no longer than it has room for, a
    /// picture only from a web address, and a time within what a pop-up may take. None when
    /// there is no title to show.
    pub fn tidy(title: &str, message: Option<&str>, image: Option<&str>, seconds: Option<u32>) -> Option<Alert> {
        fn line(text: &str, most: usize) -> String {
            text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
        }
        let title = line(title, Self::MAX_TITLE);
        if title.is_empty() {
            return None;
        }
        let image = image.map(str::trim).filter(|a| a.len() <= Self::MAX_ADDRESS && (a.starts_with("http://") || a.starts_with("https://")));
        Some(Alert {
            title,
            message: message.map(|m| line(m, Self::MAX_MESSAGE)).filter(|m| !m.is_empty()),
            image: image.map(str::to_string),
            seconds: seconds.unwrap_or(Self::DEFAULT_SECONDS).clamp(5, Self::MAX_SECONDS),
            sound: false,
        })
    }
}

/// Everything the API can do, provided by the core. An `Err` is a sentence the page shows as it
/// is, so the implementer words every failure; see [`sentence_or`] for text it did not write.
pub trait CompanionActions: Send + Sync {
    fn device_info(&self) -> DeviceInfo;
    /// Shows a pop-up on the TV, over whatever is on screen where the TV allows that.
    fn alert(&self, alert: Alert) -> Result<(), String>;
    /// What the TV's own app alone knows, as JSON in the TV's language: "settings" or "notifications".
    fn phone_view(&self, what: &str) -> Result<String, String>;
    /// Has the TV's own app do something for the phone: "setting:<key>=<value>",
    /// "notification:dismiss:<key>" or "notification:dismiss_all".
    fn phone_command(&self, command: &str) -> Result<(), String>;
    /// The current `HomeSnapshot` as JSON.
    fn snapshot_json(&self) -> String;
    /// Does what a tile's action says, and gives back anything the press has to say.
    fn perform(&self, action: &str) -> Result<Option<String>, String>;
    /// As `perform`, but a sheet or a live picture is given back for the phone to show.
    fn perform_here(&self, action: &str) -> Result<Pressed, String>;
    /// A plugin's sheet as JSON, with what each row can do but not the actions behind it.
    fn sheet_json(&self, plugin: &str, id: &str) -> Result<String, String>;
    /// Presses a row of a sheet this phone was given. `which` is press, down, up or, for a row
    /// that asks first, confirmed with the `mark` the row was shown with.
    fn sheet_press(&self, plugin: &str, sheet: &str, row: &str, which: &str, mark: Option<&str>) -> Result<Pressed, String>;
    /// A live picture a press handed to a phone, fetched now.
    fn live_picture(&self, plugin: &str, url: &str) -> Result<Vec<u8>, String>;
    /// A new address for a live picture whose address has stopped answering.
    fn live_again(&self, plugin: &str, url: &str) -> Result<String, String>;
    /// Opens on the TV a live picture a phone is showing, under the title the phone shows it by.
    fn live_on_tv(&self, plugin: &str, url: &str, title: &str) -> Result<(), String>;
    /// The TV's power and input controls as JSON.
    fn tv_controls_json(&self) -> Result<String, String>;
    fn tv_control(&self, id: &str) -> Result<(), String>;
    fn launch(&self, package: &str) -> Result<(), String>;
    /// up, down, left, right, center, back, home, menu, play_pause, rewind, fast_forward, volume_up, volume_down, mute.
    fn send_key(&self, key: &str) -> Result<(), String>;
    fn type_text(&self, text: &str) -> Result<(), String>;
    fn search(&self, query: &str) -> Result<(), String>;
    /// Asks Ask AI a question on the TV and waits for its answer, which shows there too. A
    /// newer question ends the wait of the one before it, so only one waits at a time.
    fn ask(&self, question: &str) -> Result<Asked, String>;
    /// What the home is told of this TV, as JSON: the address, the events there are and how the last send went.
    fn tell(&self) -> String;
    /// Sets the address the home is told at, or with nothing takes it away, and gives back how it then stands.
    fn set_tell(&self, address: Option<String>) -> Result<String, String>;
    /// Sends a test event to the address now. An error is a sentence saying why it was not taken.
    fn test_tell(&self) -> Result<(), String>;
    /// Kids mode as it stands, as JSON: on or off, whether a code is set, the apps allowed.
    fn kids(&self) -> String;
    /// Changes Kids mode from a paired phone, which needs no code, and gives back how it then stands.
    fn set_kids(&self, change: KidsChange) -> Result<String, String>;
    fn layout(&self) -> LayoutDoc;
    fn set_layout(&self, patch: LayoutPatch) -> Result<LayoutDoc, String>;
    fn plugins_json(&self) -> String;
    /// Install a bundle from a file; returns the plugin's info as JSON.
    fn install_plugin(&self, path: &Path) -> Result<String, String>;
    /// enable, disable, refresh, remove.
    fn plugin_command(&self, id: &str, command: &str) -> Result<(), String>;
    fn set_plugin_setting(&self, id: &str, key: &str, value: Option<String>) -> Result<(), String>;
    fn plugin_log(&self, id: &str) -> Vec<String>;
    /// A sign-in a plugin started has come back to its landing page with `query`. `key` is the
    /// part of the page's address only that plugin was told. Gives the plugin's name, or a
    /// sentence when no plugin by that id waits for one there.
    fn signed_in(&self, plugin: &str, key: &str, query: &str) -> Result<String, String>;
    fn diagnostics_json(&self) -> String;
    fn export_json(&self) -> String;
    fn import_json(&self, json: &str) -> Result<(), String>;
    /// When each backup the TV keeps by itself was made, newest first.
    fn kept_backups(&self) -> Vec<i64>;
    /// Restores the backup the TV made at `at_ms`.
    fn restore_kept_backup(&self, at_ms: i64) -> Result<(), String>;
    /// Directories artwork may be served from. Outside them only a plugin's icon is readable.
    fn art_roots(&self) -> Vec<PathBuf>;
    /// Whether `file`, a path with its links resolved, is an installed plugin's own icon, which
    /// is kept outside those directories and served all the same.
    fn is_plugin_icon(&self, _file: &Path) -> bool {
        false
    }
    fn temp_dir(&self) -> PathBuf;
    /// Fetch a URL to a file (used for install-from-URL); the core already has an HTTP client.
    fn download(&self, url: &str, into: &Path) -> Result<(), String>;
}

/// Whether `text` opens as a sentence does: with a capital, after any mark that opens a question,
/// an exclamation or a quotation in its language. Chinese and Japanese have no capitals, so such an
/// opening counts where most of the text is written so, and not for an app's name before English.
fn opens_as_a_sentence(text: &str) -> bool {
    let first = text.trim_start_matches(|c: char| matches!(c, '¿' | '¡' | '«' | '„' | '“' | '"' | '‹' | '《' | '「') || c.is_whitespace()).chars().next();
    first.is_some_and(|c| c.is_uppercase() || lounge_words::spaceless(c) && lounge_words::mostly_spaceless(text))
}

/// The marks that end a Chinese sentence.
const FULL_WIDTH_ENDS: [char; 3] = ['。', '？', '！'];

/// Whether `text` is a sentence written for a screen: a capital first, a full stop or question
/// mark last, and no longer than a few lines. A full-width mark, which only written text ends with,
/// needs no capital. An address or a title with a colon may sit inside it.
pub fn reads_as_sentence(text: &str) -> bool {
    let t = text.trim();
    (t.ends_with(FULL_WIDTH_ENDS) || opens_as_a_sentence(t) && t.ends_with(['.', '?'])) && t.chars().count() <= 400
}

/// Whether `text` holds a colon as a developer writes one, "error: detail". French sets a
/// no-break space before its colon, which is punctuation in a sentence and not that.
fn has_a_developers_colon(text: &str) -> bool {
    text.match_indices(": ").any(|(at, _)| !text[..at].ends_with(['\u{a0}', '\u{202f}']))
}

/// What the phone shows for a failure nobody worded, such as Android's own text: `detail` when it
/// still reads as a sentence, otherwise `fallback`, with `detail` kept for the log. A colon, an
/// exception, a package name or a lower-case start marks text written for a developer.
pub fn sentence_or(detail: &str, fallback: &str) -> String {
    let d = detail.trim();
    let package = |w: &str| {
        let w = w.trim_end_matches(['.', ',', '?', '!']);
        w.char_indices().any(|(i, c)| c == '.' && w[..i].ends_with(|p: char| p.is_ascii_alphabetic()) && w[i + 1..].starts_with(|n: char| n.is_ascii_alphabetic()))
    };
    let ends = d.ends_with(['.', '?']) || d.ends_with(FULL_WIDTH_ENDS);
    let written = (opens_as_a_sentence(d) || d.ends_with(FULL_WIDTH_ENDS))
        && !has_a_developers_colon(d)
        && !d.contains("Exception")
        && !d.split_whitespace().any(package)
        && d.chars().count() <= 240;
    if !written {
        tracing::warn!("companion: {d}");
        return fallback.to_string();
    }
    match ends {
        true => d.to_string(),
        false if lounge_words::mostly_spaceless(d) => format!("{d}。"),
        false => format!("{d}."),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CompanionError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

/// The device's LAN address: a private IPv4 address on an interface that is up, so a network
/// with no way to the internet still has one. When several qualify, or none does, the address
/// the OS would route outwards from decides.
pub fn local_ip() -> Option<IpAddr> {
    pick_lan_ip(&private_ipv4s(), routed_ip)
}

fn pick_lan_ip(private: &[Ipv4Addr], routed: impl FnOnce() -> Option<IpAddr>) -> Option<IpAddr> {
    match private {
        [] => routed(),
        [only] => Some(IpAddr::V4(*only)),
        several => match routed() {
            Some(IpAddr::V4(ip)) if several.contains(&ip) => Some(IpAddr::V4(ip)),
            _ => Some(IpAddr::V4(several[0])),
        },
    }
}

/// The address the OS would send from towards the internet; none when there is no route there.
fn routed_ip() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    socket.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

/// Private IPv4 addresses on interfaces that are up and running, loopback aside.
#[cfg(unix)]
fn private_ipv4s() -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // The list stays valid until freeifaddrs, and each pointer is checked before it is read.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return found;
        }
        let mut node = list;
        while let Some(ifa) = node.as_ref() {
            let flags = ifa.ifa_flags as libc::c_int;
            let live = flags & libc::IFF_UP != 0 && flags & libc::IFF_RUNNING != 0 && flags & libc::IFF_LOOPBACK == 0;
            if live && !ifa.ifa_addr.is_null() && (*ifa.ifa_addr).sa_family as libc::c_int == libc::AF_INET {
                let addr = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                let ip = Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr));
                if ip.is_private() {
                    found.push(ip);
                }
            }
            node = ifa.ifa_next;
        }
        libc::freeifaddrs(list);
    }
    found
}

#[cfg(not(unix))]
fn private_ipv4s() -> Vec<Ipv4Addr> {
    Vec::new()
}

/// The QR code of `text` as its side in modules and, row by row, whether each module is dark.
pub fn qr_modules(text: &str) -> Result<(u32, Vec<bool>), CompanionError> {
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|e| CompanionError::Other(e.to_string()))?;
    Ok((code.width() as u32, code.to_colors().iter().map(|c| *c == qrcode::Color::Dark).collect()))
}

/// Render a QR code of `text` to a PNG file; black modules on the house's light.
pub fn qr_png(text: &str, out: &Path, module_px: u32) -> Result<(), CompanionError> {
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|e| CompanionError::Other(e.to_string()))?;
    let w = code.width() as u32;
    let quiet = 4u32;
    let size = (w + quiet * 2) * module_px;
    let mut img = image::RgbaImage::from_pixel(size, size, image::Rgba([0xF6, 0xEF, 0xE7, 0xFF]));
    for (i, color) in code.to_colors().iter().enumerate() {
        if *color == qrcode::Color::Dark {
            let x = (i as u32 % w + quiet) * module_px;
            let y = (i as u32 / w + quiet) * module_px;
            for dy in 0..module_px {
                for dx in 0..module_px {
                    img.put_pixel(x + dx, y + dy, image::Rgba([0x1A, 0x10, 0x16, 0xFF]));
                }
            }
        }
    }
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    img.save_with_format(out, image::ImageFormat::Png).map_err(|e| CompanionError::Other(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_qr_code_comes_as_a_square_of_modules_with_its_three_eyes() {
        let (size, dark) = qr_modules("https://github.com/Gingerbreadfork/lounge").unwrap();
        assert!(size >= 21 && (size - 21) % 4 == 0, "{size}");
        assert_eq!(dark.len(), (size * size) as usize);
        let at = |x: u32, y: u32| dark[(y * size + x) as usize];
        // Each eye is a dark ring round a light one round a dark centre, at three of the corners.
        for (ex, ey) in [(0, 0), (size - 7, 0), (0, size - 7)] {
            assert!(at(ex, ey) && at(ex + 6, ey + 6) && !at(ex + 1, ey + 1) && at(ex + 3, ey + 3), "the eye at {ex},{ey}");
        }
        assert!(qr_modules(&"x".repeat(8000)).is_err());
    }

    #[test]
    fn a_kids_change_leaves_out_what_it_does_not_name() {
        // What an older phone page sends still reads, and changes nothing of the time.
        let older: KidsChange = serde_json::from_str(r#"{"on":true,"apps":["a.b"],"cancelReset":true}"#).unwrap();
        assert_eq!((older.on, older.cancel_reset, older.daily_minutes, older.more_minutes), (Some(true), true, None, None));
        assert!(older.bedtime.is_none());
        let off: KidsChange = serde_json::from_str(r#"{"bedtime":null,"dailyMinutes":0}"#).unwrap();
        assert!(matches!(off.bedtime, Some(None)));
        assert_eq!(off.daily_minutes, Some(0));
        let set: KidsChange = serde_json::from_str(r#"{"bedtime":{"fromMinute":1170,"toMinute":420},"moreMinutes":15}"#).unwrap();
        assert!(matches!(set.bedtime, Some(Some(KidsBedtime { from_minute: 1170, to_minute: 420 }))));
        assert_eq!(set.more_minutes, Some(15));
    }

    #[test]
    fn only_written_sentences_reach_the_phone() {
        let fallback = "The TV couldn't do that. Try again.";
        assert_eq!(sentence_or("That app is not playing anything", fallback), "That app is not playing anything.");
        assert_eq!(sentence_or("Another app is in front. Connect Power Setup on the TV.", fallback), "Another app is in front. Connect Power Setup on the TV.");
        assert_eq!(sentence_or("No video player can open this stream. Install VLC or another player.", fallback), "No video player can open this stream. Install VLC or another player.");
        // An address with its port is part of a written sentence.
        assert_eq!(sentence_or("Kodi didn't answer at 192.168.0.20:8080. Check that it is on.", fallback), "Kodi didn't answer at 192.168.0.20:8080. Check that it is on.");
        for raw in ["platform: busy", "No launch intent for com.netflix.ninja", "busy", "Permission Denial: starting Intent", "Failed to connect: Connection refused.", "SecurityException", ""] {
            assert_eq!(sentence_or(raw, fallback), fallback, "{raw}");
        }
        // A sentence in another language keeps its own punctuation and may be longer in bytes than in letters.
        for written in ["Une autre application est au premier plan\u{a0}: appuyez sur Accueil, puis réessayez.", "¿Sigue instalada la aplicación?", "„Kodi“ wurde nicht gefunden."] {
            assert_eq!(sentence_or(written, fallback), written);
            assert!(reads_as_sentence(written), "{written}");
        }
        // Chinese has no capitals and full-width marks.
        assert!(reads_as_sentence("plex.tv 没有响应。"));
        for written in ["Jellyfin 没有响应。请检查服务器，然后重试。", "该应用还在吗？", "请先配对！", "「Kodi」沒有回應。請檢查伺服器。"] {
            assert_eq!(sentence_or(written, fallback), written);
            assert!(reads_as_sentence(written), "{written}");
        }
        assert_eq!(sentence_or("该应用没有在播放任何内容", fallback), "该应用没有在播放任何内容。");
        assert_eq!(sentence_or("Couldn't open 爱奇艺", fallback), "Couldn't open 爱奇艺.");
        assert_eq!(sentence_or("无法打开 YouTube", fallback), fallback, "more Latin letters than Chinese");
        assert_eq!(sentence_or("电视无法打开 Kodi", fallback), "电视无法打开 Kodi。");
        for raw in ["no launch intent for 爱奇艺", "爱奇艺 failed to start", "爱奇艺 failed to start."] {
            assert_eq!(sentence_or(raw, fallback), fallback, "{raw}");
            assert!(!reads_as_sentence(raw), "{raw}");
        }
        assert_eq!(sentence_or(&"Ä".repeat(200), fallback), format!("{}.", "Ä".repeat(200)));
    }

    #[test]
    fn a_sentence_someone_wrote_may_name_a_title_or_an_address() {
        for written in [
            "Couldn't open Alien: Earth. Is its app still installed?",
            "Jellyfin didn't answer at nas.local:8096. Check the server, then try again.",
            "Lounge couldn't read or write the plugin's files: No space left on device (os error 28). Check that the TV has free space, then try again.",
            "The server at nas.local:8096 didn't answer like a Jellyfin server. Check the server address in the plugin's settings.",
        ] {
            assert!(reads_as_sentence(written), "{written}");
        }
        for raw in ["No space left on device (os error 28)", "nas.local:8096 didn't answer.", "platform: busy", "no", ""] {
            assert!(!reads_as_sentence(raw), "{raw}");
        }
        assert!(!reads_as_sentence(&format!("A{}.", "a".repeat(400))));
    }

    #[test]
    fn a_private_address_needs_no_route_out() {
        let lan = Ipv4Addr::new(192, 168, 1, 20);
        let vpn = Ipv4Addr::new(10, 8, 0, 2);
        let public = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));
        assert_eq!(pick_lan_ip(&[lan], || None), Some(IpAddr::V4(lan)));
        assert_eq!(pick_lan_ip(&[lan], || Some(public)), Some(IpAddr::V4(lan)));
        assert_eq!(pick_lan_ip(&[lan, vpn], || Some(IpAddr::V4(vpn))), Some(IpAddr::V4(vpn)));
        assert_eq!(pick_lan_ip(&[lan, vpn], || None), Some(IpAddr::V4(lan)));
        assert_eq!(pick_lan_ip(&[], || Some(public)), Some(public));
        assert_eq!(pick_lan_ip(&[], || None), None);
    }

    #[test]
    fn this_machine_has_a_lan_address_when_it_has_a_private_one() {
        let private = private_ipv4s();
        if let Some(IpAddr::V4(routed)) = routed_ip()
            && routed.is_private()
        {
            assert!(private.contains(&routed), "{routed} is missing from {private:?}");
        }
        if private.is_empty() {
            eprintln!("skipped: no private IPv4 address on this machine");
            return;
        }
        let ip = local_ip();
        assert!(matches!(ip, Some(IpAddr::V4(v4)) if private.contains(&v4)), "{ip:?} is not one of {private:?}");
    }
}
