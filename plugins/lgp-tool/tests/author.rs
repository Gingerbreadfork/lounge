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
fn a_plugin_that_panics_says_where() {
    let dir = tempfile::tempdir().unwrap();
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sdk");
    let (made, said) = tool(dir.path(), &["new", "second-plugin", "--sdk", &sdk.to_string_lossy()]);
    assert!(made, "{said}");
    assert!(tool(dir.path(), &["keygen", "publisher.key"]).0);
    let source = dir.path().join("second-plugin/src/lib.rs");
    let written = std::fs::read_to_string(&source).unwrap();
    let panicking = |function: &str| {
        let opens = written.find(function).map(|at| at + written[at..].find('{').unwrap() + 1).unwrap();
        format!("{}\n        let none: Vec<u8> = Vec::new();\n        let _ = none[none.len() + 1];{}", &written[..opens], &written[opens..])
    };

    // In a refresh the place is in the plugin's log.
    std::fs::write(&source, panicking("fn refresh(")).unwrap();
    let (ran, said) = tool(dir.path(), &["run", "second-plugin"]);
    assert!(!ran && said.contains("error: panicked at src/lib.rs:") && said.contains("index out of bounds: the len is 0 but the index is 1"), "{said}");

    // In the manifest, which is read before the plugin has a log, it is in the reason given.
    std::fs::write(&source, panicking("fn manifest(")).unwrap();
    let (built, said) = tool(dir.path(), &["build", "second-plugin"]);
    assert!(!built && said.contains("panicked at src/lib.rs:"), "{said}");
}

