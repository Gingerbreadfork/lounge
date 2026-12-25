use super::*;
use crate::api::{SettingKind, SettingSpec};

#[test]
fn a_header_sent_more_than_once_reaches_the_plugin_whole() {
    let mut headers = std::collections::BTreeMap::new();
    for (name, value) in [("WWW-Authenticate", "Digest realm=\"tv\""), ("www-authenticate", "Basic realm=\"tv\""), ("Set-Cookie", "a=1; Expires=Wed, 21 Oct 2026 07:28:00 GMT"), ("Set-Cookie", "b=2"), ("ETag", "v1")] {
        join_header(&mut headers, name, value);
    }
    assert_eq!(headers["www-authenticate"], "Digest realm=\"tv\", Basic realm=\"tv\"");
    assert_eq!(headers["set-cookie"], "b=2");
    assert_eq!(headers["etag"], "v1");
}

#[test]
fn hosts_and_redirects() {
    assert_eq!(host_of("https://user:pw@API.Example.com:8096/path?q=1").as_deref(), Some("api.example.com"));
    assert_eq!(host_of("nonsense"), None);
    assert_eq!(host_of("http://[::1]:8787/api").as_deref(), Some("::1"));
    assert_eq!(host_of("http://[fe80::1%25eth0]/x").as_deref(), Some("fe80::1%25eth0"));
    assert_eq!(resolve_relative("https://a.com/x/y", "/z"), "https://a.com/z");
    assert_eq!(resolve_relative("https://a.com/x/y", "z"), "https://a.com/x/z");
    assert_eq!(resolve_relative("https://a.com/x/y", "https://b.com/q"), "https://b.com/q");
}

#[test]
fn locations_resolve_like_a_browser() {
    let base = "http://a.com:8096/web/index.html?x=1#top";
    assert_eq!(resolve_relative(base, "/login?next=https://app/"), "http://a.com:8096/login?next=https://app/");
    assert_eq!(resolve_relative(base, "//cdn.b.com/i.jpg"), "http://cdn.b.com/i.jpg");
    assert_eq!(resolve_relative(base, "?page=2"), "http://a.com:8096/web/index.html?page=2");
    assert_eq!(resolve_relative(base, "../img/a.png"), "http://a.com:8096/img/a.png");
    assert_eq!(resolve_relative(base, "./b/../c"), "http://a.com:8096/web/c");
    assert_eq!(resolve_relative("http://a.com", "x"), "http://a.com/x");
    assert_eq!(resolve_relative(base, "HTTPS://Other.org/"), "HTTPS://Other.org/");
}

#[test]
fn origins_include_the_port() {
    assert_eq!(origin_of("http://a.com/x"), origin_of("HTTP://A.com:80/y"));
    assert_ne!(origin_of("http://a.com/x"), origin_of("https://a.com/x"));
    assert_ne!(origin_of("http://a.com:8096/x"), origin_of("http://a.com:8920/x"));
    assert_ne!(origin_of("http://a.com/x"), origin_of("http://b.com/x"));
    assert_eq!(origin_of("http://[::1]:8787/"), Some(("http".into(), "::1".into(), Some(8787))));
}

#[test]
fn redaction_keeps_only_where() {
    assert_eq!(redact("http://u:p@nextpvr:8866/service?method=x&sid=secret"), "http://nextpvr:8866/service");
    assert_eq!(redact("https://a.com"), "https://a.com");
}

#[test]
fn own_addresses_are_recognised() {
    for ip in ["127.0.0.1", "127.8.9.1", "0.0.0.0", "0.1.2.3", "::1", "::", "::ffff:127.0.0.1"] {
        assert!(is_own_address(ip.parse().unwrap()), "{ip}");
    }
    assert!(!is_own_address("192.0.2.77".parse().unwrap()));
    assert!(!is_own_address("8.8.8.8".parse().unwrap()));
}

#[test]
fn a_link_local_address_of_this_device_is_known_by_its_interface() {
    // Each line holds an address of this machine as 32 hex digits, then its interface's number in hex.
    let Ok(held) = std::fs::read_to_string("/proc/net/if_inet6") else { return };
    for own in own_link_local(&held) {
        assert!(is_own(&SocketAddr::V6(own)), "{own}");
        // A name the person gave that is looked up to that address is not followed to it.
        let reach = Reach { home: vec!["shield.local".into()], ..Reach::default() };
        let fetcher = Fetcher::with_resolver(GuardedResolver { inner: LeadsTo(SocketAddr::V6(own)), reach: reach.clone() }, reach, CONNECT_TIMEOUT);
        let err = fetcher.fetch(&HttpRequest::get("http://shield.local:8096/"), &|_| true).unwrap_err();
        assert!(err.to_string().contains("this device"), "{own}: {err}");
    }
    assert!(!is_own(&"[fe80::203:1]:80".parse().unwrap()));
}

/// The link-local addresses this machine holds and can use, each with its interface's number.
/// A line holds the address as 32 hex digits, the interface in hex, two more fields and flags.
fn own_link_local(held: &str) -> Vec<std::net::SocketAddrV6> {
    let ready = |flags: &str| u32::from_str_radix(flags, 16).is_ok_and(|flags| flags & 0x48 == 0);
    held.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|fields| fields.len() >= 5 && fields[0].starts_with("fe80") && ready(fields[4]))
        .map(|fields| std::net::SocketAddrV6::new(std::net::Ipv6Addr::from(u128::from_str_radix(fields[0], 16).unwrap()), 8096, 0, u32::from_str_radix(fields[1], 16).unwrap()))
        .collect()
}

/// Says every name leads to one address.
#[derive(Debug)]
struct LeadsTo(SocketAddr);

impl Resolver for LeadsTo {
    fn resolve(&self, _: &Uri, _: &Config, _: NextTimeout) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let mut found = self.empty();
        found.push(self.0);
        Ok(found)
    }
}

