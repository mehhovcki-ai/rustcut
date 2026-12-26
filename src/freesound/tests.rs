//! A small server of our own stands in for Freesound, with an answer as its documentation describes it. Nothing here ever asks
//! the real one.
use super::*;
use crate::media::tests::{clear, dir, make};
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;

/// `answer` says for the address in a question which number and bytes come back, `HERE` in them becomes the address of the server.
/// What was asked is written down.
pub struct Server {
    pub home: String,
    asked: Arc<Mutex<Vec<String>>>,
}
impl Server {
    pub fn new(answer: impl Fn(&str) -> (u32, Vec<u8>) + Send + 'static) -> Server {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let home = format!("http://{}", door.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let (list, here) = (asked.clone(), home.clone());
        std::thread::spawn(move || {
            for guest in door.incoming() {
                let Ok(mut guest) = guest else { continue };
                let (mut said, mut buf) = (vec![], [0; 4096]);
                while !said.windows(4).any(|w| w == b"\r\n\r\n") {
                    match guest.read(&mut buf) {
                        Ok(n) if n > 0 => said.extend(&buf[..n]),
                        _ => break,
                    }
                }
                let said = String::from_utf8_lossy(&said).into_owned();
                let path = said.split(' ').nth(1).unwrap_or("").to_string();
                list.lock().unwrap().push(said);
                let (number, mut body) = answer(&path);
                if let Some(text) = std::str::from_utf8(&body).ok().filter(|t| t.contains(HERE)) {
                    body = text.replace(HERE, &here).into_bytes();
                }
                let more = if number == 302 { "Location: https://example.org/\r\n" } else { "" };
                let head = format!("HTTP/1.1 {number} X\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = guest.write_all(head.as_bytes()).and_then(|_| guest.write_all(&body));
            }
        });
        Server { home, asked }
    }
    pub fn shop(&self, key: &str) -> Freesound {
        Freesound { home: self.home.clone(), key: key.into() }
    }
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

pub const HERE: &str = "http://here";

/// one sound as the documentation describes it
pub fn sound(home: &str, id: u64, name: &str, licence: &str, secs: f64) -> Value {
    json!({
        "id": id, "name": name, "username": "alice", "license": licence, "duration": secs,
        "previews": {
            "preview-hq-ogg": format!("{home}/data/previews/0/{id}_1-hq.ogg"), "preview-hq-mp3": format!("{home}/data/previews/0/{id}_1-hq.mp3"),
            "preview-lq-ogg": format!("{home}/data/previews/0/{id}_1-lq.ogg"), "preview-lq-mp3": format!("{home}/data/previews/0/{id}_1-lq.mp3"),
        },
        "images": { "waveform_m": format!("{home}/data/displays/0/{id}_1_wave_M.png"), "spectral_m": "" },
    })
}
const ZERO: &str = "http://creativecommons.org/publicdomain/zero/1.0/";
const BY: &str = "https://creativecommons.org/licenses/by/4.0/";
const BY_NC: &str = "https://creativecommons.org/licenses/by-nc/4.0/";

pub fn answer(sounds: Vec<Value>) -> Vec<u8> {
    json!({ "count": 1204, "next": "https://freesound.org/apiv2/search/?&query=whoosh&page=2", "previous": null, "results": sounds })
        .to_string()
        .into_bytes()
}
fn real() -> Freesound {
    Freesound { home: HOME.into(), key: "k".into() }
}

#[test]
fn a_search_asks_for_what_is_allowed_and_keeps_the_key_out_of_the_address() {
    let s = Server::new(|_| (200, answer(vec![])));
    let shop = s.shop("Secret123");
    shop.search(&Ask { words: "door & \"slam\" ü".into(), length: 1, kind: 1, page: 2, ..Default::default() }).unwrap();
    let said = s.asked().remove(0);
    let address = said.lines().next().unwrap();
    assert!(address.starts_with("GET /apiv2/search/?query=door%20%26%20%22slam%22%20%C3%BC&filter="), "{address}");
    let filter = r#"license:("Creative Commons 0" OR "Attribution") duration:[0 TO 2] category:"Sound effects""#;
    assert!(address.contains(&escaped(filter)) && address.contains("&page_size=30&page=3 "), "{address}");
    assert!(!address.contains("Secret123"));
    assert!(said.contains("\r\nAuthorization: Token Secret123\r\n"), "{said}");
    // more like one of them, with every licence
    shop.search(&Ask { like: Some(77), all_licences: true, ..Default::default() }).unwrap();
    assert!(s.asked()[0].starts_with("GET /apiv2/search/?similar_to=77&filter=&fields="));
}

#[test]
fn strangers_can_not_do_harm_with_an_answer() {
    let bad = |change: &dyn Fn(&mut Value)| {
        let mut v = sound(HOME, 5, "Rain", BY, 3.0);
        change(&mut v);
        real().read(&v)
    };
    let good = bad(&|_| {}).unwrap();
    assert_eq!((good.credit.name.as_str(), good.credit.licence_name().as_str(), good.secs), ("Rain", "CC BY 4.0", 3.0));
    for (n, change) in [
        (|v: &mut Value| v["license"] = json!("https://example.org/mine")) as fn(&mut Value),
        |v| v["license"] = json!(null),
        |v| v["id"] = json!("../../x"),
        |v| v["id"] = json!(-1),
        |v| v["duration"] = json!(-5.0),
        |v| v["duration"] = json!(1e300),
        |v| v["username"] = json!("\n"),
        |v| v["previews"] = json!([]),
        |v| *v = json!("no"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(bad(&change), None, "{n}");
    }
    let odd = bad(&|v| v["name"] = json!(format!("../a\u{202e}\r\nb{}", "x".repeat(900)))).unwrap();
    assert!(odd.credit.name.starts_with("../a bxx") && odd.credit.name.chars().count() == 200);
    assert_eq!(bad(&|v| v["name"] = json!("")).unwrap().credit.name, "Sound 5");
    // the other file when one address is not theirs, a wave is not needed
    let mp3 = bad(&|v| {
        v["previews"]["preview-hq-ogg"] = json!("https://example.org/a.ogg");
        v["images"] = json!(null);
    });
    assert!(mp3.is_some_and(|f| f.sound.ends_with("5_1-hq.mp3") && f.wave.is_empty()));

    let ok = |u: &str| real().is_theirs(u);
    assert!(ok("https://freesound.org/data/previews/1/1_2-hq.ogg") && ok("https://cdn.freesound.org/previews/1/1_2-hq.mp3"));
    for u in [
        "http://freesound.org/a.ogg",
        "file:///etc/passwd",
        "https://freesound.org.example.net/a.ogg",
        "https://notfreesound.org/a.ogg",
        "https://me@freesound.org/a.ogg",
        "https://example.net\\.freesound.org/a.ogg",
        "https://example.net#.freesound.org/a.ogg",
        "https://freesound.org:81/a.ogg",
        "https://freesound.org/a.ogg\" -o x",
        "https://freesound.org/{a,b}.ogg",
        "https://freesound.org",
        "-ohttps://freesound.org/a",
        "",
    ] {
        assert!(!ok(u), "{u}");
    }
}

#[test]
fn what_may_not_earn_money_is_only_shown_when_it_is_wanted() {
    // also when Freesound does not keep to what it was asked for
    let s = Server::new(|_| {
        let all = [ZERO, BY, BY_NC, "http://creativecommons.org/licenses/sampling+/1.0/"];
        (200, answer(all.into_iter().zip(1..).map(|(l, id)| sound(HOME, id, "x", l, 1.0)).collect()))
    });
    let ids = |all| {
        let page = s.shop("k").search(&Ask { words: "x".into(), all_licences: all, ..Default::default() }).unwrap();
        assert_eq!((page.count, page.more), (1204, true));
        page.sounds.iter().map(|f| f.credit.id).collect::<Vec<_>>()
    };
    assert_eq!((ids(false), ids(true)), (vec![1, 2], vec![1, 2, 3, 4]));
    let many = Server::new(|_| (200, answer((0..500).map(|id| sound(HOME, id, "x", ZERO, 1.0)).collect())));
    assert_eq!(many.shop("k").search(&Ask::default()).unwrap().sounds.len(), PAGE);
}

#[test]
fn what_goes_wrong_is_said_in_words_and_without_the_key() {
    let ask = |s: &Freesound| s.search(&Ask { words: "x".into(), ..Default::default() }).unwrap_err();
    let said = |t: Trouble| if let Trouble::Said(s) = t { s } else { panic!("{t:?}") };
    for (number, word) in
        [(429, "60 questions a minute"), (500, "trouble of its own"), (503, "trouble of its own"), (403, "let you in"), (302, "")]
    {
        let s = Server::new(move |_| (number, vec![]));
        let e = said(ask(&s.shop("Secret123")));
        assert!(e.contains(word) && !e.contains("Secret") && !e.contains("127.0"), "{number}: {e}");
        assert_eq!(s.asked().len(), 1, "nobody is asked again and again");
    }
    let s = Server::new(|_| (401, vec![]));
    assert_eq!(ask(&s.shop("Secret123")), Trouble::Key(WRONG));
    // without a key, or with something that is none, nothing is sent
    s.asked();
    assert_eq!(ask(&s.shop("")), Trouble::Key(""));
    for k in ["a\"\nurl = \"file:///etc/passwd", "a b", "ключ", &"a".repeat(300)] {
        assert_eq!(ask(&s.shop(k)), Trouble::Key(WRONG));
    }
    assert!(s.asked().is_empty());
    for body in [&b"<html>"[..], b"[]", b"{\"results\": 5}", b""] {
        let s = Server::new(move |_| (200, body.to_vec()));
        assert!(said(ask(&s.shop("k"))).contains("does not understand"));
    }
    let s = Server::new(|_| (200, vec![b' '; 5_000_000]));
    assert!(said(ask(&s.shop("k"))).contains("too large"));
    // nobody there
    let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let e = said(ask(&Freesound { home: format!("http://{gone}"), key: "k".into() }));
    assert!(e.contains("Are you online"), "{e}");
}

#[test]
fn a_sound_is_fetched_once_and_stays_with_the_project() {
    let d = dir("freesound");
    let (cache, one, two) = (d.join("cache"), d.join("one"), d.join("two"));
    std::fs::create_dir_all(&cache).unwrap();
    make(&["-f", "lavfi", "-i", "sine=440:d=1.5"], &d.join("a.wav"));
    let wav = std::fs::read(d.join("a.wav")).unwrap();
    let s = Server::new(move |path| match path {
        p if p.contains("/7_1-hq.ogg") => (200, wav.clone()),
        p if p.contains("/8_1-hq.ogg") => (200, b"#EXTM3U\n#EXTINF:1,\nhttp://127.0.0.1:1/x.ts\n".to_vec()),
        _ => (404, vec![]),
    });
    let shop = s.shop("Secret123");
    let found = |id| shop.read(&sound(&s.home, id, "../../Whoosh / fast", BY, 1.5)).unwrap();
    // two at once, then one to listen to, then for a project
    std::thread::scope(|t| (0..2).for_each(|_| _ = t.spawn(|| shop.listen(&found(7), &cache).unwrap())));
    let m = shop.bring(&found(7), &cache, &one).unwrap();
    let asked = s.asked();
    assert_eq!(asked.len(), 1, "fetched once");
    assert!(!asked[0].contains("Secret123"), "the key is only for questions");
    assert_eq!(
        (m.name.as_str(), m.path.clone(), m.audio, m.credit.clone()),
        ("../../Whoosh / fast", one.join("freesound-7.ogg"), true, Some(found(7).credit))
    );
    assert!((m.dur - 1.5).abs() < 0.05);
    // the cache was emptied, the project still has it. Another project gets it from the cache as long as that has it
    let same = shop.bring(&found(7), &cache, &two).unwrap();
    assert_eq!(same.path, two.join("freesound-7.ogg"));
    std::fs::remove_file(cache.join("freesound-7.heard")).unwrap();
    assert_eq!(shop.bring(&found(7), &cache, &one).unwrap(), m);
    assert!(s.asked().is_empty());
    // a list of other addresses is no sound, and one that is gone leaves nothing behind
    assert!(shop.bring(&found(8), &cache, &one).unwrap_err().contains("not a sound"));
    assert!(shop.listen(&found(9), &cache).unwrap_err().contains("any more"));
    // an address from a settings file that somebody wrote
    let forged = Found { sound: "https://example.org/x.ogg".into(), ..found(9) };
    s.asked();
    assert!(shop.listen(&forged, &cache).is_err() && s.asked().is_empty());
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&one).unwrap().count(), 1);
    clear(&d);
}

#[test]
fn a_picture_of_a_wave_becomes_bars() {
    let d = dir("freesoundwave");
    // a wedge in any colours on a dark ground
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=black:s=120x71:d=1,format=rgb24,geq=r='if(lt(abs(Y-35),X/4),200,10)':g='if(lt(abs(Y-35),X/4),X,10)':b=10",
            "-frames:v",
            "1",
        ],
        &d.join("w.png"),
    );
    let png = std::fs::read(d.join("w.png")).unwrap();
    let b = bars(&png).unwrap();
    assert_eq!(b.len(), BARS);
    assert!(b.windows(2).all(|w| w[0] <= w[1]) && b[0] < 20 && b[BARS - 1] > 190, "{b:?}");
    let s = Server::new(move |path| if path.contains("/2_1_") { (404, vec![]) } else { (200, png.clone()) });
    let shop = s.shop("Secret123");
    let all: Vec<_> = (1..=3).map(|id| shop.read(&sound(&s.home, id, "x", ZERO, 1.0)).unwrap()).collect();
    assert_eq!(shop.waves(&all), [(1, b.clone()), (3, b)], "one that is missing is no trouble for the others");
    assert!(s.asked().iter().all(|a| !a.contains("Secret123")));
    // no picture, and one that says it is huge
    assert_eq!((bars(b"GIF89a"), bars(b"")), (None, None));
    let mut huge = std::fs::read(d.join("w.png")).unwrap();
    huge[16..24].copy_from_slice(&[0x7f; 8]);
    assert_eq!(bars(&huge), None);
    clear(&d);
}

#[test]
fn a_bug_while_fetching_blocks_nobody() {
    let r = alone(u64::MAX, || panic!("on purpose"));
    assert_eq!(r, Err("rustcut hit a bug with this file".into()));
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(alone(u64::MAX, || Ok("here".into()))));
    assert_eq!(wait.recv_timeout(std::time::Duration::from_secs(10)), Ok(Ok("here".into())));
}
