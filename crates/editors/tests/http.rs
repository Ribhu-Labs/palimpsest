//! The editors' server over HTTP: what it refuses, and what its pages show. The rules
//! are in `docs/adr/0014-editors-front-end-and-browser-test.md`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Read, Write},
    net::{Shutdown, TcpStream},
    path::{Path, PathBuf},
    process::{self, Command},
    time::Duration,
};

use palimpsest_core::{record::RecordType, setting::Setting};

#[path = "support/editors.rs"]
mod editors;

use editors::{Editors, PROGRAM};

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

/// The title of the page that the server gives, also with status 200, when it cannot load
/// the setting.
const NOT_LOADED: &str = "The setting does not load";

/// A page that shows something of the setting.
#[track_caller]
fn page(editors: &Editors, path: &str) -> String {
    let (status, html) = get(editors, path);
    assert_eq!(status, 200, "{path}: {html}");
    assert_ne!(text(&html)[0], NOT_LOADED, "{path}: {html}");
    html
}

/// Each piece of text in the main part of a page.
fn text(html: &str) -> Vec<&str> {
    let (_, main) = html.split_once("<main>").unwrap();
    let pieces = main.split('<').filter_map(|part| part.split_once('>'));
    let pieces = pieces.map(|(_, text)| text.trim());
    pieces.filter(|text| !text.is_empty()).collect()
}

fn connect(editors: &Editors) -> TcpStream {
    let stream = TcpStream::connect(host(editors)).unwrap();
    let wait = Some(Duration::from_secs(30));
    stream.set_read_timeout(wait).unwrap();
    stream
}

/// Sends exactly these bytes, and gives the whole answer.
fn send_bytes(editors: &Editors, bytes: &[u8]) -> String {
    let mut stream = connect(editors);
    stream.write_all(bytes).unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// Sends a request with exactly these lines, and gives the whole answer. No body
/// follows, whatever the lines say.
fn send(editors: &Editors, lines: &[&str]) -> String {
    let request = format!("{}\r\nConnection: close\r\n\r\n", lines.join("\r\n"));
    send_bytes(editors, request.as_bytes())
}

/// The answer has this status, says where it ends, and says that the connection does too.
#[track_caller]
fn assert_status(answer: &str, status: u16) {
    let expected = format!("HTTP/1.1 {status} ");
    assert!(answer.starts_with(&expected), "not {status}: {answer}");
    let (head, html) = answer.split_once("\r\n\r\n").unwrap();
    let headers: Vec<_> = head.split("\r\n").collect();
    let length = format!("Content-Length: {}", html.len());
    assert!(headers.contains(&&length[..]), "no {length}: {head}");
    assert!(headers.contains(&"Connection: close"), "{head}");
}

// -- what is refused ----------------------------------------------------------

#[test]
fn only_the_printed_host_is_served() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let port = host.strip_prefix("127.0.0.1:").unwrap();
    let get = "GET / HTTP/1.1";
    let right = format!("Host: {host}");

    // The name of a header can have any case.
    let shouted = format!("HOST: {host}");
    assert_status(&send(&editors, &[get, &shouted]), 200);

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
    assert_status(&get("Transfer-Encoding: chunked"), 413);
}

/// A web page can make a browser declare more than any memory holds: it makes one blob
/// out of many references to a small one. So no memory may be taken by that length.
#[test]
fn a_declared_length_does_not_end_the_editors() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let (to, origin) = (format!("Host: {host}"), format!("Origin: http://{host}"));
    let foreign = "Origin: http://elsewhere.example";
    // 256 GiB, which a browser has sent, 1 TiB, more than a process can address, the most
    // that a number has room for, and one more than that.
    for length in [
        "274877906944",
        "1099511627776",
        "1000000000000000",
        "18446744073709551615",
        "18446744073709551616",
    ] {
        let length = format!("Content-Length: {length}");
        let post = |origin| send(&editors, &["POST / HTTP/1.1", &to, origin, &length]);
        assert_status(&post(&origin), 413);
        assert_status(&post(foreign), 403);
        assert_status(&send(&editors, &["GET / HTTP/1.1", &to, &length]), 413);
        page(&editors, "/");
    }
}

#[test]
fn a_body_that_is_too_long_still_gets_its_answer() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let length = 32 << 20;
    let mut request = format!(
        "POST / HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nContent-Length: {length}\r\n\r\n"
    )
    .into_bytes();
    request.resize(request.len() + length, b'x');
    assert_status(&send_bytes(&editors, &request), 413);
}

