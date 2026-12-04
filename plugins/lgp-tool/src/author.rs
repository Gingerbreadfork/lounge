//! What a plugin's author runs: `new` starts a crate, `build` makes its signed bundle and
//! `install` sends the bundle to a TV this computer is paired with, as a phone is.

use crate::{flag, load_key, new_key, sign_to, USAGE};
use ed25519_dalek::SigningKey;
use lounge_plugin_api::valid_plugin_id;
use lounge_plugins::bundle::Bundle;
use serde_json::{json, Value};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where a new plugin's SDK comes from, at the release this tool belongs to.
const SDK_SOURCE: &str = "https://github.com/Gingerbreadfork/lounge";
const TARGET: &str = "wasm32-unknown-unknown";
/// The port the TV's phone companion listens on.
const TV_PORT: u16 = 8787;
/// How long `install` waits for the plugin's first refresh on the TV.
const REFRESH_WAIT: Duration = Duration::from_secs(30);

const CARGO_TOML: &str = r#"[package]
name = "@PACKAGE@"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
lounge-plugin-sdk = @SDK@

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true
"#;

const LIB_RS: &str = r#"use lounge_plugin_sdk::{self as sdk, host, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};

pub struct Mine;

const ROW: &str = "notes";

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: @ID@.into(),
            name: @NAME@.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Two tiles to read, as a place to start.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            // Every host refresh fetches from goes here, such as "api.example.com".
            fetch_hosts: vec![],
            refresh_minutes: 30,
            rows: vec![RowSpec { id: ROW.into(), title: @ROW_TITLE@.into(), style: RowStyle::Compact }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        sdk::info!("refreshed at {}", host::now_ms());
        Ok(vec![
            tile("works", "It works", "This tile comes from src/lib.rs"),
            tile("next", "Make it yours", "Change refresh, then run lgp-tool install"),
        ])
    }
}

/// A tile to read: it carries no action, so pressing it opens nothing.
fn tile(id: &str, title: &str, subtitle: &str) -> Item {
    Item { id: id.into(), kind: ItemKind::Program, title: title.into(), subtitle: Some(subtitle.into()), row: Some(ROW.into()), ..Default::default() }
}

sdk::export_plugin!(Mine);
"#;

pub fn new(args: &[String]) -> Result<(), String> {
    let folder = Path::new(args.first().filter(|a| !a.starts_with("--")).ok_or(USAGE)?);
    let package = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if !package.starts_with(|c: char| c.is_ascii_lowercase()) || !package.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err(format!("{package:?} can't name a plugin's crate: use lowercase letters, digits and dashes, starting with a letter, such as my-plugin"));
    }
    if folder.exists() {
        return Err(format!("{} already exists", folder.display()));
    }
    let id = flag(args, "--id").unwrap_or_else(|| format!("local.{package}"));
    if !valid_plugin_id(&id) {
        return Err(format!("{id:?} can't be a plugin's id: use lowercase names joined by dots, such as com.you.thing"));
    }
    let name = flag(args, "--name").unwrap_or_else(|| sentence_case(package));
    let sdk = match flag(args, "--sdk") {
        Some(path) => {
            let path = std::fs::canonicalize(&path).map_err(|e| format!("{path}: {e}"))?;
            format!("{{ path = {} }}", Value::from(path.to_string_lossy()))
        }
        None => format!("{{ git = \"{SDK_SOURCE}\", tag = \"v{}\" }}", env!("CARGO_PKG_VERSION")),
    };
    let write = |file: &str, text: String| {
        let path = folder.join(file);
        std::fs::create_dir_all(path.parent().unwrap_or(folder)).and_then(|()| std::fs::write(&path, text)).map_err(|e| format!("{}: {e}", path.display()))
    };
    write("Cargo.toml", CARGO_TOML.replace("@PACKAGE@", package).replace("@SDK@", &sdk))?;
    write("src/lib.rs", LIB_RS.replace("@ID@", &format!("{id:?}")).replace("@NAME@", &format!("{name:?}")).replace("@ROW_TITLE@", &format!("{:?}", format!("From {name}"))))?;
    write(".gitignore", "target/\n*.lgp\n".into())?;
    println!("Made {name} in {}, with the id {id}. The id names the plugin on a TV for good, so choose your own in src/lib.rs before you share it.", folder.display());
    println!("\n  cd {}\n  lgp-tool run        build it and print what it would put on the TV\n  lgp-tool install    build it, sign it and send it to your TV", folder.display());
    Ok(())
}

