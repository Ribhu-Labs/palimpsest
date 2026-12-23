//! The editors' server over HTTP: what it refuses, and what its pages show. The rules
//! are in `docs/adr/0014-editors-front-end-and-browser-test.md`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    time::Duration,
};

use palimpsest_core::{record::RecordType, setting::Setting};

#[path = "support/editors.rs"]
mod editors;

use editors::Editors;

fn fixture(name: &str) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fixtures.join(name).join("setting.toml")
}

fn demo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/demo/setting.toml")
}

/// The `Host` that the server wants.
fn host(editors: &Editors) -> &str {
    let host = editors.url.strip_prefix("http://").unwrap();
    host.strip_suffix('/').unwrap()
}

/// The status and the text of a page.
fn get(editors: &Editors, path: &str) -> (u16, String) {
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(30)))
        .build();
    let url = format!("{}{}", editors.url, path.trim_start_matches('/'));
    let mut answer = ureq::Agent::from(agent).get(url).call().unwrap();
    let html = answer.body_mut().read_to_string().unwrap();
    (answer.status().as_u16(), html)
}

fn page(editors: &Editors, path: &str) -> String {
    let (status, html) = get(editors, path);
    assert_eq!(status, 200, "{path}: {html}");
    html
}

/// Each piece of text in the main part of a page.
fn text(html: &str) -> Vec<&str> {
    let (_, main) = html.split_once("<main>").unwrap();
    let pieces = main.split('<').filter_map(|part| part.split_once('>'));
    let pieces = pieces.map(|(_, text)| text.trim());
    pieces.filter(|text| !text.is_empty()).collect()
}

/// Sends a request with exactly these lines, and gives the whole answer. No body
/// follows, whatever the lines say.
fn send(editors: &Editors, lines: &[&str]) -> String {
    let mut stream = TcpStream::connect(host(editors)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let request = format!("{}\r\nConnection: close\r\n\r\n", lines.join("\r\n"));
    stream.write_all(request.as_bytes()).unwrap();
    stream.shutdown(std::net::Shutdown::Write).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[track_caller]
fn assert_status(answer: &str, status: u16) {
    let expected = format!("HTTP/1.1 {status} ");
    assert!(answer.starts_with(&expected), "not {status}: {answer}");
}

// -- what is refused ----------------------------------------------------------

#[test]
fn only_the_printed_host_is_served() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let port = host.strip_prefix("127.0.0.1:").unwrap();
    let get = "GET / HTTP/1.1";
    let right = format!("Host: {host}");

    let answer = send(&editors, &[get, &right]);
    assert_status(&answer, 200);
    let kind = "\r\nContent-Type: text/html; charset=utf-8\r\n";
    assert!(answer.contains(kind), "{answer}");

    assert_status(&send(&editors, &[get]), 403);
    for wrong in [
        "Host: 127.0.0.1".to_owned(),
        "Host:".to_owned(),
        format!("Host: localhost:{port}"),
        format!("Host: rebound.example:{port}"),
        format!("Host: {host}.rebound.example"),
    ] {
        assert_status(&send(&editors, &[get, &wrong]), 403);
        assert_status(&send(&editors, &[get, &right, &wrong]), 403);
        assert_status(&send(&editors, &[get, &wrong, &right]), 403);
    }
}

#[test]
fn a_post_from_another_origin_is_refused() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let post = |origins: &[&str]| {
        let mut lines = vec!["POST / HTTP/1.1".to_owned(), format!("Host: {host}")];
        lines.push("Content-Length: 0".to_owned());
        lines.extend(origins.iter().map(|origin| format!("Origin: {origin}")));
        let lines: Vec<_> = lines.iter().map(String::as_str).collect();
        send(&editors, &lines)
    };
    let right = format!("http://{host}");

    // Past the check. No page takes a post yet.
    let answer = post(&[&right]);
    assert_status(&answer, 405);
    assert!(answer.contains("\r\nAllow: GET\r\n"), "{answer}");

    assert_status(&post(&[]), 403);
    for wrong in [
        "null",
        "http://elsewhere.example",
        "http://127.0.0.1",
        &format!("https://{host}"),
        &format!("{right}.elsewhere.example"),
    ] {
        assert_status(&post(&[wrong]), 403);
        assert_status(&post(&[&right, wrong]), 403);
        assert_status(&post(&[wrong, &right]), 403);
    }

    // The right origin does not make up for a wrong host.
    let origin = format!("Origin: {right}");
    let lines = ["POST / HTTP/1.1", "Host: rebound.example", &origin];
    assert_status(&send(&editors, &lines), 403);
    // Every method that is not a GET needs it.
    let lines = ["DELETE / HTTP/1.1", &format!("Host: {host}")];
    assert_status(&send(&editors, &lines), 403);
}