#[test]
fn a_download_that_is_refused_leaves_no_folder() {
    let dir = tempfile::tempdir().unwrap();
    let art = dir.path().join("art");
    let fetcher = Fetcher::guarded(Reach::default());
    assert!(fetcher.download("http://films.example/p.jpg", &art, 1024, Duration::from_secs(1), &|_| false).is_err());
    assert!(!art.exists());
}

#[test]
fn only_literal_local_names_may_reach_the_tv() {
    let m = Manifest { fetch_hosts: vec!["*".into(), "localhost".into(), "[::1]".into(), "192.168.1.5".into(), "evil.example".into(), "*.local".into()], ..Default::default() };
    assert_eq!(local_hosts(&m), vec!["192.168.1.5", "::1", "localhost"]);
}

#[test]
fn an_address_a_person_typed_may_be_the_tv_itself_and_a_name_may_not() {
    let server = SettingSpec { key: "server".into(), kind: SettingKind::Url, ..Default::default() };
    let m = Manifest { fetch_hosts: vec!["$server".into(), "*".into()], settings: vec![server], ..Default::default() };
    let typed = |value: &'static str| move |k: &str| (k == "server").then(|| value.to_string());
    for (value, host) in [("http://127.0.0.1:32400", "127.0.0.1"), ("localhost:8096", "localhost"), ("http://[::1]:8096/emby", "::1"), ("HTTP://LocalHost:8089", "localhost"), ("192.168.1.5:8096", "192.168.1.5")] {
        assert_eq!(reach(&m, &typed(value)).this_device, vec![host], "{value}");
        assert!(host_permitted(&m, host, &typed(value)), "{value}");
    }
    // Whatever follows a link's host is the link's own, however it is written.
    for link in ["http://provider.example/get?a=1,127.0.0.1", "http://provider.example/get?a=1,http://127.0.0.1/", "http://127.0.0.1;x@provider.example/list", "http://provider.example/a,http://127.0.0.1/", "http://provider.example/#,localhost", "http://provider.example?a=1,127.0.0.1", "http://provider.example#,localhost", "http://provider.example/a\u{a0}127.0.0.1", "http://provider.example/a\u{2028}127.0.0.1"] {
        assert!(reach(&m, &typed(link)).this_device.is_empty(), "{link}");
    }
    assert_eq!(reach(&m, &typed("192.168.1.5:8096,127.0.0.1;localhost http://[::1]:8920/emby")).this_device, vec!["127.0.0.1", "192.168.1.5", "::1", "localhost"]);
    assert_eq!(reach(&m, &typed("http://user:p,ss@127.0.0.1:8080")).this_device, vec!["127.0.0.1"]);
    // Every kind a person types into counts, and none whose values are the plugin's own or a number.
    for (kind, counts) in [(SettingKind::Text, true), (SettingKind::Url, true), (SettingKind::Password, true), (SettingKind::SecretUrl, true), (SettingKind::List, true), (SettingKind::Choice, false), (SettingKind::Toggle, false), (SettingKind::Number, false)] {
        let of_kind = Manifest { fetch_hosts: vec!["$server".into()], settings: vec![SettingSpec { key: "server".into(), kind, ..Default::default() }], ..Default::default() };
        assert_eq!(!reach(&of_kind, &typed("127.0.0.1")).this_device.is_empty(), counts, "{kind:?}");
    }
    // A value picked from the plugin's own list is not the person's, so it opens nothing.
    let quality = SettingSpec { key: "server".into(), kind: SettingKind::Choice, ..Default::default() };
    let picks = Manifest { fetch_hosts: vec!["$server".into()], settings: vec![quality], ..Default::default() };
    assert!(reach(&picks, &typed("127.0.0.1")).this_device.is_empty());
    assert!(!host_permitted(&picks, "127.0.0.1", &typed("127.0.0.1")));
    assert!(reach(&Manifest { fetch_hosts: vec!["$server".into()], ..Default::default() }, &typed("127.0.0.1")).this_device.is_empty());
    // A name is looked up, so it stays out, as does an address written as one number.
    for value in ["http://shield.local:32400", "https://tv.example.com", "http://2130706433:8096"] {
        assert!(reach(&m, &typed(value)).this_device.is_empty(), "{value}");
    }
    // Loopback is open only to the plugin whose setting holds it.
    assert!(!host_permitted(&m, "127.0.0.1", &typed("http://192.168.1.5:8096")));
    assert!(!host_permitted(&Manifest { fetch_hosts: vec!["*".into()], ..Default::default() }, "127.0.0.1", &typed("http://127.0.0.1:8096")));
    // The fetch itself goes through for the typed address and for no other spelling of it.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok");
        }
    });
    let value: &'static str = Box::leak(format!("http://127.0.0.1:{port}").into_boxed_str());
    let fetcher = Fetcher::guarded(reach(&m, &typed(value)));
    let err = fetcher.fetch(&HttpRequest::get(format!("http://localhost:{port}/")), &|_| true).unwrap_err();
    assert!(err.to_string().contains("this device"), "{err}");
    assert_eq!(fetcher.fetch(&HttpRequest::get(format!("http://127.0.0.1:{port}/")), &|h| host_permitted(&m, h, &typed(value))).unwrap().body, "ok");
}

#[test]
fn credentials_in_a_url_become_a_decoded_basic_header() {
    let (address, basic) = credentials_of("http://kodi:p%40ss%21@tv.lan:8080/image/x?y=1");
    assert_eq!(address, "http://tv.lan:8080/image/x?y=1");
    assert_eq!(basic.as_deref(), Some(format!("Basic {}", base64_encode(b"kodi:p@ss!")).as_str()));
    assert_eq!(credentials_of("https://example.com/a@b"), ("https://example.com/a@b".to_string(), None));
    assert_eq!(percent_decode("100%"), "100%");
}

