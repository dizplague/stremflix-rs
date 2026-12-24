//! Drives the engine through its C interface, as Swift does, against the bundled test addon.
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

#[repr(C)]
struct SfEngine {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn sf_engine_open(dir: *const c_char, dht: bool, error: *mut *mut c_char) -> *mut SfEngine;
    fn sf_call(e: *const SfEngine, method: *const c_char, params: *const c_char, context: *mut c_void, cb: extern "C" fn(*mut c_void, *const c_char));
    fn sf_engine_close(e: *mut SfEngine);
    fn sf_string_free(s: *mut c_char);
}

// Links the library the declarations above come from.
use stremflix_ios as _;

extern "C" fn answer(context: *mut c_void, json: *const c_char) {
    let tx = unsafe { Box::from_raw(context.cast::<Sender<Value>>()) };
    tx.send(serde_json::from_slice(unsafe { CStr::from_ptr(json) }.to_bytes()).unwrap()).unwrap();
}

struct Client(*mut SfEngine);

impl Client {
    fn open(dir: &std::path::Path) -> Self {
        let dir = CString::new(dir.to_str().unwrap()).unwrap();
        let e = unsafe { sf_engine_open(dir.as_ptr(), false, std::ptr::null_mut()) };
        assert!(!e.is_null());
        Self(e)
    }

    fn start(&self, method: &str, params: &str) -> Receiver<Value> {
        let (tx, rx) = channel::<Value>();
        let (m, p) = (CString::new(method).unwrap(), CString::new(params).unwrap());
        unsafe { sf_call(self.0, m.as_ptr(), p.as_ptr(), Box::into_raw(Box::new(tx)).cast(), answer) };
        rx
    }

    fn call(&self, method: &str, params: Value) -> Value {
        self.start(method, &params.to_string()).recv_timeout(Duration::from_secs(30)).unwrap()
    }

    fn ok(&self, method: &str, params: Value) -> Value {
        let mut v = self.call(method, params);
        assert!(v.get("ok").is_some(), "{method}: {v}");
        v["ok"].take()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        unsafe { sf_engine_close(self.0) };
    }
}

fn addon() -> String {
    let torrent = Some(("0123456789abcdef0123456789abcdef01234567".into(), "127.0.0.1:6881".into()));
    test_addon::spawn(test_addon::Config { media_dir: None, torrent }).unwrap()
}

#[test]
fn browse_pick_and_resume() {
    let dir = tempfile::tempdir().unwrap();
    let base = addon();
    let c = Client::open(dir.path());
    assert_eq!(c.ok("addons.list", json!({})), json!([]));

    let link = format!("{}/manifest.json", base.replace("http://", "stremio://"));
    let added = c.ok("addons.add", json!({"url": link}));
    let url = format!("{base}/manifest.json");
    assert_eq!(added["url"], url, "a stremio:// link installs its manifest URL");

    let row = c.ok("home", json!({}))[0].clone();
    let items = c.ok("catalog", json!({"addon": row["addon"], "kind": row["kind"], "id": row["id"]}));
    let (kind, id) = (&items[0]["type"], &items[0]["id"]);
    assert_eq!(c.ok("search", json!({"query": "test pat"})).as_array().unwrap().len(), 1);
    assert_eq!(c.ok("meta", json!({"kind": kind, "id": id}))["name"], "Test Pattern");

    let found = c.ok("streams", json!({"kind": kind, "id": id}));
    assert_eq!(found["errors"], json!([]));
    let (http, torrent) = (&found["streams"][0], &found["streams"][1]);
    assert_eq!((&http["torrent"], &torrent["torrent"]), (&json!(false), &json!(true)));
    assert_eq!(c.ok("play", json!({"source": http["source"]}))["url"], http["source"]);
    assert!(torrent["source"].as_str().unwrap().contains("&so=0"), "the file index survives");

    c.ok("progress.save", json!({"kind": kind, "id": id, "title": "Test Pattern", "source": torrent["source"], "position": 12.5, "duration": 60.0}));
    drop(c);

    let c = Client::open(dir.path());
    let seen = c.ok("progress.list", json!({}));
    assert_eq!((&seen[0]["id"], &seen[0]["position"], &seen[0]["source"]), (id, &json!(12.5), &torrent["source"]), "progress outlives a restart");
    c.ok("progress.remove", json!({"kind": kind, "id": id}));
    assert_eq!(c.ok("progress.list", json!({})), json!([]));
    c.ok("addons.remove", json!({"url": url}));
    assert_eq!(c.ok("addons.list", json!({})), json!([]));
}

