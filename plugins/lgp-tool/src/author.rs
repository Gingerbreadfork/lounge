//! What a plugin's author runs: `new` starts a crate, `build` makes its signed bundle and
//! `install` sends the bundle to a TV this computer is paired with, as a phone is. `set`,
//! `log` and `remove` then fill in the plugin's settings there, read its log and take it off.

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
/// How long a command waits for the plugin's refresh on the TV.
const REFRESH_WAIT: Duration = Duration::from_secs(30);
/// How long a refresh is taken to be the last, on a TV that does not say whether another follows.
const SETTLE_WAIT: Duration = Duration::from_secs(3);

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

/// The test a new crate starts with, for an SDK that has `sdk::testing`.
const LIB_TEST: &str = r#"
#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    /// `cargo test` runs this on your computer, with a stand-in for the TV.
    #[test]
    fn a_refresh_brings_two_tiles() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.at(1_767_225_600_000);
        let items = Mine::refresh(&tv.context()).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(tv.logs(), ["info: refreshed at 1767225600000"]);
    }
}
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
    // The SDK at the tool's own release is the one a crate takes unless a folder is named.
    let tested = flag(args, "--sdk").is_some() || has_test_host(env!("CARGO_PKG_VERSION"));
    let lib_rs = LIB_RS.replace("@ID@", &format!("{id:?}")).replace("@NAME@", &format!("{name:?}")).replace("@ROW_TITLE@", &format!("{:?}", format!("From {name}")));
    write("src/lib.rs", if tested { lib_rs + LIB_TEST } else { lib_rs })?;
    // A store kept with `run --state` can hold the tokens of a sign-in, so it stays out of git.
    write(".gitignore", "target/\n*.lgp\n*state.json\n".into())?;
    println!("Made {name} in {}, with the id {id}. The id names the plugin on a TV for good, so choose your own in src/lib.rs before you share it.", folder.display());
    println!("\n  cd {}\n  lgp-tool run        build it and print what it would put on the TV\n  lgp-tool install    build it, sign it and send it to your TV", folder.display());
    if tested {
        println!("  cargo test          run the test it starts with on this computer");
    }
    println!("\nA tutorial goes on from here: {SDK_SOURCE}/blob/main/docs/PLUGIN_TUTORIAL.md");
    Ok(())
}