#[test]
fn refusals_read_as_sentences_without_secrets() {
    let err = Fetcher::new().fetch(&HttpRequest::get("https://evil.example/x?token=1"), &|_| false).unwrap_err();
    assert_eq!(err.to_string(), "This plugin may not reach evil.example, which isn't on its allow list. Check the addresses in its settings.");
    // Plugins tell these two refusals by the words the interface names.
    assert!(err.to_string().contains(crate::api::OFF_THE_LIST));
    assert!(fetch_error(ureq::Error::Timeout(ureq::Timeout::Global), "http://a.tv/x").english.contains(crate::api::TOO_SLOW));
    assert_eq!(too_large("http://me:pw@iptv.example/get.php?password=pw", 8 << 20), "The server at http://iptv.example/get.php sent too much: the body is larger than 8 MB.");
    assert_eq!(too_large("http://a.tv/p.jpg", 1024), "The server at http://a.tv/p.jpg sent too much: the body is larger than 1 KB.");
}

#[test]
fn a_refusal_is_found_as_the_sdk_passes_it_on() {
    let refusal = Refusal { english: "Nothing answered at http://a/x: no route to http://me:pw@b/y?key=1.".into(), unreached: false, spoken: "Keine Antwort von http://a/x: no route to http://me:pw@b/y?key=1.".into() };
    assert_eq!(refusal.spoken_in("Kodi: Nothing answered at http://a/x: no route to http://me:pw@b/y?key=1."), "Kodi: Keine Antwort von http://a/x: no route to http://me:pw@b/y?key=1.");
    assert_eq!(refusal.spoken_in("Kodi: Nothing answered at http://a/x: no route to http://b/y?…"), "Kodi: Keine Antwort von http://a/x: no route to http://b/y?…");
    assert_eq!(refusal.spoken_in("Kodi didn't answer."), "Kodi didn't answer.");
}

#[test]
fn only_hosts_a_plugin_was_given_lead_into_the_home_network() {
    let request = |url: &str| HttpRequest { timeout_ms: 300, ..HttpRequest::get(url.to_string()) };
    let err = Fetcher::guarded(Reach::default()).fetch(&request("http://192.168.77.1:9/"), &|_| true).unwrap_err();
    assert_eq!(err.to_string(), "Lounge didn't fetch http://192.168.77.1:9/: 192.168.77.1 leads into the home network, where the plugin may reach only the addresses it is given.");
    // Named, or covered by the home network entry, the address is tried and simply does not answer.
    for reach in [Reach { home: vec!["192.168.77.1".into()], ..Reach::default() }, Reach { any_home_name: true, ..Reach::default() }] {
        let err = Fetcher::guarded(reach).fetch(&request("http://192.168.77.1:9/"), &|_| true).unwrap_err();
        assert!(!err.to_string().contains("home network"), "{err}");
    }
}

/// A server with a certificate of its own, like Sunshine's web interface, answering one
/// request per connection on loopback.
fn self_signed_server() -> u16 {
    use rustls::pki_types::pem::PemObject;
    let cert = rustls::pki_types::CertificateDer::from_pem_slice(include_bytes!("../../testdata/self-signed.crt")).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::from_pem_slice(include_bytes!("../../testdata/self-signed.key")).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .unwrap();
    let config = std::sync::Arc::new(config);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut tcp = stream;
            let mut tls = rustls::ServerConnection::new(config.clone()).unwrap();
            let mut stream = rustls::Stream::new(&mut tls, &mut tcp);
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            // A client that distrusts the certificate hangs up during the handshake.
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(n) if n > 0 => request.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            if !request.is_empty() {
                let _ = std::io::Write::write_all(&mut stream, b"HTTP/1.1 200 OK\r\ncontent-length: 7\r\nconnection: close\r\n\r\ntrusted");
                stream.conn.send_close_notify();
                let _ = stream.conn.complete_io(stream.sock);
            }
        }
    });
    port
}

#[test]
fn a_servers_own_certificate_is_trusted_only_where_the_plugin_asked() {
    let port = self_signed_server();
    let url = format!("https://127.0.0.1:{port}/api/apps");
    let loopback = Reach { this_device: vec!["127.0.0.1".into()], home: vec!["127.0.0.1".into()], ..Reach::default() };

    // Without the flag the certificate is checked like any other and fails.
    let err = Fetcher::guarded(loopback.clone()).fetch(&HttpRequest::get(url.clone()), &|_| true).unwrap_err().to_string();
    // In English, so that a plugin finds it whatever language the TV is in.
    assert!(err.starts_with(&format!("Lounge couldn't trust the certificate of {url}: {UNTRUSTED_CERTIFICATE}")), "{err}");

    // With it, a server the plugin was given answers.
    let trusting = Fetcher::guarded(Reach { self_signed: true, ..loopback.clone() });
    assert_eq!(trusting.fetch(&HttpRequest::get(url.clone()), &|_| true).unwrap().body, "trusted");
    let dir = tempfile::tempdir().unwrap();
    let download = trusting.download(&url, dir.path(), 1024, Duration::from_secs(5), &|_| true).unwrap();
    assert_eq!(std::fs::read(download.path).unwrap(), b"trusted");

    // By name, the flag covers only servers given or named and home-network names.
    let public = Fetcher::guarded(Reach { self_signed: true, home: vec!["nas.example.org".into()], any_home_name: true, ..Reach::default() });
    assert!(public.trusts_own_certificate("nas.example.org"));
    assert!(public.trusts_own_certificate("192.168.0.20") && public.trusts_own_certificate("gaming-pc") && public.trusts_own_certificate("pc.local"));
    assert!(!public.trusts_own_certificate("api.example.com") && !public.trusts_own_certificate("8.8.8.8"));
    assert!(!Fetcher::guarded(Reach { home: vec!["nas.example.org".into()], ..Reach::default() }).trusts_own_certificate("nas.example.org"));
    assert!(!Fetcher::new().trusts_own_certificate("192.168.0.20"));

    // By address, an unverified connection never leaves the home network, even for a server
    // the plugin was given or names; a verified one to the same address goes through.
    let resolver = GuardedResolver { inner: DefaultResolver::default(), reach: Reach { self_signed: true, home: vec!["8.8.8.8".into(), "192.168.77.1".into()], ..Reach::default() } };
    let timeout = || NextTimeout { after: Duration::from_secs(1).into(), reason: ureq::Timeout::Resolve };
    let unverified = ureq::Agent::config_builder().tls_config(TlsConfig::builder().disable_verification(true).build()).build();
    let verified = ureq::Agent::config_builder().build();
    let public: Uri = "https://8.8.8.8:9/".parse().unwrap();
    let err = resolver.resolve(&public, &unverified, timeout()).unwrap_err().to_string();
    assert!(err.contains("public internet"), "{err}");
    assert!(resolver.resolve(&public, &verified, timeout()).is_ok());
    assert!(resolver.resolve(&"http://8.8.8.8:9/".parse().unwrap(), &unverified, timeout()).is_ok());
    assert!(resolver.resolve(&"https://192.168.77.1:9/".parse().unwrap(), &unverified, timeout()).is_ok());

    // An address literal in the allow list counts as this device's, and is held to the same rule.
    let listed = Reach { self_signed: true, this_device: vec!["8.8.8.8".into(), "127.0.0.1".into()], home: vec!["8.8.8.8".into(), "127.0.0.1".into()], ..Reach::default() };
    let resolver = GuardedResolver { inner: DefaultResolver::default(), reach: listed };
    let err = resolver.resolve(&public, &unverified, timeout()).unwrap_err().to_string();
    assert!(err.contains("public internet"), "{err}");
    assert!(resolver.resolve(&public, &verified, timeout()).is_ok());
    assert!(resolver.resolve(&"https://127.0.0.1:9/".parse().unwrap(), &unverified, timeout()).is_ok());
}

