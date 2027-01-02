//! The server over a real socket: what an unpaired client gets, and what the cookie opens.

use lounge_companion::{Alert, Companion, CompanionActions, DeviceInfo, LayoutDoc, LayoutPatch, LiveRef, Pressed, SheetRef};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Fake;

/// What the fake TV's own app was asked to do for the phone.
static ASKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The pop-ups the fake TV was asked to show.
static SHOWN: std::sync::Mutex<Vec<Alert>> = std::sync::Mutex::new(Vec::new());

/// The last pop-up shown under `title`. Tests run side by side and share the list, so each looks for its own.
fn shown_as(title: &str) -> Alert {
    SHOWN.lock().unwrap().iter().rev().find(|a| a.title == title).cloned().unwrap()
}

impl CompanionActions for Fake {
    fn phone_view(&self, what: &str) -> Result<String, String> {
        match what {
            "settings" => Ok(r#"{"groups":[]}"#.into()),
            "notifications" => Ok(r#"{"on":true,"list":[]}"#.into()),
            _ => Err("unknown".into()),
        }
    }
    fn phone_command(&self, command: &str) -> Result<(), String> {
        ASKED.lock().unwrap().push(command.to_string());
        if command == "setting:theme=Neon" { Err("The TV doesn't have that theme.".into()) } else { Ok(()) }
    }
    /// A title of `behind` is refused the way a TV that may not draw over other apps refuses.
    fn alert(&self, alert: Alert) -> Result<(), String> {
        if alert.title == "behind" {
            return Err("Lounge can't show this over another app yet.".into());
        }
        SHOWN.lock().unwrap().push(alert);
        Ok(())
    }
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo { name: "TV".into(), model: "TV".into(), version: "0".into(), tier: "a".into(), lang: "en".into(), ask: false }
    }
    fn snapshot_json(&self) -> String {
        "{}".into()
    }
    /// An action of `fail:` and some words fails with those words, and one of `say:` says them.
    fn perform(&self, action: &str) -> Result<Option<String>, String> {
        match action.strip_prefix("fail:") {
            Some(said) => Err(said.to_string()),
            None => Ok(action.strip_prefix("say:").map(str::to_string)),
        }
    }
    /// An action of `sheet:` or `live:` hands that back for the phone to show.
    fn perform_here(&self, action: &str) -> Result<Pressed, String> {
        let mut pressed = Pressed::default();
        if let Some(id) = action.strip_prefix("sheet:") {
            pressed.sheet = Some(SheetRef { plugin: "lamps".into(), id: id.into() });
        } else if let Some(url) = action.strip_prefix("live:") {
            pressed.live = Some(LiveRef { plugin: "lamps".into(), title: "Door".into(), url: url.into() });
        } else {
            pressed.say = self.perform(action)?;
        }
        Ok(pressed)
    }
    fn sheet_json(&self, plugin: &str, id: &str) -> Result<String, String> {
        Ok(serde_json::json!({ "title": format!("{plugin} {id}"), "rows": [] }).to_string())
    }
    fn sheet_press(&self, _: &str, sheet: &str, row: &str, which: &str, mark: Option<&str>) -> Result<Pressed, String> {
        Ok(Pressed { say: Some(format!("{sheet} {row} {which}{}", mark.map(|m| format!(" {m}")).unwrap_or_default())), ..Pressed::default() })
    }
    /// Only the picture at `shown` was handed out.
    fn live_picture(&self, _: &str, url: &str) -> Result<Vec<u8>, String> {
        if url == "http://camera.local/shown.jpg" { Ok(vec![0xFF, 0xD8, 0xFF, 1, 2, 3]) } else { Err("not a picture that is being shown".into()) }
    }
    fn live_again(&self, _: &str, url: &str) -> Result<String, String> {
        Ok(format!("{url}?again"))
    }
    fn live_on_tv(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn tv_controls_json(&self) -> Result<String, String> {
        Ok(r#"{"note":null,"controls":[{"id":"sleep","title":"Everything off","value":null,"group":null,"glyph":"power"}]}"#.into())
    }
    /// Only `sleep` is a control here; anything else fails in the TV's own words.
    fn tv_control(&self, id: &str) -> Result<(), String> {
        if id == "sleep" { Ok(()) } else { Err("It didn't go to sleep. Try again.".into()) }
    }
    fn launch(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    /// Only the plugin called `waiting` waits for a sign-in, at the key `k3y`, and its name is the query it was given.
    fn signed_in(&self, plugin: &str, key: &str, query: &str) -> Result<String, String> {
        if plugin != "waiting" || key != "k3y" {
            return Err("Nothing on the TV is waiting for this sign-in.".into());
        }
        Ok(format!("<{query}>"))
    }
    fn send_key(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn type_text(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn search(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn tell(&self) -> String {
        "{}".into()
    }
    fn set_tell(&self, _: Option<String>) -> Result<String, String> {
        Ok("{}".into())
    }
    fn test_tell(&self) -> Result<(), String> {
        Ok(())
    }
    fn kids(&self) -> String {
        r#"{"on":false,"hasCode":false,"apps":[]}"#.into()
    }
    fn set_kids(&self, change: lounge_companion::KidsChange) -> Result<String, String> {
        if change.on == Some(true) && change.code.is_none() {
            return Err("Set a code first, so Kids mode can be left again.".into());
        }
        Ok(format!(r#"{{"on":{},"hasCode":{},"apps":{:?}}}"#, change.on == Some(true), change.code.is_some(), change.apps.unwrap_or_default()))
    }
    fn ask(&self, question: &str) -> Result<lounge_companion::Asked, String> {
        match question.trim() {
            "" => Err("Type a question first.".into()),
            "nobody answers" => Ok(lounge_companion::Asked { answer: None, note: Some("Another app is in front.".into()) }),
            "not json" => Ok(lounge_companion::Asked { answer: Some("told you".into()), note: None }),
            question => Ok(lounge_companion::Asked { answer: Some(format!(r#"{{"question":{question:?},"kind":"told","words":"It is 14 degrees.","titles":["One","Two"],"model":"small","later":true}}"#)), note: None }),
        }
    }
    fn layout(&self) -> LayoutDoc {
        LayoutDoc::default()
    }
    fn set_layout(&self, _: LayoutPatch) -> Result<LayoutDoc, String> {
        Ok(LayoutDoc::default())
    }
    fn plugins_json(&self) -> String {
        "[]".into()
    }
    fn install_plugin(&self, _: &Path) -> Result<String, String> {
        Err("no".into())
    }
    fn plugin_command(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn set_plugin_setting(&self, _: &str, _: &str, _: Option<String>) -> Result<(), String> {
        Ok(())
    }
    fn plugin_log(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn diagnostics_json(&self) -> String {
        "{}".into()
    }
    fn export_json(&self) -> String {
        "{\"backup\":true}".into()
    }
    fn import_json(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn kept_backups(&self) -> Vec<i64> {
        vec![2_000, 1_000]
    }
    fn restore_kept_backup(&self, at_ms: i64) -> Result<(), String> {
        if at_ms == 2_000 { Ok(()) } else { Err("The TV doesn't have that backup any more. Choose another one.".into()) }
    }
    fn art_roots(&self) -> Vec<PathBuf> {
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests")]
    }
    fn is_plugin_icon(&self, file: &std::path::Path) -> bool {
        file.ends_with("src/server.rs")
    }
    fn temp_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }
    fn download(&self, _: &str, _: &Path) -> Result<(), String> {
        Err("no".into())
    }
}

/// Send raw request text, return the status line and the headers, lower-cased.
fn send(port: u16, request: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(n) = s.read(&mut chunk) {
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf).to_ascii_lowercase();
    let status = text.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, text)
}

/// Send a request that asks to close the connection, and return the whole response as sent.
fn exchange(port: u16, request: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    // A picture's bytes are not text, so the reply is read as bytes first.
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// Send a request that asks to close the connection, and return the head, lower-cased, and the body as bytes.
fn fetch(port: u16, request: &str) -> (String, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let end = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or_else(|| panic!("no head in {} bytes", out.len()));
    (String::from_utf8_lossy(&out[..end]).to_ascii_lowercase(), out[end + 4..].to_vec())
}

/// The page's build as it lies on disk, which the server embeds.
fn dist() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../companion/dist")
}

/// A file of the page's build under `folder` whose name ends in `ending`.
fn built(folder: &str, ending: &str) -> String {
    let names = std::fs::read_dir(dist().join(folder)).unwrap().filter_map(|f| f.ok()?.file_name().into_string().ok());
    let name = names.filter(|n| n.ends_with(ending)).min().unwrap_or_else(|| panic!("the page's build has no {ending} under {folder}"));
    format!("{folder}/{name}")
}

fn status(response: &str) -> u16 {
    response.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0)
}

fn json_body(response: &str) -> serde_json::Value {
    serde_json::from_str(response.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("")).unwrap_or_else(|e| panic!("{e}: {response}"))
}

/// Exchange a typed `code` or a QR `link`'s key at `POST /api/pair`, as the page does.
fn post_pair(port: u16, host: &str, field: &str, value: &str) -> String {
    let body = format!("{{\"{field}\":\"{value}\"}}");
    exchange(port, &format!("POST /api/pair HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
}

/// Pair a phone the way scanning the TV's QR code does, and return its token.
fn pair(companion: &Companion, host: &str) -> String {
    let link = companion.new_pairing(&format!("http://{host}"), now()).unwrap().link;
    let response = post_pair(companion.port, host, "link", &link);
    json_body(&response)["token"].as_str().unwrap_or_else(|| panic!("no token: {response}")).to_string()
}

/// The session cookie's value `POST /api/session` hands a paired phone.
fn session_cookie(port: u16, host: &str, token: &str) -> String {
    let response = exchange(port, &format!("POST /api/session HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"));
    response
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .and_then(|(_, v)| v.trim().strip_prefix("lounge_session=")?.split(';').next().map(str::to_string))
        .unwrap_or_else(|| panic!("no session cookie: {response}"))
}

/// Forget the phone a token belongs to, as another phone or the TV would.
fn forget(port: u16, host: &str, token: &str) {
    let devices = json_body(&exchange(port, &format!("GET /api/devices HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n")));
    let id = devices.as_array().unwrap().iter().find(|d| d["current"] == true).unwrap()["id"].as_str().unwrap().to_string();
    let (status, _) = send(port, &format!("DELETE /api/devices/{id} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\n\r\n"));
    assert_eq!(status, 204);
}

/// A request for one of the fake's artwork files: this test file itself.
fn art_request(host: &str) -> String {
    file_request(host, "tests/server.rs")
}

/// A request for a file of this crate as a picture.
fn file_request(host: &str, file: &str) -> String {
    let path: String = format!("{}/{file}", env!("CARGO_MANIFEST_DIR"))
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"/._-".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("GET /api/art?path={path} HTTP/1.1\r\nHost: {host}\r\n")
}

#[test]
fn the_server_checks_before_it_listens() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");

    // An unpaired upload claiming 30 MB is turned away at once, before any of it is sent.
    let started = Instant::now();
    let (status, _) = send(port, &format!("POST /api/restore HTTP/1.1\r\nHost: {host}\r\nContent-Length: 31457280\r\n\r\n"));
    assert_eq!(status, 401);
    assert!(started.elapsed() < Duration::from_secs(2));

    // A name the TV does not go by is not answered.
    let (status, _) = send(port, "GET /api/state HTTP/1.1\r\nHost: rebind.attacker.example\r\n\r\n");
    assert_eq!(status, 421);

    // A paired phone gets a cookie; it opens the backup, not the rest of the API.
    let token = pair(&companion, &host);
    let (status, head) = send(port, &format!("POST /api/session HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\n\r\n"));
    assert_eq!(status, 204);
    assert!(head.contains("set-cookie: lounge_session=") && head.contains("httponly") && head.contains("samesite=strict"), "{head}");
    let cookie = format!("Cookie: lounge_session={}", session_cookie(port, &host, &token));
    let (status, _) = send(port, &format!("GET /api/backup HTTP/1.1\r\nHost: {host}\r\n{cookie}\r\n\r\n"));
    assert_eq!(status, 200);
    let (status, _) = send(port, &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\n{cookie}\r\n\r\n"));
    assert_eq!(status, 401);
    // The backups the TV keeps are listed and restored for a paired phone alone.
    let (status, _) = send(port, &format!("GET /api/backups HTTP/1.1\r\nHost: {host}\r\n\r\n"));
    assert_eq!(status, 401);
    let listed = json_body(&exchange(port, &format!("GET /api/backups HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n")));
    assert_eq!(listed, serde_json::json!([2_000, 1_000]));
    for (at, expected) in [("2000", 204), ("5", 400), ("x", 400)] {
        let (status, _) = send(port, &format!("POST /api/backups/{at}/restore HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\n\r\n"));
        assert_eq!(status, expected, "{at}");
    }
    let (status, _) = send(port, &format!("GET /api/backup?token={token} HTTP/1.1\r\nHost: {host}\r\n\r\n"));
    assert_eq!(status, 401);

    // Small JSON bodies only, except on the upload routes.
    let big = "x".repeat(100 * 1024);
    let (status, _) = send(port, &format!("POST /api/text HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{big}", big.len()));
    assert_eq!(status, 413);
}

#[test]
fn a_script_goes_gzipped_to_a_browser_that_takes_it_and_plain_to_one_that_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let get = |path: &str, accepts: &str| fetch(port, &format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\n{accepts}Connection: close\r\n\r\n"));

    for (ending, kind) in [(".js", "text/javascript"), (".css", "text/css")] {
        let file = built("assets", ending);
        let plain = std::fs::read(dist().join(&file)).unwrap();
        let packed = std::fs::read(dist().join(format!("{file}.gz"))).unwrap();
        assert!(packed.starts_with(&[0x1f, 0x8b]) && packed.len() < plain.len(), "{file}");

        // The gzipped copy goes out as it was built, named for what it is and kept as long.
        let (head, body) = get(&file, "Accept-Encoding: gzip, deflate\r\n");
        assert!(head.starts_with("http/1.1 200"), "{head}");
        assert!(head.contains("content-encoding: gzip") && head.contains("vary: accept-encoding"), "{head}");
        assert!(head.contains(&format!("content-type: {kind}")) && head.contains("max-age=31536000, immutable"), "{head}");
        assert!(head.contains(&format!("content-length: {}", packed.len())), "{head}");
        assert_eq!(body, packed, "{file}");

        // A browser that does not ask for gzip, or rules it out, is sent the file itself.
        for accepts in ["", "Accept-Encoding: identity\r\n", "Accept-Encoding: br, gzip;q=0\r\n"] {
            let (head, body) = get(&file, accepts);
            assert!(!head.contains("content-encoding") && head.contains("vary: accept-encoding"), "{accepts}: {head}");
            assert!(head.contains(&format!("content-type: {kind}")), "{head}");
            assert_eq!(body, plain, "{file} {accepts}");
        }
    }

    // A font is packed already, and goes out whole whatever the browser takes.
    let font = built("fonts", ".woff2");
    let (head, body) = get(&font, "Accept-Encoding: gzip\r\n");
    assert!(head.contains("content-type: font/woff2") && !head.contains("content-encoding") && !head.contains("vary:"), "{head}");
    assert_eq!(body, std::fs::read(dist().join(&font)).unwrap());

    // The page itself is written out for the TV's language, so it is never the built copy.
    let (head, body) = get("", "Accept-Encoding: gzip\r\n");
    assert!(head.contains("content-type: text/html") && !head.contains("content-encoding"), "{head}");
    assert!(String::from_utf8_lossy(&body).contains("<html lang=\""), "{head}");
}

#[test]
fn the_cookie_is_a_key_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let session = session_cookie(port, &host, &token);
    assert_ne!(session, token);

    // The cookie opens pictures, and the token does not work as one.
    let art = art_request(&host);
    assert_eq!(send(port, &format!("{art}Cookie: lounge_session={session}\r\n\r\n")).0, 200);
    assert_eq!(send(port, &format!("{art}Cookie: lounge_session={token}\r\n\r\n")).0, 401);
    // A file outside the artwork folders is served only when the TV says it is a plugin's icon.
    let cookie = format!("Cookie: lounge_session={session}\r\n\r\n");
    assert_eq!(send(port, &format!("{}{cookie}", file_request(&host, "src/server.rs"))).0, 200);
    assert_eq!(send(port, &format!("{}{cookie}", file_request(&host, "src/lib.rs"))).0, 403);
    assert_eq!(send(port, &format!("{}{cookie}", file_request(&host, "tests/../src/lib.rs"))).0, 403);
    // An SVG goes out as one, shut in so that opened as a page it runs nothing. Another file is plain bytes.
    let (status, answer) = send(port, &format!("{}{cookie}", file_request(&host, "tests/dot.svg")));
    assert_eq!(status, 200);
    assert!(answer.contains("content-type: image/svg+xml") && answer.contains("content-security-policy: sandbox;"), "{answer}");
    assert!(send(port, &format!("{art}{cookie}")).1.contains("content-type: application/octet-stream"));

    // Nothing the token unlocks takes the cookie's value, as a cookie or as a token.
    assert_eq!(send(port, &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\nCookie: lounge_session={session}\r\n\r\n")).0, 401);
    assert_eq!(send(port, &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {session}\r\n\r\n")).0, 401);
    assert_eq!(send(port, &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\n\r\n")).0, 200);

    // Forgetting the phone takes its cookie with it.
    forget(port, &host, &token);
    assert_eq!(send(port, &format!("{art}Cookie: lounge_session={session}\r\n\r\n")).0, 401);
}

#[test]
fn a_qr_link_pairs_once_for_a_token_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let link = companion.new_pairing(&format!("http://{host}"), now()).unwrap().link;
    let state = |bearer: &str| send(port, &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {bearer}\r\n\r\n")).0;
    assert_eq!(state(&link), 401);

    let response = post_pair(port, &host, "link", &link);
    assert_eq!(status(&response), 200, "{response}");
    let token = json_body(&response)["token"].as_str().unwrap().to_string();
    assert_ne!(token, link);
    assert_eq!(state(&token), 200);

    // The key in the link is spent and never opens anything.
    assert_eq!(state(&link), 401);
    assert_eq!(status(&post_pair(port, &host, "link", &link)), 403);

    // A typed code still pairs as it did.
    let code = companion.new_pairing(&format!("http://{host}"), now()).unwrap().code;
    let response = post_pair(port, &host, "code", &code);
    assert_eq!(status(&response), 200, "{response}");
    assert_eq!(state(json_body(&response)["token"].as_str().unwrap()), 200);
}

#[test]
fn a_used_code_is_replaced_and_a_late_phone_is_told_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let shown = companion.new_pairing(&format!("http://{host}"), now()).unwrap();
    assert_eq!(status(&post_pair(port, &host, "link", &shown.link)), 200);

    // A second phone that scanned the same picture is told the cause and the fix.
    let response = post_pair(port, &host, "link", &shown.link);
    assert_eq!(status(&response), 403);
    assert_eq!(json_body(&response)["error"], "That code has been used or has expired. Choose New code on the TV and try again.");

    // The TV already has a fresh code to show, and it pairs.
    let fresh = companion.live_pairing(now()).unwrap();
    assert_ne!(fresh.code, shown.code);
    assert_eq!(status(&post_pair(port, &host, "code", &fresh.code)), 200);
}

#[test]
fn a_sentence_the_tv_wrote_reaches_the_phone_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let told = |said: &str| {
        let body = serde_json::json!({ "action": format!("fail:{said}") }).to_string();
        let request = format!("POST /api/open HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        json_body(&exchange(port, &request))["error"].as_str().unwrap_or_default().to_string()
    };
    // A title with a colon, a server by its name and the plugin host's own words all pass.
    for said in [
        "Couldn't open Alien: Earth. Is its app still installed?",
        "Jellyfin didn't answer at nas.local:8096. Check the server, then try again.",
        "Lounge couldn't read or write the plugin's files: No space left on device (os error 28). Check that the TV has free space, then try again.",
    ] {
        assert_eq!(told(said), said);
    }
    // Text nobody worded stays in the log.
    for raw in ["No space left on device (os error 28)", "platform: busy", "no"] {
        assert_eq!(told(raw), "The TV couldn't open that. Try it from the TV.");
    }
}

#[test]
fn a_press_that_says_something_is_answered_with_its_words() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let open = |action: &str| {
        let body = serde_json::json!({ "action": action }).to_string();
        exchange(port, &format!("POST /api/open HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
    };
    let said = open("say:Movie time set");
    assert_eq!(status(&said), 200);
    assert_eq!(json_body(&said)["say"], "Movie time set");
    // A press with nothing to say is answered with nothing, as before.
    assert_eq!(status(&open("app:tv.example")), 204);
}

#[test]
fn a_phone_is_handed_sheets_and_live_pictures_to_show_itself() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let post = |path: &str, body: serde_json::Value| {
        let body = body.to_string();
        exchange(port, &format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
    };
    let get = |path: &str, token: &str| exchange(port, &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"));

    // A press made for the phone's own screen says which sheet or picture to show.
    let sheet = json_body(&post("/api/open", serde_json::json!({ "action": "sheet:room", "here": true })));
    assert_eq!(sheet, serde_json::json!({ "sheet": { "plugin": "lamps", "id": "room" } }));
    let live = json_body(&post("/api/open", serde_json::json!({ "action": "live:http://camera.local/shown.jpg", "here": true })));
    assert_eq!(live, serde_json::json!({ "live": { "plugin": "lamps", "title": "Door", "url": "http://camera.local/shown.jpg" } }));
    assert_eq!(json_body(&post("/api/open", serde_json::json!({ "action": "say:Lamp on", "here": true }))), serde_json::json!({ "say": "Lamp on" }));

    // The sheet is read by name, and a row is pressed by name.
    assert_eq!(json_body(&get("/api/plugins/lamps/sheet?id=room%3Aden", &token))["title"], "lamps room:den");
    let pressed = post("/api/plugins/lamps/sheet", serde_json::json!({ "sheet": "room", "row": "lamp", "which": "press" }));
    assert_eq!(json_body(&pressed), serde_json::json!({ "say": "room lamp press" }));
    // A yes to a row that asks first carries the mark the row was shown with.
    let yes = post("/api/plugins/lamps/sheet", serde_json::json!({ "sheet": "room", "row": "unlock", "which": "confirmed", "mark": "00ab" }));
    assert_eq!(json_body(&yes), serde_json::json!({ "say": "room unlock confirmed 00ab" }));

    // The picture comes as a picture that nothing keeps, and only the one that was handed out.
    let frame = get("/api/plugins/lamps/picture?url=http%3A%2F%2Fcamera.local%2Fshown.jpg", &token);
    assert_eq!(status(&frame), 200);
    let head = frame.to_ascii_lowercase();
    assert!(head.contains("content-type: image/jpeg") && head.contains("cache-control: no-store"), "{frame}");
    assert_eq!(status(&get("/api/plugins/lamps/picture?url=http%3A%2F%2Fcamera.local%2Fother.jpg", &token)), 502);
    assert_eq!(json_body(&post("/api/plugins/lamps/live", serde_json::json!({ "url": "http://camera.local/shown.jpg" })))["url"], "http://camera.local/shown.jpg?again");
    assert_eq!(status(&post("/api/plugins/lamps/live", serde_json::json!({ "url": "http://camera.local/shown.jpg", "tv": true }))), 204);

    // None of it answers a phone the TV does not know.
    for path in ["/api/plugins/lamps/sheet?id=room", "/api/plugins/lamps/picture?url=http%3A%2F%2Fcamera.local%2Fshown.jpg", "/api/tv", "/api/tell", "/api/kids"] {
        assert_eq!(status(&get(path, "not-a-token")), 401, "{path}");
    }
}

#[test]
fn the_home_shows_a_pop_up_with_its_own_key_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let phone = pair(&companion, &host);
    let call = |method: &str, path: &str, key: &str, body: &str| {
        exchange(port, &format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
    };
    let ring = r#"{"title":"  Someone is at\n the door ","message":"Front door","image":"http://ha.local:8123/api/camera_proxy/camera.door?token=abc","duration":900}"#;
    // No key has been made, and a phone's token is not one.
    assert_eq!(json_body(&call("GET", "/api/alerts", &phone, ""))["keySet"], false);
    assert_eq!(status(&call("POST", "/api/alert", &phone, ring)), 401);
    let key = json_body(&call("POST", "/api/alerts/key", &phone, ""))["key"].as_str().unwrap().to_string();
    assert_eq!(json_body(&call("GET", "/api/alerts", &phone, ""))["keySet"], true);
    assert_eq!(status(&call("POST", "/api/alert", "guess", ring)), 401);
    assert_eq!(status(&call("POST", "/api/alert", &key, ring)), 204);
    // The key shows pop-ups and cannot say where the TV tells the home, nor read it.
    assert_eq!(status(&call("GET", "/api/tell", &key, "")), 401);
    assert_eq!(status(&call("PUT", "/api/tell", &key, r#"{"address":"http://example.org/hook"}"#)), 401);
    assert_eq!(status(&call("POST", "/api/tell/test", &key, "")), 401);
    assert_eq!(status(&call("PUT", "/api/tell", &phone, r#"{"address":"http://example.org/hook"}"#)), 200);
    let shown = shown_as("Someone is at the door");
    assert_eq!((shown.message.as_deref(), shown.seconds), (Some("Front door"), Alert::MAX_SECONDS));
    assert!(shown.image.unwrap().starts_with("http://ha.local:8123/"));
    // What the Home Assistant blueprint sends for a sensor with no camera: empty lines are none.
    assert_eq!(status(&call("POST", "/api/alert", &key, r#"{"title": "Front Door", "message": "", "image": "", "seconds": 45}"#)), 204);
    let shown = shown_as("Front Door");
    assert_eq!((shown.message, shown.image, shown.seconds, shown.sound), (None, None, 45, false));
    // A chime only when the sender asks for one, and it reaches the TV's own app only then.
    assert!(!shown_as("Someone is at the door").sound);
    assert_eq!(status(&call("POST", "/api/alert", &key, r#"{"title":"Doorbell","sound":true}"#)), 204);
    assert!(shown_as("Doorbell").sound);
    assert!(serde_json::to_string(&shown_as("Doorbell")).unwrap().contains(r#""sound":true"#));
    assert!(!serde_json::to_string(&shown_as("Front Door")).unwrap().contains("sound"));
    // Anything but true is no chime, and the pop-up still shows.
    for (title, sound) in [("Null", "null"), ("Yes", r#""yes""#), ("One", "1"), ("True text", r#""true""#)] {
        assert_eq!(status(&call("POST", "/api/alert", &key, &format!(r#"{{"title":"{title}","sound":{sound}}}"#))), 204);
        assert!(!shown_as(title).sound, "{title}");
    }
    // The key opens nothing but pop-ups.
    assert_eq!(status(&call("GET", "/api/layout", &key, "")), 401);
    // No title is nothing to show, a picture must be a web address, and the TV's own refusal is passed on.
    assert_eq!(status(&call("POST", "/api/alert", &key, r#"{"title":"  "}"#)), 400);
    assert_eq!(status(&call("POST", "/api/alert", &key, r#"{"title":"Post","image":"file:///sdcard/x.png"}"#)), 204);
    assert_eq!(shown_as("Post").image, None);
    let refused = call("POST", "/api/alert", &key, r#"{"title":"behind"}"#);
    assert_eq!((status(&refused), json_body(&refused)["error"].as_str()), (400, Some("Lounge can't show this over another app yet.")));
    // The phone can send a test, and taking the key away shuts the door again.
    assert_eq!(status(&call("POST", "/api/alerts/test", &phone, "")), 204);
    assert!(shown_as("This is a pop-up from your home").sound);
    assert_eq!(status(&call("DELETE", "/api/alerts/key", &phone, "")), 204);
    assert_eq!(status(&call("POST", "/api/alert", &key, ring)), 401);
}

#[test]
fn the_phone_changes_a_setting_and_dismisses_a_notification() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let phone = pair(&companion, &host);
    let call = |method: &str, path: &str, token: &str, body: &str| {
        exchange(port, &format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
    };
    // None of it is open to a caller that is not a paired phone.
    assert_eq!(status(&call("GET", "/api/settings", "guess", "")), 401);
    assert_eq!(json_body(&call("GET", "/api/settings", &phone, ""))["groups"], serde_json::json!([]));
    assert_eq!(json_body(&call("GET", "/api/notifications", &phone, ""))["on"], true);
    assert_eq!(status(&call("PUT", "/api/settings", &phone, r#"{"key":"show_clock","value":"false"}"#)), 204);
    assert_eq!(status(&call("POST", "/api/notifications/dismiss", &phone, r#"{"key":"0|tv.app|7|null|10"}"#)), 204);
    assert_eq!(status(&call("POST", "/api/notifications/dismiss", &phone, "{}")), 204);
    assert_eq!(*ASKED.lock().unwrap(), vec!["setting:show_clock=false", "notification:dismiss:0|tv.app|7|null|10", "notification:dismiss_all"]);
    // A name that is not a setting's is refused here, and the TV's own refusal is passed on.
    assert_eq!(status(&call("PUT", "/api/settings", &phone, r#"{"key":"x=y","value":"1"}"#)), 400);
    let refused = call("PUT", "/api/settings", &phone, r#"{"key":"theme","value":"Neon"}"#);
    assert_eq!((status(&refused), json_body(&refused)["error"].as_str()), (400, Some("The TV doesn't have that theme.")));
}

#[test]
fn the_phone_says_a_few_words_on_the_tv() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let phone = pair(&companion, &host);
    let say = |token: &str, body: &str| {
        exchange(port, &format!("POST /api/message HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
    };
    assert_eq!(status(&say("guess", r#"{"text":"Hello"}"#)), 401);
    // A message is a pop-up of its words alone, on one line, and nothing is not a message.
    assert_eq!(status(&say(&phone, r#"{"text":" Dinner\nis ready now "}"#)), 204);
    assert!(SHOWN.lock().unwrap().iter().any(|a| a.title == "Dinner is ready now" && a.message.is_none() && a.image.is_none()));
    assert_eq!(status(&say(&phone, r#"{"text":"  "}"#)), 400);
}

#[test]
fn a_question_is_answered_with_what_the_tv_said_and_a_note_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let phone = pair(&companion, &host);
    let ask = |token: &str, question: &str| {
        let body = serde_json::json!({ "question": question }).to_string();
        exchange(port, &format!("POST /api/ask HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
    };
    assert_eq!(status(&ask("guess", "How warm is it?")), 401);
    // The TV's answer comes back as it gave it, with what this server does not know left in.
    let answered = ask(&phone, "How warm is it?");
    assert_eq!(status(&answered), 200);
    let said = serde_json::json!({ "question": "How warm is it?", "kind": "told", "words": "It is 14 degrees.", "titles": ["One", "Two"], "model": "small", "later": true });
    assert_eq!(json_body(&answered), serde_json::json!({ "answer": said, "note": null }));
    // No answer in time is still an answer to the request, and the note comes with it.
    assert_eq!(json_body(&ask(&phone, "nobody answers")), serde_json::json!({ "answer": null, "note": "Another app is in front." }));
    assert_eq!(json_body(&ask(&phone, "not json")), serde_json::json!({ "answer": null, "note": null }));
    // A refusal is the TV's own sentence.
    let refused = ask(&phone, "  ");
    assert_eq!((status(&refused), json_body(&refused)["error"].as_str()), (400, Some("Type a question first.")));
}

#[test]
fn the_phone_lists_the_tv_s_controls_and_runs_one() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let listed = exchange(port, &format!("GET /api/tv HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"));
    assert_eq!(json_body(&listed)["controls"][0]["title"], "Everything off");
    let run = |id: &str| {
        let body = serde_json::json!({ "id": id }).to_string();
        exchange(port, &format!("POST /api/tv HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
    };
    assert_eq!(status(&run("sleep")), 204);
    // A control that fails says why in the TV's own sentence.
    let failed = run("cec_tv_power");
    assert_eq!(status(&failed), 400);
    assert_eq!(json_body(&failed)["error"], "It didn't go to sleep. Try again.");
}

#[test]
fn a_sign_in_lands_without_pairing_and_only_where_one_is_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let get = |path: &str| exchange(port, &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"));

    // The query reaches the plugin whole, and what the page shows of it is escaped.
    let landed = get("/signin/waiting/k3y?code=abc&state=1");
    assert_eq!(status(&landed), 200);
    assert!(landed.contains("<h1>Signed in</h1>"), "{landed}");
    assert!(landed.contains("&lt;code=abc&amp;state=1&gt; has what it needs. Look at the TV."), "{landed}");
    assert!(landed.to_ascii_lowercase().contains("cache-control: no-store"), "{landed}");

    // Another plugin's page, a guess at the key and an address with no key are all turned away.
    for path in ["/signin/other/k3y?code=abc", "/signin/waiting/guess?code=abc"] {
        let stray = get(path);
        assert_eq!(status(&stray), 409, "{path}");
        assert!(stray.contains("<h1>Not signed in</h1>") && stray.contains("Nothing on the TV is waiting for this sign-in."), "{stray}");
    }
    assert!(!get("/signin/waiting?code=abc").contains("Signed in"));

    // A name the TV does not go by is not answered here either.
    let (code, _) = send(port, "GET /signin/waiting/k3y?code=abc HTTP/1.1\r\nHost: rebind.attacker.example\r\n\r\n");
    assert_eq!(code, 421);
}

#[test]
fn the_live_socket_says_the_tv_is_still_there() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let mut socket = open_socket(port, &host, &session_cookie(port, &host, &token));
    socket.get_ref().set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    assert_eq!(frame(&mut socket).0, TEXT);
    // With nothing new to send, a heartbeat that is not a snapshot arrives anyway.
    let (op, payload) = frame(&mut socket);
    assert_eq!((op, payload.as_slice()), (TEXT, b"ping".as_slice()));
}

/// What the server has sent on `s` up to the end of a response head, or nothing within `wait`.
fn head(s: &mut TcpStream, wait: Duration) -> String {
    s.set_read_timeout(Some(wait)).unwrap();
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        match s.read(&mut byte) {
            Ok(1) => buf.push(byte[0]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[test]
fn an_upload_is_not_read_until_its_turn() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let backup = "{\"backup\":true}";

    // Each upload waits for the server's "100 Continue", which it sends once it reads the body.
    let start = || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request = format!(
            "POST /api/restore HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n",
            backup.len()
        );
        s.write_all(request.as_bytes()).unwrap();
        s
    };
    let mut first = start();
    assert_eq!(status(&head(&mut first, Duration::from_secs(5))), 100);

    // The first holds the turn while its body arrives, and the second's body is left unread.
    let mut second = start();
    assert_eq!(head(&mut second, Duration::from_millis(300)), "");
    first.write_all(backup.as_bytes()).unwrap();
    assert_eq!(status(&head(&mut first, Duration::from_secs(5))), 204);
    assert_eq!(status(&head(&mut second, Duration::from_secs(5))), 100);
    second.write_all(backup.as_bytes()).unwrap();
    assert_eq!(status(&head(&mut second, Duration::from_secs(5))), 204);

    // The route's limit still holds once an upload has its turn.
    let big = "x".repeat(2 * 1024 * 1024 + 1);
    let (status, _) = send(port, &format!("POST /api/restore HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{big}", big.len()));
    assert_eq!(status, 413);
}

/// A connection from `from`, one of this machine's own addresses, with `sent` written on it.
fn connect_from(from: [u8; 4], port: u16, sent: &str) -> TcpStream {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_io().build().unwrap();
    let mut s = runtime.block_on(async {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind((from, 0).into()).unwrap();
        socket.connect(([127, 0, 0, 1], port).into()).await.unwrap().into_std().unwrap()
    });
    s.set_nonblocking(false).unwrap();
    // The server may already have closed it.
    let _ = s.write_all(sent.as_bytes());
    s
}

/// Whether the server has closed a connection it has sent nothing on.
fn closed(s: &mut TcpStream) -> bool {
    s.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    match s.read(&mut [0u8; 1]) {
        Ok(n) => n == 0,
        Err(e) => !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut),
    }
}

/// A request to pair whose body never comes, which any device on the network can send.
const NEVER_FINISHED: &str = "POST /api/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{";

#[test]
fn connections_are_capped_and_stopping_does_not_wait_for_them() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    // A dozen connections that never finish a request fill one address's share.
    let mut stalled: Vec<TcpStream> = (0..12)
        .map(|_| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(b"GET /api/state HTTP/1.1\r\n").unwrap();
            std::thread::sleep(Duration::from_millis(10));
            s
        })
        .collect();
    // One more is answered, in the place of the one that came first.
    let (status, _) = send(port, &format!("GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"));
    assert_eq!(status, 401);
    assert_eq!(stalled.iter_mut().map(closed).collect::<Vec<_>>(), [[true].as_slice(), &[false; 11]].concat());

    // Stopping does not wait for the stalled ones, and the port is free straight after.
    let started = Instant::now();
    drop(companion);
    assert!(started.elapsed() < Duration::from_secs(2), "took {:?}", started.elapsed());
    assert!(std::net::TcpListener::bind(("0.0.0.0", port)).is_ok());
}

#[test]
fn a_paired_phone_gets_in_while_others_hold_every_connection() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let mut live = open_socket(port, &host, &session_cookie(port, &host, &token));
    assert_eq!(frame(&mut live).0, TEXT);
    // An upload that is on its way, with half of it still to come.
    let backup = "{\"backup\":true}";
    let mut upload = TcpStream::connect(("127.0.0.1", port)).unwrap();
    upload
        .write_all(format!("POST /api/restore HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", backup.len(), &backup[..7]).as_bytes())
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));

    // One device under many addresses takes every connection there is, and takes it again when it is closed.
    let mut held: Vec<TcpStream> = Vec::new();
    for _ in 0..3 {
        held.retain_mut(|s| !closed(s));
        for n in 0..60 {
            held.push(connect_from([127, 0, 0, 2 + n % 6], port, NEVER_FINISHED));
        }
        let state = exchange(port, &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"));
        assert_eq!(status(&state), 200, "{state}");
    }
    // A phone that is new to the TV can pair meanwhile.
    pair(&companion, &host);

    // What the phone had open is still there.
    upload.write_all(&backup.as_bytes()[7..]).unwrap();
    assert_eq!(status(&head(&mut upload, Duration::from_secs(5))), 204);
    companion.notify();
    loop {
        let (op, payload) = frame(&mut live);
        assert_eq!(op, TEXT);
        if payload != b"ping" {
            break;
        }
    }
}

#[test]
fn a_phone_s_oldest_live_socket_makes_way_when_its_share_is_full() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let session = session_cookie(port, &host, &pair(&companion, &host));
    // The phone may have left the first ones behind when its Wi-Fi went.
    let mut open: Vec<_> = (0..15)
        .map(|_| {
            let mut socket = open_socket(port, &host, &session);
            assert_eq!(frame(&mut socket).0, TEXT);
            socket
        })
        .collect();
    let still_open = |open: &mut Vec<BufReader<TcpStream>>| open.iter_mut().map(|socket| !closed(socket.get_mut())).collect::<Vec<_>>();
    assert_eq!(still_open(&mut open), [[false; 3].as_slice(), &[true; 12]].concat());

    // An ordinary request is answered too, for the next oldest.
    assert_eq!(send(port, &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\n\r\n")).0, 401);
    assert_eq!(still_open(&mut open), [[false; 4].as_slice(), &[true; 11]].concat());
}

#[test]
fn the_live_socket_upgrades() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");
    let token = pair(&companion, &host);
    let session = session_cookie(port, &host, &token);
    let (status, _) = send(
        port,
        &format!(
            "GET /api/ws HTTP/1.1\r\nHost: {host}\r\nCookie: lounge_session={session}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        ),
    );
    assert_eq!(status, 101);
}

/// Open the live socket with a session cookie and read past the upgrade's response.
fn open_socket(port: u16, host: &str, session: &str) -> BufReader<TcpStream> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(
        format!(
            "GET /api/ws HTTP/1.1\r\nHost: {host}\r\nCookie: lounge_session={session}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        )
        .as_bytes(),
    )
    .unwrap();
    let mut socket = BufReader::new(s);
    let mut line = String::new();
    socket.read_line(&mut line).unwrap();
    assert!(line.contains(" 101 "), "{line}");
    while line != "\r\n" {
        line.clear();
        socket.read_line(&mut line).unwrap();
    }
    socket
}

/// The next frame the server sends, as its opcode and payload.
fn frame(socket: &mut impl Read) -> (u8, Vec<u8>) {
    let mut head = [0u8; 2];
    socket.read_exact(&mut head).unwrap();
    let len = match head[1] & 0x7f {
        126 => {
            let mut n = [0u8; 2];
            socket.read_exact(&mut n).unwrap();
            u16::from_be_bytes(n) as usize
        }
        127 => {
            let mut n = [0u8; 8];
            socket.read_exact(&mut n).unwrap();
            u64::from_be_bytes(n) as usize
        }
        n => n as usize,
    };
    let mut payload = vec![0u8; len];
    socket.read_exact(&mut payload).unwrap();
    (head[0] & 0x0f, payload)
}

const TEXT: u8 = 1;
const CLOSE: u8 = 8;

fn close_code(payload: &[u8]) -> u16 {
    u16::from_be_bytes([payload[0], payload[1]])
}

#[test]
fn a_forgotten_phone_loses_its_live_socket() {
    let dir = tempfile::tempdir().unwrap();
    let companion = Companion::start(0, dir.path(), Arc::new(Fake)).unwrap();
    let port = companion.port;
    let host = format!("127.0.0.1:{port}");

    // Forgotten from another phone, it gets no more snapshots and is told why.
    let token = pair(&companion, &host);
    let mut socket = open_socket(port, &host, &session_cookie(port, &host, &token));
    assert_eq!(frame(&mut socket).0, TEXT);
    forget(port, &host, &token);
    companion.notify();
    let (op, payload) = frame(&mut socket);
    assert_eq!(op, CLOSE);
    assert_eq!(close_code(&payload), 4401);

    // Forgotten from the TV, its socket closes without waiting for a new snapshot.
    let token = pair(&companion, &host);
    let mut socket = open_socket(port, &host, &session_cookie(port, &host, &token));
    assert_eq!(frame(&mut socket).0, TEXT);
    companion.forget_all().unwrap();
    let (op, payload) = frame(&mut socket);
    assert_eq!(op, CLOSE);
    assert_eq!(close_code(&payload), 4401);
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}
