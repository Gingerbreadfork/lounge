//! `lgp-tool`: the plugin developer's command line.
//!
//! ```text
//! lgp-tool new <folder> [--id com.you.thing] [--name "My plugin"] [--sdk folder]    start a plugin's crate
//! lgp-tool build [folder] [--key key-file]         build the crate and write its signed bundle beside Cargo.toml
//! lgp-tool install [folder|bundle.lgp] [--tv address] [--code digits] [--on] [--key key-file]
//! lgp-tool set [folder|bundle.lgp|id] key=value... [--ask key]... [--tv address]    fill in the plugin's settings on the TV
//! lgp-tool log [folder|bundle.lgp|id] [--tv address]       print what the plugin has logged on the TV
//! lgp-tool remove [folder|bundle.lgp|id] [--yes] [--tv address]    take the plugin off the TV, with its settings
//! lgp-tool keygen <key-file>                       write a new Ed25519 signing key (hex seed, mode 0600, never over a file)
//! lgp-tool bundle <plugin.wasm> <key-file> <out.lgp> [--manifest manifest.json] [--assets folder]
//! lgp-tool inspect <bundle.lgp>                    print the manifest and verify the signature
//! lgp-tool words sync [folder] [--add tag]...      write the crate's translation catalogs from the text in its source
//! lgp-tool words check [folder]                    say what is missing or wrong in the catalogs
//! lgp-tool run [folder|plugin.wasm|bundle.lgp] [--set key=value]... [--secret key=value]... [--fixtures dir] [--now ms] [--artwork] [--state file] [--search query] [--resolve action] [--sheet id] [--told what=item] [--chat words|request.json] [--lang tag] [--utc-offset minutes] [--next-utc-offset ms,minutes] [--clock 12|24] [--tier a|b|c] [--hidden-row id]... [--app package]... [--language tag] [--no-zones] [--sign-out] [--json]
//! ```
//! `new`, `build`, `install`, `set`, `log` and `remove` are in [`author`] and `words` in [`words`]; `--sdk` takes the SDK from a folder on this
//! computer instead of the repository. `run` with a folder, or with no file at all, builds the
//! crate there first. It executes `refresh`, or `search`, `resolve`, `sheet` or `told`, with a host that keeps key-values in memory, or in
//! the `--state` file between runs as the TV keeps them between refreshes, reads settings from
//! the flags, and fetches live unless `--fixtures` points at a directory of fixtures; [`FIXTURES`]
//! describes them. `--now` fixes the clock a refresh is given, `--lang` the language the
//! plugin answers in, each `--hidden-row` one of its rows the person hid, and each `--app` one
//! of the manifest's `for_apps` that is on the TV. A plugin that asks how a time zone's clock runs
//! is answered from the time zone database built into this tool, or not at all with `--no-zones`,
//! as on a Lounge too old to say. `--sign-out` first deletes from the `--state`
//! file what the manifest's `sign_in_keys` name, as Sign out on the plugin's page does. It prints the
//! log, the fuel used and the items, or with `--json` every item as JSON and the log on stderr,
//! then any pictures the TV would not show; `--artwork` downloads each one as the TV would to
//! find out. `--resolve` prints each field of the action that came back on a line of its own, or
//! with `--json` the whole action.

use ed25519_dalek::{Signer, SigningKey};
use lounge_plugin_api::{HttpRequest, HttpResponse, Item, ItemKind, Manifest, RefreshContext, GLYPHS};
use lounge_plugins::bundle::Bundle;
use lounge_plugins::PluginError;
use lounge_plugins::host::{kept, kept_results, kept_sheet, rowless, Host, Kept, Limits, Services, MAX_ARTWORK_BYTES, SEARCH_LIMIT, WINDOW_HOURS};
use lounge_plugins::http::{host_of, host_permitted, reach, redact, too_large, Fetcher, Opened, Refusal};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod author;
mod words;
mod zones;

fn main() {
    let given: Vec<String> = std::env::args().skip(1).collect();
    let command = given.first().map(String::as_str).unwrap_or_default();
    let args = match arguments(command, given.get(1..).unwrap_or_default()) {
        Ok(Some(args)) => Ok(args),
        Ok(None) => {
            println!("{}", usage_of(command));
            return;
        }
        Err(refused) => Err(refused),
    };
    let result = args.and_then(|args| match command {
        "new" => author::new(&args),
        "build" => author::build(&args),
        "install" => author::install(&args),
        "set" => author::set(&args),
        "log" => author::log(&args),
        "remove" => author::remove(&args),
        "keygen" => keygen(&args),
        "bundle" => bundle(&args),
        "inspect" => inspect(&args),
        "run" => run(&args),
        "words" => words::words(&args),
        _ => Err(format!("{USAGE}\n\n{FIXTURES}")),
    });
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

const USAGE: &str = "usage: lgp-tool new <folder> [--id com.you.thing] [--name \"My plugin\"] [--sdk folder] | build [folder] [--key key] | install [folder|lgp] [--tv address] [--code digits] [--on] [--key key] | set [folder|lgp|id] key=value... [--ask key] [--tv address] [--code digits] | log [folder|lgp|id] [--tv address] [--code digits] | remove [folder|lgp|id] [--yes] [--tv address] [--code digits] | keygen <key> | bundle <wasm> <key> <out.lgp> [--manifest m.json] [--assets folder] | inspect <lgp> | words sync [folder] [--add tag] | words check [folder] | run [folder|wasm|lgp] [--set k=v] [--secret k=v] [--fixtures dir] [--now ms] [--artwork] [--state file] [--search q] [--resolve action] [--sheet id] [--told what=item] [--chat words|request.json] [--lang tag] [--utc-offset minutes] [--next-utc-offset ms,minutes] [--clock 12|24] [--tier a|b|c] [--hidden-row id] [--app package] [--language tag] [--no-zones] [--sign-out] [--json]";

const FIXTURES: &str = "fixtures: --fixtures dir answers each fetch from <sha256 of the url, hex>.body in dir.
A request that is not a GET, or carries a body, first looks for <sha256 of \"METHOD url\\nbody\">.body, so
each call of a sign-in or JSON-RPC flow can have its own answer; a missing fixture's error names both files.
A body sent as bytes is hashed as those bytes.
The body may be binary, such as a gzip file: as on the TV, it reaches the plugin as text when it is UTF-8 and
as body_base64 otherwise, and a body over the TV's 8 MB limit fails the fetch unless the plugin asks to read
the answer in pieces. An optional <sha256>.head
beside it gives the status on its first line (\"404\" or \"HTTP/1.1 404 Not Found\") and headers on the
lines after it (\"WWW-Authenticate: Digest realm=...\"). Without one the answer is 200 with no headers.";

fn keygen(args: &[String]) -> Result<(), String> {
    let out = args.first().ok_or(USAGE)?;
    let key = new_key(Path::new(out))?;
    println!("wrote {out}\npublisher key: {}", hex::encode(key.verifying_key().as_bytes()));
    Ok(())
}

/// Writes a new signing key that only its owner can read, and never over a file.
fn new_key(out: &Path) -> Result<SigningKey, String> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
    let key = SigningKey::from_bytes(&seed);
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(out).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("{} already exists; keygen never replaces a signing key", out.display()),
        _ => format!("{}: {e}", out.display()),
    })?;
    std::io::Write::write_all(&mut file, hex::encode(seed).as_bytes()).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(key)
}

fn load_key(path: &str) -> Result<SigningKey, String> {
    let hex_seed = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let seed: [u8; 32] = hex::decode(hex_seed.trim())
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| "key must be 32 bytes".to_string())?;
    Ok(SigningKey::from_bytes(&seed))
}

fn bundle(args: &[String]) -> Result<(), String> {
    let wasm_path = args.first().ok_or(USAGE)?;
    let key_path = args.get(1).ok_or(USAGE)?;
    let out = args.get(2).ok_or(USAGE)?;
    let wasm = std::fs::read(wasm_path).map_err(|e| format!("{wasm_path}: {e}"))?;
    let assets = match flag(args, "--assets") {
        Some(folder) if !Path::new(&folder).is_dir() => return Err(format!("--assets {folder}: there is no such folder")),
        Some(folder) => carried_in(Path::new(&folder))?,
        None => Vec::new(),
    };
    sign_to(&wasm, flag(args, "--manifest").as_deref(), &assets, &load_key(key_path)?, out).map(|_| ())
}