/// Says every name leads to a public address, and that it leads nowhere once the certificate is to
/// be checked, so nothing is ever connected to. It notes which of the two each lookup was for.
#[derive(Debug, Clone, Default)]
struct OnTheInternet(std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>);

impl Resolver for OnTheInternet {
    fn resolve(&self, _: &Uri, config: &Config, _: NextTimeout) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let unchecked = config.tls_config().disable_verification();
        self.0.lock().unwrap().push(if unchecked { "unchecked" } else { "checked" });
        if !unchecked {
            return Err(ureq::Error::HostNotFound);
        }
        let mut found = self.empty();
        found.push("203.0.113.7:443".parse().unwrap());
        Ok(found)
    }
}

#[test]
fn a_server_given_by_the_person_is_reached_on_the_internet_with_its_certificate_checked() {
    let lookups = OnTheInternet::default();
    let reach = Reach { self_signed: true, home: vec!["home.example.org".into()], ..Reach::default() };
    let fetcher = Fetcher::with_resolver(GuardedResolver { inner: lookups.clone(), reach: reach.clone() }, reach, CONNECT_TIMEOUT);
    let url = "https://home.example.org/api/";
    let told = |err: PluginError| assert!(err.to_string().contains("couldn't be found"), "{err}");
    let seen = || std::mem::take(&mut *lookups.0.lock().unwrap());
    told(fetcher.fetch(&HttpRequest::get(url), &|_| true).unwrap_err());
    assert_eq!(seen(), ["unchecked", "checked"]);
    told(fetcher.fetch(&HttpRequest { method: "POST".into(), body: Some("{}".into()), ..HttpRequest::get(url) }, &|_| true).unwrap_err());
    assert_eq!(seen(), ["unchecked", "checked"]);
    let dir = tempfile::tempdir().unwrap();
    told(fetcher.download(url, dir.path(), 1024, Duration::from_secs(5), &|_| true).map(|_| ()).unwrap_err());
    assert_eq!(seen(), ["unchecked", "checked"]);
    // A server that is not one of the person's is only ever asked with it checked.
    told(fetcher.fetch(&HttpRequest::get("https://api.example.com/"), &|_| true).unwrap_err());
    assert_eq!(seen(), ["checked"]);
}

#[test]
fn a_guarded_fetcher_will_not_reach_loopback_by_any_name() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let fetcher = Fetcher::guarded(Reach::default());
    for url in [format!("http://127.0.0.1:{port}/"), format!("http://2130706433:{port}/"), format!("http://localhost:{port}/"), format!("http://[::ffff:127.0.0.1]:{port}/")] {
        let err = fetcher.fetch(&HttpRequest::get(url.clone()), &|_| true).unwrap_err();
        assert!(err.to_string().contains("this device"), "{url}: {err}");
    }
    let named = Fetcher::guarded(Reach { this_device: vec!["127.0.0.1".into()], ..Reach::default() });
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok");
        }
    });
    let r = named.fetch(&HttpRequest::get(format!("http://127.0.0.1:{port}/")), &|_| true).unwrap();
    assert_eq!(r.body, "ok");
}

#[test]
fn a_link_a_person_gave_reaches_the_home_network_but_never_this_device() {
    let dir = tempfile::tempdir().unwrap();
    let fail = |reach: Reach, url: &str| match Fetcher::guarded(reach).download(url, dir.path(), 1024, Duration::from_millis(500), &|_| true) {
        Ok(_) => panic!("{url} was downloaded"),
        Err(e) => e.to_string(),
    };
    let given = Reach { whole_home: true, ..Reach::default() };

    // Loopback is refused by any name, before a request is made.
    let tv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    tv.set_nonblocking(true).unwrap();
    let port = tv.local_addr().unwrap().port();
    for url in [format!("http://127.0.0.1:{port}/a.lgp"), format!("http://localhost:{port}/a.lgp"), format!("http://[::1]:{port}/a.lgp")] {
        let err = fail(given.clone(), &url);
        assert!(err.contains("this device"), "{url}: {err}");
    }

    // A home address is tried and simply does not answer; a link-local one is never tried.
    let err = fail(given.clone(), "http://192.168.77.1:9/a.lgp");
    assert!(!err.contains("home network"), "{err}");
    let err = fail(given.clone(), "http://169.254.77.1:9/a.lgp");
    assert!(err.contains("home network"), "{err}");
    let err = fail(given.clone(), "file:///etc/passwd");
    assert!(err.contains("not an http or https link"), "{err}");

    // Redirects keep to the same rules.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let server_port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for location in ["ftp://example.com/a.lgp".to_string(), format!("http://localhost:{port}/a.lgp")] {
            if let Ok((mut s, _)) = server.accept() {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let reply = format!("HTTP/1.1 302 Found\r\nlocation: {location}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
            }
        }
    });
    let test_server = Reach { this_device: vec!["127.0.0.1".into()], ..given };
    let err = fail(test_server.clone(), &format!("http://127.0.0.1:{server_port}/one"));
    assert!(err.contains("not an http or https link"), "{err}");
    let err = fail(test_server, &format!("http://127.0.0.1:{server_port}/two"));
    assert!(err.contains("this device"), "{err}");
    assert!(tv.accept().is_err(), "a request reached this device");
}