#[test]
fn a_new_plugin_builds_runs_bundles_and_installs() {
    // Outside this workspace, as a plugin of someone else's is.
    let dir = tempfile::tempdir().unwrap();
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sdk");
    let (made, said) = tool(dir.path(), &["new", "first-plugin", "--name", "First \"plugin\"", "--sdk", &sdk.to_string_lossy()]);
    assert!(made, "{said}");
    assert!(said.contains("local.first-plugin"), "{said}");
    // A store kept beside the plugin can hold a sign-in's tokens, so git is told to leave it.
    assert!(std::fs::read_to_string(dir.path().join("first-plugin/.gitignore")).unwrap().lines().any(|line| line == "*state.json"));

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

    // The test the crate starts with passes on this computer.
    let tested = Command::new("cargo")
        .args(["test", "--quiet"])
        .current_dir(dir.path().join("first-plugin"))
        .env("CARGO_TARGET_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("new-plugin"))
        .output()
        .unwrap();
    assert!(tested.status.success(), "{}{}", String::from_utf8_lossy(&tested.stdout), String::from_utf8_lossy(&tested.stderr));
    assert!(String::from_utf8_lossy(&tested.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&tested.stdout));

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
/// this version's refresh. `set`, `log` and `remove` then work on the plugin by its folder's
/// bundle or its id. A TV that has forgotten the computer is said, with the way back.
fn sent_to_a_tv(dir: &Path, bundle: &Path) {
    use std::sync::{Arc, Mutex};
    const ID: &str = "local.first-plugin";
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let asked: Arc<Mutex<Vec<Asked>>> = Arc::default();
    let tv = {
        let asked = asked.clone();
        std::thread::spawn(move || {
            // What the TV says of the plugin changes as it is installed, set up and removed.
            // `busy` is how many more looks find a refresh still waiting or running, and `old`
            // is a Lounge that does not say whether one is.
            let (mut installs, mut removed, mut settings, mut busy, mut old) = (0, false, 0, 0, false);
            for stream in listener.incoming() {
                let request = serve(&mut stream.unwrap(), |asked| {
                    let paired = asked.head.contains("Bearer tok");
                    match asked.line.split(' ').take(2).collect::<Vec<_>>()[..] {
                        ["POST", "/api/pair"] if asked.body == br#"{"code":"123456"}"# => (200, r#"{"token":"tok","device":"Fake\u001b TV"}"#.into()),
                        _ if !paired => (401, r#"{"error":"The TV has forgotten this phone. Pair it again to carry on."}"#.into()),
                        ["GET", "/old"] => {
                            old = true;
                            (204, String::new())
                        }
                        ["GET", "/api/plugins/local.first-plugin/log"] if installs == 0 => (200, r#"["1 info: before"]"#.into()),
                        ["GET", "/api/plugins/local.first-plugin/log"] if settings == 0 => (200, r#"["1 info: before","2 info: one","3 info: two"]"#.into()),
                        ["GET", "/api/plugins/local.first-plugin/log"] => (200, r#"["1 info: before","2 info: one","3 info: two","4 info: three"]"#.into()),
                        ["POST", "/api/plugins/install"] => {
                            installs += 1;
                            busy = 2;
                            (200, format!(r#"{{"id":"{ID}","name":"First","version":"0.1.0","enabled":false,"updateAsksToReach":["a.example"]}}"#))
                        }
                        ["POST", "/api/plugins/local.first-plugin/enable"] => (204, String::new()),
                        ["PUT", "/api/plugins/local.first-plugin/settings"] if asked.body.ends_with(br#""value":"refused"}"#) => (507, r#"{"error":"The TV couldn't save that setting. Try again."}"#.into()),
                        ["PUT", "/api/plugins/local.first-plugin/settings"] => {
                            settings += 1;
                            busy = 2;
                            (204, String::new())
                        }
                        ["POST", "/api/plugins/local.first-plugin/remove"] => {
                            removed = true;
                            (204, String::new())
                        }
                        ["GET", "/api/plugins"] if installs == 0 || removed => (200, r#"[{"id":"other"}]"#.into()),
                        ["GET", "/api/plugins"] => {
                            let refreshing = if old { String::new() } else { format!(r#""refreshing":{},"#, busy > 0) };
                            let now = if busy > 0 && settings == 0 {
                                // Until this version has refreshed, the list shows what the one before was waiting for.
                                r#""lastRefreshMs":null,"ask":{"say":"An old sign-in."}"#.to_string()
                            } else if busy > 0 {
                                // A refresh that was running when the setting arrived ends without it.
                                format!(r#""lastRefreshMs":{},"lastError":"Add the password.""#, 4 + 2 * settings)
                            } else {
                                format!(r#""lastRefreshMs":{},"ask":null,"items":{}"#, 5 + 2 * settings, 2 + settings.min(1))
                            };
                            busy = (busy - 1).max(0);
                            (200, format!(r#"[{{"id":"other"}},{{"id":"{ID}","name":"First","enabled":true,"fetchHosts":["$server"],"settings":[{{"key":"password","kind":"password"}},{{"key":"server","kind":"secret_url"}},{{"key":"shelf","kind":"text"}}],{refreshing}{now}}}]"#))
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
    // Runs the tool with nobody at the keyboard, and `typed` as what comes in on its input.
    let tool = |args: &[&str], typed: &str| {
        use std::io::Write;
        let mut child = Command::new(env!("CARGO_BIN_EXE_lgp-tool"))
            .args(args)
            .current_dir(dir)
            .env("HOME", &home)
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(typed.as_bytes()).unwrap();
        let output = child.wait_with_output().unwrap();
        (output.status.success(), String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr))
    };
    // Tells the stand-in something from the test itself.
    let poke = |path: &str| {
        let mut stream = std::net::TcpStream::connect(&address).unwrap();
        std::io::Write::write_all(&mut stream, format!("GET {path} HTTP/1.1\r\nAuthorization: Bearer tok\r\n\r\n").as_bytes()).unwrap();
        // Read to the end, so the stand-in has written its whole answer before the line closes.
        let _ = std::io::Read::read_to_end(&mut stream, &mut Vec::new());
    };
    let bundle = bundle.to_str().unwrap();
    let bodies = |line: &str| asked.lock().unwrap().iter().filter(|a| a.line.starts_with(line)).map(|a| String::from_utf8_lossy(&a.body).into_owned()).collect::<Vec<_>>();
    let saved = || bodies("PUT /api/plugins/local.first-plugin/settings");

    let (sent, said) = tool(&["install", bundle, "--tv", &format!("http://{address}/"), "--code", "123 456", "--on"], "");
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
    let list = home.join(".config/lounge/tvs.json");
    let kept = std::fs::read_to_string(&list).unwrap();
    assert!(kept.contains(&address) && kept.contains("\"tok\""), "{kept}");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&list).unwrap().permissions()) & 0o777, 0o600);

    // Settings go to the plugin whose bundle is named: what decides where it connects first
    // and the password last, whatever order they were typed in. The refresh reported is one
    // that ran with all of them, not the one that was running when they arrived.
    let (set, said) = tool(&["set", bundle, "password=hunter2", "shelf=films", "server=http://nas:8096/list"], "");
    assert!(set, "{said}");
    assert_eq!(saved(), [r#"{"key":"server","value":"http://nas:8096/list"}"#, r#"{"key":"shelf","value":"films"}"#, r#"{"key":"password","value":"hunter2"}"#]);
    for line in ["Saved server, shelf, password for First on Fake TV.", "It is on and refreshed, with 3 items.", "  info: three"] {
        assert!(said.contains(line), "{line:?} is not in {said}");
    }
    assert!(!said.contains("Add the password") && !said.contains("info: two") && !said.contains("hunter2"), "{said}");

    // A value asked for is read from the keyboard and never shown, and an empty one clears the setting.
    let (set, said) = tool(&["set", "--ask", "password", ID, "shelf="], "s3cret\n");
    assert!(set && !said.contains("s3cret"), "{said}");
    assert_eq!(saved()[3..], [r#"{"key":"shelf","value":null}"#, r#"{"key":"password","value":"s3cret"}"#]);

    // Nothing typed is not a wish to clear the setting, and neither is a word with no equals sign.
    for (args, typed, why) in [
        (vec!["set", ID, "--ask", "password"], "", "given nothing"),
        (vec!["set", ID, "--ask", "password"], "\n", "Nothing was typed for password"),
        (vec!["set", ID, "password", "hunter2"], "", "key=value"),
        (vec!["set", bundle, "nope=1"], "", r#"First has no setting "nope". Its settings are password, server, shelf."#),
        (vec!["set", bundle], "", "key=value"),
    ] {
        let (set, said) = tool(&args, typed);
        assert!(!set && said.contains(why) && !said.contains("hunter2"), "{args:?}: {said}");
    }
    assert_eq!(saved().len(), 5);

    // When the TV turns one away, what was saved before it is said.
    let (set, said) = tool(&["set", ID, "shelf=music", "password=refused"], "");
    assert!(!set && said.contains("The TV couldn't save that setting.") && said.contains("shelf was saved and password was not."), "{said}");

    // A Lounge that does not say whether a refresh is running is watched until its refreshes stop coming.
    poke("/old");
    let (set, said) = tool(&["set", ID, "shelf=films"], "");
    assert!(set && said.contains("It is on and refreshed, with 3 items.") && !said.contains("Add the password"), "{said}");

    // The folder's own bundle names the plugin when nothing else does.
    let (read, said) = tool(&["log", "first-plugin"], "");
    assert!(read && said.contains("  info: before\n  info: one\n  info: two\n  info: three"), "{said}");
    for (args, why) in [(vec!["log", "Nothing_here"], "is not a plugin's folder, its bundle or its id"), (vec!["log", ID, "other.plugin"], "Name one plugin")] {
        let (read, said) = tool(&args, "");
        assert!(!read && said.contains(why), "{args:?}: {said}");
    }

    // Removing asks first, and with nobody to ask it wants to be told.
    let (removed, said) = tool(&["remove", ID], "");
    assert!(!removed && said.contains("--yes") && bodies("POST /api/plugins/local.first-plugin/remove").is_empty(), "{said}");
    let (removed, said) = tool(&["remove", ID, "--yes"], "");
    assert!(removed && said.contains("Removed First (local.first-plugin) from Fake TV, with its settings and what it kept there."), "{said}");
    let (read, said) = tool(&["log", ID], "");
    assert!(!read && said.contains("local.first-plugin isn't on Fake TV. Put it there with lgp-tool install."), "{said}");

    // A list that will not read is left alone.
    std::fs::write(&list, "{ not json").unwrap();
    let (sent, said) = tool(&["install", bundle], "");
    assert!(!sent && said.contains("can't be read as the list of paired TVs"), "{said}");
    assert_eq!(std::fs::read_to_string(&list).unwrap(), "{ not json");

    // A TV that no longer knows the token says so, and nobody is at the keyboard to pair again.
    std::fs::write(&list, kept.replace("\"tok\"", "\"stale\"")).unwrap();
    let (sent, said) = tool(&["install", bundle], "");
    assert!(!sent && said.contains("has forgotten this computer") && said.contains("--code"), "{said}");

    poke("/stop");
    tv.join().unwrap();
}
