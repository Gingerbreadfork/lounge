//! The core writes in the language it is told, keeps to it across a restart, and goes back to
//! English when asked. These change the language of the whole process, so they sit in a test
//! binary of their own and in one test.

use lounge_core::{AppRecord, Core, CoreConfig, DeviceTier, InputRecord, InputState, Platform, PlatformError};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Quiet;

impl Platform for Quiet {
    fn launch_app(&self, _: String, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn view_uri(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn switch_input(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn tune(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn control(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn open_app_info(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn media_command(&self, _: String, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn request_permission(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn play_stream(&self, _: String, _: String, _: Option<i64>, _: std::collections::HashMap<String, String>, _: bool) -> Result<(), PlatformError> { Ok(()) }
    fn send_key(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn type_text(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn preferences(&self) -> Result<std::collections::HashMap<String, String>, PlatformError> { Ok(Default::default()) }
    fn restore_preferences(&self, _: std::collections::HashMap<String, String>) -> Result<(), PlatformError> { Ok(()) }
    fn tv_controls(&self) -> Result<lounge_core::TvControls, PlatformError> { Ok(lounge_core::TvControls::default()) }
    fn run_tv_control(&self, _: String) -> Result<(), PlatformError> { Ok(()) }
    fn phone_view(&self, _: String) -> Result<String, PlatformError> { Ok("{}".into()) }
    fn zone_clock(&self, _: String, _: i64, _: i64) -> Result<Option<lounge_core::ZoneClock>, PlatformError> { Ok(None) }
}

fn config(dir: &Path) -> CoreConfig {
    CoreConfig {
        data_dir: dir.to_string_lossy().into_owned(),
        cache_dir: dir.join("cache").to_string_lossy().into_owned(),
        tier: DeviceTier::B,
        utc_offset_minutes: 0,
        has_tv_controls: false,
        device_name: "Test TV".into(),
        screen_width: 1920,
        screen_height: 1080,
    }
}

fn app(package: &str) -> AppRecord {
    AppRecord {
        package: package.into(),
        activity: format!("{package}.Main"),
        label: package.into(),
        banner_path: None,
        icon_path: None,
        last_used_ms: None,
        installed_ms: 1,
        is_game: false,
        is_leanback: true,
    }
}

fn tuner() -> InputRecord {
    InputRecord { id: "tuner".into(), label: String::new(), custom_label: None, kind: "tuner".into(), hdmi_port: None, state: InputState::Connected, package: "tv.input".into(), passthrough: false }
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The header of the row of apps and the name of a tuner the TV gave none, as the home shows them.
fn shown(core: &Core) -> (Option<String>, Option<String>) {
    let home = core.snapshot();
    let apps = home.rows.iter().find(|row| row.id == "apps").map(|row| row.title.clone());
    let tuner = home.rows.iter().flat_map(|row| &row.tiles).find(|tile| tile.id == "input:tuner").map(|tile| tile.title.clone());
    (apps, tuner)
}

/// A signed bundle of a plugin called Films, and Filme in German.
fn films(dir: &Path) -> String {
    use ed25519_dalek::{Signer, SigningKey};
    let manifest = r#"{"id":"tv.example.films","name":"Films","version":"1","kinds":["content"],"locales":{"de":{"Films":"Filme"}}}"#;
    let ok = format!(r#"{{"ok":{manifest}}}"#);
    let wasm = wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 2)
          (data (i32.const 1024) "{said}")
          (func (export "lg_alloc") (param i32) (result i32) (i32.const 32768))
          (func (export "lg_free") (param i32 i32))
          (func (export "lg_manifest") (result i64) (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const {len})))
          (func (export "lg_refresh") (param i32 i32) (result i64) (i64.const 0)))"#,
        said = ok.replace('"', "\\\""),
        len = ok.len(),
    ))
    .unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);
    let signature = key.sign(&lounge_plugins::bundle::Bundle::signed_bytes(manifest.as_bytes(), &wasm));
    let path = dir.join("films.lgp");
    lounge_plugins::bundle::Bundle::write(&path, manifest.as_bytes(), &wasm, &key.verifying_key().to_bytes(), &signature.to_bytes()).unwrap();
    path.to_string_lossy().into_owned()
}

/// The names of the installed plugins, as Settings lists them.
fn plugins(core: &Core) -> Vec<String> {
    core.plugins().into_iter().map(|p| p.name).collect()
}

#[test]
fn the_home_is_written_in_the_language_it_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    core.ingest_apps(vec![app("tv.example.one")]);
    core.ingest_inputs(vec![tuner()]);
    let english = (Some("Your apps".to_string()), Some("Live TV".to_string()));
    wait_for("the English home", || shown(&core) == english);
    assert_eq!(core.language(), "en");
    core.install_plugin(films(dir.path()), true).unwrap();
    assert_eq!(plugins(&core), ["Films"]);

    // A region Lounge has no translation of its own for reads as the language.
    assert_eq!(core.set_locale("de-AT".into()), "de");
    wait_for("the German home", || {
        let (apps, tuner) = shown(&core);
        apps.is_some() && tuner.is_some() && apps != english.0 && tuner != english.1
    });
    let german = shown(&core);
    assert_eq!(plugins(&core), ["Filme"]);

    // What was stored was written in German, so a restart starts in German before it is told anything.
    drop(core);
    assert_eq!(lounge_words::speak("en", &[]), "en");
    let core = Core::open(config(dir.path()), Arc::new(Quiet)).unwrap();
    assert_eq!(core.language(), "de");
    assert_eq!(plugins(&core), ["Filme"]);
    wait_for("the German home after a restart", || shown(&core).0 == german.0);

    // A language Lounge does not ship is English.
    assert_eq!(core.set_locale("ja".into()), "en");
    assert_eq!(plugins(&core), ["Films"]);
    wait_for("the English row of apps again", || shown(&core).0 == english.0);
    // The inputs the core was given before the restart went with it, so the TV sends them again.
    core.ingest_inputs(vec![tuner()]);
    wait_for("the English home again", || shown(&core) == english);
    // From here a change of language rewords them with nothing sent again.
    assert_eq!(core.set_locale("de".into()), "de");
    wait_for("the German tuner", || shown(&core) == german);
    assert_eq!(core.set_locale("en".into()), "en");
    wait_for("the English tuner", || shown(&core) == english);
}