/// "my-plugin" as a name to show: "My plugin".
fn sentence_case(package: &str) -> String {
    capitalised(&package.replace('-', " "))
}

fn capitalised(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_ascii_uppercase().to_string() + letters.as_str()).unwrap_or_default()
}

pub fn build(args: &[String]) -> Result<(), String> {
    bundle_of(folder_of(args), args).map(|_| ())
}

fn folder_of(args: &[String]) -> &Path {
    Path::new(args.first().filter(|a| !a.starts_with("--")).map_or(".", String::as_str))
}

/// Builds the crate in `folder` for WebAssembly and returns the module it made.
pub fn build_wasm(folder: &Path) -> Result<PathBuf, String> {
    let cargo_toml = folder.join("Cargo.toml");
    let Ok(cargo_toml) = std::fs::canonicalize(&cargo_toml) else {
        return Err(format!("{} isn't there: run this in a plugin's folder, or start one with lgp-tool new", cargo_toml.display()));
    };
    let output = Command::new("cargo")
        .args(["build", "--release", "--target", TARGET, "--message-format=json-render-diagnostics"])
        .current_dir(folder)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("cargo isn't installed. Get Rust from https://rustup.rs, then run: rustup target add {TARGET}"),
            _ => format!("cargo: {e}"),
        })?;
    if !output.status.success() {
        return Err(format!("The plugin didn't build. If cargo says the {TARGET} target is missing, run: rustup target add {TARGET}"));
    }
    // Cargo names every file it made; the crate's own module is the one wanted.
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|made| made["reason"] == "compiler-artifact" && made["manifest_path"].as_str().is_some_and(|p| std::fs::canonicalize(p).is_ok_and(|theirs| theirs == cargo_toml)))
        .filter_map(|made| made["filenames"].as_array()?.iter().filter_map(Value::as_str).find(|f| f.ends_with(".wasm")).map(PathBuf::from))
        .next_back()
        .ok_or_else(|| format!("{} built no plugin module. Its [lib] needs crate-type = [\"cdylib\", \"rlib\"].", cargo_toml.display()))
}

/// Builds the crate in `folder` and writes its signed bundle beside its Cargo.toml.
fn bundle_of(folder: &Path, args: &[String]) -> Result<PathBuf, String> {
    let key = signing_key(args)?;
    let module = build_wasm(folder)?;
    let wasm = std::fs::read(&module).map_err(|e| format!("{}: {e}", module.display()))?;
    let file = Path::new(module.file_stem().unwrap_or_default()).with_extension("lgp");
    let out = if folder == Path::new(".") { file } else { folder.join(file) };
    sign_to(&wasm, None, &key, &out.to_string_lossy())?;
    Ok(out)
}

/// The key named by `--key` or `LOUNGE_PUBLISHER_KEY`, or the author's own, made on first use.
fn signing_key(args: &[String]) -> Result<SigningKey, String> {
    if let Some(named) = flag(args, "--key").or_else(|| std::env::var("LOUNGE_PUBLISHER_KEY").ok().filter(|k| !k.is_empty())) {
        return load_key(&named);
    }
    let path = config_dir()?.join("publisher.key");
    if path.exists() {
        return load_key(&path.to_string_lossy());
    }
    let key = new_key(&path)?;
    eprintln!("Made your signing key at {}. Back it up: a TV takes updates of your plugins only from this key.", path.display());
    Ok(key)
}

fn config_dir() -> Result<PathBuf, String> {
    std::env::home_dir().map(|home| home.join(".config").join("lounge")).ok_or_else(|| "this computer names no home folder to keep the signing key in; name a key file with --key".to_string())
}