#[test]
fn headers_stay_with_their_origin() {
    // Two servers: the first redirects to the second, which reports what it was sent.
    let second = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let second_port = second.local_addr().unwrap().port();
    let first = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let first_port = first.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = first.accept() {
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let reply = format!("HTTP/1.1 302 Found\r\nlocation: http://localhost:{second_port}/next\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
        }
    });
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = second.accept() {
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let seen = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            let body = if seen.contains("x-plex-token") { "leaked" } else { "clean" };
            let reply = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
        }
    });
    let fetcher = Fetcher::new();
    let req = HttpRequest::get(format!("http://127.0.0.1:{first_port}/start")).header("X-Plex-Token", "secret");
    let r = fetcher.fetch(&req, &|_| true).unwrap();
    assert_eq!(r.body, "clean");
}

#[test]
fn a_picture_s_headers_go_with_the_request_and_stay_with_their_origin() {
    // Each server sends /away to the other and answers anything else with the key it was sent.
    let serve = |listener: std::net::TcpListener, other: u16| {
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let asked = String::from_utf8_lossy(&buf[..n]).into_owned();
                let header = |name: &str| asked.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_string())).unwrap_or_default();
                let reply = if asked.starts_with("GET /away") {
                    format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{other}/there\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                } else if asked.starts_with("GET /round") {
                    format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{other}/back\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                } else if asked.starts_with("GET /back") {
                    format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{other}/home\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                } else if asked.starts_with("GET /same") {
                    "HTTP/1.1 302 Found\r\nlocation: /there\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string()
                } else {
                    let body = format!("key={} auth={}", header("x-api-key"), header("authorization"));
                    format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
                };
                let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
            }
        });
    };
    let (first, second) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("127.0.0.1:0").unwrap());
    let (first_port, second_port) = (first.local_addr().unwrap().port(), second.local_addr().unwrap().port());
    serve(first, second_port);
    serve(second, first_port);
    let dir = tempfile::tempdir().unwrap();
    let fetcher = Fetcher::new();
    let got = |address: String, headers: &[(&str, &str)]| {
        let headers = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let fetched = fetcher.download_with(&address, &headers, dir.path(), 1 << 20, Duration::from_secs(5), &|_| true).unwrap();
        std::fs::read_to_string(fetched.path).unwrap()
    };
    let at = |path: &str| format!("http://127.0.0.1:{first_port}{path}");
    assert_eq!(got(at("/poster.jpg"), &[("X-Api-Key", "secret")]), "key=secret auth=");
    // A redirect on the same server keeps them, and one to another server goes without.
    assert_eq!(got(at("/same"), &[("X-Api-Key", "secret")]), "key=secret auth=");
    assert_eq!(got(at("/away"), &[("X-Api-Key", "secret"), ("Authorization", "Bearer t")]), "key= auth=");
    // One that leaves and comes back to the first server arrives there without them too.
    assert_eq!(got(at("/round"), &[("X-Api-Key", "secret")]), "key= auth=");
    // The same host on another port is another server.
    assert_eq!(got(format!("http://127.0.0.1:{second_port}/away"), &[("X-Api-Key", "secret")]), "key= auth=");
    // A sign-in in the address is used where the headers bring none of their own.
    let signed = |path: &str| format!("http://me:pw@127.0.0.1:{first_port}{path}");
    assert_eq!(got(signed("/a.jpg"), &[("X-Api-Key", "secret")]), "key=secret auth=Basic bWU6cHc=");
    assert_eq!(got(signed("/b.jpg"), &[("authorization", "Bearer t")]), "key= auth=Bearer t");
    // With no headers it is the download it always was.
    assert_eq!(std::fs::read_to_string(fetcher.download(&at("/plain.jpg"), dir.path(), 1 << 20, Duration::from_secs(5), &|_| true).unwrap().path).unwrap(), "key= auth=");
}

/// Reads one request and returns its request line and body.
fn read_request(s: &mut std::net::TcpStream) -> (String, String) {
    let (mut buf, mut chunk) = (Vec::new(), [0u8; 2048]);
    let mut more = |buf: &mut Vec<u8>| {
        let n = s.read(&mut chunk).unwrap_or(0);
        buf.extend_from_slice(&chunk[..n]);
        n > 0
    };
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if !more(&mut buf) {
            break buf.len();
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let length: usize = head
        .lines()
        .find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok()))
        .unwrap_or(0);
    while buf.len() < head_end + length && more(&mut buf) {}
    (head.lines().next().unwrap_or("").to_string(), String::from_utf8_lossy(&buf[head_end..]).into_owned())
}

#[test]
fn a_body_stays_with_its_origin() {
    // Each server redirects /same to itself and /away to the other, and echoes the rest.
    let serve = |listener: std::net::TcpListener, other: u16| {
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let (line, body) = read_request(&mut s);
                let reply = match line.split(' ').nth(1).unwrap_or("") {
                    "/same" => "HTTP/1.1 307 Temporary Redirect\r\nlocation: /echo\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string(),
                    "/away" => format!("HTTP/1.1 307 Temporary Redirect\r\nlocation: http://127.0.0.1:{other}/echo\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"),
                    _ => {
                        let echo = format!("{} {body}", line.split(' ').next().unwrap_or(""));
                        format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{echo}", echo.len())
                    }
                };
                let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
            }
        });
    };
    let (first, second) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("127.0.0.1:0").unwrap());
    let (first_port, second_port) = (first.local_addr().unwrap().port(), second.local_addr().unwrap().port());
    serve(first, second_port);
    serve(second, first_port);
    let login = |path: &str| HttpRequest { method: "POST".into(), body: Some("user=me&password=secret".into()), ..HttpRequest::get(format!("http://127.0.0.1:{first_port}{path}")) };
    let fetcher = Fetcher::new();
    assert_eq!(fetcher.fetch(&login("/same"), &|_| true).unwrap().body, "POST user=me&password=secret");
    assert_eq!(fetcher.fetch(&login("/away"), &|_| true).unwrap().body, "POST ");
}