#[test]
fn bad_input_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let c = Client::open(dir.path());
    for (method, params) in [
        ("nope", json!({})),
        ("catalog", json!({})),
        ("addons.add", json!({"url": "file:///etc/passwd"})),
        ("addons.add", json!({"url": "stremio:///detail/movie/tt1"})),
        ("play", json!({"source": "file:///etc/passwd"})),
        ("play", json!({"source": "/etc/passwd"})),
        ("streams", json!({"kind": "movie", "id": "tt1"})),
        ("progress.save", json!({"kind": "file", "id": "x", "title": "", "source": "http://a.example/", "position": 0.0, "duration": 1.0})),
        ("progress.save", json!({"kind": "movie", "id": "tt1", "title": "", "source": "/etc/passwd", "position": 0.0, "duration": 1.0})),
    ] {
        let v = c.call(method, params.clone());
        assert!(v["error"].is_string(), "{method} {params}: {v}");
    }
    let v = c.start("home", "{not json").recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(v["error"].is_string());

    let mut error = std::ptr::null_mut();
    let file = dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    let path = CString::new(file.to_str().unwrap()).unwrap();
    assert!(unsafe { sf_engine_open(path.as_ptr(), false, &mut error) }.is_null());
    assert!(!error.is_null());
    unsafe { sf_string_free(error) };
}

/// A pending call must still be answered, or Swift's `await` would hang forever.
#[test]
fn closing_answers_pending_calls() {
    let dir = tempfile::tempdir().unwrap();
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let c = Client::open(dir.path());
    let url = format!("http://{}/manifest.json", silent.local_addr().unwrap());
    let rx = c.start("addons.add", &json!({"url": url}).to_string());
    let _held = silent.accept().unwrap();
    drop(c);
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), json!({"error": "the call was interrupted"}));
}

/// Downloads a torrent from a local seeder and reads it back over the URL a player would open.
#[test]
fn torrent_plays_over_http() {
    use std::io::{Read, Write};
    let (seed, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let file = seed.path().join("video.mp4");
    let video: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&file, &video).unwrap();

    let rt = tokio::runtime::Runtime::new().unwrap();
    let (magnet, _seeder) = rt.block_on(async {
        let t = librqbit::create_torrent(&file, Default::default(), &librqbit::spawn_utils::BlockingSpawner::new(2)).await.unwrap();
        let listen = librqbit::ListenerOptions { listen_addr: "127.0.0.1:0".parse().unwrap(), ..Default::default() };
        let mut o = librqbit::SessionOptions { persistence: None, fastresume: false, disable_local_service_discovery: true, listen: Some(listen), ..Default::default() };
        o.dht = None;
        let s = librqbit::Session::new_with_opts(seed.path().into(), o).await.unwrap();
        let add = librqbit::AddTorrentOptions { overwrite: true, output_folder: Some(seed.path().to_str().unwrap().into()), disable_trackers: true, ..Default::default() };
        s.add_torrent(librqbit::AddTorrent::from_bytes(t.as_bytes().unwrap()), Some(add)).await.unwrap();
        (format!("magnet:?xt=urn:btih:{}&x.pe={}", t.info_hash().as_string(), s.listen_addr().unwrap()), s)
    });

    let c = Client::open(dir.path());
    let url = c.ok("play", json!({"source": magnet}))["url"].as_str().unwrap().to_string();
    let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let get = |range: &str| {
        let mut s = std::net::TcpStream::connect(host).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        write!(s, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nRange: bytes={range}\r\n\r\n").unwrap();
        let mut all = Vec::new();
        s.read_to_end(&mut all).unwrap();
        let at = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (String::from_utf8_lossy(&all[..at]).into_owned(), all[at + 4..].to_vec())
    };
    let (head, body) = get("2000000-2000999");
    assert!(head.starts_with("HTTP/1.1 206 "), "{head}");
    assert_eq!(body, video[2_000_000..2_001_000], "a seek reads the right bytes");
    c.ok("stop", json!({}));
}