pub fn install(args: &[String]) -> Result<(), String> {
    let bundle = match args.first().filter(|a| !a.starts_with("--")) {
        Some(file) if file.ends_with(".lgp") => PathBuf::from(file),
        _ => bundle_of(folder_of(args), args)?,
    };
    let named = |e: &dyn std::fmt::Display| format!("{}: {e}", bundle.display());
    let bytes = std::fs::read(&bundle).map_err(|e| named(&e))?;
    let id = Bundle::read(&bundle).map_err(|e| named(&e))?.manifest.id;
    let mut tvs = Tvs::load()?;
    let address = match flag(args, "--tv").or_else(|| tvs.last()) {
        Some(named) => tv_address(&named)?,
        None => tv_address(&ask("the TV's address, shown in Lounge's Settings under Phone companion", "--tv <address>")?)?,
    };
    let code = flag(args, "--code");
    let mut token = match tvs.token(&address) {
        Some(token) if code.is_none() => token,
        _ => pair(&address, code, &mut tvs)?,
    };
    // What the plugin has logged so far, so only what this install adds is printed. It is
    // also the first call with the token, which a TV may have forgotten.
    let log_path = format!("/api/plugins/{id}/log");
    let mut logged = call("GET", &address, &log_path, Some(&token), Sent::Nothing)?;
    if logged.status == 401 {
        eprintln!("The TV at {address} has forgotten this computer.");
        token = pair(&address, None, &mut tvs)?;
        logged = call("GET", &address, &log_path, Some(&token), Sent::Nothing)?;
    }
    let logged = lines(&logged.ok()?);
    let plugin = call("POST", &address, "/api/plugins/install", Some(&token), Sent::Bytes(&bytes))?.ok()?;
    tvs.used(&address)?;
    println!("{} {} is on {}.", text(&plugin["name"]), text(&plugin["version"]), tvs.name(&address));
    let mut on = plugin["enabled"] == true;
    let more: Vec<String> = plugin["updateAsksToReach"].as_array().into_iter().flatten().map(text).collect();
    if !more.is_empty() {
        println!("This version also asks to reach {}, so the TV turned it off.", more.join(", "));
    }
    if !on && args.iter().any(|a| a == "--on") {
        call("POST", &address, &format!("/api/plugins/{id}/enable"), Some(&token), Sent::Nothing)?.ok()?;
        if !more.is_empty() {
            println!("Turned on, which allows that.");
        }
        on = true;
    }
    if !on {
        println!("It is off. Run lgp-tool install --on, or turn it on in Lounge's Settings under Plugins.");
        return Ok(());
    }
    refreshed(&address, &token, &id, &logged)
}

fn lines(log: &Value) -> Vec<String> {
    log.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

/// Waits for the plugin's refresh on the TV and prints how it went, with the log lines it added
/// to those in `logged`.
fn refreshed(address: &str, token: &str, id: &str, logged: &[String]) -> Result<(), String> {
    let started = Instant::now();
    let plugin = loop {
        let plugins = call("GET", address, "/api/plugins", Some(token), Sent::Nothing)?.ok()?;
        let plugin = plugins.as_array().into_iter().flatten().find(|p| p["id"] == id).cloned().unwrap_or_default();
        // An install clears the time of the last refresh, so one that is there is this version's.
        if !plugin["lastRefreshMs"].is_null() {
            break plugin;
        }
        if started.elapsed() > REFRESH_WAIT {
            println!("It is on and still refreshing. Its page under Plugins on the TV says how that goes.");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    if !plugin["ask"]["say"].is_null() {
        println!("It is on and waits for you: {}", text(&plugin["ask"]["say"]));
    } else if !plugin["lastError"].is_null() {
        println!("It is on, and its refresh failed: {}", text(&plugin["lastError"]));
    } else {
        let items = plugin["items"].as_u64().unwrap_or(0);
        println!("It is on and refreshed, with {items} {}.", if items == 1 { "item" } else { "items" });
    }
    let log = lines(&call("GET", address, &format!("/api/plugins/{id}/log"), Some(token), Sent::Nothing)?.ok()?);
    for line in new_lines(logged, &log) {
        // The TV dates each line in milliseconds, which says nothing here.
        let said = line.split_once(' ').filter(|(when, _)| when.chars().all(|c| c.is_ascii_digit())).map_or(line.as_str(), |(_, said)| said);
        println!("  {}", plain(said));
    }
    Ok(())
}

/// The lines of `now` that follow the last line of `before`. The TV keeps only its latest
/// lines, so the two are matched by that line and not by count.
fn new_lines<'a>(before: &[String], now: &'a [String]) -> &'a [String] {
    let seen = before.last().and_then(|last| now.iter().rposition(|line| line == last));
    seen.map_or(now, |at| &now[at + 1..])
}

/// Pairs this computer with the TV by the six digits it shows, and keeps the token.
fn pair(address: &str, code: Option<String>, tvs: &mut Tvs) -> Result<String, String> {
    // Finds out that the TV is not there before asking for any digits.
    call("GET", address, "/api/plugins", None, Sent::Nothing)?;
    let code = match code {
        Some(code) => code,
        None => ask("the six digits under Phone companion in Lounge's Settings on the TV", "--code <digits>")?,
    };
    let digits: String = code.chars().filter(char::is_ascii_digit).collect();
    let reply = call("POST", address, "/api/pair", None, Sent::Json(json!({ "code": digits })))?.ok()?;
    let token = reply["token"].as_str().ok_or("the TV's answer held no pairing")?.to_string();
    tvs.keep(address, &token, &reply["device"].as_str().map(plain).unwrap_or_else(|| "the TV".into()))?;
    eprintln!("Paired with {}.", tvs.name(address));
    Ok(token)
}

/// Asks at the terminal for `what`, or says which flag gives it when there is nobody to ask.
fn ask(what: &str, flag: &str) -> Result<String, String> {
    if !std::io::stdin().is_terminal() {
        return Err(format!("lgp-tool needs {what}. Give it with {flag}."));
    }
    eprint!("{}: ", capitalised(what));
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).map_err(|e| e.to_string())?;
    Ok(answer.trim().to_string())
}