/// The pictures in a plugin's `assets` folder, by name, for its bundle to carry. A folder
/// that is not there holds none, and a file whose name opens with a dot is passed over.
fn carried_in(folder: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    use lounge_plugin_api::{drawable_vector, valid_asset_name, MAX_ASSETS, MAX_ASSETS_BYTES, MAX_ASSET_BYTES, MAX_VECTOR_BYTES};
    let files = match std::fs::read_dir(folder) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", folder.display())),
    };
    let mut carried = Vec::new();
    for file in files.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let shown = file.path().display().to_string();
        if name.starts_with('.') {
            continue;
        }
        if !file.path().is_file() {
            return Err(format!("{shown} is a folder: the pictures a bundle carries lie in {} itself", folder.display()));
        }
        if !valid_asset_name(&name) {
            return Err(format!("{shown} can't be carried under that name: use lowercase letters, digits, dots, dashes and underscores, opening with a letter or a digit"));
        }
        let bytes = std::fs::read(file.path()).map_err(|e| format!("{shown}: {e}"))?;
        if bytes.len() > MAX_ASSET_BYTES {
            return Err(format!("{shown} is {} KB, and a carried picture is at most {} KB", bytes.len() / 1024, MAX_ASSET_BYTES / 1024));
        }
        let drawn = bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(&[0xff, 0xd8, 0xff]) || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP");
        // An SVG opens with a tag, and the TV draws only one that is small and declares nothing.
        if bytes.starts_with(b"<") && !drawable_vector(&bytes) {
            return Err(format!("{shown} is not an SVG the TV draws: one opens with its <svg tag, is at most {} KB and has no document type", MAX_VECTOR_BYTES / 1024));
        }
        if !drawn && !drawable_vector(&bytes) {
            return Err(format!("{shown} is not a PNG, JPEG, WebP or SVG picture, which are the ones the TV draws"));
        }
        carried.push((name, bytes));
    }
    carried.sort();
    let all: usize = carried.iter().map(|(_, bytes)| bytes.len()).sum();
    if carried.len() > MAX_ASSETS || all > MAX_ASSETS_BYTES {
        return Err(format!("{} holds {} pictures of {} KB together, and a bundle carries at most {MAX_ASSETS} of {} KB together", folder.display(), carried.len(), all / 1024, MAX_ASSETS_BYTES / 1024));
    }
    Ok(carried)
}

/// Each carried picture's name with the SHA-256 of its bytes, as the manifest lists them.
fn listed(assets: &[(String, Vec<u8>)]) -> BTreeMap<String, String> {
    use sha2::Digest;
    assets.iter().map(|(name, bytes)| (name.clone(), hex::encode(sha2::Sha256::digest(bytes)))).collect()
}

/// Signs a module with `key` and writes its bundle to `out`, with the pictures in `assets`.
fn sign_to(wasm: &[u8], manifest_path: Option<&str>, assets: &[(String, Vec<u8>)], key: &SigningKey, out: &str) -> Result<Manifest, String> {
    // The manifest comes from the module itself unless one is given; either way it must match.
    // It is written as the module wrote it, so a field this tool does not know stays in.
    let host = Host::new(Arc::new(RunServices::default()), Limits::default());
    let mut written = host.manifest_json_of(&host.load("probe", Manifest::default(), wasm).map_err(explained)?).map_err(explained)?;
    // The pictures are listed by the tool, whatever the module said of them, since the tool packs them.
    if let Some(fields) = written.as_object_mut() {
        fields.remove("assets");
        if !assets.is_empty() {
            fields.insert("assets".into(), serde_json::to_value(listed(assets)).map_err(|e| e.to_string())?);
        }
    }
    let reported: Manifest = serde_json::from_value(written.clone()).map_err(|e| e.to_string())?;
    let manifest_json = match manifest_path {
        Some(p) => {
            let bytes = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?;
            let given: Manifest = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            if given != reported {
                return Err("manifest.json differs from what the module reports and the pictures given".into());
            }
            bytes
        }
        None => serde_json::to_vec_pretty(&written).map_err(|e| e.to_string())?,
    };
    reported.validate()?;
    let sig = key.sign(&Bundle::signed_bytes(&manifest_json, wasm));
    Bundle::write_with(Path::new(out), &manifest_json, wasm, assets, key.verifying_key().as_bytes(), &sig.to_bytes()).map_err(at(out))?;
    let carries = if assets.is_empty() { String::new() } else { format!(", {} pictures", assets.len()) };
    println!("{out}: {} v{} ({} bytes of wasm{carries}), publisher {}", reported.id, reported.version, wasm.len(), hex::encode(key.verifying_key().as_bytes()));
    Ok(reported)
}