/// Whether the SDK released as `version` has `sdk::testing`. The releases up to 0.9.8 do not.
fn has_test_host(version: &str) -> bool {
    let mut numbers = version.split('.').map(|part| part.parse::<u32>().unwrap_or(0));
    [numbers.next().unwrap_or(0), numbers.next().unwrap_or(0), numbers.next().unwrap_or(0)] > [0, 9, 8]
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

/// Builds the crate in `folder` and writes its signed bundle beside its Cargo.toml, carrying
/// the pictures in the crate's `assets` folder.
fn bundle_of(folder: &Path, args: &[String]) -> Result<PathBuf, String> {
    let key = signing_key(args)?;
    let module = build_wasm(folder)?;
    let wasm = std::fs::read(&module).map_err(|e| format!("{}: {e}", module.display()))?;
    let file = Path::new(module.file_stem().unwrap_or_default()).with_extension("lgp");
    let out = if folder == Path::new(".") { file } else { folder.join(file) };
    sign_to(&wasm, None, &crate::carried_in(&folder.join("assets"))?, &key, &out.to_string_lossy())?;
    // Text with no translation is shown in English, which nothing else would point out.
    if let Ok(checked) = crate::words::check(folder).map(|checked| checked.problems.len())
        && checked > 0
    {
        let named = if folder == Path::new(".") { String::new() } else { format!(" {}", folder.display()) };
        println!("translations: {checked} problems; lgp-tool words check{named} lists them");
    }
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
    let read = Bundle::read(&bundle).map_err(|e| named(&e))?;
    let (publisher, id) = (read.publisher_hex(), read.manifest.id);
    let (tv, _) = Tv::open(args)?;
    // What the plugin has logged so far, so only what this install adds is printed.
    let logged = tv.log(&id)?;
    let plugin = tv.send("POST", "/api/plugins/install", Sent::Bytes(&bytes)).map_err(|refused| match tv.plugin(&id) {
        // A TV keeps to the key a plugin first came with, so a copy from another key has to go first.
        Ok(there) if there["publisher"].as_str().is_some_and(|theirs| theirs != publisher) => {
            format!("{refused}\nTo put this one in its place, run lgp-tool remove {id}, which also removes its settings on the TV, then lgp-tool install --on.")
        }
        _ => refused,
    })?;
    println!("{} {} is on {}.", text(&plugin["name"]), text(&plugin["version"]), tv.name);
    let mut on = plugin["enabled"] == true;
    let more: Vec<String> = plugin["updateAsksToReach"].as_array().into_iter().flatten().map(text).collect();
    if !more.is_empty() {
        println!("This version also asks to reach {}, so the TV turned it off.", more.join(", "));
    }
    if !on && args.iter().any(|a| a == "--on") {
        tv.send("POST", &format!("/api/plugins/{id}/enable"), Sent::Nothing)?;
        if !more.is_empty() {
            println!("Turned on, which allows that.");
        }
        on = true;
    }
    if !on {
        println!("It is off. Run lgp-tool install --on, or turn it on in Lounge's Settings under Plugins.");
        return Ok(());
    }
    // An install clears the time of the last refresh, so one that is there is this version's.
    tv.refreshed(&id, None, &logged)
}

/// Fills in settings of a plugin on the TV, as `key=value`, or `key=` to clear one. A value
/// named with `--ask key` is typed here and not shown, so a password stays out of the
/// shell's history.
pub fn set(args: &[String]) -> Result<(), String> {
    let (target, rest) = split_target(args, |arg| !arg.contains('='));
    if rest.iter().any(|word| !word.contains('=')) {
        // The word is not repeated: it may be a password typed with a space for the equals sign.
        return Err("Each setting is written key=value, with no space around the equals sign. A plugin is named once, before them.".into());
    }
    let asked: Vec<&String> = args.iter().enumerate().filter(|(_, arg)| *arg == "--ask").map(|(at, _)| args.get(at + 1).ok_or(USAGE)).collect::<Result<_, _>>()?;
    if rest.is_empty() && asked.is_empty() {
        return Err("Name what to set as key=value, or --ask key to type a value here without showing it.".into());
    }
    let id = plugin_id(target)?;
    let (tv, plugins) = Tv::open(args)?;
    let plugin = on_tv(&plugins, &id, &tv)?;
    let (name, settings) = (text(&plugin["name"]), plugin["settings"].as_array().cloned().unwrap_or_default());
    let known: Vec<String> = settings.iter().map(|s| text(&s["key"])).collect();
    let keys = rest.iter().map(|pair| pair.split_once('=').map_or(*pair, |(key, _)| key)).chain(asked.iter().map(|key| key.as_str()));
    if let Some(stray) = keys.clone().find(|key| !known.iter().any(|k| k == key)) {
        let has = if known.is_empty() { "It has no settings.".to_string() } else { format!("Its settings are {}.", known.join(", ")) };
        return Err(format!("{name} has no setting {:?}. {has}", plain(stray)));
    }
    // Everything is checked before a value is asked for, so nothing is typed in vain.
    let mut values: Vec<(String, Option<String>)> = Vec::new();
    for pair in &rest {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        values.push((key.to_string(), Some(value.to_string()).filter(|v| !v.is_empty())));
    }
    for key in asked {
        let value = ask_hidden(&format!("the value for {key}"))?;
        if value.is_empty() {
            return Err(format!("Nothing was typed for {key}, so nothing was saved. To clear it, write {key}= instead."));
        }
        values.push((key.clone(), Some(value)));
    }
    // What decides where the plugin connects goes first and a password last: the TV forgets a
    // plugin's passwords when the address they were entered for moves.
    let hosts: Vec<String> = plugin["fetchHosts"].as_array().into_iter().flatten().map(text).collect();
    let rank = |key: &str| {
        let kind = settings.iter().find(|s| s["key"] == key).and_then(|s| s["kind"].as_str()).unwrap_or_default().to_string();
        if kind == "url" || hosts.iter().any(|h| h.strip_prefix('$') == Some(key)) {
            0
        } else if kind == "password" || kind == "secret_url" {
            2
        } else {
            1
        }
    };
    values.sort_by_key(|(key, _)| rank(key));
    let logged = tv.log(&id)?;
    let mut saved: Vec<&str> = Vec::new();
    for (key, value) in &values {
        if let Err(e) = tv.send("PUT", &format!("/api/plugins/{id}/settings"), Sent::Json(json!({ "key": key, "value": value }))) {
            let left: Vec<&str> = values.iter().map(|(key, _)| key.as_str()).filter(|key| !saved.contains(key)).collect();
            let done = if saved.is_empty() { "Nothing was saved".to_string() } else { format!("{} was saved", saved.join(", ")) };
            return Err(format!("{e}\n{done} and {} was not.", left.join(", ")));
        }
        saved.push(key);
    }
    println!("Saved {} for {name} on {}.", saved.join(", "), tv.name);
    if plugin["enabled"] != true {
        println!("It is off, so nothing was refreshed.");
        return Ok(());
    }
    tv.refreshed(&id, plugin["lastRefreshMs"].as_i64(), &logged)
}

/// Prints what a plugin has logged on the TV.
pub fn log(args: &[String]) -> Result<(), String> {
    let id = plugin_id(one_target(args)?)?;
    let (tv, plugins) = Tv::open(args)?;
    on_tv(&plugins, &id, &tv)?;
    let log = tv.log(&id)?;
    if log.is_empty() {
        println!("Nothing logged yet.");
    }
    print_log(&log);
    Ok(())
}

/// Removes a plugin from the TV, with its settings and what it kept there, once the person
/// says yes at the terminal or `--yes` says it for them.
pub fn remove(args: &[String]) -> Result<(), String> {
    let id = plugin_id(one_target(args)?)?;
    let (tv, plugins) = Tv::open(args)?;
    let name = text(&on_tv(&plugins, &id, &tv)?["name"]);
    if !args.iter().any(|a| a == "--yes") {
        if !std::io::stdin().is_terminal() {
            return Err(format!("Nobody is at the keyboard to say yes. Add --yes to remove {name} ({id}) from {}.", tv.name));
        }
        eprint!("Remove {name} ({id}) from {}, with its settings and what it kept there? Type yes: ", tv.name);
        let _ = std::io::stderr().flush();
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer).map_err(|e| e.to_string())?;
        if answer.trim() != "yes" {
            return Err("Nothing was removed.".into());
        }
    }
    tv.send("POST", &format!("/api/plugins/{id}/remove"), Sent::Nothing)?;
    println!("Removed {name} ({id}) from {}, with its settings and what it kept there.", tv.name);
    Ok(())
}