#[test]
fn a_request_carries_bytes_that_are_not_text() {
    // The server answers with the length of the body and its bytes as hex.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let (mut buf, mut chunk) = (Vec::new(), [0u8; 2048]);
            let (head_end, length) = loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..at]).to_ascii_lowercase();
                    break (at + 4, head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0));
                }
                if n == 0 {
                    break (buf.len(), 0);
                }
            };
            while buf.len() < head_end + length {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            let body = format!("{} {}", length, hex::encode(&buf[head_end..]));
            let reply = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
        }
    });
    let fetcher = Fetcher::new();
    let post = HttpRequest { method: "POST".into(), ..HttpRequest::get(format!("http://127.0.0.1:{port}/upload")) };
    let bytes = [0u8, 0xff, 0x80, b'\n', 0xc3, 0x28];
    assert_eq!(fetcher.fetch(&post.clone().with_bytes(&bytes), &|_| true).unwrap().body, "6 00ff800ac328");
    // Text is sent as it is, and bytes given beside it are what is sent.
    assert_eq!(fetcher.fetch(&HttpRequest { body: Some("hi".into()), ..post.clone() }, &|_| true).unwrap().body, "2 6869");
    let both = HttpRequest { body: Some("text".into()), body_base64: Some(crate::api::base64_encode(&[1, 2])), ..post.clone() };
    assert_eq!(fetcher.fetch(&both, &|_| true).unwrap().body, "2 0102");
    assert_eq!(fetcher.fetch(&post, &|_| true).unwrap().body, "0 ");
}

#[test]
fn a_fragment_tells_two_pictures_at_one_address_apart_and_is_never_sent() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let (line, _) = read_request(&mut s);
            let reply = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{line}", line.len());
            let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let fetcher = Fetcher::new();
    let get = |fragment: &str| fetcher.download(&format!("http://me:pw@127.0.0.1:{port}/api/covers/1#{fragment}"), dir.path(), 1024, Duration::from_secs(5), &|_| true).unwrap();
    let (one, other) = (get("1a2b"), get("3c4d"));
    assert_ne!(one.path, other.path);
    for path in [one.path, other.path] {
        assert_eq!(std::fs::read_to_string(path).unwrap(), "GET /api/covers/1 HTTP/1.1");
    }
}

#[test]
fn a_compressed_body_is_capped_at_its_unpacked_size() {
    // Zeros pack down to far less than the cap, so only the unpacked size can exceed it.
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    std::io::Write::write_all(&mut gz, &vec![0u8; 1 << 20]).unwrap();
    let packed = gz.finish().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for _ in 0..2 {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let head = format!("HTTP/1.1 200 OK\r\ncontent-encoding: gzip\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", packed.len());
                let _ = std::io::Write::write_all(&mut s, head.as_bytes());
                let _ = std::io::Write::write_all(&mut s, &packed);
            }
        }
    });
    let mut fetcher = Fetcher::new();
    fetcher.max_body = 64 * 1024;
    let Err(err) = fetcher.fetch(&HttpRequest::get(format!("http://127.0.0.1:{port}/")), &|_| true) else {
        panic!("an oversized body was read");
    };
    assert!(err.to_string().contains("body is larger than"), "{err}");
    let dir = tempfile::tempdir().unwrap();
    let Err(err) = fetcher.download(&format!("http://127.0.0.1:{port}/art"), dir.path(), 64 * 1024, Duration::from_secs(5), &|_| true) else {
        panic!("an oversized download was kept");
    };
    assert!(err.to_string().contains("body is larger than"), "{err}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// A lookup that never answers within the time it is given.
#[derive(Debug)]
struct Hung;

impl Resolver for Hung {
    fn resolve(&self, _: &Uri, _: &Config, timeout: NextTimeout) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        Err(ureq::Error::Timeout(timeout.reason))
    }
}

#[test]
fn only_a_server_that_was_never_reached_is_said_to_be_unreached() {
    let fetcher = Fetcher::new();
    let failed = |url: String, timeout_ms: u32| fetcher.fetch_worded(&HttpRequest { timeout_ms, ..HttpRequest::get(url) }, &|_| true).unwrap_err();
    // Nothing listens at the address, or nothing knows its name.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert!(failed(format!("http://127.0.0.1:{closed}/x"), 2_000).unreached);
    assert!(failed("http://nothing-here.invalid/x".into(), 15_000).unreached);

    // A lookup that runs out of time has reached nothing, whichever of the request's times ended it.
    let hung = Fetcher::with_resolver(Lookup(Hung), Reach::default(), CONNECT_TIMEOUT);
    assert!(hung.fetch_worded(&HttpRequest { timeout_ms: 300, ..HttpRequest::get("http://slow-to-find.example/x") }, &|_| true).unwrap_err().unreached);

    // A server that takes the request and is slow to answer has been reached.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            std::thread::sleep(Duration::from_millis(900));
        }
    });
    assert!(!failed(format!("http://127.0.0.1:{port}/x"), 300).unreached);
}

