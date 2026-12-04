//! A plugin started with `new` builds, runs and bundles, so the crate the tool writes stays in
//! step with the SDK, and its bundle is sent to a stand-in for the TV.

use std::path::Path;
use std::process::Command;

/// Runs the tool in `dir` and returns whether it succeeded, with what it printed.
fn tool(dir: &Path, args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_lgp-tool"))
        .args(args)
        .current_dir(dir)
        // One build folder for every run of the test, so only the first compiles the SDK.
        .env("CARGO_TARGET_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("new-plugin"))
        .env("LOUNGE_PUBLISHER_KEY", dir.join("publisher.key"))
        .output()
        .unwrap();
    (output.status.success(), String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr))
}

#[test]
fn a_new_plugin_builds_runs_bundles_and_installs() {
    // Outside this workspace, as a plugin of someone else's is.
    let dir = tempfile::tempdir().unwrap();
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sdk");
    let (made, said) = tool(dir.path(), &["new", "first-plugin", "--name", "First \"plugin\"", "--sdk", &sdk.to_string_lossy()]);
    assert!(made, "{said}");
    assert!(said.contains("local.first-plugin"), "{said}");

    let output = Command::new(env!("CARGO_BIN_EXE_lgp-tool"))
        .args(["run", "first-plugin", "--json"])
        .current_dir(dir.path())
        .env("CARGO_TARGET_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("new-plugin"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let items: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let titles: Vec<&str> = items.as_array().unwrap().iter().filter_map(|item| item["title"].as_str()).collect();
    assert_eq!(titles, ["It works", "Make it yours"]);
    assert!(items[0]["row"].is_string() && items[0]["action"]["view"].is_null(), "{items}");

    // A key named from outside has to exist, and then signs the bundle.
    let (built, said) = tool(dir.path(), &["build", "first-plugin"]);
    assert!(!built && said.contains("publisher.key"), "{said}");
    assert!(tool(dir.path(), &["keygen", "publisher.key"]).0);
    let (built, said) = tool(dir.path(), &["build", "first-plugin"]);
    assert!(built, "{said}");
    let (verified, said) = tool(dir.path(), &["inspect", "first-plugin/first_plugin.lgp"]);
    assert!(verified && said.contains("signature ok") && said.contains("First \\\"plugin\\\""), "{said}");

    // A folder that is there is never written over.
    assert!(!tool(dir.path(), &["new", "first-plugin"]).0);

    sent_to_a_tv(dir.path(), &dir.path().join("first-plugin/first_plugin.lgp"));
}

/// One request a stand-in TV was sent.
struct Asked {
    line: String,
    head: String,
    body: Vec<u8>,
}

/// Reads one request and answers it with `answer`, which gives a status and a body.
fn serve(stream: &mut std::net::TcpStream, answer: impl FnOnce(&Asked) -> (u16, String)) -> Asked {
    use std::io::{Read, Write};
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let (head_end, length) = loop {
        let n = stream.read(&mut chunk).unwrap();
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..at]).to_lowercase();
            let length = head.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse::<usize>().unwrap());
            break (at + 4, length);
        }
        assert!(n > 0, "the request ended early");
    };
    while bytes.len() < head_end + length {
        let n = stream.read(&mut chunk).unwrap();
        bytes.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
    let asked = Asked { line: head.lines().next().unwrap_or_default().to_string(), head, body: bytes[head_end..].to_vec() };
    let (status, body) = answer(&asked);
    write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    asked
}