#[test]
fn a_body_has_a_known_length_and_at_most_one_mebibyte() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let (to, origin) = (format!("Host: {host}"), format!("Origin: http://{host}"));
    let post = |length| send(&editors, &["POST / HTTP/1.1", &to, &origin, length]);
    assert_status(&post("Content-Length: 1048576"), 405);
    assert_status(&post("Content-Length: 1048577"), 413);
    assert_status(&post("Transfer-Encoding: chunked"), 413);
    let get = |length| send(&editors, &["GET / HTTP/1.1", &to, length]);
    assert_status(&get("Content-Length: 1048577"), 413);
}

#[test]
fn a_client_that_sends_half_a_request_does_not_stop_the_others() {
    let editors = Editors::start(&demo());
    let mut stalled = TcpStream::connect(host(&editors)).unwrap();
    let head = format!(
        "POST / HTTP/1.1\r\nHost: {}\r\nContent-Length: 5000\r\n\r\n",
        host(&editors)
    );
    stalled.write_all(head.as_bytes()).unwrap();
    // It has its answer, so the server has begun to wait for the rest of its body.
    stalled.read_exact(&mut [0; 12]).unwrap();
    page(&editors, "/");

    // More than any program can hold.
    let length = format!("Content-Length: {}", u64::MAX);
    let to = format!("Host: {}", host(&editors));
    send(&editors, &["GET / HTTP/1.1", &to, &length]);
    page(&editors, "/");
}

#[test]
fn only_this_machine_can_connect() {
    let editors = Editors::start(&demo());
    let port = host(&editors).strip_prefix("127.0.0.1:").unwrap();
    // Linux gives this machine all of 127.0.0.0/8, so a server that listens on every
    // address answers here too.
    assert!(TcpStream::connect(format!("127.0.0.2:{port}")).is_err());
}

// -- the command line ---------------------------------------------------------

#[test]
fn the_port_is_the_one_of_the_command_line() {
    let setting = demo();
    let first = Editors::start(&setting);
    let port = host(&first).strip_prefix("127.0.0.1:").unwrap();
    // No port is sure to be free, but this one is sure not to be.
    let setting = setting.as_ref();
    let arguments = ["--setting".as_ref(), setting, "--port".as_ref()];
    let second = Editors::launch(&[&arguments[..], &[port.as_ref()]].concat());
    assert_eq!(second.err(), Some(Some(1)));
    // 0 takes a free one.
    let third = Editors::launch(&[&arguments[..], &["0".as_ref()]].concat());
    page(&third.expect("the editors start"), "/");
}

#[test]
fn a_wrong_command_line_is_refused() {
    let demo = demo();
    let demo = demo.to_str().unwrap();
    for arguments in [
        &[][..],
        &["--setting"],
        &["--port", "0"],
        &[demo],
        &["--setting", demo, "--port"],
        &["--setting", demo, "--port", "65536"],
        &["--setting", demo, "--host", "0.0.0.0"],
    ] {
        let arguments: Vec<_> = arguments.iter().map(|text| text.as_ref()).collect();
        let started = Editors::launch(&arguments);
        assert_eq!(started.err(), Some(Some(2)), "{arguments:?}");
    }
}

// -- pages --------------------------------------------------------------------

#[test]
fn the_first_page_has_the_packs_in_load_order() {
    let editors = Editors::start(&fixture("three-packs"));
    let expected = [
        "Setting three-packs",
        "The packs in load order: a later one changes the records of those before it.",
        "Pack",
        "Version",
        "Needs",
        "first",
        "0.1.0",
        "second",
        "1.2.3",
        "third",
        "0.3.0",
        "second 1.2.0 or later, first 0.1.0 or later",
    ];
    assert_eq!(text(&page(&editors, "/")), expected);
}