/// The one plugin a command names, or none when it names nothing.
fn one_target(args: &[String]) -> Result<Option<&str>, String> {
    let (target, rest) = split_target(args, |_| true);
    if rest.is_empty() { Ok(target) } else { Err("Name one plugin: its folder, its bundle or its id.".into()) }
}

/// The flags of these commands that are followed by a value.
const VALUED: [&str; 4] = ["--tv", "--code", "--key", "--ask"];
/// How long a command waits between two looks at the TV.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// The words of a command line that are neither flags nor their values: the first that
/// `names_a_plugin` accepts, and the rest.
fn split_target(args: &[String], names_a_plugin: impl Fn(&str) -> bool) -> (Option<&str>, Vec<&str>) {
    let mut words = Vec::new();
    let mut skip = false;
    for arg in args {
        if skip {
            skip = false;
        } else if arg.starts_with("--") {
            skip = VALUED.contains(&arg.as_str());
        } else {
            words.push(arg.as_str());
        }
    }
    let target = words.iter().position(|word| names_a_plugin(word)).map(|at| words.remove(at));
    (target, words)
}

/// The id of the plugin a command is about: the one named, or the one whose bundle is in the
/// folder named or in this one. A name that is both a folder without a bundle and an id is the id.
fn plugin_id(named: Option<&str>) -> Result<String, String> {
    let read = |bundle: &Path| Bundle::read(bundle).map(|b| b.manifest.id).map_err(|e| format!("{}: {e}", bundle.display()));
    let bundles_in = |folder: &Path| -> Result<Vec<PathBuf>, String> {
        let mut bundles: Vec<PathBuf> = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "lgp")).collect();
        bundles.sort();
        Ok(bundles)
    };
    let folder = match named {
        Some(file) if file.ends_with(".lgp") => return read(Path::new(file)),
        Some(both) if Path::new(both).is_dir() && valid_plugin_id(both) && bundles_in(Path::new(both))?.is_empty() => return Ok(both.to_string()),
        Some(folder) if Path::new(folder).is_dir() => Path::new(folder),
        Some(id) if valid_plugin_id(id) => return Ok(id.to_string()),
        Some(other) => return Err(format!("{other:?} is not a plugin's folder, its bundle or its id, such as com.you.thing")),
        None => Path::new("."),
    };
    match bundles_in(folder)?.as_slice() {
        [one] => read(one),
        [] => Err(format!("{} holds no bundle yet. Run lgp-tool install there first, or name the plugin by its id, such as com.you.thing.", folder.display())),
        several => Err(format!("{} holds {} bundles. Name one of them, or the plugin by its id.", folder.display(), several.len())),
    }
}