#[test]
fn a_body_without_an_end_is_cut_off() {
    let editors = Editors::start(&demo());
    let mut stream = connect(&editors);
    let host = host(&editors);
    let head = format!("POST / HTTP/1.1\r\nHost: {host}\r\nContent-Length: 1099511627776\r\n\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    let part = vec![b'x'; 1 << 20];
    let sent = (0..1024).take_while(|_| stream.write_all(&part).is_ok());
    let sent = sent.count();
    assert!(sent < 1024, "the editors took {sent} MiB");
}

#[test]
fn a_length_that_is_no_number_is_refused() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let (to, origin) = (format!("Host: {host}"), format!("Origin: http://{host}"));
    let zero = "Content-Length: 0";
    for wrong in ["abc", "", "-1", "+1", "1.0", "0x10", "1, 1", "1 1"] {
        let wrong = format!("Content-Length: {wrong}");
        for lines in [&[&wrong[..]][..], &[zero, &wrong], &[&wrong, zero]] {
            let get = [&["GET / HTTP/1.1", &to[..]], lines].concat();
            assert_status(&send(&editors, &get), 400);
            let post = [&["POST / HTTP/1.1", &to[..], &origin], lines].concat();
            assert_status(&send(&editors, &post), 400);
        }
    }
    // Two lengths are one too many, also when they agree.
    let twice = ["GET / HTTP/1.1", &to, zero, zero];
    assert_status(&send(&editors, &twice), 400);
    assert_status(&send(&editors, &["GET / HTTP/1.1", &to, zero]), 200);
}

#[test]
fn what_is_not_a_request_is_refused() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let to = format!("Host: {host}");
    let get = "GET / HTTP/1.1";
    for lines in [
        &["GET /", &to][..],
        &["GET  / HTTP/1.1", &to],
        &["GET / HTTP/1.1 ", &to],
        &["GET / HTTP/2.0", &to],
        &["GET / http/1.1", &to],
        &["", &to],
        // No method, and no target.
        &[" / HTTP/1.1", &to],
        &["GET  HTTP/1.1", &to],
        // Only visible ASCII can be in them.
        &["GET\t / HTTP/1.1", &to],
        &["G\u{c9}T / HTTP/1.1", &to],
        &["GET /\0 HTTP/1.1", &to],
        &["GET /\u{7f} HTTP/1.1", &to],
        &["GET /pack?id=\u{e9} HTTP/1.1", &to],
        &[get, &to, "no colon"],
        &[get, &to, ": no name"],
        &[get, &to, "N\u{e4}me: a"],
        &[get, &to, "Na\u{7f}me: a"],
        &[get, &to, "Origin : null"],
        // The way to fold a line that is no longer allowed.
        &[get, &to, " Origin: null"],
        &[get, &to, "Name: a\nb"],
        &[get, &to, "Name: a\rb"],
        &[get, &to, "Name: a\0b"],
        &[get, &to, "Name: a\u{7f}b"],
    ] {
        let answer = send(&editors, lines);
        assert_status(&answer, 400);
    }
    let bytes = [
        b"GET / HTTP/1.1\r\nHost: ",
        host.as_bytes(),
        b"\r\nName: \xff\r\n\r\n",
    ];
    assert_status(&send_bytes(&editors, &bytes.concat()), 400);
    assert_status(&send(&editors, &["GET / HTTP/1.0", &to]), 200);
    assert_status(&send(&editors, &[get, &to, "Name: a\tb \u{e9}"]), 200);
    // The first and the last byte that a target can have.
    assert_status(&send(&editors, &["GET /?!~ HTTP/1.1", &to]), 200);
    // The end is missing.
    let cut = format!("{get}\r\n{to}\r\n");
    assert_status(&send_bytes(&editors, cut.as_bytes()), 400);
}

#[test]
fn a_head_has_at_most_64_kibibytes() {
    let editors = Editors::start(&demo());
    let head = |length| {
        let start = format!("GET / HTTP/1.1\r\nHost: {}\r\nCookie: ", host(&editors));
        let filler = "x".repeat(length - start.len() - 4);
        format!("{start}{filler}\r\n\r\n")
    };
    assert_status(&send_bytes(&editors, head(65_536).as_bytes()), 200);
    assert_status(&send_bytes(&editors, head(65_537).as_bytes()), 431);
}