#[test]
fn the_page_of_a_pack_has_its_records_by_type() {
    let editors = Editors::start(&fixture("three-packs"));
    let expected = [
        "Pack third",
        "Version 0.3.0",
        "realm",
        "auth:/place",
        "item_kind",
        "terrain",
        "generator_params",
        "terrain",
    ];
    assert_eq!(text(&page(&editors, "/pack?id=third")), expected);
}

#[test]
fn the_page_of_a_record_has_the_merged_fields_and_where_each_comes_from() {
    let editors = Editors::start(&fixture("three-packs"));
    let head = ["Field", "Value", "Set by", "Overrode"];
    let shown = |path: &str, title: &str, cells: &[&str]| {
        let expected = [&[title], &head[..], cells].concat();
        assert_eq!(text(&page(&editors, path)), expected);
    };
    shown(
        "/record?type=realm&id=auth:/place",
        "realm auth:/place",
        &["name", "&quot;Three&quot;", "third", "first", ",", "second"],
    );
    let terrain = [
        ["params.amplitude", "200.0", "third"],
        ["params.octaves", "4", "first"],
    ];
    let path = "/record?type=generator_params&id=terrain";
    shown(path, "generator_params terrain", &terrain.concat());
    // A record in which no pack sets a field.
    let path = "/record?type=generator_params&id=resident";
    shown(path, "generator_params resident", &[]);
}

#[test]
fn every_record_can_be_reached_by_links() {
    let editors = Editors::start(&demo());
    let mut waiting = vec!["/".to_owned()];
    let mut found = BTreeSet::new();
    let mut records = BTreeSet::new();
    while let Some(path) = waiting.pop() {
        if !found.insert(path.clone()) {
            continue;
        }
        let html = page(&editors, &path);
        let links = html.split("href=\"").skip(1);
        waiting.extend(links.map(|link| link.split('"').next().unwrap().replace("&amp;", "&")));
        if let Some(query) = path.strip_prefix("/record?") {
            let mut query: BTreeMap<_, _> = form_urlencoded::parse(query.as_bytes()).collect();
            let mut part = |name| query.remove(name).unwrap().into_owned();
            records.insert((part("type"), part("id")));
        }
    }

    let setting = Setting::load(&demo()).unwrap();
    let expected: BTreeSet<_> = RecordType::ALL
        .into_iter()
        .flat_map(|t| setting.records(t).map(move |(id, _)| (t, id)))
        .map(|(t, id)| (t.name().to_owned(), id.to_owned()))
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(records, expected);
}

#[test]
fn what_is_not_there_is_not_found() {
    let editors = Editors::start(&demo());
    for path in [
        "/no-such-page",
        "/pack",
        "/pack?id=no-such-pack",
        "/record",
        "/record?type=item_kind&id=no-such-kind",
        "/record?type=no-such-type&id=hand-lamp",
        "/record?type=realm&id=hand-lamp",
    ] {
        assert_eq!(get(&editors, path).0, 404, "{path}");
    }
}

#[test]
fn the_text_of_a_pack_is_escaped() {
    let editors = Editors::start(&fixture("markup"));
    let html = page(&editors, "/record?type=realm&id=auth:/place");
    let shown = "&lt;script&gt;&quot;one&quot; &amp; &#39;two&#39;&lt;/script&gt;";
    assert!(html.contains(shown), "{html}");
    assert!(!html.contains("<script>"), "{html}");
}

#[test]
fn a_setting_that_does_not_load_shows_every_mistake() {
    let editors = Editors::start(&fixture("mistakes"));
    let place = "pack `pack`: file `records/world.toml`: \
                 record `realm &quot;auth:/place&quot;`: field";
    let expected = [
        "The setting does not load",
        &format!("{place} `&lt;script&gt;`: a realm has no such field"),
        &format!("{place} `name`: must be a string, not 1"),
    ];
    for path in ["/", "/pack?id=pack", "/record?type=realm&id=auth:/place"] {
        assert_eq!(text(&page(&editors, path)), expected, "{path}");
    }
}

#[test]
fn a_page_shows_the_files_as_they_are_now() {
    let setting = Path::new(env!("CARGO_TARGET_TMPDIR")).join("changing-setting.toml");
    fs::write(&setting, "id = 'before'\npacks = []\n").unwrap();
    let editors = Editors::start(&setting);
    assert_eq!(text(&page(&editors, "/"))[0], "Setting before");
    fs::write(&setting, "id = 'after'\npacks = []\n").unwrap();
    assert_eq!(text(&page(&editors, "/"))[0], "Setting after");
}