/// The plugin with this id among those the TV listed, or what to do when it is not there.
fn on_tv<'a>(plugins: &'a [Value], id: &str, tv: &Tv) -> Result<&'a Value, String> {
    plugins.iter().find(|p| p["id"] == id).ok_or_else(|| format!("{id} isn't on {}. Put it there with lgp-tool install.", tv.name))
}

fn print_log(lines: &[String]) {
    for line in lines {
        println!("  {}", plain(said(line)));
    }
}

/// A log line without the time in milliseconds the TV puts before it, which says nothing here.
fn said(line: &str) -> &str {
    line.split_once(' ').filter(|(when, _)| when.chars().all(|c| c.is_ascii_digit())).map_or(line, |(_, said)| said)
}

/// A TV this computer is paired with, and the token it gave.
struct Tv {
    address: String,
    token: String,
    name: String,
}

impl Tv {
    /// The TV `--tv` names, or the one last sent to, paired now when it is not yet, with its
    /// list of plugins. Reading the list is the first call with the token, which a TV may
    /// have forgotten.
    fn open(args: &[String]) -> Result<(Tv, Vec<Value>), String> {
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
        let mut listed = call("GET", &address, "/api/plugins", Some(&token), Sent::Nothing)?;
        if listed.status == 401 {
            eprintln!("The TV at {address} has forgotten this computer.");
            token = pair(&address, None, &mut tvs)?;
            listed = call("GET", &address, "/api/plugins", Some(&token), Sent::Nothing)?;
        }
        let plugins = listed.ok()?.as_array().cloned().unwrap_or_default();
        tvs.used(&address)?;
        let name = tvs.name(&address);
        Ok((Tv { address, token, name }, plugins))
    }

    /// The TV's answer to a request, or the sentence it refused with.
    fn send(&self, method: &str, path: &str, sent: Sent) -> Result<Value, String> {
        call(method, &self.address, path, Some(&self.token), sent)?.ok()
    }

    /// The plugin's log on the TV, oldest line first.
    fn log(&self, id: &str) -> Result<Vec<String>, String> {
        Ok(lines(&self.send("GET", &format!("/api/plugins/{id}/log"), Sent::Nothing)?))
    }

    /// The plugin as the TV lists it now.
    fn plugin(&self, id: &str) -> Result<Value, String> {
        let plugins = self.send("GET", "/api/plugins", Sent::Nothing)?;
        Ok(plugins.as_array().into_iter().flatten().find(|p| p["id"] == id).cloned().unwrap_or_default())
    }