/// Another web page chooses the body of its request, so that must never be read as a
/// request of its own.
#[test]
fn a_body_is_not_a_request() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let inner = format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n");
    let length = inner.len();
    let chunk = format!("{length:x}\r\n{inner}\r\n0\r\n\r\n");
    for (header, body, status) in [
        (format!("Content-Length: {length}"), &inner, 405),
        // Whoever believes this length finds the start of the next request in the body.
        ("Content-Length: 0".to_owned(), &inner, 405),
        ("Transfer-Encoding: chunked".to_owned(), &chunk, 413),
        ("Transfer-Encoding: chunked".to_owned(), &inner, 413),
    ] {
        let outer = format!("POST / HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n{header}");
        let answer = send_bytes(&editors, format!("{outer}\r\n\r\n{body}").as_bytes());
        assert_eq!(answer.matches("HTTP/1.1 ").count(), 1, "{answer}");
        assert_status(&answer, status);
    }
}

#[test]
fn a_client_that_sends_half_a_request_does_not_stop_the_others() {
    let editors = Editors::start(&demo());
    let mut silent = connect(&editors);
    let mut half = connect(&editors);
    half.write_all(b"GET / HT").unwrap();
    let mut stalled = connect(&editors);
    let head = format!(
        "POST / HTTP/1.1\r\nHost: {}\r\nContent-Length: 5000\r\n\r\n",
        host(&editors)
    );
    stalled.write_all(head.as_bytes()).unwrap();
    // The answer has an end, though the server still waits for the rest of the body.
    let mut answer = String::new();
    stalled.read_to_string(&mut answer).unwrap();
    assert_status(&answer, 403);
    page(&editors, "/");
    // None of that waited until the server let go of the silent client.
    silent.set_nonblocking(true).unwrap();
    let still_open = silent.read(&mut [0]).unwrap_err();
    assert_eq!(still_open.kind(), ErrorKind::WouldBlock);
    drop((half, stalled));
}

/// Waits until the server closes a connection that has not sent a whole request. After an
/// answer the end comes before the close. Without one it is the close, and the server has
/// that file free again.
#[track_caller]
fn wait_for_close(mut stalled: TcpStream) {
    let mut answer = String::new();
    let ended = stalled.read_to_string(&mut answer);
    ended.expect("the server ends the connection");
    assert_eq!(answer, "");
}

/// The server waits 10 s, and this test at most 30 s for each connection.
#[test]
fn a_client_that_stalls_is_let_go() {
    let editors = Editors::start(&demo());
    let silent = connect(&editors);
    let mut half = connect(&editors);
    half.write_all(b"GET / HTTP/1.1\r\nHo").unwrap();
    page(&editors, "/");
    for stalled in [silent, half] {
        wait_for_close(stalled);
    }
    page(&editors, "/");
}

#[test]
fn too_many_connections_do_not_end_the_editors() {
    // With so few files allowed, a program cannot accept them all at once.
    let script = r#"ulimit -n 24; exec "$0" --setting "$1""#;
    let mut limited = Command::new("sh");
    limited.args(["-c", script, PROGRAM]).arg(demo());
    let editors = Editors::run(&mut limited).expect("the editors start");
    let many: Vec<_> = (0..60).map(|_| connect(&editors)).collect();
    // Closed from here, they could still take the files that the page needs.
    for silent in many {
        wait_for_close(silent);
    }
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
        NOT_LOADED,
        &format!("{place} `&lt;script&gt;`: a realm has no such field"),
        &format!("{place} `name`: must be a string, not 1"),
    ];
    for path in ["/", "/pack?id=pack", "/record?type=realm&id=auth:/place"] {
        let (status, html) = get(&editors, path);
        assert_eq!(status, 200, "{path}");
        assert_eq!(text(&html), expected, "{path}");
    }
}

#[test]
fn a_page_shows_the_files_as_they_are_now() {
    // Runs of this test can overlap, so each has a file of its own.
    let name = format!("changing-setting-{}.toml", process::id());
    let setting = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&setting, "id = 'before'\npacks = []\n").unwrap();
    let editors = Editors::start(&setting);
    assert_eq!(text(&page(&editors, "/"))[0], "Setting before");
    fs::write(&setting, "id = 'after'\npacks = []\n").unwrap();
    assert_eq!(text(&page(&editors, "/"))[0], "Setting after");
    fs::remove_file(&setting).unwrap();
}