/// An address as typed or pasted, as the host and port to call: "http://192.168.0.20:8787/"
/// and "192.168.0.20" are the same TV.
fn tv_address(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    let rest = typed.strip_prefix("http://").unwrap_or(typed);
    let host = rest.split(['/', '#', '?']).next().unwrap_or_default();
    if host.is_empty() || rest.contains("://") || host.contains(char::is_whitespace) {
        return Err(format!("{typed:?} isn't a TV's address. It reads like 192.168.0.20:{TV_PORT}."));
    }
    // An IPv6 address holds colons of its own inside its brackets.
    let has_port = host.rsplit_once(':').is_some_and(|(_, port)| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()));
    Ok(if has_port { host.to_string() } else { format!("{host}:{TV_PORT}") })
}

/// A string of the TV's answer, ready to print.
fn text(value: &Value) -> String {
    plain(value.as_str().unwrap_or_default())
}

/// Words from the TV or a plugin without the characters that steer a terminal.
fn plain(words: &str) -> String {
    words.chars().filter(|c| !c.is_control()).collect()
}

enum Sent<'a> {
    Nothing,
    Json(Value),
    Bytes(&'a [u8]),
}

struct Reply {
    status: u16,
    body: Value,
    /// The sentence a refusal came with, whether as JSON or as plain words.
    said: Option<String>,
}

impl Reply {
    /// The answer's JSON, or the sentence the TV refused with.
    fn ok(self) -> Result<Value, String> {
        if (200..300).contains(&self.status) {
            return Ok(self.body);
        }
        Err(self.said.unwrap_or_else(|| format!("The TV answered with error {}.", self.status)))
    }
}

fn call(method: &str, address: &str, path: &str, token: Option<&str>, sent: Sent) -> Result<Reply, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).timeout_connect(Some(Duration::from_secs(8))).http_status_as_error(false).proxy(None).build().into();
    let url = format!("http://{address}{path}");
    let os = match std::env::consts::OS {
        "macos" => "Macintosh",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    let agent_name = format!("lgp-tool/{} ({os})", env!("CARGO_PKG_VERSION"));
    let bearer = token.map(|t| format!("Bearer {t}"));
    let result = match (method, sent) {
        ("GET", _) => {
            let mut request = agent.get(&url).header("User-Agent", &agent_name);
            if let Some(bearer) = &bearer {
                request = request.header("Authorization", bearer);
            }
            request.call()
        }
        (_, sent) => {
            let mut request = agent.post(&url).header("User-Agent", &agent_name);
            if let Some(bearer) = &bearer {
                request = request.header("Authorization", bearer);
            }
            match sent {
                Sent::Nothing => request.send_empty(),
                Sent::Json(body) => request.header("Content-Type", "application/json").send(body.to_string()),
                Sent::Bytes(body) => request.header("Content-Type", "application/octet-stream").send(body),
            }
        }
    };
    let mut response = result.map_err(|e| format!("The TV at {address} didn't answer ({e}). Check it is on, and that Phone companion is on in Lounge's Settings."))?;
    let status = response.status().as_u16();
    let words = response.body_mut().read_to_string().unwrap_or_default();
    let body: Value = serde_json::from_str(&words).unwrap_or(Value::Null);
    let said = match body["error"].as_str() {
        Some(error) => Some(plain(error)),
        None => Some(plain(words.trim())).filter(|words| body.is_null() && !words.is_empty() && words.len() <= 400),
    };
    Ok(Reply { status, body, said })
}