    /// Waits until no refresh of the plugin is waiting or running and prints how the last one
    /// went, with the log lines added to those in `logged`. A TV whose Lounge does not say
    /// whether one is running is watched for a refresh later than the one at `since`.
    fn refreshed(&self, id: &str, since: Option<i64>, logged: &[String]) -> Result<(), String> {
        let started = Instant::now();
        let at = |plugin: &Value| plugin["lastRefreshMs"].as_i64();
        let mut plugin = self.plugin(id)?;
        // The stamp of a refresh that came in since `since`, and when it was first seen.
        let mut newer: Option<(i64, Instant)> = None;
        loop {
            let done = match plugin["refreshing"].as_bool() {
                Some(busy) => !busy && at(&plugin).is_some(),
                None => {
                    // Each newer refresh may be followed by one more, so it is given a moment.
                    if let Some(stamp) = at(&plugin).filter(|stamp| Some(*stamp) != since && newer.is_none_or(|(seen, _)| seen != *stamp)) {
                        newer = Some((stamp, Instant::now()));
                    }
                    newer.is_some_and(|(_, seen)| seen.elapsed() > SETTLE_WAIT)
                }
            };
            if done {
                break;
            }
            if started.elapsed() > REFRESH_WAIT {
                println!("It is on and still refreshing. Its page under Plugins on the TV says how that goes.");
                return Ok(());
            }
            std::thread::sleep(LOOK_EVERY);
            plugin = self.plugin(id)?;
        }
        // The count of items follows the refresh by a moment.
        std::thread::sleep(LOOK_EVERY);
        let plugin = self.plugin(id)?;
        let log = self.log(id)?;
        let lines = new_lines(logged, &log);
        if !plugin["ask"]["say"].is_null() {
            println!("It is on and waits for you: {}", text(&plugin["ask"]["say"]));
        } else if !plugin["lastError"].is_null() {
            println!("It is on, and its refresh failed: {}", text(&plugin["lastError"]));
        } else {
            // The TV counts the items once their pictures are in, so the refresh's own line is asked first.
            let items = brought(lines).or(plugin["items"].as_u64()).unwrap_or(0);
            println!("It is on and refreshed, with {items} {}.", if items == 1 { "item" } else { "items" });
        }
        print_log(lines);
        Ok(())
    }
}

/// How many items the latest refresh in `lines` brought, from the line the TV logs for it.
fn brought(lines: &[String]) -> Option<u64> {
    lines.iter().rev().find_map(|line| said(line).strip_prefix("info: refreshed: ")?.split_once(" items in ")?.0.parse().ok())
}

fn lines(log: &Value) -> Vec<String> {
    log.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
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

/// Asks at the terminal for `what` without showing what is typed, or reads it from input
/// that is piped in. A terminal that cannot hide typing is said before anything is typed.
fn ask_hidden(what: &str) -> Result<String, String> {
    let at_terminal = std::io::stdin().is_terminal();
    let echo = |on: bool| Command::new("stty").arg(if on { "echo" } else { "-echo" }).status().is_ok_and(|s| s.success());
    let hidden = at_terminal && echo(false);
    if at_terminal {
        if !hidden {
            eprintln!("This terminal can't hide what is typed, so the value will show.");
        }
        eprint!("{}: ", capitalised(what));
        let _ = std::io::stderr().flush();
    }
    let mut answer = String::new();
    let read = std::io::stdin().read_line(&mut answer);
    if hidden {
        echo(true);
        eprintln!();
    }
    if read.map_err(|e| e.to_string())? == 0 {
        return Err(format!("lgp-tool was given nothing for {what}."));
    }
    Ok(answer.trim_end_matches(['\r', '\n']).to_string())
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
        (method, sent) => {
            let mut request = if method == "PUT" { agent.put(&url) } else { agent.post(&url) }.header("User-Agent", &agent_name);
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
    fn the_starter_test_waits_for_an_sdk_that_can_run_it() {
        assert_eq!(["0.9.8", "0.9", "0.4.3", ""].map(has_test_host), [false; 4]);
        assert_eq!(["0.9.9", "0.10.0", "1.0.0", "0.9.10"].map(has_test_host), [true; 4]);
    }

    #[test]
    fn the_items_a_refresh_brought_are_read_from_its_own_line() {
        let lines = |all: &[&str]| all.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        assert_eq!(brought(&lines(&["1767225600000 info: refreshed: 2 items in 5 ms", "1767225600900 warn: slow", "1767225601000 info: refreshed: 8 items in 757 ms"])), Some(8));
        assert_eq!(brought(&lines(&["info: refreshed: 1 items in 3 ms"])), Some(1));
        assert_eq!(brought(&lines(&["1767225600000 info: refreshed at 1767225600000", "1767225600000 warn: refreshed: 9 items in 1 ms"])), None);
    }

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