#[test]
fn the_timeout_covers_every_redirect() {
    // A server that is slow to answer and always redirects back to itself.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                std::thread::sleep(Duration::from_millis(500));
                let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 302 Found\r\nlocation: /again\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            });
        }
    });
    let fetcher = Fetcher::new();
    let url = format!("http://127.0.0.1:{port}/start");
    let timeout = Duration::from_millis(800);

    let started = Instant::now();
    let err = fetcher.fetch(&HttpRequest { timeout_ms: timeout.as_millis() as u32, ..HttpRequest::get(url.clone()) }, &|_| true).unwrap_err();
    assert!(err.to_string().contains("took too long to answer. Check that it is on, then try again."), "{err}");
    assert!(started.elapsed() < timeout * 2, "{:?}", started.elapsed());

    let dir = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let Err(err) = fetcher.download(&url, dir.path(), 1024, timeout, &|_| true) else { panic!("the download finished") };
    assert!(err.to_string().contains("took too long to answer. Check that it is on, then try again."), "{err}");
    assert!(started.elapsed() < timeout * 2, "{:?}", started.elapsed());
}

#[test]
fn a_redirect_to_another_server_is_told_by_that_server_alone() {
    // Nothing listens where the redirect leads once this listener is gone.
    let away = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let answer = format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{away}/live/alice/s3cret\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = std::io::Write::write_all(&mut stream, answer.as_bytes());
        }
    });
    let e = Fetcher::new().fetch(&HttpRequest::get(format!("http://127.0.0.1:{port}/list")), &|_| true).unwrap_err().to_string();
    assert!(e.contains(&format!("http://127.0.0.1:{away}")) && !e.contains("alice"), "{e}");
}

/// Serves every connection to a new listener with `answer`, which is given what was asked
/// and writes the whole reply. Returns the listener's port.
fn serving(answer: impl Fn(&str, &mut std::net::TcpStream) + Send + Sync + 'static) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let answer = std::sync::Arc::new(answer);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let answer = answer.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                answer(&String::from_utf8_lossy(&buf[..n]), &mut stream);
            });
        }
    });
    port
}

/// Everything an opened answer's body holds, or why reading it stopped.
fn read_whole(opened: Opened) -> std::io::Result<Vec<u8>> {
    let mut body = opened.body;
    let mut bytes = Vec::new();
    body.read_to_end(&mut bytes).map(|_| bytes)
}

#[test]
fn an_opened_answer_is_read_past_the_size_a_whole_one_may_have() {
    use std::io::Write;
    // Nine megabytes sent in chunks, which a fetch of the whole answer refuses.
    let body: Vec<u8> = (0..9 * 1024 * 1024).map(|i: usize| (i % 249) as u8).collect();
    let sent = body.clone();
    let port = serving(move |_, stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\netag: \"v7\"\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n");
        for chunk in sent.chunks(100_000) {
            let _ = stream.write_all(format!("{:x}\r\n", chunk.len()).as_bytes());
            let _ = stream.write_all(chunk);
            let _ = stream.write_all(b"\r\n");
        }
        let _ = stream.write_all(b"0\r\n\r\n");
    });
    let fetcher = Fetcher::new();
    let request = HttpRequest::get(format!("http://127.0.0.1:{port}/guide.xml?key=secret"));
    let err = fetcher.fetch(&request, &|_| true).unwrap_err();
    assert!(err.to_string().contains("body is larger than 8 MB"), "{err}");
    let until = Instant::now() + Duration::from_secs(30);
    let opened = fetcher.open(&request, until, 64 << 20, &|_| true).unwrap();
    assert_eq!((opened.status, opened.headers["etag"].as_str()), (200, "\"v7\""));
    assert_eq!(opened.named, format!("http://127.0.0.1:{port}/guide.xml"));
    assert!(read_whole(opened).unwrap() == body);
    // A limit of one byte more than the body lets all of it through.
    let opened = fetcher.open(&request, until, body.len() as u64 + 1, &|_| true).unwrap();
    assert!(read_whole(opened).unwrap() == body);
    // More than it may hold as the server sends it ends the reading.
    let opened = fetcher.open(&request, until, 1 << 20, &|_| true).unwrap();
    let err = failed_reading(read_whole(opened).unwrap_err(), "http://tv.example/guide.xml");
    assert_eq!(err.english, "The server at http://tv.example/guide.xml sent too much: the body is larger than 1 MB.");
}

#[test]
fn an_opened_answer_packed_on_the_way_is_read_unpacked() {
    use std::io::Write;
    let body: Vec<u8> = (0..300_000).map(|i: usize| (i % 7) as u8).collect();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&body).unwrap();
    let packed = gz.finish().unwrap();
    let port = serving(move |_, stream| {
        let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-encoding: gzip\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", packed.len()).as_bytes());
        let _ = stream.write_all(&packed);
    });
    let opened = Fetcher::new().open(&HttpRequest::get(format!("http://127.0.0.1:{port}/")), Instant::now() + Duration::from_secs(10), 64 << 20, &|_| true).unwrap();
    assert!(read_whole(opened).unwrap() == body);
}