/// `install` pairs with a TV by its code, sends the bundle, turns the plugin on and waits for
/// this version's refresh. A TV that has forgotten the computer is said, with the way back.
fn sent_to_a_tv(dir: &Path, bundle: &Path) {
    use std::sync::{Arc, Mutex};
    const ID: &str = "local.first-plugin";
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let asked: Arc<Mutex<Vec<Asked>>> = Arc::default();
    let tv = {
        let asked = asked.clone();
        std::thread::spawn(move || {
            // What the plugin says of itself changes as the TV refreshes it.
            let mut listed = 0;
            let mut installs = 0;
            for stream in listener.incoming() {
                let request = serve(&mut stream.unwrap(), |asked| {
                    let paired = asked.head.contains("Bearer tok");
                    match asked.line.split(' ').take(2).collect::<Vec<_>>()[..] {
                        ["POST", "/api/pair"] if asked.body == br#"{"code":"123456"}"# => (200, r#"{"token":"tok","device":"Fake\u001b TV"}"#.into()),
                        _ if !paired => (401, r#"{"error":"The TV has forgotten this phone. Pair it again to carry on."}"#.into()),
                        ["GET", "/api/plugins/local.first-plugin/log"] if installs == 0 => (200, r#"["1 info: before"]"#.into()),
                        ["GET", "/api/plugins/local.first-plugin/log"] => (200, r#"["1 info: before","2 info: one","3 info: two"]"#.into()),
                        ["POST", "/api/plugins/install"] => {
                            installs += 1;
                            (200, format!(r#"{{"id":"{ID}","name":"First","version":"0.1.0","enabled":false,"updateAsksToReach":["a.example"]}}"#))
                        }
                        ["POST", "/api/plugins/local.first-plugin/enable"] => (204, String::new()),
                        ["GET", "/api/plugins"] => {
                            listed += 1;
                            // The first look still shows what the version before was waiting for.
                            let now = if listed == 1 { r#""lastRefreshMs":null,"ask":{"say":"An old sign-in."}"# } else { r#""lastRefreshMs":5,"ask":null,"items":2"# };
                            (200, format!(r#"[{{"id":"other"}},{{"id":"{ID}",{now}}}]"#))
                        }
                        _ => (404, r#"{"error":"Not found."}"#.into()),
                    }
                });
                let done = request.line.starts_with("GET /stop");
                asked.lock().unwrap().push(request);
                if done {
                    break;
                }
            }
        })
    };
    let home = dir.join("home");
    let install = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_lgp-tool")).arg("install").arg(bundle).args(args).env("HOME", &home).env("HTTP_PROXY", "http://127.0.0.1:9").stdin(std::process::Stdio::null()).output().unwrap();
        (output.status.success(), String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr))
    };

    let (sent, said) = install(&["--tv", &format!("http://{address}/"), "--code", "123 456", "--on"]);
    assert!(sent, "{said}");
    for line in ["Paired with Fake TV.", "First 0.1.0 is on Fake TV.", "also asks to reach a.example", "Turned on, which allows that.", "It is on and refreshed, with 2 items.", "  info: one\n  info: two"] {
        assert!(said.contains(line), "{line:?} is not in {said}");
    }
    assert!(!said.contains("An old sign-in") && !said.contains("info: before"), "{said}");
    {
        let asked = asked.lock().unwrap();
        let upload = asked.iter().find(|a| a.line.starts_with("POST /api/plugins/install")).unwrap();
        assert_eq!(upload.body, std::fs::read(bundle).unwrap());
        assert!(upload.head.contains("Bearer tok") && upload.head.to_lowercase().contains("user-agent: lgp-tool/"), "{}", upload.head);
        // The token goes to no request before the pairing.
        assert!(!asked[0].head.contains("Bearer"));
    }
    let kept = std::fs::read_to_string(home.join(".config/lounge/tvs.json")).unwrap();
    assert!(kept.contains(&address) && kept.contains("\"tok\""), "{kept}");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(home.join(".config/lounge/tvs.json")).unwrap().permissions()) & 0o777, 0o600);

    // A list that will not read is left alone.
    let list = home.join(".config/lounge/tvs.json");
    std::fs::write(&list, "{ not json").unwrap();
    let (sent, said) = install(&[]);
    assert!(!sent && said.contains("can't be read as the list of paired TVs"), "{said}");
    assert_eq!(std::fs::read_to_string(&list).unwrap(), "{ not json");

    // A TV that no longer knows the token says so, and nobody is at the keyboard to pair again.
    std::fs::write(&list, kept.replace("\"tok\"", "\"stale\"")).unwrap();
    let (sent, said) = install(&[]);
    assert!(!sent && said.contains("has forgotten this computer") && said.contains("--code"), "{said}");

    // Ends the stand-in's loop.
    let mut last = std::net::TcpStream::connect(&address).unwrap();
    std::io::Write::write_all(&mut last, b"GET /stop HTTP/1.1\r\n\r\n").unwrap();
    let _ = std::io::Read::read(&mut last, &mut [0u8; 64]);
    tv.join().unwrap();
}