/// The TVs this computer is paired with, kept beside the signing key and readable only by its
/// owner: `{"last": address, "tvs": {address: {"token": …, "name": …}}}`.
struct Tvs {
    path: PathBuf,
    doc: Value,
}

impl Tvs {
    fn load() -> Result<Tvs, String> {
        let path = config_dir()?.join("tvs.json");
        let doc = match std::fs::read(&path) {
            // A list that will not read is left for its owner to look at, never written over.
            Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
                .ok()
                .filter(|doc| doc["tvs"].is_object())
                .ok_or_else(|| format!("{} can't be read as the list of paired TVs. Move it away, then pair again.", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({ "tvs": {} }),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        Ok(Tvs { path, doc })
    }

    /// The TV last sent to, for a run that names none.
    fn last(&self) -> Option<String> {
        self.doc["last"].as_str().map(str::to_string)
    }

    fn token(&self, address: &str) -> Option<String> {
        self.doc["tvs"][address]["token"].as_str().map(str::to_string)
    }

    fn name(&self, address: &str) -> String {
        plain(self.doc["tvs"][address]["name"].as_str().unwrap_or(address))
    }

    fn keep(&mut self, address: &str, token: &str, name: &str) -> Result<(), String> {
        self.doc["tvs"][address] = json!({ "token": token, "name": name });
        self.doc["last"] = address.into();
        self.save()
    }

    /// Makes this the TV a run that names none sends to.
    fn used(&mut self, address: &str) -> Result<(), String> {
        if self.doc["last"] == address {
            return Ok(());
        }
        self.doc["last"] = address.into();
        self.save()
    }

    /// Writes the list whole beside itself and moves it into place, so a write that fails
    /// leaves the list as it was. The new file is readable only by its owner.
    fn save(&self) -> Result<(), String> {
        let fresh = self.path.with_extension("json.new");
        let named = |e: std::io::Error| format!("{}: {e}", fresh.display());
        std::fs::create_dir_all(self.path.parent().unwrap_or(Path::new("."))).map_err(named)?;
        let _ = std::fs::remove_file(&fresh);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&fresh).map_err(named)?;
        file.write_all(serde_json::to_string_pretty(&self.doc).map_err(|e| e.to_string())?.as_bytes()).map_err(named)?;
        std::fs::rename(&fresh, &self.path).map_err(named)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tv_s_address_is_read_however_it_was_copied() {
        for typed in ["192.168.0.20", "192.168.0.20:8787", "http://192.168.0.20:8787", " http://192.168.0.20:8787/#token=abc "] {
            assert_eq!(tv_address(typed).unwrap(), "192.168.0.20:8787", "{typed}");
        }
        assert_eq!(tv_address("tv.local:9000/").unwrap(), "tv.local:9000");
        assert_eq!(tv_address("[fe80::1]").unwrap(), "[fe80::1]:8787");
        assert_eq!(tv_address("[fe80::1]:8787").unwrap(), "[fe80::1]:8787");
        for typed in ["", "https://tv.example", "living room"] {
            assert!(tv_address(typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn only_the_lines_an_install_added_are_new() {
        let log = |lines: &[&str]| lines.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let now = log(&["1 info: a", "2 info: b", "3 info: a", "4 error: c"]);
        assert_eq!(new_lines(&log(&["1 info: a", "2 info: b"]), &now), &now[2..]);
        assert_eq!(new_lines(&[], &now), &now[..]);
        // The line last seen has rolled out of what the TV keeps.
        assert_eq!(new_lines(&log(&["0 info: gone"]), &now), &now[..]);
        assert!(new_lines(&now, &now).is_empty());
    }

    #[test]
    fn a_crate_s_name_reads_as_a_plugin_s() {
        assert_eq!(sentence_case("my-plugin"), "My plugin");
        assert_eq!(sentence_case("bins"), "Bins");
    }
}