#[test]
fn an_opened_answer_keeps_to_the_rules_of_a_fetch() {
    use std::io::Write;
    // The second server says whether the first one's header reached it.
    let second = serving(|asked, stream| {
        let body = if asked.to_ascii_lowercase().contains("x-plex-token") { "leaked" } else { "clean" };
        let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes());
    });
    let first = serving(move |_, stream| {
        let _ = stream.write_all(format!("HTTP/1.1 302 Found\r\nlocation: http://localhost:{second}/next?key=s3cret\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes());
    });
    let until = || Instant::now() + Duration::from_secs(10);
    let request = HttpRequest::get(format!("http://127.0.0.1:{first}/start")).header("X-Plex-Token", "secret");
    let fetcher = Fetcher::new();
    // A redirect to another server is followed without the plugin's headers, and named by its server alone.
    let opened = fetcher.open(&request, until(), 1 << 20, &|_| true).unwrap();
    assert_eq!(opened.named, format!("http://localhost:{second}"));
    assert_eq!(read_whole(opened).unwrap(), b"clean");
    // Each hop is held against the allow list.
    let Err(refused) = fetcher.open(&request, until(), 1 << 20, &|host| host == "127.0.0.1") else { panic!("the redirect was followed") };
    assert!(refused.english.contains("localhost, which isn't on its allow list"), "{}", refused.english);
    // A plugin's fetcher turns away this device as it does for a whole answer.
    let Err(refused) = Fetcher::guarded(Reach::default()).open(&request, until(), 1 << 20, &|_| true) else { panic!("this device was reached") };
    assert!(refused.english.contains("this device"), "{}", refused.english);
    // A certificate nobody vouches for is refused in the words a plugin looks for.
    let port = self_signed_server();
    let Err(refused) = fetcher.open(&HttpRequest::get(format!("https://localhost:{port}/")), until(), 1 << 20, &|_| true) else { panic!("the certificate was trusted") };
    assert!(refused.english.contains(crate::api::UNTRUSTED_CERTIFICATE), "{}", refused.english);
}

#[test]
fn a_request_s_time_covers_an_opened_answer_s_head_and_not_its_body() {
    use std::io::Write;
    // /slow-head waits before it answers at all. Anything else answers at once and sends its
    // body a little at a time for longer than the request's own time, or with /never, for ever.
    let port = serving(|asked, stream| {
        if asked.starts_with("GET /slow-head") {
            std::thread::sleep(Duration::from_millis(1_500));
        }
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\nconnection: close\r\n\r\n");
        for part in 0..10 {
            if asked.starts_with("GET /never") && part == 5 {
                std::thread::sleep(Duration::from_secs(20));
            }
            std::thread::sleep(Duration::from_millis(80));
            let _ = stream.write_all(b"x");
            let _ = stream.flush();
        }
    });
    let fetcher = Fetcher::new();
    let ask = |path: &str| HttpRequest { timeout_ms: 400, ..HttpRequest::get(format!("http://127.0.0.1:{port}{path}")) };
    let opened = fetcher.open(&ask("/"), Instant::now() + Duration::from_secs(10), 1 << 20, &|_| true).unwrap();
    assert_eq!(read_whole(opened).unwrap(), b"xxxxxxxxxx");
    let began = Instant::now();
    let Err(slow) = fetcher.open(&ask("/slow-head"), Instant::now() + Duration::from_secs(10), 1 << 20, &|_| true) else { panic!("the head was waited for") };
    assert!(slow.english.contains(crate::api::TOO_SLOW), "{}", slow.english);
    assert!(began.elapsed() < Duration::from_millis(1_200), "{:?}", began.elapsed());
    // A name that is slow to look up is given up on in the request's time too, and counts as
    // an address that was never reached.
    #[derive(Debug)]
    struct Waits;
    impl Resolver for Waits {
        fn resolve(&self, _: &Uri, _: &Config, timeout: NextTimeout) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
            std::thread::sleep((*timeout.after).min(Duration::from_secs(5)));
            Err(ureq::Error::Timeout(timeout.reason))
        }
    }
    let lost = Fetcher::with_resolver(Lookup(Waits), Reach::default(), CONNECT_TIMEOUT);
    let began = Instant::now();
    let Err(slow) = lost.open(&HttpRequest { timeout_ms: 300, ..HttpRequest::get("http://slow-to-find.example/x") }, Instant::now() + Duration::from_secs(4), 1 << 20, &|_| true) else { panic!("the name was found") };
    assert!(slow.unreached && slow.english.contains(crate::api::TOO_SLOW), "{}", slow.english);
    assert!(began.elapsed() < Duration::from_millis(1_500), "{:?}", began.elapsed());
    // The body is read until the time it was given and no longer.
    let began = Instant::now();
    let opened = fetcher.open(&ask("/never"), Instant::now() + Duration::from_millis(1_200), 1 << 20, &|_| true).unwrap();
    let named = opened.named.clone();
    let err = failed_reading(read_whole(opened).unwrap_err(), &named);
    assert!(err.english.contains(crate::api::TOO_SLOW), "{}", err.english);
    assert!(began.elapsed() < Duration::from_secs(4), "{:?}", began.elapsed());
}

#[test]
fn a_body_packed_on_the_way_that_does_not_unpack_is_said_as_a_gzip_file_that_does_not() {
    use std::io::Write;
    let body: Vec<u8> = (0..300_000).map(|i: usize| (i * i % 251) as u8).collect();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&body).unwrap();
    let packed = gz.finish().unwrap();
    let port = serving(move |asked, stream| {
        let mut sent = packed.clone();
        let mut length = sent.len();
        if asked.contains("/cut") {
            sent.truncate(length / 2);
            length = sent.len();
        } else if asked.contains("/dropped") {
            sent.truncate(length / 2);
        } else if asked.contains("/sum") {
            let at = sent.len() - 8;
            sent[at] ^= 0xff;
        } else if asked.contains("/flipped") {
            sent[1000..1100].iter_mut().for_each(|byte| *byte ^= 0x55);
        } else if asked.contains("/no-sum") {
            sent.truncate(length - 8);
            length = sent.len();
        }
        let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-encoding: gzip\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n").as_bytes());
        let _ = stream.write_all(&sent);
    });
    let failure = |path: &str| {
        let opened = Fetcher::new().open(&HttpRequest::get(format!("http://127.0.0.1:{port}{path}?key=secret")), Instant::now() + Duration::from_secs(10), 64 << 20, &|_| true).unwrap();
        let named = opened.named.clone();
        let e = read_whole(opened).unwrap_err();
        (unpacking_failure(&e), failed_reading(e, &named).english)
    };
    for path in ["/cut", "/sum", "/flipped", "/no-sum"] {
        let (how, said) = failure(path);
        assert!(how.is_some(), "{path}");
        assert_eq!(said, format!("The server at http://127.0.0.1:{port}{path} sent a file that could not be unpacked."));
    }
    // A connection that drops part-way is the server not answering, packed body or not.
    let (how, said) = failure("/dropped");
    assert_eq!(how, None);
    assert!(said.starts_with(&format!("Nothing answered at http://127.0.0.1:{port}/dropped")) && !said.contains(crate::api::NOT_UNPACKED) && !said.contains("gzip"), "{said}");
}