fn inspect(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or(USAGE)?;
    let b = Bundle::read(Path::new(path)).map_err(at(path))?;
    b.verify().map_err(|e| e.to_string())?;
    // An icon is said by its size; its text would fill the screen.
    let icon = b.manifest.icon_png().map(|png| format!("a PNG of {} bytes", png.len()));
    let shown = Manifest { icon: icon.or(b.manifest.icon.clone()), ..b.manifest.clone() };
    println!("{}", serde_json::to_string_pretty(&shown).map_err(|e| e.to_string())?);
    println!("publisher {}\nsignature ok, {} bytes of wasm", b.publisher_hex(), b.wasm.len());
    for (name, bytes) in &b.assets {
        println!("carries {name}, {} bytes", bytes.len());
    }
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    // The pictures the bundle carries are known for a crate and for a bundle, not for a bare module.
    let mut carried: Option<BTreeMap<String, String>> = None;
    // A folder, or no file at all, is a plugin's crate to build first.
    let built = match args.first().filter(|a| !a.starts_with("--")) {
        Some(named) if !Path::new(named).is_dir() => named.clone(),
        folder => {
            let folder = Path::new(folder.map_or(".", String::as_str));
            carried = Some(listed(&carried_in(&folder.join("assets"))?));
            author::build_wasm(folder)?.to_string_lossy().into_owned()
        }
    };
    let path = &built;
    let (manifest, wasm) = if path.ends_with(".lgp") {
        let b = Bundle::read(Path::new(path)).map_err(at(path))?;
        b.verify().map_err(|e| e.to_string())?;
        carried = Some(b.manifest.assets.clone());
        (Some(b.manifest), b.wasm)
    } else {
        (None, std::fs::read(path).map_err(|e| format!("{path}: {e}"))?)
    };
    let state = flag(args, "--state").map(PathBuf::from);
    // Where and what the TV is taken to be: at UTC and of the first tier unless a flag says otherwise.
    let utc_offset_minutes: i32 = match flag(args, "--utc-offset") {
        Some(minutes) => minutes.parse().ok().filter(|m| (-720..=840).contains(m)).ok_or_else(|| format!("--utc-offset {minutes}: give the minutes from UTC, from -720 to 840, such as 600 or -300"))?,
        None => 0,
    };
    // What the TV tells a plugin of itself has flags of its own and is not a setting to fill in.
    if let Some(own) = pairs(args, "--set").into_keys().chain(pairs(args, "--secret").into_keys()).find(|key| key.starts_with('$')) {
        return Err(format!("--set {own}: a key that opens with $ is the TV's own. Use --lang, --utc-offset, --next-utc-offset, --clock, --tier, --hidden-row or --app."));
    }
    let tier = flag(args, "--tier").unwrap_or_else(|| "a".into());
    if !["a", "b", "c"].contains(&tier.as_str()) {
        return Err(format!("--tier {tier}: a tier is a, b or c"));
    }
    // When the TV's clock next changes for daylight saving: never, unless a flag says.
    let next_utc_offset = match flag(args, "--next-utc-offset") {
        Some(change) => {
            let read = change.split_once(',').and_then(|(at_ms, minutes)| Some((at_ms.trim().parse::<i64>().ok()?, minutes.trim().parse::<i32>().ok()?)));
            Some(read.filter(|(at_ms, minutes)| *at_ms > 0 && (-720..=840).contains(minutes)).ok_or_else(|| format!("--next-utc-offset {change}: give the moment in milliseconds and the minutes from UTC from then, such as 1806768000000,600"))?)
        }
        None => None,
    };
    let clock = flag(args, "--clock").unwrap_or_else(|| "12".into());
    if !["12", "24"].contains(&clock.as_str()) {
        return Err(format!("--clock {clock}: a clock shows 12 hours or 24"));
    }
    let now_ms: i64 = match flag(args, "--now") {
        Some(ms) => ms.parse().map_err(|_| format!("--now takes milliseconds since 1970, not {ms:?}"))?,
        None => std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0),
    };
    let services = Arc::new(RunServices {
        kv: Mutex::new(state.as_deref().map(load_state).transpose()?.unwrap_or_default()),
        settings: Mutex::new(as_the_tv_tells(pairs(args, "--set"), flag(args, "--lang").as_deref(), (utc_offset_minutes, next_utc_offset), &clock, &tier, &every(args, "--hidden-row"), &every(args, "--app"))),
        secrets: Mutex::new(pairs(args, "--secret")),
        fixtures: flag(args, "--fixtures").map(PathBuf::from),
        zones_at: (!args.iter().any(|a| a == "--no-zones")).then_some(now_ms),
        ..Default::default()
    });
    let host = Host::new(services.clone(), Limits::default());
    let manifest = match manifest {
        Some(m) => m,
        None => host.manifest_of(&host.load("probe", Manifest::default(), &wasm).map_err(explained)?).map_err(explained)?,
    };
    // A value the TV would not keep for a setting is said here, where the TV would refuse it.
    {
        let mut settings = services.settings.lock();
        for spec in &manifest.settings {
            let Some(given) = settings.get(&spec.key).cloned() else { continue };
            // A password is kept exactly as typed, since spaces at its ends can be part of it.
            let typed = if spec.kind == lounge_plugin_api::SettingKind::Password { given.as_str() } else { given.trim() };
            match spec.kept(typed) {
                Some(kept) => drop(settings.insert(spec.key.clone(), kept)),
                None => return Err(format!("--set {}={given}: the setting can't take that value, so the TV would not keep it", spec.key)),
            }
        }
    }
    secrets_from_settings(&manifest, &mut services.settings.lock(), &mut services.secrets.lock());
    if args.iter().any(|a| a == "--sign-out") {
        if state.is_none() {
            return Err("--sign-out forgets what --state keeps between runs, so give the --state file with it".into());
        }
        let said = sign_out(&manifest, &mut services.kv.lock())?;
        services.logs.lock().push(format!("tv: {said}"));
    }
    let _ = services.manifest.set(manifest.clone());
    let plugin = host.load(&manifest.id.clone(), manifest, &wasm).map_err(explained)?;
    let fuel_used = Arc::new(Mutex::new(None));
    let _ = tracing::subscriber::set_global_default(FuelMeter(fuel_used.clone()));
    let started = std::time::Instant::now();
    if let Some(action) = flag(args, "--resolve") {
        let resolved = host.resolve(&plugin, &action).inspect_err(|_| print_logs(&services));
        // A resolve may sign in again, so its key-values are kept as a refresh's are.
        if let Some(file) = &state {
            save_state(file, &services.kv.lock())?;
        }
        let resolved = resolved.map_err(|e| e.to_string())?;
        if args.iter().any(|a| a == "--json") {
            for line in services.logs.lock().iter() {
                eprintln!("log: {line}");
            }
            println!("{}", serde_json::to_string_pretty(&resolved).map_err(|e| e.to_string())?);
            return Ok(());
        }
        print_logs(&services);
        let done = if resolved.did_the_work() { " nothing to open, since the plugin did the work" } else { "" };
        println!("resolved in {:.0} ms:{done}", started.elapsed().as_secs_f64() * 1000.0);
        for line in action_lines(&resolved) {
            println!("  {line}");
        }
        return Ok(());
    }
    if let Some(word) = flag(args, "--told") {
        const HOW: &str = "--told takes what was done and the item's id, as in watched=ep:42; what was done is watched, unwatched, hidden or shown";
        let (what, item) = word.split_once('=').ok_or(HOW)?;
        let what: lounge_plugin_api::Deed = serde_json::from_value(what.into()).map_err(|_| HOW)?;
        if what == lounge_plugin_api::Deed::Unknown || item.is_empty() {
            return Err(HOW.into());
        }
        let asks = services.manifest.get().is_some_and(|manifest| manifest.told);
        let heard = host.told(&plugin, &[lounge_plugin_api::Told { what, item: item.to_string() }]).inspect_err(|_| print_logs(&services));
        // Passing word on may sign in again, so its key-values are kept as a refresh's are.
        if let Some(file) = &state {
            save_state(file, &services.kv.lock())?;
        }
        let heard = heard.map_err(|e| e.to_string())?;
        print_logs(&services);
        if heard {
            println!("told in {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
        } else {
            println!("the module has no lg_told, so the TV would tell it nothing");
        }
        if !asks {
            println!("the manifest does not set told, so the TV would tell this plugin nothing");
        }
        return Ok(());
    }
    if let Some(asked) = flag(args, "--chat") {
        // A file holds a whole request; anything else is one thing the person said.
        let request: lounge_plugin_api::ChatRequest = match std::fs::read_to_string(&asked) {
            Ok(json) => serde_json::from_str(&json).map_err(|e| format!("{asked}: {e}"))?,
            Err(_) => lounge_plugin_api::ChatRequest { messages: vec![lounge_plugin_api::ChatMessage { text: asked, ..Default::default() }], language: flag(args, "--language"), ..Default::default() },
        };
        let reply = host.chat(&plugin, &request).inspect_err(|_| print_logs(&services));
        if let Some(file) = &state {
            save_state(file, &services.kv.lock())?;
        }
        let reply = reply.map_err(|e| e.to_string())?;
        print_logs(&services);
        eprintln!("answered in {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
        println!("{}", serde_json::to_string_pretty(&reply).map_err(|e| e.to_string())?);
        return Ok(());
    }
    if let Some(id) = flag(args, "--sheet") {
        let sheet = host.sheet(&plugin, &id).inspect_err(|_| print_logs(&services));
        if let Some(file) = &state {
            save_state(file, &services.kv.lock())?;
        }
        let (sheet, notes) = kept_sheet(sheet.map_err(|e| e.to_string())?);
        services.logs.lock().extend(notes.into_iter().map(|n| format!("tv: {n}")));
        if args.iter().any(|a| a == "--json") {
            for line in services.logs.lock().iter() {
                eprintln!("log: {line}");
            }
            println!("{}", serde_json::to_string_pretty(&sheet).map_err(|e| e.to_string())?);
            return Ok(());
        }
        print_logs(&services);
        println!("sheet in {:.0} ms: {}{}", started.elapsed().as_secs_f64() * 1000.0, sheet.title, sheet.subtitle.as_ref().map(|s| format!(" — {s}")).unwrap_or_default());
        for row in &sheet.rows {
            let does: Vec<String> = [("ok", &row.resolve), ("left", &row.down), ("right", &row.up), ("opens", &row.sheet)]
                .into_iter()
                .filter_map(|(key, action)| action.as_ref().map(|a| format!("{key} {a}")))
                .collect();
            println!(
                "  [{:?}] {}{}{}{}{}{}",
                row.kind,
                row.title,
                row.value.as_ref().map(|v| format!(": {v}")).unwrap_or_default(),
                row.subtitle.as_ref().map(|s| format!(" — {s}")).unwrap_or_default(),
                row.on.map(|on| if on { " (on)" } else { " (off)" }).unwrap_or_default(),
                row.ask.as_ref().map(|a| format!(" asks {a:?}")).unwrap_or_default(),
                if does.is_empty() { String::new() } else { format!(" -> {}", does.join(", ")) },
            );
        }
        if let Some(note) = &sheet.footnote {
            println!("  {note}");
        }
        return Ok(());
    }
    // What the TV would keep of the answer, with the notes it would put in the plugin's log.
    let mut rows = Vec::new();
    let refreshed = flag(args, "--search").is_none();
    let items = match flag(args, "--search") {
        Some(q) => host.search(&plugin, &q, SEARCH_LIMIT).map(kept_results),
        None => host
            .refresh_counted(
                &plugin,
                &RefreshContext {
                    now_ms,
                    utc_offset_minutes,
                    tier: tier.clone(),
                    since_ms: None,
                    window_hours: WINDOW_HOURS,
                },
            )
            .map(|(items, sent)| {
                let kept = kept(items, sent);
                let stray = services.manifest.get().and_then(|manifest| rowless(manifest, &kept));
                let Kept { items, rows: published, notes } = kept;
                services.logs.lock().extend(notes.into_iter().chain(stray).map(|n| format!("tv: {n}")));
                rows = published;
                items
            }),
    }
    .inspect_err(|_| print_logs(&services));
    if let Some(file) = &state {
        save_state(file, &services.kv.lock())?;
    }
    let items = items.map_err(|e| match e {
        // What the TV would show as a step to take, with the parts it shows apart from the sentence.
        lounge_plugins::PluginError::Asks(ask) => {
            let part = |name: &str, value: &Option<String>| value.as_ref().map(|v| format!("\n  {name}: {v}")).unwrap_or_default();
            format!("plugin asks: {}{}{}{}{}", ask.say, part("link", &ask.link), part("code", &ask.code), part("after", &ask.after), part("a new code deletes", &ask.code_key))
        }
        e => e.to_string(),
    })?;
    let elapsed = started.elapsed();
    let manifest = services.manifest.get().cloned().unwrap_or_default();
    let artwork = check_artwork(&items, &manifest, carried.as_ref(), &services, args.iter().any(|a| a == "--artwork"));
    if args.iter().any(|a| a == "--json") {
        for line in services.logs.lock().iter() {
            eprintln!("log: {line}");
        }
        // The rows the TV keeps of the refresh come first, as row items.
        let published = rows.iter().map(|row| Item { row_style: row.style, ..Item::new_row(row.id.as_str(), row.title.as_str()) });
        let all: Vec<Item> = published.chain(items).collect();
        println!("{}", serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?);
        for line in &artwork {
            eprintln!("{line}");
        }
        return Ok(());
    }
    print_logs(&services);
    let fuel = fuel_used.lock().map(|f| format!(", {} of {} fuel", amount(f), amount(Limits::default().fuel))).unwrap_or_default();
    println!("{} items in {:.0} ms{fuel}", items.len(), elapsed.as_secs_f64() * 1000.0);
    if let Some(note) = services.kv.lock().get(lounge_plugin_api::NOTE_KEY).filter(|_| refreshed) {
        println!("  note on its page: {}", String::from_utf8_lossy(note));
    }
    // Every row the plugin has after a refresh, with how many of the items are in it.
    for row in manifest.rows_with(&rows).into_iter().filter(|_| refreshed) {
        let held = items.iter().filter(|it| it.row.as_deref() == Some(row.id.as_str())).count();
        let made = if manifest.rows.iter().any(|known| known.id == row.id) { "" } else { ", made by this refresh" };
        println!("  row {:?} ({}, {}{made}): {held} items", row.title, row.id, format!("{:?}", row.style).to_lowercase());
    }
    for it in items.iter().take(40) {
        println!(
            "  [{:?}] {}{}{}{}{}{}",
            it.kind,
            it.title,
            it.subtitle.as_ref().map(|s| format!(" — {s}")).unwrap_or_default(),
            it.progress.map(|p| format!(" ({:.0}%)", p * 100.0)).unwrap_or_default(),
            it.channel_number.as_ref().map(|n| format!(" ch {n}")).unwrap_or_default(),
            control_of(it),
            press_of(it),
        );
        if let Some(shader) = &it.shader {
            let names: Vec<&str> = shader.uniforms.keys().map(String::as_str).collect();
            println!("      shader: {} bytes, uniforms set: {}", shader.source.len(), if names.is_empty() { "none".into() } else { names.join(", ") });
        }
    }
    if items.len() > 40 {
        println!("  … and {} more", items.len() - 40);
    }
    if items.iter().any(|it| it.glyph.as_ref().is_some_and(|g| !GLYPHS.contains(&g.as_str()))) {
        println!("glyphs Lounge draws: {}", GLYPHS.join(", "));
    }
    for line in &artwork {
        println!("{line}");
    }
    Ok(())
}

/// Each field of `action` that is set, one to a line: what it opens, in the order the TV
/// looks for one, then what goes with it.
fn action_lines(action: &lounge_plugin_api::Action) -> Vec<String> {
    let opens = [
        ("play", &action.play),
        ("view", &action.view),
        ("launch", &action.launch),
        ("resolve", &action.resolve),
        ("search", &action.search),
        ("sheet", &action.sheet),
        ("live", &action.live),
    ];
    let mut first = None;
    let mut lines = Vec::new();
    for (name, value) in opens {
        let Some(value) = value else { continue };
        match first {
            None => {
                first = Some(name);
                lines.push(format!("{name}: {value}"));
            }
            Some(winner) => lines.push(format!("{name}: {value}, not used since {winner} comes first")),
        }
    }
    let with = [("fallback_launch", action.fallback_launch.clone()), ("title", action.title.clone()), ("start_ms", action.start_ms.map(|ms| ms.to_string()))];
    lines.extend(with.into_iter().filter_map(|(name, value)| value.map(|v| format!("{name}: {v}"))));
    if action.media == lounge_plugin_api::Media::Audio {
        lines.push("media: audio".into());
    }
    lines.extend(action.headers.iter().map(|(name, value)| format!("header: {name}: {value}")));
    lines.extend(action.say.iter().map(|say| format!("say: {say}")));
    lines
}

/// What pressing an item does, for one that is not a control: the first field of its action
/// that opens something. A tile to read has nothing here.
fn press_of(it: &Item) -> String {
    if it.glyph.is_some() || it.on.is_some() {
        return String::new();
    }
    let action = &it.action;
    let opens = [("play", &action.play), ("view", &action.view), ("launch", &action.launch), ("resolve", &action.resolve), ("search", &action.search), ("sheet", &action.sheet), ("live", &action.live)];
    let Some((name, value)) = opens.into_iter().find_map(|(name, value)| Some((name, value.as_ref()?))) else {
        return String::new();
    };
    // A long address is cut so the line stays one line.
    let shown: String = value.chars().take(60).collect();
    format!(" -> {name} {shown}{}", if shown.len() < value.len() { "…" } else { "" })
}

/// How a control item looks and what it leads to: its glyph, state, light, row and sheet.
fn control_of(it: &Item) -> String {
    let parts: Vec<String> = [
        it.glyph.as_ref().map(|g| if GLYPHS.contains(&g.as_str()) { g.clone() } else { format!("{g}, a glyph Lounge does not draw") }),
        it.on.map(|on| if on { "on".to_string() } else { "off".to_string() }),
        it.tint.clone(),
        it.row.as_ref().map(|r| format!("row {r}")),
        it.more.as_ref().map(|m| format!("more {m}")),
        it.action.resolve.as_ref().map(|a| format!("ok {a}")),
        it.action.sheet.as_ref().map(|a| format!("opens {a}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if it.glyph.is_none() && it.on.is_none() { String::new() } else { format!(" [{}]", parts.join(", ")) }
}

/// What the TV would make of the items' pictures: any from a host the plugin may not reach and,
/// from fixtures or with `download`, any a tile could not show. Wallpapers are checked for their
/// host only, since the TV takes larger pictures for them.
fn check_artwork(items: &[Item], manifest: &Manifest, carried: Option<&BTreeMap<String, String>>, services: &RunServices, download: bool) -> Vec<String> {
    // Each picture once, with the headers of the first item that names it, as the TV sends them.
    let mut urls: Vec<(&str, bool, BTreeMap<String, String>)> = Vec::new();
    for it in items {
        for u in [&it.poster, &it.thumbnail, &it.logo].into_iter().flatten() {
            if !urls.iter().any(|(seen, _, _)| seen == u) {
                urls.push((u, it.kind == ItemKind::Wallpaper, it.sent_with_pictures()));
            }
        }
    }
    if urls.is_empty() {
        return Vec::new();
    }
    let setting = |key: &str| services.value(key);
    let permitted = |host: &str| host_permitted(manifest, host, &setting);
    let fetcher = Fetcher::guarded(reach(manifest, &setting));
    let dir = std::env::temp_dir().join(format!("lgp-tool-art-{}", std::process::id()));
    let mut problems = Vec::new();
    for (url, wallpaper, headers) in &urls {
        if let Some(name) = lounge_plugin_api::asset_named(url) {
            // Whether the bundle carries it can be said only where its pictures are known.
            if carried.is_some_and(|carried| !carried.contains_key(name)) {
                problems.push(format!("  {url}: the bundle carries no picture of that name"));
            }
            continue;
        }
        let Some(host) = host_of(url) else {
            problems.push(format!("  {}: not an address the TV can fetch", redact(url)));
            continue;
        };
        if !permitted(&host) {
            problems.push(format!("  {}: {host} is not in fetch_hosts", redact(url)));
            continue;
        }
        if *wallpaper {
            continue;
        }
        if let Some(fixtures) = &services.fixtures {
            let get = HttpRequest { method: "GET".into(), url: url.to_string(), headers: Default::default(), body: None, timeout_ms: 0, ..Default::default() };
            let size = fixture_names(&get).iter().find_map(|n| std::fs::metadata(fixtures.join(format!("{n}.body"))).ok()).map(|m| m.len() as usize);
            if let Some(size) = size.filter(|&s| s > MAX_ARTWORK_BYTES) {
                problems.push(format!("  {}: {:.1} MB, over the {} MB a tile's picture may be", redact(url), size as f64 / 1_048_576.0, MAX_ARTWORK_BYTES / 1_048_576));
            }
        } else if download && let Err(e) = fetcher.download_with(url, headers, &dir, MAX_ARTWORK_BYTES, std::time::Duration::from_secs(20), &permitted) {
            // The TV's sentence usually names the address itself.
            let (address, said) = (redact(url), e.to_string());
            problems.push(if said.contains(&address) { format!("  {said}") } else { format!("  {address}: {said}") });
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let mut out = Vec::new();
    if !problems.is_empty() {
        out.push(format!("artwork: {} of {} pictures would not show on the TV:", problems.len(), urls.len()));
        out.extend(problems);
    }
    let fetched = urls.iter().filter(|(url, _, _)| lounge_plugin_api::asset_named(url).is_none()).count();
    if !download && services.fixtures.is_none() && fetched > 0 {
        out.push(format!("artwork: {fetched} pictures not downloaded; --artwork fetches them as the TV would"));
    }
    out
}

/// A bundle error for whoever runs the tool: a file that will not read or write is named by its
/// path, where the TV would give advice about its own storage.
fn at(path: &str) -> impl Fn(PluginError) -> String + '_ {
    move |e| match e {
        PluginError::Io(io) => format!("{path}: {io}"),
        other => other.to_string(),
    }
}

/// An error as the TV words it and, for a module that stopped or cannot run, why.
fn explained(e: PluginError) -> String {
    match &e {
        PluginError::Trap { said, cause } | PluginError::Wasm { said, cause } => format!("{said}\nwhy: {cause}"),
        _ => e.to_string(),
    }
}

fn amount(n: u64) -> String {
    if n >= 1_000_000_000 { format!("{:.2} billion", n as f64 / 1e9) } else { format!("{:.1} million", n as f64 / 1e6) }
}

/// Signs the plugin out of what the store holds, as Sign out on its page does: what is kept
/// under the manifest's `sign_in_keys` goes, with a sign-in that landed and was not yet read.
/// It answers with a line for the log, or with why the TV would have no Sign out to offer.
fn sign_out(manifest: &Manifest, kv: &mut HashMap<String, Vec<u8>>) -> Result<String, String> {
    if manifest.sign_in_keys.is_empty() {
        return Err("the manifest names no sign_in_keys, so the plugin's page on the TV has no Sign out".into());
    }
    // An empty value is the same as none, on the TV as here.
    let gone: Vec<&str> = manifest.sign_in_keys.iter().filter(|key| kv.remove(key.as_str()).is_some_and(|value| !value.is_empty())).map(String::as_str).collect();
    kv.remove(lounge_plugin_api::CALLBACK_KEY);
    Ok(if gone.is_empty() {
        "nothing is kept under the manifest's sign_in_keys, so the plugin's page would not offer Sign out".into()
    } else {
        format!("signed out: deleted {}", gone.join(", "))
    })
}

fn print_logs(services: &RunServices) {
    for line in services.logs.lock().iter() {
        println!("  log: {line}");
    }
}

/// Catches the host's debug line saying how much fuel a call used.
struct FuelMeter(Arc<Mutex<Option<u64>>>);

impl tracing::Subscriber for FuelMeter {
    fn enabled(&self, metadata: &tracing::Metadata) -> bool {
        metadata.target().starts_with("lounge_plugins")
    }
    fn new_span(&self, _: &tracing::span::Attributes) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        if let Some(n) = message.0.strip_suffix(" fuel").and_then(|m| m.rsplit(' ').next()).and_then(|n| n.parse().ok()) {
            *self.0.lock() = Some(n);
        }
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// The key-value store as a JSON object: text values as strings, others as `{"base64": …}`.
fn load_state(file: &Path) -> Result<HashMap<String, Vec<u8>>, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    let map: HashMap<String, serde_json::Value> = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    map.into_iter()
        .map(|(k, v)| {
            let bytes = match v {
                serde_json::Value::String(s) => s.into_bytes(),
                serde_json::Value::Object(o) => match o.get("base64").and_then(|b| b.as_str()) {
                    Some(b) => lounge_plugin_api::base64_decode(b),
                    None => return Err(format!("{}: {k}: expected a string or {{\"base64\": …}}", file.display())),
                },
                _ => return Err(format!("{}: {k}: expected a string or {{\"base64\": …}}", file.display())),
            };
            Ok((k, bytes))
        })
        .collect()
}

fn save_state(file: &Path, kv: &HashMap<String, Vec<u8>>) -> Result<(), String> {
    let mut map = serde_json::Map::new();
    let mut keys: Vec<&String> = kv.keys().collect();
    keys.sort();
    for k in keys {
        let v = &kv[k];
        map.insert(
            k.clone(),
            match std::str::from_utf8(v) {
                Ok(s) => serde_json::Value::String(s.to_string()),
                Err(_) => serde_json::json!({"base64": lounge_plugin_api::base64_encode(v)}),
            },
        );
    }
    let text = serde_json::to_string_pretty(&map).map_err(|e| e.to_string())?;
    write_private(file, text.as_bytes()).map_err(|e| format!("{}: {e}", file.display()))
}

/// Writes a file only its owner may read, since a plugin's store can hold a sign-in's tokens.
fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        // A file from an earlier run keeps the mode it was made with until it is set here.
        if let Ok(kept) = std::fs::metadata(file) {
            let mut mode = kept.permissions();
            mode.set_mode(0o600);
            if let Err(e) = std::fs::set_permissions(file, mode) {
                eprintln!("{}: others can still read this file ({e})", file.display());
            }
        }
    }
    options.open(file)?.write_all(bytes)
}

/// Moves what `--set` gave for a secret setting to the secrets, where the plugin reads it, as
/// one typed on the TV is. What `--secret` gave for the same key stands.
fn secrets_from_settings(manifest: &Manifest, settings: &mut HashMap<String, String>, secrets: &mut HashMap<String, String>) {
    for spec in manifest.settings.iter().filter(|spec| spec.kind.is_secret()) {
        if let Some(given) = settings.remove(&spec.key) {
            secrets.entry(spec.key.clone()).or_insert(given);
        }
    }
}

/// What each command takes: the flags followed by a value, the flags that stand alone, and the
/// fewest and the most words beside them. A command that says itself what is wrong with its
/// words is given any number.
type Takes = (&'static str, &'static [&'static str], &'static [&'static str], (usize, usize));
const TAKES: [Takes; 11] = [
    ("new", &["--id", "--name", "--sdk"], &[], (1, 1)),
    ("build", &["--key"], &[], (0, 1)),
    ("install", &["--tv", "--code", "--key"], &["--on"], (0, 1)),
    ("set", &["--ask", "--tv", "--code"], &[], (0, usize::MAX)),
    ("log", &["--tv", "--code"], &[], (0, usize::MAX)),
    ("remove", &["--tv", "--code"], &["--yes"], (0, usize::MAX)),
    ("keygen", &[], &[], (1, 1)),
    ("bundle", &["--manifest", "--assets"], &[], (3, 3)),
    ("inspect", &[], &[], (1, 1)),
    (
        "run",
        &[
            "--set", "--secret", "--fixtures", "--now", "--state", "--search", "--resolve", "--sheet", "--told", "--chat", "--lang", "--language", "--utc-offset", "--next-utc-offset", "--clock",
            "--tier", "--hidden-row", "--app",
        ],
        &["--artwork", "--json", "--sign-out", "--no-zones"],
        (0, 1),
    ),
    ("words", &["--add"], &[], (1, 2)),
];

/// The part of the usage line that is about `command`.
fn usage_of(command: &str) -> String {
    let all = USAGE.trim_start_matches("usage: lgp-tool ");
    let own: Vec<&str> = all.split(" | ").filter(|part| part.split(' ').next() == Some(command)).collect();
    format!("usage: lgp-tool {}", own.join(" | "))
}

/// A command's arguments as its code reads them: its words first in the order given, then its
/// flags, with `--flag=value` as two. A flag the command does not take, or a word too many, is
/// refused with the command's usage, so that nothing is passed over. `None` when help was asked for.
fn arguments(command: &str, given: &[String]) -> Result<Option<Vec<String>>, String> {
    let Some((_, valued, bare, (least, most))) = TAKES.iter().find(|(name, ..)| *name == command) else { return Ok(Some(given.to_vec())) };
    let usage = usage_of(command);
    let (mut words, mut flags) = (Vec::new(), Vec::new());
    let mut given = given.iter();
    while let Some(arg) = given.next() {
        if !arg.starts_with('-') || arg == "-" {
            words.push(arg.clone());
            continue;
        }
        let (name, joined) = arg.split_once('=').map_or((arg.as_str(), None), |(name, value)| (name, Some(value.to_string())));
        if valued.contains(&name) {
            let value = joined.or_else(|| given.next().cloned()).ok_or_else(|| format!("{name} needs a value after it.\n{usage}"))?;
            flags.extend([name.to_string(), value]);
        } else if bare.contains(&name) && joined.is_none() {
            flags.push(name.to_string());
        } else if bare.contains(&name) {
            return Err(format!("{name} takes no value.\n{usage}"));
        } else if name == "--help" || name == "-h" {
            return Ok(None);
        } else if command == "set" {
            // The word is not repeated: it may be a password that begins with a dash.
            return Err(format!("lgp-tool set has no flag like that. A value that begins with a dash is written key=value.\n{usage}"));
        } else {
            return Err(format!("lgp-tool {command} has no {name}.\n{usage}"));
        }
    }
    if words.len() < *least || words.len() > *most {
        return Err(usage);
    }
    words.extend(flags);
    Ok(Some(words))
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

/// Every value given after `name`, which may be given more than once.
fn every(args: &[String], name: &str) -> Vec<String> {
    args.windows(2).filter(|pair| pair[0] == name).map(|pair| pair[1].clone()).collect()
}

/// `settings` with what the TV tells a plugin of itself: the language it is asked to speak,
/// how far its clock is from UTC and which clock it shows, its tier, which of the plugin's
/// rows the person hid and which of its apps are there.
fn as_the_tv_tells(mut settings: HashMap<String, String>, lang: Option<&str>, (utc_offset_minutes, next_utc_offset): (i32, Option<(i64, i32)>), clock: &str, tier: &str, hidden_rows: &[String], apps: &[String]) -> HashMap<String, String> {
    if let Some(lang) = lang {
        settings.insert(lounge_plugin_api::LOCALE_SETTING.to_string(), lang.to_string());
    }
    settings.insert(lounge_plugin_api::UTC_OFFSET_SETTING.to_string(), utc_offset_minutes.to_string());
    if let Some((at_ms, minutes)) = next_utc_offset {
        settings.insert(lounge_plugin_api::NEXT_UTC_OFFSET_SETTING.to_string(), format!("{at_ms} {minutes}"));
    }
    settings.insert(lounge_plugin_api::CLOCK_SETTING.to_string(), clock.to_string());
    settings.insert(lounge_plugin_api::TIER_SETTING.to_string(), tier.to_string());
    let mut hidden = hidden_rows.to_vec();
    hidden.sort();
    hidden.dedup();
    settings.insert(lounge_plugin_api::HIDDEN_ROWS_SETTING.to_string(), serde_json::to_string(&hidden).unwrap_or_else(|_| "[]".into()));
    settings.insert(lounge_plugin_api::APPS_SETTING.to_string(), serde_json::to_string(apps).unwrap_or_else(|_| "[]".into()));
    settings
}

fn pairs(args: &[String], name: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (i, a) in args.iter().enumerate() {
        if a == name
            && let Some((k, v)) = args.get(i + 1).and_then(|kv| kv.split_once('='))
        {
            out.insert(k.to_string(), v.to_string());
        }
    }
    out
}

#[derive(Default)]
struct RunServices {
    kv: Mutex<HashMap<String, Vec<u8>>>,
    settings: Mutex<HashMap<String, String>>,
    secrets: Mutex<HashMap<String, String>>,
    logs: Mutex<Vec<String>>,
    fixtures: Option<PathBuf>,
    /// The moment time zones are answered for as a TV asked then would be, or nothing to answer
    /// for none.
    zones_at: Option<i64>,
    /// How many times the plugin has asked for chance.
    drawn: std::sync::atomic::AtomicU64,
    /// The plugin's manifest once it is known, for the TV's rules on where fetches may go.
    manifest: std::sync::OnceLock<Manifest>,
}

impl RunServices {
    /// A setting or secret, as the TV's rules on where fetches may go read them.
    fn value(&self, key: &str) -> Option<String> {
        self.settings.lock().get(key).cloned().or_else(|| self.secrets.lock().get(key).cloned())
    }
}

impl Services for RunServices {
    fn kv_get(&self, _p: &str, key: &str) -> Option<Vec<u8>> {
        self.kv.lock().get(key).cloned()
    }
    fn kv_set(&self, _p: &str, key: &str, value: &[u8], max_keys: usize) -> bool {
        let mut kv = self.kv.lock();
        if !kv.contains_key(key) && kv.len() >= max_keys {
            return false;
        }
        kv.insert(key.to_string(), value.to_vec());
        true
    }
    fn kv_delete(&self, _p: &str, key: &str) {
        self.kv.lock().remove(key);
    }
    fn secret(&self, _p: &str, key: &str) -> Option<String> {
        self.secrets.lock().get(key).cloned()
    }
    /// The TV keeps secrets beside the other settings, so a host named in a secret address is
    /// one the plugin may reach. The plugin itself is handed a secret only through `secret`.
    fn setting(&self, _p: &str, key: &str) -> Option<String> {
        self.settings.lock().get(key).cloned().or_else(|| self.secrets.lock().get(key).cloned())
    }
    fn log(&self, _p: &str, level: i32, message: &str) {
        let tag = ["debug", "info", "warn", "error"].get(level as usize).unwrap_or(&"log");
        self.logs.lock().push(format!("{tag}: {message}"));
    }
    fn zone_clock(&self, _p: &str, zone: &str) -> Option<lounge_plugin_api::ZoneClock> {
        zones::clock(zone, self.zones_at?)
    }
    /// What the plugin says of its answer so far is printed as it comes, apart from the answer.
    fn said(&self, _p: &str, words: &str) {
        eprintln!("said: {words}");
    }
    /// With fixtures a run is the same every time, so its chance is too: the count of the
    /// asking, hashed.
    fn random(&self, _p: &str) -> Option<[u8; 32]> {
        if self.fixtures.is_some() {
            use sha2::Digest;
            let asked = self.drawn.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Some(sha2::Sha256::digest(asked.to_le_bytes()).into());
        }
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).ok()?;
        Some(bytes)
    }
    fn fetch(&self, _p: &str, request: &HttpRequest) -> Result<HttpResponse, String> {
        if let Some(dir) = &self.fixtures {
            return fixture(dir, request);
        }
        let manifest = self.manifest.get().ok_or("nothing may be fetched while the manifest is read")?;
        // The TV's own rules: the allow list on every hop, and loopback and the home network
        // only where the TV would let the plugin reach them.
        let setting = |key: &str| self.value(key);
        Fetcher::guarded(reach(manifest, &setting)).fetch(request, &|host| host_permitted(manifest, host, &setting)).map_err(|e| e.to_string())
    }
    fn fetch_open(&self, _p: &str, request: &HttpRequest, until: std::time::Instant, most: u64) -> Option<Result<Opened, Refusal>> {
        if let Some(dir) = &self.fixtures {
            return Some(fixture_open(dir, request).map_err(Refusal::plain));
        }
        let Some(manifest) = self.manifest.get() else { return Some(Err(Refusal::plain("nothing may be fetched while the manifest is read".into()))) };
        let setting = |key: &str| self.value(key);
        Some(Fetcher::guarded(reach(manifest, &setting)).open(request, until, most, &|host| host_permitted(manifest, host, &setting)))
    }
}

/// The recorded answer for `request` with its body still to read from the file, whatever its size.
fn fixture_open(dir: &Path, request: &HttpRequest) -> Result<Opened, String> {
    let names = fixture_names(request);
    let Some((name, body)) = names.iter().find_map(|n| std::fs::File::open(dir.join(format!("{n}.body"))).ok().map(|file| (n.clone(), file))) else {
        let files: Vec<String> = names.iter().map(|n| format!("{n}.body")).collect();
        return Err(format!("no fixture for {} {} ({})", request.method, request.url, files.join(", or for any request to this URL ")));
    };
    let (status, headers) = match std::fs::read_to_string(dir.join(format!("{name}.head"))) {
        Ok(head) => parse_head(&head).map_err(|e| format!("{name}.head: {e}"))?,
        Err(_) => (200, Default::default()),
    };
    Ok(Opened { status, headers, named: redact(&request.url), body: Box::new(body) })
}

/// The recorded answer for `request`, shaped the way the TV's host shapes a live one.
fn fixture(dir: &Path, request: &HttpRequest) -> Result<HttpResponse, String> {
    let names = fixture_names(request);
    let Some((name, bytes)) = names.iter().find_map(|n| std::fs::read(dir.join(format!("{n}.body"))).ok().map(|b| (n.clone(), b))) else {
        let files: Vec<String> = names.iter().map(|n| format!("{n}.body")).collect();
        return Err(format!("no fixture for {} {} ({})", request.method, request.url, files.join(", or for any request to this URL ")));
    };
    let limit = Fetcher::new().max_body;
    if bytes.len() > limit {
        return Err(too_large(&request.url, limit as u64));
    }
    let (status, headers) = match std::fs::read_to_string(dir.join(format!("{name}.head"))) {
        Ok(head) => parse_head(&head).map_err(|e| format!("{name}.head: {e}"))?,
        Err(_) => (200, Default::default()),
    };
    Ok(match String::from_utf8(bytes) {
        Ok(body) => HttpResponse { status, headers, body, body_base64: None },
        Err(e) => HttpResponse { status, headers, body: String::new(), body_base64: Some(lounge_plugin_api::base64_encode(e.as_bytes())) },
    })
}

/// The fixture names that may answer `request`, the most particular first.
fn fixture_names(request: &HttpRequest) -> Vec<String> {
    use sha2::Digest;
    let hash = |bytes: &[u8]| hex::encode(sha2::Sha256::digest(bytes));
    let body = request.body_bytes();
    let by_url = hash(request.url.as_bytes());
    if request.method.eq_ignore_ascii_case("GET") && body.is_empty() {
        vec![by_url]
    } else {
        // The body is hashed as the bytes that are sent, whether it was given as text or not.
        let mut whole = format!("{} {}\n", request.method.to_ascii_uppercase(), request.url).into_bytes();
        whole.extend(body);
        vec![hash(&whole), by_url]
    }
}

/// A status line ("404" or "HTTP/1.1 404 Not Found") and then "Name: value" headers, with
/// names lowercased as the host does.
fn parse_head(head: &str) -> Result<(u16, BTreeMap<String, String>), String> {
    let mut lines = head.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().ok_or("empty")?;
    let code = if first.starts_with("HTTP/") { first.split_whitespace().nth(1).unwrap_or("") } else { first };
    let status = code.parse::<u16>().map_err(|_| format!("{first:?} is not a status"))?;
    let mut headers = BTreeMap::new();
    for line in lines {
        let (k, v) = line.split_once(':').ok_or_else(|| format!("{line:?} is not a header"))?;
        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
    }
    Ok((status, headers))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lgp-tool-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_flag_is_read_wherever_it_stands_and_one_the_command_does_not_take_is_refused() {
        let read = |line: &str| {
            let given: Vec<String> = line.split(' ').map(String::from).collect();
            arguments(&given[0], &given[1..]).map(|args| args.map(|args| args.join(" ")))
        };
        let args = |line: &str| read(line).unwrap().unwrap();
        // A value joined with = is the same as one that follows, and the folder is found after a flag.
        assert_eq!(args("install --on --tv=192.168.1.20 ../demo"), "../demo --on --tv 192.168.1.20");
        assert_eq!(args("build --key=other.key"), "--key other.key");
        assert_eq!(args("run demo --set a=b=c --set=d=e --utc-offset -60 --json"), "demo --set a=b=c --set d=e --utc-offset -60 --json");
        assert_eq!(args("set demo key=--value --ask token --code 123456"), "demo key=--value --ask token --code 123456");
        assert_eq!(args("log demo --code 123456 --tv 10.0.0.2"), "demo --code 123456 --tv 10.0.0.2");
        assert_eq!(args("remove --yes --code=123456"), "--yes --code 123456");
        // A misspelt flag does not leave the command to do something else.
        let refused = read("run demo --fixture dir").unwrap_err();
        assert!(refused.starts_with("lgp-tool run has no --fixture.\nusage: lgp-tool run [folder|wasm|lgp]") && !refused.contains("keygen"), "{refused}");
        assert!(read("remove demo --yes=1").unwrap_err().starts_with("--yes takes no value."));
        assert!(read("install --tv").unwrap_err().starts_with("--tv needs a value after it."));
        assert!(read("build --on").is_err());
        // Nor does a word too many, or a flag where a file belongs.
        assert!(read("run demo.lgp jellyfin on").unwrap_err().starts_with("usage: lgp-tool run"));
        assert!(read("build ../x key other.key").is_err());
        assert!(read("install x.lgp on tv 10.0.0.2").is_err());
        assert!(read("bundle a.wasm key --assets pics").unwrap_err().starts_with("usage: lgp-tool bundle"));
        assert_eq!(args("bundle a.wasm key out.lgp --assets pics"), "a.wasm key out.lgp --assets pics");
        // What may be a password is not repeated.
        assert!(!read("set demo token -hunter2").unwrap_err().contains("hunter2"));
        // Asking for help does nothing else, and a value that reads like it is a value.
        assert_eq!(read("install --help"), Ok(None));
        assert_eq!(read("build -h ../demo"), Ok(None));
        assert_eq!(args("run demo --search --help"), "demo --search --help");
        assert_eq!(usage_of("words"), "usage: lgp-tool words sync [folder] [--add tag] | words check [folder]");
        // The usage line and this table name the same flags for every command.
        for (command, valued, bare, _) in TAKES {
            let usage = usage_of(command);
            assert!(usage.len() > "usage: lgp-tool ".len(), "{command} is not in the usage line");
            let shown: Vec<&str> = usage.split(['[', ']', ' ']).filter(|word| word.starts_with("--")).collect();
            let taken: Vec<&str> = valued.iter().chain(bare).copied().collect();
            assert!(shown.iter().all(|flag| taken.contains(flag)) && taken.iter().all(|flag| shown.contains(flag)), "{command}: {shown:?} against {taken:?}");
        }
    }

    #[test]
    fn a_secret_given_as_a_setting_is_handed_over_as_a_secret() {
        use lounge_plugin_api::{SettingKind, SettingSpec};
        let spec = |key: &str, kind| SettingSpec { key: key.into(), label: key.into(), kind, ..Default::default() };
        let manifest = Manifest { settings: vec![spec("server", SettingKind::Text), spec("password", SettingKind::Password), spec("token", SettingKind::Password)], ..Default::default() };
        let pairs = |given: &[(&str, &str)]| given.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
        let mut settings = pairs(&[("server", "http://nas"), ("password", " spaced "), ("token", "from --set")]);
        let mut secrets = pairs(&[("token", "from --secret")]);
        secrets_from_settings(&manifest, &mut settings, &mut secrets);
        assert_eq!(settings, pairs(&[("server", "http://nas")]));
        assert_eq!(secrets, pairs(&[("password", " spaced "), ("token", "from --secret")]));
    }

    #[cfg(unix)]
    #[test]
    fn a_kept_store_is_readable_by_its_owner_alone() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("state");
        let file = d.join("state.json");
        // One left open to others by an earlier run is closed as it is written again.
        std::fs::write(&file, "{}").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let kept: HashMap<String, Vec<u8>> = [("token".to_string(), b"s3cret".to_vec())].into_iter().collect();
        save_state(&file, &kept).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(load_state(&file).unwrap(), kept);
        let fresh = d.join("fresh.json");
        save_state(&fresh, &kept).unwrap();
        assert_eq!(std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_tile_s_line_says_what_pressing_it_does() {
        use lounge_plugin_api::Action;
        let tile = |action: Action| Item { action, ..Default::default() };
        assert_eq!(press_of(&tile(Action::view("https://example.com/film/1"))), " -> view https://example.com/film/1");
        assert_eq!(press_of(&tile(Action::play("https://example.com/a.mp4", "A"))), " -> play https://example.com/a.mp4");
        assert_eq!(press_of(&tile(Action::resolve("station:42"))), " -> resolve station:42");
        // A tile to read has no action, and a control says its own beside its state.
        assert_eq!(press_of(&tile(Action::default())), "");
        assert_eq!(press_of(&Item { glyph: Some("light".into()), ..tile(Action::sheet("lamp")) }), "");
        let long = format!("https://example.com/{}", "a".repeat(80));
        assert_eq!(press_of(&tile(Action::view(long))).chars().count(), " -> view ".len() + 60 + 1);
    }

    #[test]
    fn a_resolved_action_is_said_a_field_to_a_line() {
        use lounge_plugin_api::Action;
        let radio = Action::play("https://radio.example/jazz.mp3", "Jazz").audio().starting_at(9_000).header("Referer", "https://radio.example/");
        assert_eq!(action_lines(&radio), ["play: https://radio.example/jazz.mp3", "title: Jazz", "start_ms: 9000", "media: audio", "header: Referer: https://radio.example/"]);
        assert_eq!(action_lines(&Action::view("app://film/1").or_launch("com.example.app")), ["view: app://film/1", "fallback_launch: com.example.app"]);
        assert_eq!(action_lines(&Action::sheet("lamp")), ["sheet: lamp"]);
        // Only the first field that opens something counts on the TV.
        let both = Action { launch: Some("com.example.app".into()), ..Action::sheet("lamp") };
        assert_eq!(action_lines(&both), ["launch: com.example.app", "sheet: lamp, not used since launch comes first"]);
        assert!(action_lines(&Action::default()).is_empty());
        assert_eq!(action_lines(&Action::default().said("Done")), ["say: Done"]);
    }

    #[test]
    fn a_crate_s_pictures_are_packed_and_listed_as_the_tv_holds_them_to() {
        let d = dir("assets");
        let assets = d.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let png = |shade: u8| [b"\x89PNG\r\n\x1a\n".as_slice(), &[shade; 40]].concat();
        std::fs::write(assets.join("sun.png"), png(1)).unwrap();
        std::fs::write(assets.join("rain.png"), png(2)).unwrap();
        std::fs::write(assets.join(".DS_Store"), b"not a picture").unwrap();
        let carried = carried_in(&assets).unwrap();
        assert_eq!(carried.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["rain.png", "sun.png"]);
        // A folder that is not there holds no pictures.
        assert!(carried_in(&d.join("none")).unwrap().is_empty());

        // The bundle lists each by the hash of its bytes, and the TV's reader takes it.
        let says = r#"{"ok":{"id":"tv.example.sky","name":"Sky","version":"1"}}"#;
        let wasm = wat::parse_str(format!(
            r#"(module (memory (export "memory") 2) (data (i32.const 1024) "{m}")
              (func (export "lg_alloc") (param i32) (result i32) (i32.const 70000))
              (func (export "lg_free") (param i32 i32))
              (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0))
              (func (export "lg_manifest") (result i64) (i64.const {packed})))"#,
            m = says.replace('"', "\\\""),
            packed = (1024u64 << 32) | says.len() as u64,
        ))
        .unwrap();
        let out = d.join("sky.lgp");
        let key = SigningKey::from_bytes(&[5; 32]);
        let manifest = sign_to(&wasm, None, &carried, &key, &out.to_string_lossy()).unwrap();
        assert_eq!(manifest.assets, listed(&carried));
        let bundle = Bundle::read(&out).unwrap();
        bundle.verify().unwrap();
        assert_eq!(bundle.assets, carried);

        // A file the TV cannot draw, or one under a name it cannot keep, stops the build.
        std::fs::write(assets.join("notes.txt"), b"not a picture").unwrap();
        assert!(carried_in(&assets).unwrap_err().contains("not a PNG, JPEG, WebP or SVG"));
        std::fs::remove_file(assets.join("notes.txt")).unwrap();
        // An SVG is carried as it is, unless it declares what the TV will not read.
        std::fs::write(assets.join("drawing.svg"), br#"<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg"><circle r="4"/></svg>"#).unwrap();
        assert_eq!(carried_in(&assets).unwrap().iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["drawing.svg", "rain.png", "sun.png"]);
        std::fs::write(assets.join("drawing.svg"), br#"<!DOCTYPE svg [<!ENTITY a "aa">]><svg xmlns="http://www.w3.org/2000/svg"/>"#).unwrap();
        assert!(carried_in(&assets).unwrap_err().contains("not an SVG the TV draws"));
        std::fs::remove_file(assets.join("drawing.svg")).unwrap();
        std::fs::write(assets.join("Sun 2.png"), png(3)).unwrap();
        assert!(carried_in(&assets).unwrap_err().contains("can't be carried under that name"));
        std::fs::remove_file(assets.join("Sun 2.png")).unwrap();
        std::fs::write(assets.join("big.png"), [b"\x89PNG\r\n\x1a\n".as_slice(), &vec![0; lounge_plugin_api::MAX_ASSET_BYTES]].concat()).unwrap();
        assert!(carried_in(&assets).unwrap_err().contains("at most 512 KB"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_carried_picture_an_item_names_is_checked_where_the_bundle_s_are_known() {
        let item = |logo: &str| Item { id: logo.into(), title: logo.into(), logo: Some(logo.into()), ..Default::default() };
        let items = [item("asset:sun.png"), item("asset:moon.png")];
        let carried: BTreeMap<String, String> = [("sun.png".to_string(), "a".repeat(64))].into();
        let lines = check_artwork(&items, &Manifest::default(), Some(&carried), &RunServices::default(), false);
        assert_eq!(lines, ["artwork: 1 of 2 pictures would not show on the TV:", "  asset:moon.png: the bundle carries no picture of that name"]);
        // A bare module says nothing of what its bundle will carry, so nothing is said of them.
        assert!(check_artwork(&items, &Manifest::default(), None, &RunServices::default(), false).is_empty());
    }

    fn file_for(dir: &Path, url: &str, ext: &str) -> PathBuf {
        use sha2::Digest;
        dir.join(format!("{}.{ext}", hex::encode(sha2::Sha256::digest(url.as_bytes()))))
    }

    fn get(url: &str) -> HttpRequest {
        HttpRequest { method: "GET".into(), url: url.into(), headers: Default::default(), body: None, timeout_ms: 0, ..Default::default() }
    }

    #[test]
    fn a_request_with_a_body_finds_its_own_answer_before_the_url_s() {
        let d = dir("bodies");
        let post = |body: &str| HttpRequest { method: "post".into(), body: Some(body.into()), ..get("http://a/rpc") };
        std::fs::write(d.join(format!("{}.body", fixture_names(&post("{\"m\":1}"))[0])), "one").unwrap();
        std::fs::write(file_for(&d, "http://a/rpc", "body"), "any").unwrap();
        assert_eq!(fixture(&d, &post("{\"m\":1}")).unwrap().body, "one");
        assert_eq!(fixture(&d, &post("{\"m\":2}")).unwrap().body, "any");
        assert_eq!(fixture(&d, &get("http://a/rpc")).unwrap().body, "any");
        // A body sent as bytes is named by those bytes, so text sent either way finds one answer.
        assert_eq!(fixture_names(&post("{\"m\":1}").with_bytes(b"{\"m\":1}")), fixture_names(&post("{\"m\":1}")));
        assert_ne!(fixture_names(&post("").with_bytes(&[0xff, 0x00])), fixture_names(&post("")));
        let elsewhere = HttpRequest { url: "http://a/none".into(), ..post("x") };
        let missing = fixture(&d, &elsewhere).map(|_| ()).unwrap_err();
        assert!(missing.contains("no fixture for post http://a/none") && missing.contains("or for any request to this URL"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_sign_out_deletes_what_the_manifest_names_and_says_so() {
        let manifest = Manifest { sign_in_keys: vec!["token".into(), "servers".into()], ..Default::default() };
        let mut kv: HashMap<String, Vec<u8>> = [("token", "t"), ("servers", ""), ("device", "d"), (lounge_plugin_api::CALLBACK_KEY, "code=1")].into_iter().map(|(key, value)| (key.to_string(), value.as_bytes().to_vec())).collect();
        assert_eq!(sign_out(&manifest, &mut kv).as_deref(), Ok("signed out: deleted token"));
        assert_eq!(kv.keys().collect::<Vec<_>>(), ["device"]);
        assert!(sign_out(&manifest, &mut kv).unwrap().starts_with("nothing is kept"));
        assert!(sign_out(&Manifest::default(), &mut kv).unwrap_err().contains("names no sign_in_keys"));
        // The flag takes no value.
        let args = |given: &[&str]| arguments("run", &given.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert!(args(&["--sign-out", "--state", "kept.json"]).is_ok());
    }

    #[test]
    fn a_time_zone_is_answered_for_unless_the_run_is_told_not_to() {
        let told = |zones_at: Option<i64>| RunServices { zones_at, ..Default::default() }.zone_clock("p", "Asia/Tokyo").map(|clock| clock.text());
        assert_eq!((told(Some(1_798_200_000_000)).as_deref(), told(None)), (Some("540"), None));
        // The flag takes no value.
        let args = |given: &[&str]| arguments("run", &given.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert!(args(&["--no-zones", "--now", "5"]).is_ok());
    }

    #[test]
    fn hidden_rows_are_told_as_the_tv_tells_them() {
        let args: Vec<String> = ["run", "--hidden-row", "room:kitchen, hall", "--tier", "b", "--hidden-row", "films", "--hidden-row", "films"].map(String::from).to_vec();
        let told = as_the_tv_tells(HashMap::new(), None, (0, Some((5_000, 60))), "24", "b", &every(&args, "--hidden-row"), &["tv.example.app".to_string()]);
        assert_eq!((told[lounge_plugin_api::NEXT_UTC_OFFSET_SETTING].as_str(), told[lounge_plugin_api::CLOCK_SETTING].as_str()), ("5000 60", "24"));
        let services = RunServices { settings: Mutex::new(told), ..Default::default() };
        assert_eq!(services.setting("p", lounge_plugin_api::HIDDEN_ROWS_SETTING).as_deref(), Some(r#"["films","room:kitchen, hall"]"#));
        assert_eq!(services.setting("p", lounge_plugin_api::APPS_SETTING).as_deref(), Some(r#"["tv.example.app"]"#));
        // Without the flag every row is shown, as on a TV where none is hidden.
        let none = as_the_tv_tells(HashMap::new(), None, (0, None), "12", "a", &[], &[]);
        assert!(!none.contains_key(lounge_plugin_api::NEXT_UTC_OFFSET_SETTING));
        assert_eq!(none[lounge_plugin_api::HIDDEN_ROWS_SETTING], "[]");
        assert_eq!(none[lounge_plugin_api::APPS_SETTING], "[]");
    }

    #[test]
    fn the_store_holds_no_more_keys_than_the_tv_s() {
        let services = RunServices::default();
        let max = Limits::default().kv_keys;
        for i in 0..max {
            assert!(services.kv_set("p", &format!("k{i}"), b"v", max));
        }
        assert!(!services.kv_set("p", &format!("k{max}"), b"v", max));
        assert!(services.kv_set("p", "k0", b"changed", max));
        assert_eq!(services.kv.lock().len(), max);
    }

    #[test]
    fn pictures_from_hosts_the_plugin_may_not_reach_are_reported() {
        let manifest = Manifest { fetch_hosts: vec!["api.example.com".into()], ..Default::default() };
        let item = |poster: &str, kind: ItemKind| Item { id: poster.into(), title: "T".into(), kind, poster: Some(poster.into()), ..Default::default() };
        let items = vec![
            item("https://api.example.com/p.jpg", ItemKind::Program),
            item("https://cdn.other.com/p.jpg?token=secret", ItemKind::Program),
            item("not a url", ItemKind::Program),
            item("https://walls.other.com/w.jpg", ItemKind::Wallpaper),
        ];
        let lines = check_artwork(&items, &manifest, None, &RunServices::default(), false);
        assert_eq!(lines[0], "artwork: 3 of 4 pictures would not show on the TV:");
        assert!(lines.iter().any(|l| l.contains("cdn.other.com is not in fetch_hosts") && !l.contains("secret")));
        assert!(lines.iter().any(|l| l.contains("walls.other.com is not in fetch_hosts")));
        assert!(lines.iter().any(|l| l.contains("not an address the TV can fetch")));
        assert!(lines.last().unwrap().contains("--artwork fetches them"));
    }

    #[test]
    fn fixtures_carry_binary_bodies_statuses_and_headers() {
        let d = dir("fixtures");
        std::fs::write(file_for(&d, "http://a/text", "body"), "hello").unwrap();
        std::fs::write(file_for(&d, "http://a/gz", "body"), [0x1f, 0x8b, 0x08, 0xff]).unwrap();
        std::fs::write(file_for(&d, "http://a/locked", "body"), "").unwrap();
        std::fs::write(file_for(&d, "http://a/locked", "head"), "HTTP/1.1 401 Unauthorized\nWWW-Authenticate: Digest realm=\"tvheadend\", nonce=\"n\"\n").unwrap();
        let text = fixture(&d, &get("http://a/text")).unwrap();
        assert_eq!((text.status, text.body.as_str(), text.body_base64.is_none()), (200, "hello", true));
        let gz = fixture(&d, &get("http://a/gz")).unwrap();
        assert_eq!(gz.bytes(), [0x1f, 0x8b, 0x08, 0xff]);
        assert!(gz.body.is_empty());
        let locked = fixture(&d, &get("http://a/locked")).unwrap();
        assert_eq!(locked.status, 401);
        assert_eq!(locked.headers["www-authenticate"], "Digest realm=\"tvheadend\", nonce=\"n\"");
        assert!(fixture(&d, &get("http://a/missing")).unwrap_err().contains("no fixture"));
        std::fs::write(file_for(&d, "http://a/huge", "body"), vec![b'x'; Fetcher::new().max_body + 1]).unwrap();
        assert_eq!(fixture(&d, &get("http://a/huge")).unwrap_err(), "The server at http://a/huge sent too much: the body is larger than 8 MB.");
        // Asked for in pieces, the same answer is there to read whole, with its status and headers.
        let mut huge = fixture_open(&d, &get("http://a/huge")).ok().unwrap();
        assert_eq!(std::io::copy(&mut huge.body, &mut std::io::sink()).unwrap(), 8 * 1024 * 1024 + 1);
        let locked = fixture_open(&d, &get("http://a/locked")).ok().unwrap();
        assert_eq!((locked.status, locked.headers["www-authenticate"].as_str()), (401, "Digest realm=\"tvheadend\", nonce=\"n\""));
        assert!(fixture_open(&d, &get("http://a/missing")).err().unwrap().contains("no fixture"));
        assert_eq!(parse_head("404").unwrap().0, 404);
        assert!(parse_head("teapot").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_bundle_that_is_not_there_is_named_by_its_path() {
        let missing = Bundle::read(Path::new("/nowhere/missing.lgp")).err().unwrap();
        let said = at("missing.lgp")(missing);
        assert!(said.starts_with("missing.lgp: "), "{said}");
        assert!(!said.contains("free space"), "{said}");
        // What is wrong inside a bundle is still said as the TV says it.
        assert_eq!(at("x.lgp")(PluginError::Signature), PluginError::Signature.to_string());
    }

    #[test]
    fn a_module_that_stops_says_why_in_the_terminal() {
        let stopped = PluginError::Trap { said: "Test stopped partway through.".into(), cause: "out of fuel: the plugin took too long".into() };
        assert_eq!(explained(stopped), "Test stopped partway through.\nwhy: out of fuel: the plugin took too long");
        assert_eq!(explained(PluginError::Failed("Add the server address in the plugin's settings.".into())), "Add the server address in the plugin's settings.");
        let host = Host::new(Arc::new(RunServices::default()), Limits::default());
        let err = host.load("probe", Manifest::default(), b"not wasm").map_err(explained).err().unwrap();
        assert!(err.starts_with("The plugin can't run on this version of Lounge. Ask its publisher for a version that can.\nwhy: "), "{err}");
    }

    #[test]
    fn keygen_never_overwrites_and_keeps_the_seed_private() {
        let d = dir("keygen");
        let path = d.join("new").join("publisher.key").to_string_lossy().into_owned();
        keygen(std::slice::from_ref(&path)).unwrap();
        let first = std::fs::read(&path).unwrap();
        assert!(keygen(std::slice::from_ref(&path)).unwrap_err().contains("already exists"));
        assert_eq!(std::fs::read(&path).unwrap(), first);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(load_key(&path).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }
}
