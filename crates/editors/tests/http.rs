//! The editors' server over HTTP: what it refuses, and what its pages show. The rules
//! are in `docs/adr/0014-editors-front-end-and-browser-test.md`.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    io::{ErrorKind, Read, Write},
    net::{Shutdown, TcpStream},
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::{Path, PathBuf},
    process::{self, Command},
    time::Duration,
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command as GameCommand, Core, MOST_WAIT},
    determinism::SplitMix64,
    environment::Environment,
    fact::{Cause, Fact},
    generators::{
        Body, Cell, Content, GalaxyParams, GeneratorSet, LineParams, Params, PortParams,
        RegionParams, ResidentParams, SiteKind, SiteParams, SpeciesParams, SystemParams,
        TerrainParams,
    },
    lookup::EntityKind,
    narrator::FakeProvider,
    path_id::{Layer, PathId},
    record::RecordType,
    region::Region,
    save::MOST_BYTES,
    setting::Setting,
};
use serde_json::Value;

#[path = "support/directory.rs"]
mod directory;
#[path = "support/editors.rs"]
mod editors;
#[path = "support/pages.rs"]
mod pages;
#[path = "support/saves.rs"]
mod saves;

use directory::Directory;
use editors::{Editors, PROGRAM};
use pages::{NOT_LOADED, cells, get, page, plain, rows_below, section, text};
use saves::{DEPOT, HOUR, Saves, a_game, consult, fixture, new_game_of, text_of, wait};

fn demo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/demo/setting.toml")
}

/// The setting of the tests that name exact facts: a small one with one market.
fn one_market() -> PathBuf {
    fixture("one-market")
}

/// The `Host` that the server wants.
fn host(editors: &Editors) -> &str {
    let host = editors.url.strip_prefix("http://").unwrap();
    host.strip_suffix('/').unwrap()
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

    // Past the check. The first page takes no post.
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
        &format!(
            "{place} `name`: must be a string of at most 64 characters, with no control character, \
             and none of U+061C, U+200B, U+200E, U+200F, U+2028 to U+202E, U+2060 to U+206F, \
             U+FEFF and U+E0000 to U+E007F, not 1"
        ),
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

// -- changing a field ---------------------------------------------------------

/// The authored site, whose name `demo-addon` changes.
const SITE: &str = "type=site&id=auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";

/// The editors on a copy of the demo packs, and the record file of `demo-addon`.
struct Demo {
    // First, so that the editors end before their files go.
    editors: Editors,
    setting: PathBuf,
    records: PathBuf,
    file: PathBuf,
    /// The text of the file at the start.
    before: String,
    copy: Directory,
}

impl Demo {
    fn start(test: &str) -> Self {
        let (copy, setting) = Directory::with_demo(test);
        let records = copy.0.join("packs/demo-addon/records");
        let file = records.join("changes.toml");
        Self {
            editors: Editors::start(&setting),
            before: fs::read_to_string(&file).unwrap(),
            setting,
            records,
            file,
            copy,
        }
    }

    /// Posts the form of the site in `demo-addon`.
    fn save(&self, fields: &[(&str, &str)]) -> String {
        post(&self.editors, &edit_site(), &form(fields))
    }

    fn now(&self) -> String {
        fs::read_to_string(&self.file).unwrap()
    }

    /// The names in `records/`.
    fn entries(&self) -> BTreeSet<String> {
        let entries = fs::read_dir(&self.records).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.collect()
    }

    /// The file is as it was at the start, and there is no other beside it.
    #[track_caller]
    fn assert_untouched(&self) {
        assert_eq!(self.now(), self.before);
        assert_eq!(self.entries(), BTreeSet::from(["changes.toml".to_owned()]));
    }
}

fn edit_site() -> String {
    format!("/edit?pack=demo-addon&{SITE}")
}

/// The body that a browser makes of a form.
fn form(fields: &[(&str, &str)]) -> String {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.extend_pairs(fields).finish()
}

/// The head of a post from a page of the editors, with a body of this length.
fn post_head(editors: &Editors, path: &str, length: usize) -> String {
    let host = host(editors);
    let lines = [
        &format!("POST {path} HTTP/1.1"),
        &format!("Host: {host}"),
        &format!("Origin: http://{host}"),
        "Content-Type: application/x-www-form-urlencoded",
        &format!("Content-Length: {length}"),
    ];
    format!("{}\r\n\r\n", lines.join("\r\n"))
}

/// Posts a form as a page of the editors does, in one write.
fn post(editors: &Editors, path: &str, form: &str) -> String {
    let head = post_head(editors, path, form.len());
    send_bytes(editors, format!("{head}{form}").as_bytes())
}

/// The save worked: the answer leads to the merged record.
#[track_caller]
fn assert_saved(answer: &str) {
    assert_status(answer, 303);
    let location = "\r\nLocation: /record?type=";
    assert!(answer.contains(location), "{answer}");
}

/// The save was refused, with one reason above the form. Gives that reason.
#[track_caller]
fn refusal(answer: &str, status: u16) -> &str {
    assert_status(answer, status);
    let shown = text(answer);
    assert_eq!(shown[1], "Not saved", "{answer}");
    assert!(shown[3].starts_with("Each value is TOML"), "{answer}");
    shown[2]
}

const YARD: (&str, &str) = ("name", "\"Gantry Nine Yard\"");

/// The text of `demo-addon`'s file after [`YARD`] is saved.
fn with_yard(before: &str) -> String {
    let after = before.replace("Gantry Nine Depot", "Gantry Nine Yard");
    assert_ne!(after, before);
    after
}

#[test]
fn a_saved_field_changes_its_line_and_nothing_else() {
    let demo = Demo::start("saved-field");
    let answer = demo.save(&[YARD, ("kind", ""), ("position", "")]);
    assert_saved(&answer);
    // So the comments are still there.
    assert_eq!(demo.now(), with_yard(&demo.before));

    let (_, next) = answer.split_once("\r\nLocation: ").unwrap();
    let shown = page(&demo.editors, next.split_once("\r\n").unwrap().0);
    let row = ["name", "&quot;Gantry Nine Yard&quot;", "demo-addon", "demo"];
    assert!(text(&shown).windows(4).any(|cells| cells == row), "{shown}");
}

#[test]
fn a_form_longer_than_one_read_is_saved() {
    let demo = Demo::start("long-form");
    // The value is short: a backslash at the end of a line takes out the space after it.
    let name = format!("\"\"\"Gantry \\\n{}Yard\"\"\"", " ".repeat(350_000));
    assert_saved(&demo.save(&[("name", &name)]));
    let expected = demo.before.replace("\"Gantry Nine Depot\"", &name);
    assert_eq!(demo.now(), expected);
}

#[test]
fn a_form_ends_where_its_length_says() {
    let demo = Demo::start("form-end");
    let form = form(&[YARD]);
    let head = post_head(&demo.editors, &edit_site(), form.len());
    let sent = format!("{head}{form}&name=%22more%22");
    let answer = send_bytes(&demo.editors, sent.as_bytes());
    assert_saved(&answer);
    assert_eq!(answer.matches("HTTP/1.1 ").count(), 1, "{answer}");
    assert_eq!(demo.now(), with_yard(&demo.before));
}

#[test]
fn a_form_that_the_client_cuts_short_is_refused() {
    let demo = Demo::start("cut-form");
    let form = form(&[YARD]);
    let head = post_head(&demo.editors, &edit_site(), form.len() + 1);
    let answer = send_bytes(&demo.editors, format!("{head}{form}").as_bytes());
    assert_status(&answer, 400);
    demo.assert_untouched();
}

#[test]
fn a_form_without_a_length_is_refused() {
    let demo = Demo::start("no-length");
    let form = form(&[YARD]);
    let head = post_head(&demo.editors, &edit_site(), form.len());
    let head = head.replace(&format!("\r\nContent-Length: {}", form.len()), "");
    let answer = send_bytes(&demo.editors, format!("{head}{form}").as_bytes());
    assert_status(&answer, 411);
    demo.assert_untouched();
}

/// The server waits 10 s for more, and this test at most 30 s.
#[test]
fn a_form_that_stops_halfway_is_let_go() {
    let demo = Demo::start("stalled-form");
    let form = form(&[YARD]);
    let head = post_head(&demo.editors, &edit_site(), form.len() + 1);
    let mut stalled = connect(&demo.editors);
    let sent = format!("{head}{form}");
    stalled.write_all(sent.as_bytes()).unwrap();
    let mut answer = String::new();
    let ended = stalled.read_to_string(&mut answer);
    ended.expect("the server ends the connection");
    assert_status(&answer, 400);
    demo.assert_untouched();
}

#[test]
fn a_form_with_a_wrong_length_is_refused() {
    let demo = Demo::start("wrong-length");
    let form = form(&[YARD]);
    let head = post_head(&demo.editors, &edit_site(), form.len());
    let right = format!("Content-Length: {}\r\n", form.len());
    for (wrong, status) in [
        ("Content-Length: 1048577\r\n".to_owned(), 413),
        ("Content-Length: 18446744073709551616\r\n".to_owned(), 413),
        ("Transfer-Encoding: chunked\r\n".to_owned(), 413),
        (format!("{right}Transfer-Encoding: chunked\r\n"), 413),
        (format!("Content-Length: +{}\r\n", form.len()), 400),
        (format!("{right}{right}"), 400),
    ] {
        let head = head.replace(&right, &wrong);
        let answer = send_bytes(&demo.editors, format!("{head}{form}").as_bytes());
        assert_status(&answer, status);
        demo.assert_untouched();
    }
    // With the right one it is saved.
    assert_saved(&demo.save(&[YARD]));
}

#[test]
fn only_a_page_of_the_editors_can_save() {
    let demo = Demo::start("other-pages");
    let form = form(&[YARD]);
    let head = post_head(&demo.editors, &edit_site(), form.len());
    let host = host(&demo.editors);
    let to = format!("Host: {host}\r\n");
    let from = format!("Origin: http://{host}\r\n");
    let elsewhere = "Origin: http://elsewhere.example\r\n";
    for (right, wrong, status) in [
        (&to[..], "Host: rebound.example\r\n", 403),
        (&from, "", 403),
        (&from, "Origin: null\r\n", 403),
        (&from, elsewhere, 403),
        (&from, &format!("{from}{elsewhere}"), 403),
        ("POST ", "PUT ", 405),
        ("POST ", "DELETE ", 405),
    ] {
        let head = head.replace(right, wrong);
        let answer = send_bytes(&demo.editors, format!("{head}{form}").as_bytes());
        assert_status(&answer, status);
        demo.assert_untouched();

        // The answer does not wait for a body, so none is read before the refusal. This
        // one never comes, and after 10 s of waiting for it the answer would be 400.
        let length = format!("Content-Length: {}", form.len());
        let head = head.replace(&length, "Content-Length: 1000");
        let mut waiting = connect(&demo.editors);
        waiting.write_all(head.as_bytes()).unwrap();
        let mut answer = String::new();
        waiting.read_to_string(&mut answer).unwrap();
        assert_status(&answer, status);
    }
    // What is refused above works from such a page.
    let answer = send_bytes(&demo.editors, format!("{head}{form}").as_bytes());
    assert_saved(&answer);
}

#[test]
fn a_page_says_which_methods_it_takes() {
    let editors = Editors::start(&demo());
    let host = host(&editors);
    let (to, origin) = (format!("Host: {host}"), format!("Origin: http://{host}"));
    for (path, methods) in [
        (&edit_site()[..], "GET, POST"),
        ("/", "GET"),
        ("/editor", "GET"),
    ] {
        let line = format!("DELETE {path} HTTP/1.1");
        let answer = send(&editors, &[&line, &to, &origin]);
        assert_status(&answer, 405);
        let allow = format!("\r\nAllow: {methods}\r\n");
        assert!(answer.contains(&allow), "{answer}");
    }
}

#[test]
fn a_get_writes_nothing() {
    let demo = Demo::start("get");
    let shown = page(&demo.editors, &format!("{}&{}", edit_site(), form(&[YARD])));
    assert!(shown.contains("Gantry Nine Depot"), "{shown}");
    demo.assert_untouched();
}

/// In a frame of another site, a click of the user would post the editors' own form.
#[test]
fn no_page_can_be_shown_in_a_frame() {
    let editors = Editors::start(&demo());
    let to = format!("Host: {}", host(&editors));
    let policy = "\r\nContent-Security-Policy: frame-ancestors 'none'\r\n";
    for (lines, status) in [
        (&["GET / HTTP/1.1", &to][..], 200),
        (&["GET / HTTP/1.1"], 403),
        (&["GET /no-such-page HTTP/1.1", &to], 404),
    ] {
        let answer = send(&editors, lines);
        assert_status(&answer, status);
        assert!(answer.contains(policy), "{answer}");
    }
}

#[test]
fn a_form_has_the_fields_of_the_record_as_the_pack_has_them() {
    let editors = Editors::start(&demo());
    let intro = "Each value is TOML, as in the pack's file. A field that is left empty is not \
                 set by this pack.";
    let shown = |query: &str, title: &str, fields: &[(&str, &str)]| {
        let html = page(&editors, &format!("/edit?{query}"));
        let cells = fields.iter().flat_map(|(name, value)| [*name, *value]);
        let mut expected = vec![title, intro];
        expected.extend(cells.filter(|cell| !cell.is_empty()));
        expected.push("Save");
        assert_eq!(text(&html), expected);
        // Under these names a browser posts them.
        for (name, value) in fields {
            let field = format!(" name=\"{name}\"");
            let (_, field) = html.split_once(&field).expect("the form has the field");
            // HTML drops the first line end.
            let value = format!(">\n{value}</textarea>");
            assert!(field.split_once('>').unwrap().1.starts_with(&value[1..]));
        }
    };
    let site = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
    shown(
        &format!("pack=demo-addon&{SITE}"),
        &format!("Edit site {site} in demo-addon"),
        &[
            ("name", "&quot;Gantry Nine Depot&quot;"),
            ("kind", ""),
            ("position", ""),
            ("leads_to", ""),
        ],
    );
    // As the author wrote them: the merged record shows 1600.0.
    shown(
        "pack=demo&type=generator_params&id=terrain",
        "Edit generator_params terrain in demo",
        &[
            ("params.amplitude", "1_600.0"),
            ("params.wavelength", "180_000.0"),
            ("params.octaves", "12"),
        ],
    );
}

#[test]
fn a_record_links_to_its_form_in_each_pack_that_has_it() {
    let editors = Editors::start(&fixture("three-packs"));
    let packs = |path: &str| {
        let html = page(&editors, path);
        let links = html.split("href=\"/edit?").skip(1);
        let packs = links.map(|link| {
            let query = link.split('"').next().unwrap().replace("&amp;", "&");
            page(&editors, &format!("/edit?{query}"));
            let mut query = form_urlencoded::parse(query.as_bytes());
            let pack = query.find(|(name, _)| name == "pack").unwrap().1;
            pack.into_owned()
        });
        packs.collect::<Vec<_>>()
    };
    let place = packs("/record?type=realm&id=auth:/place");
    assert_eq!(place, ["first", "second", "third"]);
    let terrain = packs("/record?type=generator_params&id=terrain");
    assert_eq!(terrain, ["first", "third"]);
}

#[test]
fn what_the_core_refuses_is_shown_next_to_the_form() {
    let demo = Demo::start("invalid-value");
    // Nothing is wrong with the name. It is not written either, and the form keeps it.
    let answer = demo.save(&[
        ("name", "\"</textarea>Nine\""),
        ("kind", "\"moon\""),
        ("position", ""),
    ]);
    let problem = "pack `demo-addon`: file `records/changes.toml`: record `site \
                   &quot;auth:/corrowan/dassery/tannerow/r2-1100-960/site-0&quot;`: field \
                   `kind`: must be one of settlement, ruin, cave, wild, anomaly, not &quot;moon&quot;";
    assert_eq!(refusal(&answer, 422), problem);
    let fields = [
        "name",
        "&quot;&lt;/textarea&gt;Nine&quot;",
        "kind",
        "&quot;moon&quot;",
        "position",
        "leads_to",
        "Save",
    ];
    assert_eq!(text(&answer)[4..], fields, "{answer}");
    demo.assert_untouched();
}

/// Only the merged setting shows this mistake: no other pack has the field.
#[test]
fn a_field_that_the_setting_needs_cannot_be_taken_out() {
    let (copy, setting) = Directory::with_demo("needed-field");
    let editors = Editors::start(&setting);
    let file = copy.0.join("packs/demo/records/items.toml");
    let before = fs::read_to_string(&file).unwrap();
    let path = "/edit?pack=demo&type=item_kind&id=hand-lamp";
    let answer = post(&editors, path, &form(&[("name", "")]));
    let problem = "field `name`: is missing, and no pack sets it";
    assert!(refusal(&answer, 422).ends_with(problem), "{answer}");
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
}

/// A value cannot bring more into the file than itself.
#[test]
fn what_is_not_one_toml_value_is_refused() {
    let demo = Demo::start("not-a-value");
    for wrong in [
        "Gantry Nine Yard",
        "\"Gantry",
        "\"a\" \"b\"",
        "\"a\"\nkind = \"ruin\"",
        "\"a\"\r\n\r\n[[item_kind]]\r\nid = \"more\"\r\nname = \"More\"",
        "\"a\" # why",
        "\"a\0b\"",
    ] {
        let answer = demo.save(&[("name", wrong)]);
        let why = refusal(&answer, 422);
        assert!(why.starts_with("field `name`: "), "{answer}");
        demo.assert_untouched();
    }
}

#[test]
fn every_value_that_is_not_toml_is_refused_with_its_reason() {
    let demo = Demo::start("two-bad-values");
    let answer = demo.save(&[
        ("name", "Gantry Nine Yard"),
        ("kind", "\"ruin\""),
        ("position", "[0.4, 0.6"),
    ]);
    assert_status(&answer, 422);
    let shown = text(&answer);
    assert_eq!(shown[1], "Not saved", "{answer}");
    // Each reason has the text that it is about.
    for (reason, field, typed) in [
        (shown[2], "field `name`: ", "Gantry Nine Yard"),
        (shown[3], "field `position`: ", "[0.4, 0.6"),
    ] {
        assert!(reason.starts_with(field), "not {field}{answer}");
        assert!(reason.contains(typed), "no {typed}: {answer}");
    }
    assert!(shown[4].starts_with("Each value is TOML"), "{answer}");
    demo.assert_untouched();
}

/// A few KB of tables in tables end a process that parses them on a small stack.
#[test]
fn a_deep_value_does_not_end_the_editors() {
    let demo = Demo::start("deep-value");
    let keys = |count| vec!["a"; count].join(".");
    let tables = |deep| {
        let open = format!("{{{}=", keys(80)).repeat(deep);
        format!("{open}1{}", "}".repeat(deep))
    };
    // `toml_edit` refuses a value by the name of its field. What it takes comes to the core,
    // whose report starts with the pack.
    let (core, editors) = ("pack `demo-addon`: ", "field `name`: ");
    for (deep, refused_by) in [
        (tables(80), core),
        (tables(81), editors),
        (format!("{{{}=1}}", keys(300_000)), editors),
        ("[".repeat(1_000_000), editors),
        (
            format!("{}{}", "[".repeat(400_000), "]".repeat(400_000)),
            editors,
        ),
        ("{a=".repeat(300_000), editors),
    ] {
        // Not as a browser encodes it, or the body would be three times as long.
        let answer = post(&demo.editors, &edit_site(), &format!("name={deep}"));
        let why = refusal(&answer, 422);
        let start: String = why.chars().take(200).collect();
        assert!(start.starts_with(refused_by), "not {refused_by}{start}");
        demo.assert_untouched();
        page(&demo.editors, "/");
    }
}

/// The names in a request are only compared. None of them becomes a part of a path.
#[test]
fn only_a_record_of_a_pack_of_the_setting_can_be_changed() {
    let demo = Demo::start("other-records");
    // Where some of these names lead, if they are taken for paths.
    let outside = demo.copy.0.join("outside");
    fs::create_dir_all(outside.join("records")).unwrap();
    fs::copy(demo.records.join("../pack.toml"), outside.join("pack.toml")).unwrap();
    let there = outside.join("records/changes.toml");
    fs::copy(&demo.file, &there).unwrap();

    let site = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
    let path = |pack, record_type, id| {
        let query = form(&[("pack", pack), ("type", record_type), ("id", id)]);
        format!("/edit?{query}")
    };
    for path in [
        path("no-such-pack", "site", site),
        path("outside", "site", site),
        path("../../outside", "site", site),
        path("../demo-addon", "site", site),
        path(outside.to_str().unwrap(), "site", site),
        path("", "site", site),
        path("demo-addon", "no-such-type", site),
        path("demo-addon", "realm", site),
        path("demo-addon", "site", ""),
        path("demo-addon", "site", "auth:/corrowan/no-such-site"),
        path(
            "demo-addon",
            "site",
            "../../../outside/records/changes.toml",
        ),
        path(
            "demo-addon",
            "site",
            "auth:/../../../../outside/records/changes",
        ),
        path("demo-addon", "site", there.to_str().unwrap()),
        // The setting has this record, but not in this pack. None is made here.
        path("demo-addon", "item_kind", "hand-lamp"),
        "/edit".to_owned(),
        "/edit?pack=demo-addon".to_owned(),
        format!("/edit?{SITE}"),
    ] {
        assert_eq!(get(&demo.editors, &path).0, 404, "{path}");
        assert_status(&post(&demo.editors, &path, &form(&[YARD])), 404);
        demo.assert_untouched();
        assert_eq!(fs::read_to_string(&there).unwrap(), demo.before);
    }
    assert_saved(&post(
        &demo.editors,
        &path("demo-addon", "site", site),
        &form(&[YARD]),
    ));
}

#[test]
fn a_form_has_each_field_of_the_record_at_most_once() {
    let demo = Demo::start("form-fields");
    for wrong in [
        vec![
            YARD,
            (
                "id",
                "\"auth:/corrowan/dassery/tannerow/r2-1100-960/site-1\"",
            ),
        ],
        vec![YARD, ("radius", "1.0")],
        vec![YARD, ("name.more", "1")],
        vec![YARD, ("file", "records/other.toml")],
        vec![YARD, ("", "")],
        vec![YARD, YARD],
        vec![YARD, ("name", "")],
        vec![YARD; 30_000],
    ] {
        assert_status(&demo.save(&wrong), 400);
        demo.assert_untouched();
    }
    // As many as fit, each with a name of its own.
    let many: String = (0..130_000).map(|n| format!("&{n:x}=1")).collect();
    assert_status(&post(&demo.editors, &edit_site(), &many), 400);
    demo.assert_untouched();
    // They do not all have to be there. One that is not keeps its value.
    assert_saved(&demo.save(&[("kind", "\"ruin\"")]));
    let line = "name = \"Gantry Nine Depot\"\n";
    let lines = format!("{line}kind = \"ruin\"\n");
    assert_eq!(demo.now(), demo.before.replace(line, &lines));
}

#[test]
fn nothing_is_saved_in_a_setting_that_does_not_load() {
    let demo = Demo::start("broken-setting");
    let broken = fs::read_to_string(&demo.setting).unwrap() + "more = 1\n";
    fs::write(&demo.setting, broken).unwrap();
    let answer = demo.save(&[YARD]);
    assert_status(&answer, 422);
    assert_eq!(text(&answer)[0], NOT_LOADED, "{answer}");
    demo.assert_untouched();
}

// -- the file that a save makes first -----------------------------------------

#[test]
fn a_leftover_file_harms_no_load_and_is_not_written() {
    let demo = Demo::start("leftover-file");
    let before = Setting::load(&demo.setting).unwrap();
    let planted = demo.records.join("changes.toml.tmp");
    fs::write(&planted, "not [ TOML").unwrap();
    assert_eq!(Setting::load(&demo.setting).unwrap(), before);

    let answer = demo.save(&[YARD]);
    let why = refusal(&answer, 409);
    assert!(why.contains("`records/changes.toml.tmp`"), "{answer}");
    assert_eq!(fs::read_to_string(&planted).unwrap(), "not [ TOML");
    assert_eq!(demo.now(), demo.before);
    assert_eq!(Setting::load(&demo.setting).unwrap(), before);
}

#[test]
fn a_link_in_the_way_is_not_followed() {
    let demo = Demo::start("planted-link");
    let before = Setting::load(&demo.setting).unwrap();
    let outside = demo.copy.0.join("outside.txt");
    fs::write(&outside, "outside").unwrap();
    // Through this one a write would make a file.
    let nothing = demo.copy.0.join("nothing.txt");
    let planted = demo.records.join("changes.toml.tmp");
    for to in [&outside, &nothing] {
        symlink(to, &planted).unwrap();
        assert_eq!(Setting::load(&demo.setting).unwrap(), before);
        let answer = demo.save(&[YARD]);
        let why = refusal(&answer, 409);
        assert!(why.contains("`records/changes.toml.tmp`"), "{answer}");
        assert_eq!(&fs::read_link(&planted).unwrap(), to);
        assert_eq!(fs::read_to_string(&outside).unwrap(), "outside");
        assert!(!nothing.exists());
        assert_eq!(demo.now(), demo.before);
        assert_eq!(Setting::load(&demo.setting).unwrap(), before);
        fs::remove_file(&planted).unwrap();
    }
}

#[test]
fn a_save_leaves_no_other_file() {
    let demo = Demo::start("no-leftover");
    let entries = demo.entries();
    assert_saved(&demo.save(&[YARD]));
    assert_eq!(demo.now(), with_yard(&demo.before));
    assert_eq!(demo.entries(), entries);
}

#[test]
fn a_save_keeps_the_permissions_of_the_file() {
    let demo = Demo::start("permissions");
    for mode in [0o640, 0o604] {
        fs::set_permissions(&demo.file, fs::Permissions::from_mode(mode)).unwrap();
        fs::write(&demo.file, &demo.before).unwrap();
        assert_saved(&demo.save(&[YARD]));
        let permissions = fs::metadata(&demo.file).unwrap().permissions();
        assert_eq!(permissions.mode() & 0o777, mode);
    }
}

/// The file that a save makes first has a longer name than the file it replaces.
#[test]
fn a_save_that_cannot_make_its_file_says_so() {
    let one = OneFile::start("long-name");
    let file = one.file.with_file_name(format!("{}.toml", "a".repeat(247)));
    let before = "[[generator_params]]\nid = \"terrain\"\n";
    fs::write(&file, before).unwrap();
    let path = "/edit?pack=pack&type=generator_params&id=terrain";
    let answer = post(&one.editors, path, &form(&[("params.octaves", "4")]));
    assert!(
        refusal(&answer, 500).contains("File name too long"),
        "{answer}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
}

// -- the text around a change -------------------------------------------------

/// The editors on a pack with one record file, whose text the test gives.
struct OneFile {
    editors: Editors,
    file: PathBuf,
    directory: Directory,
}

impl OneFile {
    fn start(test: &str) -> Self {
        let directory = Directory::new(test);
        let records = directory.0.join("pack/records");
        fs::create_dir_all(&records).unwrap();
        let manifest = "id = \"pack\"\nversion = \"0.1.0\"\n";
        fs::write(directory.0.join("pack/pack.toml"), manifest).unwrap();
        let setting = directory.0.join("setting.toml");
        fs::write(&setting, "id = \"one-file\"\npacks = [\"pack\"]\n").unwrap();
        Self {
            editors: Editors::start(&setting),
            file: records.join("world.toml"),
            directory,
        }
    }

    /// Posts fields of the terrain's parameters while the file has the text `before`.
    /// Gives the answer, and the text that the file then has.
    fn save(&self, before: &str, fields: &[(&str, &str)]) -> (String, String) {
        fs::write(&self.file, before).unwrap();
        let path = "/edit?pack=pack&type=generator_params&id=terrain";
        let answer = post(&self.editors, path, &form(fields));
        (answer, fs::read_to_string(&self.file).unwrap())
    }

    #[track_caller]
    fn assert_saves(&self, before: &str, field: (&str, &str), after: &str) {
        let (answer, now) = self.save(before, &[field]);
        assert!(answer.starts_with("HTTP/1.1 303 "), "{before:?}: {answer}");
        assert_eq!(now, after, "from {before:?}");
    }
}

/// `text` with the line ends of Windows.
fn windows(text: &str) -> String {
    text.replace('\n', "\r\n")
}

/// `text` with a byte order mark.
fn marked(text: &str) -> String {
    format!("\u{feff}{text}")
}

#[test]
fn the_form_of_the_file_is_kept() {
    let one = OneFile::start("file-form");
    let five = ("params.octaves", "5");
    let before = r#"# a

[[ generator_params ]] # b
  id  =  'terrain' # c
# d
  params . octaves=0x4   # e

# f
[[narrator_prompt]]
id = "market-news"
system = '''
A
b'''
request = "a"
fallback_more = "a"
fallback_less = "a"
fallback_same = "a"
"#;
    let after = before.replace("0x4", "5");
    one.assert_saves(before, five, &after);
    one.assert_saves(&windows(before), five, &windows(&after));
    one.assert_saves(&marked(before), five, &marked(&after));
    // No line end after the last line, or something else there.
    for end in ["", "\n# tail", "\n\n  "] {
        let text = |octaves| {
            format!("[[generator_params]]\nid = \"terrain\"\nparams.octaves = {octaves}{end}")
        };
        one.assert_saves(&text("0x4"), five, &text("5"));
    }
}

/// A browser posts every field of the form, with the line ends of Windows.
#[test]
fn a_value_that_is_not_changed_stays_as_it_is_written() {
    let demo = Demo::start("same-value");
    let before = r#"[[site]]
id = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0"
name = """
Gantry \
Nine"""
position = [ # across
  0.40,
  6e-1,
]
"#;
    for windows in [str::to_owned, windows] {
        fs::write(&demo.file, windows(before)).unwrap();
        assert_saved(&demo.save(&[
            ("name", "\"\"\"\r\nGantry \\\r\nNine\"\"\""),
            ("kind", "\"ruin\""),
            ("position", "[ # across\r\n  0.40,\r\n  6e-1,\r\n]"),
        ]));
        let after = format!("{before}kind = \"ruin\"\n");
        assert_eq!(demo.now(), windows(&after));
    }
}

#[test]
fn a_new_field_goes_to_the_others_of_its_table() {
    let one = OneFile::start("new-field");
    let amplitude = ("params.amplitude", "200.0");
    let start = "[[generator_params]]\nid = \"terrain\"\n";
    let next = "\n# next\n[[generator_params]]\nid = \"resident\"\n";
    for (before, after) in [
        ("", "params.amplitude = 200.0\n"),
        (
            "params.octaves = 4 # four\n",
            "params.octaves = 4 # four\nparams.amplitude = 200.0\n",
        ),
        (
            "params = { octaves = 4 } # four\n",
            "params = { octaves = 4 , amplitude = 200.0 } # four\n",
        ),
        (
            "\n[generator_params.params]\noctaves = 4\n",
            "\n[generator_params.params]\noctaves = 4\namplitude = 200.0\n",
        ),
    ] {
        let text = |lines| format!("{start}{lines}{next}");
        one.assert_saves(&text(before), amplitude, &text(after));
    }
    // A last line without a line end.
    let before = "[[generator_params]]\nid = \"terrain\"";
    let after = format!("{before}\nparams.amplitude = 200.0");
    one.assert_saves(before, amplitude, &after);
    // The loader takes a list in one line too.
    let before = "generator_params = [{ id = \"site\" }, { id = \"terrain\" }]\n";
    let after = before.replace("\"terrain\" }", "\"terrain\" , params.amplitude = 200.0 }");
    one.assert_saves(before, amplitude, &after);
}

#[test]
fn a_field_that_is_left_empty_is_taken_out() {
    let one = OneFile::start("empty-field");
    let none = ("params.octaves", " \r\n");
    let start = "[[generator_params]]\nid = \"terrain\"\n";
    for (before, after) in [
        // Only its own line goes. A comment above can be about something else.
        (
            "# a\n\n  # b\n  params.octaves = 4 # four\nparams.amplitude = 200.0\n",
            "# a\n\n  # b\nparams.amplitude = 200.0\n",
        ),
        ("# a\nparams.octaves = 4\n\n# end\n", "# a\n\n# end\n"),
        ("params.octaves = 4", ""),
        (
            "\n[generator_params.params]\n# a\noctaves = 4\n",
            "\n[generator_params.params]\n# a\n",
        ),
        (
            "params = { octaves = 4, amplitude = 200.0 }\n",
            "params = { amplitude = 200.0 }\n",
        ),
        ("params = { octaves = 4 }\n", "params = {}\n"),
        // The pack does not have the field.
        ("# a\n", "# a\n"),
    ] {
        let text = |lines| format!("{start}{lines}");
        one.assert_saves(&text(before), none, &text(after));
        one.assert_saves(&windows(&text(before)), none, &windows(&text(after)));
        one.assert_saves(&marked(&text(before)), none, &marked(&text(after)));
    }
    let before = "generator_params = [{ id = \"terrain\", params.octaves = 4 }]\n";
    let after = "generator_params = [{ id = \"terrain\"}]\n";
    one.assert_saves(before, none, after);
}

#[test]
fn a_field_that_is_taken_out_shows_the_value_of_an_earlier_pack() {
    let demo = Demo::start("earlier-value");
    assert_saved(&demo.save(&[("name", "")]));
    let line = "name = \"Gantry Nine Depot\"\n";
    assert_eq!(demo.now(), demo.before.replace(line, ""));
    let shown = page(&demo.editors, &format!("/record?{SITE}"));
    let row = ["name", "&quot;Gantry Nine&quot;", "demo"];
    assert!(text(&shown).windows(3).any(|cells| cells == row), "{shown}");
}

/// Only a field without any text is taken out.
#[test]
fn an_empty_string_is_saved_as_a_value() {
    let demo = Demo::start("empty-string");
    assert_saved(&demo.save(&[("name", "\"\"")]));
    let expected = demo.before.replace("\"Gantry Nine Depot\"", "\"\"");
    assert_ne!(expected, demo.before);
    assert_eq!(demo.now(), expected);
}

/// `toml_edit` would write more of these files in another way than the field.
#[test]
fn a_file_that_would_change_elsewhere_is_not_written() {
    let one = OneFile::start("other-lines");
    for before in [
        // Two kinds of line ends.
        "# a\n[[generator_params]]\r\nid = \"terrain\"\r\nparams.octaves = 4\r\n",
        // The parameters are not next to each other.
        "[[generator_params]]\nparams.octaves = 4\nid = \"terrain\"\nparams.amplitude = 200.0\n",
    ] {
        let (answer, now) = one.save(before, &[("params.octaves", "5")]);
        let why = refusal(&answer, 409);
        assert!(why.contains("`records/world.toml`"), "{answer}");
        assert_eq!(now, before);
    }
}

/// In braces over several lines a comment beside a field is, for `toml_edit`, a part of the
/// next field or of the end.
#[test]
fn a_change_in_braces_that_would_reach_another_line_is_not_written() {
    let one = OneFile::start("braces");
    let commented = "
  amplitude = 1600.0, # high
  octaves = 12, # twelve
  wavelength = 180000.0, # long
";
    let text =
        |lines| format!("[[generator_params]]\nid = \"terrain\"\nparams = {{{lines}}}\n# end\n");
    let mut written = Vec::new();
    for (what, lines, field) in [
        (
            "the comment beside the field before",
            commented,
            ("params.octaves", ""),
        ),
        (
            "the comment beside the last field",
            "\n  amplitude = 1600.0, # high\n  octaves = 12, # twelve\n",
            ("params.wavelength", "180000.0"),
        ),
        (
            "a comment above, which can be about more",
            "\n  amplitude = 1600.0,\n  # a\n  octaves = 12,\n  wavelength = 180000.0,\n",
            ("params.octaves", ""),
        ),
        (
            "the line end of the field before",
            "\n  amplitude = 1600.0,\n  octaves = 12\n",
            ("params.octaves", ""),
        ),
        (
            "the line of the last field",
            "\n  amplitude = 1600.0,\n  octaves = 12,\n",
            ("params.wavelength", "180000.0"),
        ),
    ] {
        let before = text(lines);
        let (answer, now) = one.save(&before, &[field]);
        if answer.starts_with("HTTP/1.1 409 ") {
            assert_eq!(now, before);
        } else {
            written.push(format!(
                "{what}: {field:?}: {answer:.12}: from {before:?} to {now:?}"
            ));
        }
    }
    assert!(written.is_empty(), "written: {written:#?}");

    // What stays on the lines of the field is saved.
    let (before, five) = (text(commented), ("params.octaves", "5"));
    one.assert_saves(&before, five, &before.replace("12", "5"));
    let before = text("\n  amplitude = 1600.0,\n  octaves = 12,\n  wavelength = 180000.0,\n");
    let after = before.replace("  octaves = 12,\n", "");
    one.assert_saves(&before, ("params.octaves", ""), &after);
}

// -- any file, any change -----------------------------------------------------

const PARAMETERS: [&str; 3] = ["amplitude", "octaves", "wavelength"];

/// The numbers that choose the files below. They are the same in every run.
struct Dice(SplitMix64);

impl Dice {
    /// From 0 to `sides` - 1.
    fn roll(&mut self, sides: usize) -> usize {
        (self.0.next_u64() % sides as u64) as usize
    }

    /// One of them, with a number in place of a `?`, so that no two comments are the same.
    fn pick(&mut self, from: &[&str]) -> String {
        let number = self.0.next_u64().to_string();
        from[self.roll(from.len())].replace('?', &number)
    }
}

/// A record file with the parameters of the terrain.
struct Made {
    text: String,
    /// The parameters that the terrain has in it, and their values.
    has: BTreeMap<&'static str, String>,
    /// What is before the name of a parameter.
    outer: &'static str,
    /// The parameters are in braces, on one line or over several.
    one_line: bool,
    over_lines: bool,
    /// `toml_edit` gives the file back as it is.
    plain: bool,
}

impl Made {
    fn new(dice: &mut Dice) -> Self {
        // The parameters are in a table of their own, dotted keys, braces, the braces of a
        // record in a list, or dotted keys in such a record.
        let place = dice.roll(5);
        let outer = if matches!(place, 1 | 4) {
            "params."
        } else {
            ""
        };
        let id = "id = \"terrain\"";
        let mut has = BTreeMap::new();
        let mut fields = Vec::new();
        for (name, values) in
            PARAMETERS
                .into_iter()
                .zip([["1_600.0", "2e2"], ["12", "0x4"], ["180_000.0", "9.5e4"]])
        {
            if dice.roll(3) > 0 {
                let value = dice.pick(&values);
                let equals = dice.pick(&[" = ", "=", "  =  "]);
                fields.insert(
                    dice.roll(fields.len() + 1),
                    format!("{outer}{name}{equals}{value}"),
                );
                has.insert(name, value);
            }
        }
        let mut plain = true;
        if !outer.is_empty() {
            let at = dice.roll(fields.len() + 1);
            // `toml_edit` puts the dotted keys of one table next to each other.
            plain = at == 0 || at == fields.len();
            fields.insert(at, id.to_owned());
        }

        let mut table = String::new();
        if place < 2 {
            for field in fields {
                table += &dice.pick(&["", "", "\n", "# ?\n", "\n  # ?\n", "  "]);
                table += &(field + &dice.pick(&["\n", " \n", " # ?\n"]));
            }
        } else {
            let gaps: &[&str] = match dice.roll(4) {
                0 => &["", " "],
                1 => &["", " ", "\n  "],
                _ => &["", " ", "\n  ", "\n\n  ", " # ?\n  ", "\n  # ?\n  "],
            };
            let last = fields.len();
            for (i, field) in fields.into_iter().enumerate() {
                table += &(dice.pick(gaps) + &field + &dice.pick(gaps));
                if i + 1 < last || gaps.len() > 2 && dice.roll(2) == 0 {
                    table += ",";
                }
            }
            table = format!("{{{table}{}}}", dice.pick(gaps));
        }
        let over_lines = place >= 2 && table.contains('\n');
        let next = "[[generator_params]]\nid = \"site\"\n";
        let record = match place {
            0 => format!("[[generator_params]]\n{id}\n[generator_params.params]\n{table}{next}"),
            1 => format!("[[generator_params]]\n{table}\n# next\n{next}"),
            2 => format!("[[generator_params]]\n{id}\nparams = {table} # end\n"),
            3 => format!("generator_params = [\n  {{ {id}, params = {table} }}, # end\n]\n"),
            _ => format!("generator_params = [{{ id = \"site\" }}, {table}] # end\n"),
        };
        let mut text = format!("# start\n{record}");
        if dice.roll(4) == 0 {
            text.pop();
        }
        match dice.roll(8) {
            0 | 1 => text = windows(&text),
            2 => {
                text = text.replacen('\n', "\r\n", 1);
                plain = false;
            }
            _ => {}
        }
        if dice.roll(6) == 0 {
            text = marked(&text);
        }
        Self {
            text,
            has,
            outer,
            one_line: place >= 2 && !over_lines,
            over_lines,
            plain,
        }
    }
}

/// The lines of `text` that have `name`, and all others. The last line gets a line end if it
/// has none.
fn lines_with(name: &str, text: &str) -> (Vec<String>, Vec<String>) {
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let end = if text.ends_with('\n') { "" } else { end };
    let text = format!("{text}{end}");
    let lines = text.split_inclusive('\n').map(str::to_owned);
    lines.partition(|line| line.contains(name))
}

/// D1 in "Changing a field" of the ADR: a save changes the field and nothing else, or it
/// writes nothing. The files and changes are made here, from one fixed seed.
#[test]
fn a_save_changes_only_the_field_or_nothing() {
    let one = OneFile::start("only-the-field");
    let setting = one.directory.0.join("setting.toml");
    let values = || -> BTreeMap<_, _> {
        let setting = Setting::load(&setting).unwrap();
        let record = setting
            .record(RecordType::GeneratorParams, "terrain")
            .unwrap();
        let value = |name| Some((name, record.get(&format!("params.{name}"))?.to_string()));
        PARAMETERS.into_iter().filter_map(value).collect()
    };
    let mut dice = Dice(SplitMix64::new(37));
    let mut count = BTreeMap::new();
    for case in 0..1000 {
        let made = Made::new(&mut dice);
        let name = PARAMETERS[dice.roll(3)];
        let new = match dice.roll(2) {
            0 => "",
            _ if name == "octaves" => "5",
            _ => "200.5",
        };
        let change = match (made.has.get(name), new) {
            (None, "") => continue,
            (Some(_), "") => "take out",
            (None, _) => "add",
            (Some(_), _) => "set",
        };
        // The form has every parameter, as a browser sends it, or only the changed one.
        let mut form = made.has.clone();
        if dice.roll(2) == 0 {
            form.clear();
        }
        form.insert(name, new.to_owned());
        let paths: Vec<_> = form
            .iter()
            .map(|(n, v)| (format!("params.{n}"), v))
            .collect();
        let fields: Vec<_> = paths.iter().map(|(p, v)| (&p[..], &v[..])).collect();

        fs::write(&one.file, &made.text).unwrap();
        let mut expected = values();
        let (answer, now) = one.save(&made.text, &fields);
        let (before, status) = (&made.text, &answer[..12]);
        let about = format!("case {case}, {fields:?}: {status}\n{before}\n--- now:\n{now}\n---");
        *count.entry((change, status.to_owned())).or_insert(0) += 1;
        if status.ends_with("409") {
            assert_eq!(now, *before, "refused and written: {about}");
            assert!(
                !made.plain || made.over_lines && change != "set",
                "refused for no reason: {about}"
            );
            continue;
        }
        assert!(status.ends_with("303"), "{about}");

        if change == "set" {
            // Its value stands once in the file, after its name.
            let (start, rest) = before.split_once(name).unwrap();
            let rest = rest.replacen(&made.has[name], new, 1);
            assert_eq!(
                now,
                format!("{start}{name}{rest}"),
                "not only the value: {about}"
            );
            continue;
        }
        let mut after = values();
        let (with, without, value) = match change {
            "add" => (&now, before, after.remove(name)),
            _ => (before, &now, expected.remove(name)),
        };
        assert!(value.is_some(), "{about}");
        assert_eq!(after, expected, "{about}");
        let (own, others) = lines_with(name, with);
        assert_eq!(own.len(), 1, "{about}");
        if lines_with(name, without).1 == others {
            continue;
        }
        // Only in braces on one line does the field have no line of its own.
        assert!(made.one_line, "the line of something else: {about}");
        let bare = |line: &str| line.replace([' ', ','], "");
        let value = if change == "add" {
            new
        } else {
            &made.has[name]
        };
        let left = bare(&own[0]).replacen(&format!("{}{name}={value}", made.outer), "", 1);
        let (end, all) = lines_with("# end", without);
        assert_eq!(bare(&end[0]), left, "not only the field: {about}");
        assert_eq!(all, others, "other lines: {about}");
    }
    println!("{count:?}");
    // Each of the changes was made, and each was refused.
    assert_eq!(count.len(), 6, "{count:?}");
}

// -- the preview of a generator -----------------------------------------------

const PLANET: &str = "auth:/corrowan/dassery/tannerow";

/// What a field of a form holds.
#[track_caller]
fn held(html: &str, field: &str) -> String {
    let (_, rest) = html
        .split_once(&format!("name=\"{field}\" value=\""))
        .unwrap_or_else(|| panic!("no field {field}: {html}"));
    rest.split('"').next().unwrap().to_owned()
}

fn preview(generator: &str, fields: &[(&str, &str)]) -> String {
    let fields = [&[("generator", generator)], fields].concat();
    format!("/preview?{}", form(&fields))
}

/// What the core makes, and its hash.
fn made(seed: u64, parent: &str, params: Params) -> (Content, String) {
    let parent = parent.parse().unwrap();
    let content = GeneratorSet::standard().generate(seed, &parent, &params);
    let content = content.unwrap();
    let hash = content.hash().unwrap();
    (content, hash)
}

/// The page has this hash, and no other.
#[track_caller]
fn assert_hash(html: &str, hash: &str) {
    let shown = text(html);
    let at = shown.iter().position(|text| *text == "Hash");
    let at = at.unwrap_or_else(|| panic!("no hash: {html}"));
    assert_eq!(shown[at + 1], hash);
}

fn debug(values: &[f64]) -> String {
    let values: Vec<_> = values.iter().map(|value| format!("{value:?}")).collect();
    values.join(", ")
}

#[test]
fn every_generator_has_a_form_with_the_values_of_the_setting() {
    let set = GeneratorSet::standard();
    let editors = Editors::start(&fixture("three-packs"));
    let expected: Vec<_> = set
        .iter()
        .flat_map(|g| [g.name().to_owned(), g.version().to_string()])
        .collect();
    let list = page(&editors, "/preview");
    assert_eq!(
        text(&list),
        [
            &["Generators", "Generator", "Version"].map(str::to_owned)[..],
            &expected
        ]
        .concat()
    );
    for generator in set.iter() {
        let name = generator.name();
        assert!(
            list.contains(&format!("href=\"/preview?generator={name}\"")),
            "{list}"
        );
        let form = page(&editors, &preview(name, &[]));
        // So a parameter that a generator gets later is not forgotten here.
        for path in RecordType::GeneratorParams.field_paths(name) {
            held(&form, path);
        }
        assert_eq!(held(&form, "generator"), name);
        held(&form, "seed");
        held(&form, "parent");
    }

    // Two that packs set, and the generator's own default.
    let terrain = page(&editors, &preview("terrain", &[]));
    assert_eq!(held(&terrain, "params.amplitude"), "200.0");
    assert_eq!(held(&terrain, "params.octaves"), "4");
    let default = TerrainParams::default().wavelength;
    assert_eq!(held(&terrain, "params.wavelength"), format!("{default:?}"));
    assert_eq!(get(&editors, &preview("no-such", &[])).0, 404);
}

#[test]
fn a_preview_shows_what_the_core_makes_of_the_values_of_the_setting() {
    let editors = Editors::start(&demo());
    let setting = Setting::load(&demo()).unwrap();
    let ours = setting.generator_params();
    let body = setting.body(PLANET).unwrap();
    // A float cannot hold the second one, and a cast to a float and back gives the last one again.
    for seed in [7, (1 << 53) + 1, u64::MAX] {
        let typed = &seed.to_string();
        let show = |generator: &str, more: &[(&str, &str)]| {
            page(
                &editors,
                &preview(generator, &[&[("seed", &typed[..])], more].concat()),
            )
        };

        let region = "gen:/corrowan/dassery/tannerow/r2-1100-960";
        let params = Params::Region {
            body,
            params: ours.region.clone(),
        };
        let (content, hash) = made(seed, region, params);
        let html = show("region", &[("parent", region)]);
        assert_hash(&html, &hash);
        let Content::Region(sites) = content else {
            panic!("{content:?}")
        };
        let rows = sites.iter().map(|site| {
            let kind = site.kind.name().to_owned();
            vec![site.id.slot().to_owned(), kind, debug(&site.direction)]
        });
        assert!(!sites.is_empty());
        assert_eq!(cells(&html), rows.collect::<Vec<_>>());

        let site = "gen:/corrowan/dassery/tannerow/r2-1100-960/site-3";
        let settlement = Params::Site {
            kind: SiteKind::Settlement,
            params: ours.site.clone(),
        };
        let (content, hash) = made(seed, site, settlement);
        let html = show("site", &[("parent", site), ("kind", "settlement")]);
        assert_hash(&html, &hash);
        let Content::Site(buildings) = content else {
            panic!("{content:?}")
        };
        let mut rows = Vec::new();
        let mut add = |id: &PathId, kind: &str, position: &[f64], size: &[f64]| {
            let slot = id.as_str().strip_prefix(&format!("{site}/")).unwrap();
            rows.push(
                [slot, kind, &debug(position), &debug(size)]
                    .map(str::to_owned)
                    .to_vec(),
            );
        };
        for building in &buildings {
            add(
                &building.id,
                building.kind.name(),
                &building.position,
                &building.footprint,
            );
            for item in &building.items {
                add(&item.id, &item.kind, &item.position, &[]);
            }
            for container in &building.containers {
                add(&container.id, "container", &container.position, &[]);
                for item in &container.items {
                    add(&item.id, &item.kind, &item.position, &[]);
                }
            }
        }
        // It has each of the kinds of row.
        assert!(
            buildings
                .iter()
                .any(|b| b.containers.iter().any(|c| !c.items.is_empty()))
        );
        assert_eq!(cells(&html), rows);

        let buildings = buildings.iter().map(|b| (b.id.clone(), b.kind)).collect();
        let params = Params::Resident {
            buildings,
            params: ours.resident.clone(),
        };
        let (content, hash) = made(seed, site, params);
        let html = show("resident", &[("parent", site)]);
        assert_hash(&html, &hash);
        let Content::Resident(residents) = content else {
            panic!("{content:?}")
        };
        let rows = residents.iter().map(|r| {
            let [slot, home, work] = [&r.id, &r.home, &r.work].map(|id| id.slot().to_owned());
            vec![
                slot,
                home,
                work,
                r.shift_start.to_string(),
                r.shift_length.to_string(),
            ]
        });
        assert!(!residents.is_empty());
        // Nobody typed the homes.
        let from = "the buildings that the site generator makes for a settlement there";
        assert!(html.contains(from), "{html}");
        assert_eq!(cells(&html), rows.collect::<Vec<_>>());

        let params = Params::Terrain {
            body,
            params: ours.terrain.clone(),
        };
        let html = show("terrain", &[("parent", PLANET)]);
        assert_hash(&html, &made(seed, PLANET, params).1);

        let params = Params::Port {
            body,
            params: ours.port.clone(),
        };
        let (content, hash) = made(seed, PLANET, params);
        let html = show("port", &[("parent", PLANET)]);
        assert_hash(&html, &hash);
        let Content::Port(slots) = content else {
            panic!("{content:?}")
        };
        let rows = slots.iter().map(|one| {
            let regions: Vec<_> = one.regions.iter().map(|region| region.slot()).collect();
            vec![one.id.slot().to_owned(), regions.join(", ")]
        });
        assert!(!slots.is_empty());
        assert_eq!(cells(&html), rows.collect::<Vec<_>>());
        // The table has no ports.
        let note = "it does not look up which of these regions has a settlement";
        assert!(html.contains(note), "{html}");

        let params = Params::Line {
            radius: body.radius,
            ports: setting
                .line_ports(&GeneratorSet::standard(), seed, &PLANET.parse().unwrap())
                .unwrap(),
            params: ours.line.clone(),
        };
        let (content, hash) = made(seed, PLANET, params);
        let html = show("line", &[("parent", PLANET)]);
        assert_hash(&html, &hash);
        let note = "with all but the line generator run as in the game";
        assert!(html.contains(note), "{html}");
        let Content::Line(lines) = content else {
            panic!("{content:?}")
        };
        // Those of the game.
        let game = Core::new_game(setting.clone(), seed).unwrap();
        let below = |id: &PathId| {
            let below = id.path().strip_prefix("corrowan/dassery/tannerow/");
            below.unwrap().to_owned()
        };
        let rows = lines.iter().map(|line| {
            assert_eq!(game.line(&line.id).as_ref(), Some(line));
            vec![
                below(&line.id),
                line.name.clone(),
                line.kind.name().to_owned(),
                below(&line.stops[0]),
                below(&line.stops[1]),
                line.minutes.to_string(),
                line.vehicles.to_string(),
                line.capacity.to_string(),
                line.fare.to_string(),
            ]
        });
        assert!(!lines.is_empty());
        assert_eq!(cells(&html), rows.collect::<Vec<_>>());
    }
}

/// The expected homes and works are what the game shows over a day, not a second run of the
/// generators. So a change of the game that gives a resident of this settlement another home or
/// work shows here (#214).
#[test]
fn a_preview_of_residents_has_the_homes_and_works_of_the_game() {
    let editors = Editors::start(&demo());
    let mut game = new_game();
    // A generated settlement that the game has.
    let site = (1100..1200)
        .find_map(|i| {
            let region = format!("gen:/corrowan/dassery/tannerow/r2-{i}-960");
            let sites = game.contents(&region.parse().unwrap()).unwrap();
            sites.into_iter().find(|site| {
                site.kind == EntityKind::Site(SiteKind::Settlement) && site.id.layer() == Layer::Gen
            })
        })
        .expect("a settlement")
        .id;

    let query = preview("resident", &[("seed", "7"), ("parent", site.as_str())]);
    let rows = cells(&page(&editors, &query)).into_iter();
    let shown: BTreeMap<_, _> = rows
        .map(|row| {
            let buildings = BTreeSet::from([row[1].clone(), row[2].clone()]);
            (row[0].clone(), buildings)
        })
        .collect();

    let mut seen = BTreeMap::<String, BTreeSet<String>>::new();
    // A day of the planet is less than 30 hours, so each resident is at home and at work.
    for _ in 0..30 {
        for building in game.contents(&site).unwrap() {
            for inside in game.contents(&building.id).unwrap() {
                if inside.kind == EntityKind::Resident {
                    let buildings = seen.entry(inside.id.slot().to_owned()).or_default();
                    buildings.insert(building.id.slot().to_owned());
                }
            }
        }
        wait(&mut game, 1);
    }
    assert!(!seen.is_empty());
    assert_eq!(shown, seen);
}

/// A map of one region, whose lightest cell is the highest one.
#[test]
fn a_terrain_is_shown_as_the_heights_of_one_region() {
    let editors = Editors::start(&demo());
    let setting = Setting::load(&demo()).unwrap();
    let body = setting.body(PLANET).unwrap();
    let params = Params::Terrain {
        body,
        params: setting.generator_params().terrain.clone(),
    };
    let (Content::Terrain(terrain), _) = made(7, PLANET, params) else {
        panic!("no terrain")
    };
    let slot = "r2-1100-960";
    let region = Region::from_slot(slot, body.region_grid).unwrap();
    // West to east, and in each column from the bottom, as the grid of a region counts.
    let heights: Vec<_> = (0..64 * 64)
        .map(|k| {
            let part = [k / 64, k % 64].map(|cell| (f64::from(cell) + 0.5) / 64.0);
            terrain.height(region.direction(body.region_grid, part))
        })
        .collect();
    let by_height = |a: &&f64, b: &&f64| a.total_cmp(b);
    let low = *heights.iter().min_by(by_height).unwrap();
    let high = *heights.iter().max_by(by_height).unwrap();

    let fields = [("seed", "7"), ("parent", PLANET), ("region", slot)];
    let html = page(&editors, &preview("terrain", &fields));
    let range = format!("from {low:.1} m to {high:.1} m");
    assert!(
        text(&html)
            .iter()
            .any(|text| text.contains(slot) && text.contains(&range)),
        "{range}"
    );

    let part = |rect: &str, name: &str| {
        let (_, rest) = rect.split_once(&format!("{name}=\"")).unwrap();
        rest.split('"').next().unwrap().to_owned()
    };
    let (_, svg) = html.split_once("<svg ").expect("a map");
    let rects: Vec<_> = svg.split("<rect ").skip(1).collect();
    assert_eq!(rects.len(), heights.len());
    let mut shades = BTreeMap::new();
    for rect in rects {
        let [x, y]: [usize; 2] = ["x", "y"].map(|name| part(rect, name).parse().unwrap());
        // The top row of a picture is its row 0.
        let height = heights[x * 64 + 63 - y];
        shades.insert((x, y), (height, part(rect, "fill")));
    }
    assert_eq!(shades.len(), heights.len());
    let mut shades: Vec<_> = shades.into_values().collect();
    shades.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Grey, such as `#828282`, so the order of the texts is that of the shades.
    assert!(shades.is_sorted_by_key(|(_, shade)| shade.clone()));
    assert_ne!(shades[0].1, shades[shades.len() - 1].1);
}

#[test]
fn a_preview_of_the_system_shows_its_bodies() {
    let editors = Editors::start(&demo());
    let ours = Setting::load(&demo()).unwrap();
    let params = Params::System {
        params: ours.generator_params().system.clone(),
    };
    let form = page(&editors, &preview("system", &[]));
    // The first slot of the first realm, in the layer in which the game generates a system.
    assert_eq!(held(&form, "parent"), "gen:/corrowan/s0-0");

    let system = "gen:/corrowan/s3-4";
    let (Content::System(bodies), hash) = made(7, system, params) else {
        panic!("no bodies")
    };
    let slot = |id: &PathId| {
        let slot = id.as_str().strip_prefix(&format!("{system}/"));
        slot.unwrap().to_owned()
    };
    let rows = bodies.iter().map(|body| {
        let orbit = body.orbit.map_or(String::new(), |orbit| {
            debug(&[
                orbit.semi_major_axis,
                orbit.eccentricity,
                orbit.inclination,
                orbit.ascending_node,
                orbit.argument_of_periapsis,
                orbit.mean_anomaly_at_epoch,
            ])
        });
        let at = body.environment;
        vec![
            slot(&body.id),
            body.kind.name().to_owned(),
            body.parent.as_ref().map_or(String::new(), slot),
            debug(&[body.radius]),
            body.region_grid
                .map_or(String::new(), |grid| grid.to_string()),
            debug(&[body.gm]),
            debug(&[body.rotation.period, body.rotation.axial_tilt]),
            orbit,
            debug(&[
                at.pressure,
                at.oxygen,
                at.temperature,
                at.radiation,
                at.toxicity,
            ]),
        ]
    });
    let rows: Vec<_> = rows.collect();
    // A star, planets and moons, so that each kind of row is there.
    for kind in ["star", "planet", "moon"] {
        assert!(rows.iter().any(|row| row[1] == kind), "{rows:?}");
    }
    let html = page(
        &editors,
        &preview("system", &[("seed", "7"), ("parent", system)]),
    );
    assert_hash(&html, &hash);
    assert_eq!(cells(&html), rows);

    // The form holds what the packs say, not the defaults of the generator.
    let copy = Directory::new("preview-chances");
    fs::create_dir_all(copy.0.join("pack/records")).unwrap();
    let pack = "id = \"pack\"\nversion = \"0.1.0\"\n";
    fs::write(copy.0.join("pack/pack.toml"), pack).unwrap();
    let record = "[[generator_params]]\nid = \"system\"\n\
                  params.planet_chance = 0.25\nparams.moon_chance = 0.75\n";
    fs::write(copy.0.join("pack/records/a.toml"), record).unwrap();
    let setting = copy.0.join("setting.toml");
    fs::write(&setting, "id = \"chances\"\npacks = [\"pack\"]\n").unwrap();
    let form = page(&Editors::start(&setting), &preview("system", &[]));
    assert_eq!(held(&form, "params.planet_chance"), "0.25");
    assert_eq!(held(&form, "params.moon_chance"), "0.75");
}

/// A request computes one system, which has a star, at most 8 planets and at most 4 moons of
/// each, whatever is typed.
#[test]
fn a_preview_of_a_system_has_at_most_41_bodies() {
    let editors = Editors::start(&demo());
    for seed in ["0", "7", "18446744073709551615"] {
        let fields = [
            ("seed", seed),
            ("params.planet_chance", "1.0"),
            ("params.moon_chance", "1.0"),
        ];
        let rows = cells(&page(&editors, &preview("system", &fields)));
        assert!(rows.len() <= 41, "{seed}: {}", rows.len());
        // Every planet slot is filled, so the chances that were typed count.
        let planets = rows.iter().filter(|row| row[1] == "planet").count();
        assert_eq!(planets, 8, "{seed}: {rows:?}");
        for row in rows.iter().filter(|row| row[1] == "moon") {
            let number: u32 = row[0].rsplit_once('-').unwrap().1.parse().unwrap();
            assert!(number <= 4, "{seed}: {row:?}");
        }
    }
}

#[test]
fn what_is_typed_into_the_form_reaches_the_generator() {
    let editors = Editors::start(&demo());
    let setting = Setting::load(&demo()).unwrap();
    let body: Body = setting.body(PLANET).unwrap();
    let site = "gen:/corrowan/dassery/tannerow/r0-3-4/site-1";
    let item_kinds = setting.generator_params().site.item_kinds.clone();
    let site_params = |a, b, c| SiteParams {
        item_kinds: item_kinds.clone(),
        building_chance: a,
        container_chance: b,
        item_chance: c,
    };
    for (generator, parent, fields, params) in [
        (
            "terrain",
            PLANET,
            &[
                ("params.amplitude", "900.5"),
                ("params.wavelength", "7e4"),
                ("params.octaves", "3"),
            ][..],
            Params::Terrain {
                body,
                params: TerrainParams {
                    amplitude: 900.5,
                    wavelength: 7e4,
                    octaves: 3,
                },
            },
        ),
        (
            "port",
            PLANET,
            &[("params.ports", "7")],
            Params::Port {
                body,
                params: PortParams { ports: 7 },
            },
        ),
        (
            "line",
            PLANET,
            &[("params.seats", "7"), ("params.fare", "3")],
            Params::Line {
                radius: body.radius,
                ports: setting
                    .line_ports(&GeneratorSet::standard(), 11, &PLANET.parse().unwrap())
                    .unwrap(),
                params: LineParams { seats: 7, fare: 3 },
            },
        ),
        (
            "region",
            "gen:/corrowan/dassery/tannerow/r0-3-4",
            &[
                ("params.settlement", "0.4"),
                ("params.ruin", "0.3"),
                ("params.cave", "0.2"),
                ("params.wild", "0.05"),
            ],
            Params::Region {
                body,
                params: RegionParams {
                    settlement: 0.4,
                    ruin: 0.3,
                    cave: 0.2,
                    wild: 0.05,
                },
            },
        ),
        (
            "site",
            site,
            &[
                ("kind", "ruin"),
                ("params.building_chance", "0.95"),
                ("params.container_chance", "0.9"),
                ("params.item_chance", "0.8"),
            ],
            Params::Site {
                kind: SiteKind::Ruin,
                params: site_params(0.95, 0.9, 0.8),
            },
        ),
        (
            "resident",
            site,
            &[("params.residents", "3")],
            Params::Resident {
                buildings: {
                    let ours = setting.generator_params().site.clone();
                    let params = Params::Site {
                        kind: SiteKind::Settlement,
                        params: ours,
                    };
                    let (Content::Site(made), _) = made(11, site, params) else {
                        panic!()
                    };
                    made.into_iter().map(|b| (b.id, b.kind)).collect()
                },
                params: ResidentParams { residents: 3 },
            },
        ),
        (
            "system",
            "gen:/corrowan/s3-4",
            &[
                ("params.planet_chance", "0.9"),
                ("params.moon_chance", "0.8"),
            ],
            Params::System {
                params: SystemParams {
                    planet_chance: 0.9,
                    moon_chance: 0.8,
                },
            },
        ),
    ] {
        let all = [&[("seed", "11"), ("parent", parent)], fields].concat();
        let html = page(&editors, &preview(generator, &all));
        assert_hash(&html, &made(11, parent, params).1);
        // The form keeps what was typed.
        for (field, value) in all {
            assert_eq!(held(&html, field), value);
        }
    }
    // Nothing is in the wilds.
    let html = page(
        &editors,
        &preview("site", &[("seed", "1"), ("kind", "wild")]),
    );
    assert!(
        text(&html).contains(&"The generator makes nothing there."),
        "{html}"
    );
}

#[test]
fn what_a_generator_cannot_take_is_refused_with_its_reason() {
    let editors = Editors::start(&demo());
    let outer = "auth:/corrowan/dassery/outer-planet";
    for (generator, field, value, why) in [
        ("terrain", "seed", "", "a whole number from 0"),
        ("terrain", "seed", "-1", "a whole number from 0"),
        (
            "terrain",
            "seed",
            "18446744073709551616",
            "a whole number from 0",
        ),
        ("terrain", "parent", "nowhere", "the path ID of a body"),
        ("terrain", "parent", outer, "a body with regions"),
        ("terrain", "region", "r9-0-0", "a region of the body"),
        ("terrain", "params.amplitude", "high", "a number from 0"),
        ("terrain", "params.wavelength", "inf", "a number above 0"),
        ("terrain", "params.amplitude", "-1.0", "no terrain can have"),
        ("terrain", "params.octaves", "1.5", "a whole number from 0"),
        ("terrain", "params.octaves", "33", "no terrain can have"),
        ("port", "parent", "nowhere", "the path ID of a body"),
        ("port", "parent", outer, "a body with regions"),
        (
            "port",
            "params.ports",
            "many",
            "a whole number from 0 to 31",
        ),
        (
            "port",
            "params.ports",
            "32",
            "at most 31 port slots, not 32",
        ),
        ("line", "parent", "nowhere", "the path ID of a body"),
        ("line", "parent", outer, "a body with regions"),
        (
            "line",
            "params.seats",
            "many",
            "a whole number from 0 to 4294967295",
        ),
        (
            "line",
            "params.fare",
            "-1",
            "a whole number from 0 to 4294967295",
        ),
        ("region", "parent", PLANET, "a body with regions"),
        (
            "region",
            "parent",
            "gen:/corrowan/dassery/tannerow/r9-0-0",
            "is not a region of its body",
        ),
        ("region", "params.wild", "0.9", "add up to more than 1"),
        ("site", "kind", "castle", "settlement, ruin, cave or wild"),
        (
            "site",
            "params.item_chance",
            "2.0",
            "a chance is from 0 to 1",
        ),
        (
            "site",
            "params.item_chance",
            "<b>\"&",
            "a number from 0 to 1",
        ),
        (
            "resident",
            "params.residents",
            "1001",
            "at most 1000 residents",
        ),
        ("system", "parent", "nowhere", "the path ID of a system"),
        (
            "system",
            "params.planet_chance",
            "1.5",
            "a chance is from 0 to 1",
        ),
        (
            "system",
            "params.moon_chance",
            "many",
            "a number from 0 to 1",
        ),
    ] {
        let mut fields = vec![("seed", "7")];
        fields.retain(|(name, _)| *name != field);
        fields.push((field, value));
        if field == "seed" && value.is_empty() {
            fields.push(("parent", PLANET));
        }
        let (status, html) = get(&editors, &preview(generator, &fields));
        assert_eq!(status, 422, "{field}={value}: {html}");
        let shown = text(&html);
        assert_eq!(shown[1], "Not run", "{html}");
        assert!(shown[2].contains(why), "{field}={value}: {}", shown[2]);
        assert!(!shown.contains(&"Hash"), "{html}");
        let typed = value.replace('&', "&amp;").replace('<', "&lt;");
        let typed = typed.replace('>', "&gt;").replace('"', "&quot;");
        assert_eq!(held(&html, field), typed);
    }
}

/// The seed of a generator comes from the whole ID of the parent, so the layer counts. The game makes
/// the terrain of a body from its ID, in the layer auth for a body of a pack and in gen for a
/// generated one, and the sites of a region from its ID in the layer gen, and generates nothing in a
/// site that a pack made. So with the other layer a preview would show what is nowhere in the game.
#[test]
fn a_parent_is_in_the_layer_in_which_the_game_has_it() {
    let editors = Editors::start(&demo());
    let region = "corrowan/dassery/tannerow/r0-3-4";
    let site = format!("{region}/site-0");
    let cases = [
        ("terrain", &PLANET["auth:/".len()..], ["auth", "gen"]),
        ("port", &PLANET["auth:/".len()..], ["auth", "gen"]),
        ("region", region, ["gen", "auth"]),
        ("site", &site, ["gen", "auth"]),
        ("resident", &site, ["gen", "auth"]),
    ];
    let mut wrong = Vec::new();
    for (generator, path, [right, other]) in cases {
        for (layer, expected) in [(right, 200), (other, 422)] {
            let parent = format!("{layer}:/{path}");
            let query = preview(generator, &[("seed", "7"), ("parent", &parent)]);
            let (status, html) = get(&editors, &query);
            let refused = html.contains("field `parent`: must be ");
            if status != expected || refused != (expected == 422) {
                wrong.push(format!("{generator} {parent}: {status}"));
            }
        }
        let form = page(&editors, &preview(generator, &[]));
        assert!(held(&form, "parent").starts_with(&format!("{right}:/")));
        // No output is shown before the form is sent, though it could be: every value is there.
        assert!(!text(&form).contains(&"Hash"), "{form}");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Whether the region has such a site is not looked up: any slot directly in one will do.
#[test]
fn the_parent_of_what_is_in_a_site_is_directly_in_a_region_of_a_body() {
    let editors = Editors::start(&demo());
    let setting = Setting::load(&demo()).unwrap();
    let ours = setting.generator_params();
    let show = |generator, parent| {
        let fields = [("seed", "7"), ("parent", parent)];
        get(&editors, &preview(generator, &fields))
    };
    let why = "field `parent`: must be the path ID of a site, in the layer gen, in a region of a \
               body with regions";
    let mut taken = Vec::new();
    for generator in ["site", "resident"] {
        for parent in [
            "gen:/a",
            "gen:/corrowan",
            "gen:/corrowan/dassery/tannerow/r0-3-4",
            "gen:/corrowan/dassery/tannerow/r0-3-4/site-0/x",
            "gen:/corrowan/dassery/tannerow/r9-0-0/site-0",
            // This body has no regions.
            "gen:/corrowan/dassery/outer-planet/r0-0-0/site-0",
        ] {
            let (status, html) = show(generator, parent);
            let shown = text(&html);
            let refused = status == 422 && shown[1..3] == ["Not run", why];
            if !refused || shown.contains(&"Hash") {
                taken.push(format!("{generator} {parent}: {status} {:?}", &shown[1..3]));
            }
        }
    }
    assert!(taken.is_empty(), "{taken:#?}");

    for parent in [
        "gen:/corrowan/dassery/tannerow/r0-3-4/site-0",
        "gen:/corrowan/dassery/tannerow/r0-3-4/site-1",
    ] {
        let settlement = Params::Site {
            kind: SiteKind::Settlement,
            params: ours.site.clone(),
        };
        let (content, hash) = made(7, parent, settlement);
        assert_hash(&show("site", parent).1, &hash);
        let Content::Site(buildings) = content else {
            panic!("{content:?}")
        };
        let params = Params::Resident {
            buildings: buildings.into_iter().map(|b| (b.id, b.kind)).collect(),
            params: ours.resident.clone(),
        };
        assert_hash(&show("resident", parent).1, &made(7, parent, params).1);
    }
}

#[test]
fn a_preview_in_a_site_says_how_to_see_whether_the_game_has_it() {
    let editors = Editors::start(&demo());
    let note = "<p>The form takes any ID of a site in a region. In the game there is such a site \
                only if <a href=\"/preview?generator=region\">the region generator</a> makes it \
                from the same seed and it is of the kind shown there. The game runs that generator \
                with the parameters that the preview of the region takes when you change none of \
                them.";
    // Before "Run", after it, and with a seed that is refused.
    for (seed, status) in [
        (&[][..], 200),
        (&[("seed", "7")], 200),
        (&[("seed", "")], 422),
    ] {
        for (generator, end) in [
            ("site", "</p>"),
            ("resident", " Only a settlement has residents.</p>"),
        ] {
            let html = get(&editors, &preview(generator, seed));
            assert_eq!(html.0, status, "{generator} {seed:?}: {}", html.1);
            let (above, _) = html.1.split_once("<form ").unwrap();
            let expected = format!("{note}{end}");
            assert!(above.contains(&expected), "{generator} {seed:?}: {above}");
        }
        for generator in ["terrain", "region"] {
            let (_, html) = get(&editors, &preview(generator, seed));
            assert!(!html.contains("any ID of a site"), "{html}");
            assert!(!html.contains("the region generator"), "{html}");
        }
    }
}

/// Each limit that the form states is written out here and tried against the core, with what is
/// beyond it. So a changed constant of the core shows, and a check that lets more through.
#[test]
fn the_form_states_the_ranges_that_the_core_takes() {
    let editors = Editors::start(&demo());
    let radius = Setting::load(&demo()).unwrap().body(PLANET).unwrap().radius;
    let shortest = radius / f64::from(1 << 20);
    let of_body = "a number from 0 to the radius of the body, in metres";
    let wave = "a number above 0, in metres. The radius of the body is at most 1048576 times this";
    let chance = "a number from 0 to 1";
    let share = "a number from 0 to 1. The four together are at most 1";
    let none = [
        ("params.settlement", "0.0"),
        ("params.ruin", "0.0"),
        ("params.cave", "0.0"),
        ("params.wild", "0.0"),
    ];
    let mut cases = vec![
        (
            "terrain",
            "params.amplitude",
            of_body,
            radius,
            radius * 1.01,
        ),
        (
            "terrain",
            "params.wavelength",
            wave,
            shortest,
            shortest * 0.99,
        ),
        (
            "terrain",
            "params.octaves",
            "a whole number from 0 to 32",
            32.0,
            33.0,
        ),
        (
            "resident",
            "params.residents",
            "a whole number from 0 to 1000",
            1000.0,
            1001.0,
        ),
        (
            "port",
            "params.ports",
            "a whole number from 0 to 31",
            31.0,
            32.0,
        ),
    ];
    cases.extend(none.map(|(field, _)| ("region", field, share, 1.0, 1.01)));
    let chances = ["building", "container", "item"].map(|of| format!("params.{of}_chance"));
    cases.extend(
        chances
            .iter()
            .map(|field| ("site", &field[..], chance, 1.0, 1.01)),
    );
    for (generator, field, what, most, beyond) in cases {
        let zero = if what == wave { 422 } else { 200 };
        for (value, expected) in [(most, 200), (beyond, 422), (0.0, zero), (-1.0, 422)] {
            let mut fields = vec![("seed", "7")];
            if generator == "region" {
                fields.extend(none.iter().filter(|(name, _)| *name != field));
            }
            let value = value.to_string();
            fields.push((field, &value));
            if generator == "terrain" {
                fields.push(("parent", PLANET));
            }
            let (status, html) = get(&editors, &preview(generator, &fields));
            assert!(text(&html).contains(&what), "{field}: {html}");
            assert_eq!(status, expected, "{field}={value}: {html}");
        }
    }
}

/// A setting with a realm that has as many cells of generated systems as a realm can have, and
/// before it one that has none.
fn stars(test: &str) -> (Directory, PathBuf) {
    let copy = Directory::new(test);
    fs::create_dir_all(copy.0.join("stars/records")).unwrap();
    let pack = "id = \"stars\"\nversion = \"0.1.0\"\n";
    fs::write(copy.0.join("stars/pack.toml"), pack).unwrap();
    let records = "[[realm]]\nid = \"auth:/bare\"\nname = \"Bare\"\n\n\
                   [[realm]]\nid = \"auth:/rim\"\nname = \"Rim\"\nsystem_grid = 4294967295\n\n\
                   [[generator_params]]\nid = \"galaxy\"\nparams.cell_size = 1.0e16\n";
    fs::write(copy.0.join("stars/records/world.toml"), records).unwrap();
    let setting = copy.0.join("setting.toml");
    fs::write(&setting, "id = \"stars\"\npacks = [\"stars\"]\n").unwrap();
    (copy, setting)
}

/// R4 of #276: whatever is typed and however many cells the realm has, one request computes the
/// system of one cell.
#[test]
fn a_preview_of_the_galaxy_shows_the_system_of_one_cell() {
    let (_copy, setting) = stars("preview-galaxy");
    let editors = Editors::start(&setting);
    let form = page(&editors, &preview("galaxy", &[]));
    assert_eq!(held(&form, "parent"), "auth:/rim");
    assert_eq!(held(&form, "cell"), "s0-0");
    assert_eq!(held(&form, "params.cell_size"), "1e16");

    let params = Params::Galaxy {
        grid: u32::MAX.try_into().unwrap(),
        cell: Cell {
            i: u32::MAX - 1,
            j: 7,
        },
        params: GalaxyParams { cell_size: 2e15 },
    };
    let fields = [
        ("seed", "18446744073709551615"),
        ("parent", "auth:/rim"),
        ("cell", "s4294967294-7"),
        ("params.cell_size", "2e15"),
    ];
    let html = page(&editors, &preview("galaxy", &fields));
    let (content, hash) = made(u64::MAX, "auth:/rim", params);
    assert_hash(&html, &hash);
    let Content::Galaxy(system) = content else {
        panic!("{content:?}")
    };
    let row = vec!["s4294967294-7".to_owned(), debug(&system.position)];
    assert_eq!(cells(&html), [row]);
    for (field, value) in fields {
        assert_eq!(held(&html, field), value);
    }
}

#[test]
fn a_preview_of_the_galaxy_refuses_what_is_no_cell_of_a_realm() {
    let (_copy, setting) = stars("preview-galaxy-refused");
    let editors = Editors::start(&setting);
    let parent = "field `parent`: must be the path ID of a realm with a system_grid";
    let cell = "field `cell`: must be the slot of a cell of the realm";
    let size = "a cell of a realm is above 0 and at most 1e18 m across";
    for (field, value, why) in [
        ("parent", "auth:/bare", parent),
        ("parent", "gen:/rim", parent),
        ("parent", "nowhere", parent),
        ("cell", "s4294967295-0", cell),
        ("cell", "r0-0-0", cell),
        ("params.cell_size", "0.0", size),
        ("params.cell_size", "1.1e18", size),
        (
            "params.cell_size",
            "inf",
            "field `params.cell_size`: must be",
        ),
    ] {
        let query = preview("galaxy", &[("seed", "7"), (field, value)]);
        let (status, html) = get(&editors, &query);
        assert_eq!(status, 422, "{field}={value}: {html}");
        let shown = text(&html);
        assert_eq!(shown[1], "Not run", "{html}");
        assert!(shown[2].starts_with(why), "{field}={value}: {}", shown[2]);
        assert!(!shown.contains(&"Hash"), "{html}");
        assert!(cells(&html).is_empty(), "{html}");
    }
    // The range that the form states, at its end.
    let query = preview("galaxy", &[("seed", "7"), ("params.cell_size", "1e18")]);
    let html = page(&editors, &query);
    let stated = "a number above 0 and at most 1e18, in metres";
    assert!(text(&html).contains(&stated), "{html}");
}

#[test]
fn a_setting_without_a_body_has_forms_with_no_parent() {
    let copy = Directory::new("preview-no-body");
    fs::create_dir(copy.0.join("empty")).unwrap();
    let pack = "id = \"empty\"\nversion = \"0.1.0\"\n";
    fs::write(copy.0.join("empty/pack.toml"), pack).unwrap();
    let setting = copy.0.join("setting.toml");
    fs::write(&setting, "id = \"empty\"\npacks = [\"empty\"]\n").unwrap();
    let editors = Editors::start(&setting);
    for generator in GeneratorSet::standard().iter() {
        let form = page(&editors, &preview(generator.name(), &[]));
        assert_eq!(held(&form, "parent"), "", "{form}");
    }
}

/// The demo has no body with an environment, so this is a setting with one, and with one
/// species of a pack. A body without one comes before it.
fn wild(test: &str) -> (Directory, PathBuf) {
    let copy = Directory::new(test);
    fs::create_dir_all(copy.0.join("pack/records")).unwrap();
    let pack = "id = \"pack\"\nversion = \"0.1.0\"\n";
    fs::write(copy.0.join("pack/pack.toml"), pack).unwrap();
    let records = r#"
[[realm]]
id = "auth:/rim"
name = "Rim"
[[system]]
id = "auth:/rim/lode"
name = "Lode"
[[body]]
id = "auth:/rim/lode/anvil"
name = "Anvil"
kind = "planet"
radius = 3_000_000.0
region_grid = 1000
environment = { pressure = 60_000.0, oxygen = 0.1, temperature = 240.0, radiation = 0.002, toxicity = 0.3 }
[[body]]
id = "auth:/rim/lode/adit"
name = "Adit"
kind = "moon"
radius = 500_000.0
region_grid = 100
[[species]]
id = "auth:/rim/lode/anvil/strider"
body_plan = "biped"
size = 1.5
diet = "meat"
behaviour = "pack-hunter"
speed = 6.0
density = 0.5
biomes = ["polar-lowland"]
proportions = [0.5, 0.5, 0.5]
colour = 0x336699
[[generator_params]]
id = "species"
params.species = 3
"#;
    fs::write(copy.0.join("pack/records/a.toml"), records).unwrap();
    let setting = copy.0.join("setting.toml");
    fs::write(&setting, "id = \"wild\"\npacks = [\"pack\"]\n").unwrap();
    (copy, setting)
}

const ANVIL: &str = "auth:/rim/lode/anvil";

/// The environment of [`ANVIL`], with this many species slots.
fn anvil(species: u32) -> Params {
    Params::Species {
        environment: Environment {
            pressure: 60_000.0,
            oxygen: 0.1,
            temperature: 240.0,
            radiation: 0.002,
            toxicity: 0.3,
        },
        params: SpeciesParams { species },
    }
}

#[test]
fn a_preview_of_species_shows_the_biomes_and_species_of_a_body() {
    let (_copy, setting) = wild("preview-species");
    let editors = Editors::start(&setting);
    let form = page(&editors, &preview("species", &[]));
    // The first body that can have wildlife, and what the packs set.
    assert_eq!(held(&form, "parent"), ANVIL);
    assert_eq!(held(&form, "params.species"), "3");
    assert!(form.contains("a whole number from 0 to 32"), "{form}");

    for (fields, count) in [
        (&[("seed", "7")][..], 3),
        // What is typed reaches the generator, up to its bound.
        (&[("seed", "11"), ("params.species", "32")], 32),
    ] {
        let seed = fields[0].1.parse().unwrap();
        let (Content::Species(wildlife), hash) = made(seed, ANVIL, anvil(count)) else {
            panic!("no species")
        };
        let html = page(&editors, &preview("species", fields));
        assert_hash(&html, &hash);
        let biomes: Vec<_> = wildlife
            .biomes
            .iter()
            .map(|biome| {
                vec![
                    biome.kind.name().to_owned(),
                    format!("{:?}", biome.temperature),
                ]
            })
            .collect();
        assert_eq!(rows_below(&html, "Biomes"), biomes);
        let rows: Vec<_> = wildlife
            .species
            .iter()
            .map(|one| {
                let biomes: Vec<_> = one.biomes.iter().map(|b| b.name()).collect();
                vec![
                    one.id.slot().to_owned(),
                    one.body_plan.name().to_owned(),
                    debug(&[one.size]),
                    one.diet.name().to_owned(),
                    one.behaviour.name().to_owned(),
                    debug(&[one.speed]),
                    debug(&[one.density]),
                    biomes.join(", "),
                    debug(&one.proportions),
                    format!("#{:06x}", one.colour),
                ]
            })
            .collect();
        assert_eq!(rows.len(), count as usize);
        assert_eq!(rows_below(&html, "Species"), rows);
    }

    let outside = "the path ID of a body with an environment and regions";
    for (field, value, why) in [
        ("params.species", "33", "at most 32 species slots, not 33"),
        ("params.species", "many", "a whole number from 0 to 32"),
        ("parent", "auth:/rim/lode/adit", outside),
        ("parent", "gen:/rim/lode/anvil", outside),
        ("parent", "nowhere", outside),
    ] {
        let fields = [("seed", "7"), (field, value)];
        let (status, html) = get(&editors, &preview("species", &fields));
        let shown = text(&html);
        assert_eq!((status, shown[1]), (422, "Not run"), "{html}");
        assert!(shown[2].contains(why), "{field}={value}: {}", shown[2]);
        assert!(!shown.contains(&"Hash"), "{html}");
    }
}

#[test]
fn a_species_record_is_listed() {
    let (_copy, setting) = wild("species-listed");
    let editors = Editors::start(&setting);
    let pack = page(&editors, "/pack?id=pack");
    let strider = "auth:/rim/lode/anvil/strider";
    assert!(section(&pack, "species").contains(strider), "{pack}");
    let record = page(&editors, &format!("/record?type=species&id={strider}"));
    let fields: Vec<_> = cells(&record)
        .into_iter()
        .map(|row| row[0].clone())
        .collect();
    let mut expected = RecordType::Species.field_paths(strider);
    expected.sort_unstable();
    assert_eq!(fields, expected);
}

// -- the saves ----------------------------------------------------------------

impl Saves {
    /// On the demo.
    fn start(test: &str) -> Self {
        Self::on(test, &demo())
    }
}

fn new_game() -> Core {
    new_game_of(&demo())
}

fn links(html: &str) -> Vec<String> {
    let (_, main) = html.split_once("<main>").unwrap();
    let links = main.split("href=\"").skip(1);
    links
        .map(|link| plain(link.split('"').next().unwrap()))
        .collect()
}

/// Nothing ever writes into it, so who opens it to read waits for good.
fn pipe(path: &Path) {
    assert!(Command::new("mkfifo").arg(path).status().unwrap().success());
}

#[test]
fn the_saves_are_the_files_of_their_directory() {
    let saves = Saves::start("saves-list");
    let list = || get(&saves.editors, "/saves");
    let (status, html) = list();
    assert_eq!(status, 200, "{html}");
    assert!(text(&html).contains(&"There is no file in it."), "{html}");

    let odd = "<i>&\"'%2F.jsonl";
    for name in ["b.jsonl", "a.jsonl", odd] {
        fs::write(saves.saves.join(name), new_game().save().unwrap()).unwrap();
    }
    // None of these is a file of this directory.
    fs::create_dir(saves.saves.join("c.jsonl")).unwrap();
    symlink("a.jsonl", saves.saves.join("d.jsonl")).unwrap();
    pipe(&saves.saves.join("e.jsonl"));
    // Nor can a request have this name.
    let name = OsStr::from_bytes(b"f\xff.jsonl");
    fs::write(saves.saves.join(name), "").unwrap();

    let (_, html) = list();
    let shown = text(&html);
    let names: Vec<_> = shown[shown.len() - 3..]
        .iter()
        .map(|name| plain(name))
        .collect();
    assert_eq!(names, [odd, "a.jsonl", "b.jsonl"]);
    assert!(!html.contains("<i>") && !html.contains("d.jsonl"), "{html}");
    let links = links(&html);
    assert_eq!(links.len(), 3);
    for (link, name) in links.iter().zip(names) {
        let title = format!("Save {name}");
        assert_eq!(plain(text(&page(&saves.editors, link))[0]), title);
    }

    fs::remove_dir_all(&saves.saves).unwrap();
    for path in ["/saves", "/save?name=a.jsonl"] {
        let (status, html) = get(&saves.editors, path);
        assert_eq!(status, 500, "{html}");
        assert!(html.contains("No such file"), "{html}");
    }
}

#[test]
fn without_a_directory_the_page_of_the_saves_says_how_to_give_one() {
    let editors = Editors::start(&demo());
    let html = page(&editors, "/saves");
    assert!(html.contains("--saves &lt;directory&gt;"), "{html}");
    assert_eq!(get(&editors, "/save?name=a.jsonl").0, 404);
}

/// #118: a name from a request never becomes a part of a path.
#[test]
fn only_a_file_in_the_directory_of_the_saves_is_opened() {
    let saves = Saves::start("saves-outside");
    let outside = saves.copy.0.join("outside.jsonl");
    // Whoever opens it gives no answer.
    pipe(&outside);
    pipe(&saves.saves.join("pipe"));
    fs::create_dir(saves.saves.join("directory")).unwrap();
    symlink("../outside.jsonl", saves.saves.join("link")).unwrap();
    fs::write(saves.saves.join("in.jsonl"), new_game().save().unwrap()).unwrap();
    page(&saves.editors, "/save?name=in.jsonl");

    let nowhere = get(&saves.editors, "/save?name=nowhere");
    assert_eq!(nowhere.0, 404);
    let absolute = outside.to_str().unwrap();
    let inside = saves.saves.join("in.jsonl");
    for name in [
        "..%2Foutside.jsonl",
        "../outside.jsonl",
        "%2e%2e%2foutside.jsonl",
        "..%252Foutside.jsonl",
        ".%2F..%2Foutside.jsonl",
        "directory%2F..%2F..%2Foutside.jsonl",
        absolute,
        &absolute.replace('/', "%2F"),
        // Not even another way to write a name that is there.
        ".%2Fin.jsonl",
        "directory%2F..%2Fin.jsonl",
        "in.jsonl%2F",
        "in.jsonl%00",
        inside.to_str().unwrap(),
        "directory",
        "link",
        "pipe",
        ".",
        "..",
        "",
    ] {
        let answer = get(&saves.editors, &format!("/save?name={name}"));
        assert_eq!(answer, nowhere, "{name}");
    }
    assert_eq!(get(&saves.editors, "/save"), nowhere);
}

#[test]
fn the_page_of_a_save_has_its_lines_and_its_markets() {
    let saves = Saves::on("save-lines", &one_market());
    let game = a_game(&one_market());
    let save = text_of(game.save().unwrap());
    let html = saves.page_of(&save);
    let lines: Vec<Value> = save
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let shown = |heading: &str| rows_below(&html, heading);

    let header = lines[0].as_object().unwrap();
    for name in ["setting", "seed", "time", "generators", "packs"] {
        let value = &header[name];
        let value = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned);
        assert!(
            shown("Header").contains(&vec![name.to_owned(), value]),
            "{name}"
        );
    }
    assert_eq!(shown("Header").len(), header.len());
    assert_eq!(text(&html)[0], "Save one");
    assert!(
        section(&html, "Load report").contains("No difference"),
        "{html}"
    );

    // A name with one value to it reads `rule: market`.
    let entities = shown("Stored entities");
    let stored: Vec<_> = lines.iter().filter_map(|line| line.get("entity")).collect();
    assert_eq!(entities.len(), stored.len());
    for (row, entity) in entities.iter().zip(stored) {
        assert_eq!(
            row[..2],
            [&entity["id"], &entity["kind"]].map(|text| text.as_str().unwrap())
        );
    }
    let kinds: BTreeSet<_> = entities.iter().map(|row| &row[1][..]).collect();
    let expected = BTreeSet::from(["demand", "item", "market", "player"]);
    assert_eq!(kinds, expected);
    let shift = entities.iter().find(|row| row[1] == "demand").unwrap();
    let percent = &lines.last_chunk::<3>().unwrap()[0]["fact"]["kind"]["fallback_shift"]["percent"];
    assert_eq!(shift[2], format!("percent: {percent}"));
    let player = entities.iter().find(|row| row[1] == "player").unwrap();
    let place = game.player().position.coordinates[0];
    assert!(player[2].starts_with("position: {"), "{player:?}");
    assert!(player[2].contains(&place.to_string()), "{player:?}");

    let facts = shown("Fact log");
    assert_eq!(facts.len(), game.facts().len());
    let starts = [
        ("player", "waited: duration: 432000"),
        ("rule: market", "markets: [{\"id\":\""),
        ("rule: market", "markets: [{\"id\":\""),
        ("player", &format!("took: item: {DEPOT}/dropped-kit")),
        ("player", "moved: to: {"),
        ("player", "dropped: {"),
        ("player", &format!("consulted: market: {DEPOT}/market")),
        ("rule: narrator-fallback", "fallback_shift: {\"market\":\""),
        ("player", "waited: duration: 216000"),
        ("rule: market", "markets: [{\"id\":\""),
    ];
    assert_eq!(facts.len(), starts.len());
    for (at, (row, (cause, kind))) in facts.iter().zip(starts).enumerate() {
        let time = game.facts()[at].time().0;
        assert_eq!(row[..3], [&at.to_string(), &time.to_string(), cause]);
        assert!(row[3].starts_with(kind), "{row:?}");
    }

    let markets = state(&game);
    assert!(!markets.is_empty());
    assert_eq!(shown("Macro state"), markets);
}

#[test]
fn a_save_that_does_not_load_says_why_and_shows_none_of_its_lines() {
    let saves = Saves::start("save-broken");
    let save = text_of(new_game().save().unwrap());
    let other = save.replacen("\"setting\":\"demo\"", "\"setting\":\"<b>other</b>\"", 1);
    let cut = save.trim_end();
    let fact = "{\"fact\":{\"seq\":0,\"time\":0,\"cause\":\"player\",\"kind\":{\"sung\":{}}}}\n";
    for (save, why) in [
        ("", "does not end with the end of a line"),
        ("no save\n", "line 1: "),
        (cut, "does not end with the end of a line"),
        (
            &other,
            "the save has the setting \"<b>other</b>\", and here it is \"demo\"",
        ),
        (&format!("{save}{fact}"), "unknown variant `sung`"),
    ] {
        let html = saves.page_of(save);
        let shown = text(&html);
        assert_eq!(shown[..2], ["Save one", "The save does not load"], "{html}");
        assert_eq!(shown.len(), 3, "{html}");
        assert!(plain(shown[2]).contains(why), "{html}");
        assert!(!html.contains("<b>"), "{html}");
    }
}

/// A web page can ask for any save whose name it knows, so the size of the file is no bound.
#[test]
fn a_file_longer_than_any_save_is_not_read_to_its_end() {
    let saves = Directory::new("save-long");
    let file = fs::File::create(saves.0.join("long")).unwrap();
    // It takes no room on the disk.
    file.set_len(1 << 40).unwrap();
    // Editors that read on cannot take more memory than this: 4 GiB of addresses, here in KiB.
    // This page takes 0.8 GiB, and that of a save of 254 MiB took 2.2 GiB.
    let script = r#"ulimit -v 4194304 && exec "$0" "$@""#;
    let mut limited = Command::new("sh");
    limited.args(["-c", script, PROGRAM, "--setting"]);
    limited.arg(demo()).arg("--saves").arg(&saves.0);
    let editors = Editors::run(&mut limited).expect("the editors start");
    let html = page(&editors, "/save?name=long");
    let why = format!("the save has more than {} MiB", MOST_BYTES >> 20);
    assert_eq!(text(&html)[1..], ["The save does not load", &why]);
}

#[test]
fn the_load_report_has_a_line_for_each_difference() {
    let saves = Saves::start("save-report");
    let game = a_game(&demo());
    let item = format!("{DEPOT}/dropped-kit");
    let save = text_of(game.save().unwrap());
    let report = |change: &dyn Fn(&mut Value), texts: &[(&str, &str)]| {
        let (header, rest) = save.split_once('\n').unwrap();
        let mut header: Value = serde_json::from_str(header).unwrap();
        change(&mut header);
        let mut save = format!("{header}\n{rest}");
        for (old, new) in texts {
            assert!(save.contains(old), "{old}");
            save = save.replace(old, new);
        }
        let html = saves.page_of(&save);
        let report = format!("<main>{}", section(&html, "Load report"));
        plain(&text(&report).join("\n"))
    };
    let changed = report(
        &|header| {
            header["generators"]["terrain"] = 9.into();
            header["generators"]["<i>rivers</i>"] = 2.into();
            header["generators"].as_object_mut().unwrap().remove("site");
        },
        &[],
    );
    let ours = |name: &str| {
        let set = GeneratorSet::standard();
        set.iter().find(|g| g.name() == name).unwrap().version()
    };
    let expected = [
        "generator `<i>rivers</i>`: version 2 in the save, none here".to_owned(),
        format!(
            "generator `site`: none in the save, version {} here",
            ours("site")
        ),
        format!(
            "generator `terrain`: version 9 in the save, version {} here",
            ours("terrain")
        ),
    ];
    assert_eq!(changed, expected.join("\n"));

    let versions = [0, 1].map(|at| game.setting().packs()[at].manifest.version);
    let changed = report(
        &|header| {
            header["packs"][0]["hash"] = "0123456789abcdef".into();
            header["packs"][1]["version"] = "0.0.1".into();
            let mut gone = header["packs"][0].clone();
            gone["id"] = format!("<b>\u{202e}{}", "x".repeat(5_000)).into();
            header["packs"].as_array_mut().unwrap().insert(0, gone);
        },
        &[],
    );
    let lines: Vec<_> = changed.lines().collect();
    // A name has any length and any character, so it is cut, and its control characters show.
    assert!(
        lines[0].starts_with("pack `<b>\\u{202e}xxx"),
        "{}",
        lines[0]
    );
    let end = format!(
        "xxx... [cut]`: version {} in the save, none here",
        versions[0]
    );
    assert!(lines[0].ends_with(&end), "{}", lines[0]);
    assert!(lines[0].len() < 400, "{}", lines[0].len());
    let expected = [
        format!(
            "pack `demo`: version {} in both, with other files",
            versions[0]
        ),
        format!(
            "pack `demo-addon`: version 0.0.1 in the save, version {} here",
            versions[1]
        ),
    ];
    assert_eq!(lines[1..], expected);

    let changed = report(
        &|header| _ = header["packs"].as_array_mut().unwrap().pop(),
        &[],
    );
    let expected = format!(
        "pack `demo-addon`: none in the save, version {} here",
        versions[1]
    );
    assert_eq!(changed, expected);
    let changed = report(
        &|header| header["packs"].as_array_mut().unwrap().reverse(),
        &[],
    );
    let expected =
        "the order of the packs: `demo-addon`, `demo` in the save, `demo`, `demo-addon` here";
    assert_eq!(changed, expected);

    let (player, other) = ("auth:/corrowan/player", "auth:/corrowan/somebody");
    let changed = report(&|_| (), &[(player, other)]);
    let expected =
        format!("the player: {other} in the save, {player} here. The game keeps {other}");
    assert_eq!(changed, expected);
    let (shed, gone) = (format!("\"parent\":\"{DEPOT}\""), format!("{DEPOT}/gone"));
    let changed = report(&|_| (), &[(&shed, &format!("\"parent\":\"{gone}\""))]);
    let expected = format!("item {item}: was in {gone}, which is not here. It is now in {DEPOT}");
    assert_eq!(changed, expected);
    let lost = "auth:/corrowan/dassery/lost";
    let bodies = (
        format!("\"body\":\"{PLANET}\""),
        format!("\"body\":\"{lost}\""),
    );
    let changed = report(&|_| (), &[(&bodies.0, &bodies.1)]);
    let expected = [
        format!("the player is on {lost}, which is no body with regions here"),
        format!("item {item}: was in {DEPOT}, on a body that is not here. It is only in the save"),
    ];
    assert_eq!(changed, expected.join("\n"));
}

#[test]
fn the_pages_of_the_tools_are_for_no_frame_and_take_no_post() {
    let saves = Saves::start("tools-server");
    fs::write(saves.saves.join("one"), new_game().save().unwrap()).unwrap();
    let host = host(&saves.editors);
    let (to, origin) = (format!("Host: {host}"), format!("Origin: http://{host}"));
    for path in [
        "/preview",
        "/preview?generator=terrain&seed=7",
        "/saves",
        "/save?name=one",
        "/forward?save=one&ticks=1",
    ] {
        let answer = send(&saves.editors, &[&format!("GET {path} HTTP/1.1"), &to]);
        assert_status(&answer, 200);
        let policy = "\r\nContent-Security-Policy: frame-ancestors 'none'\r\n";
        assert!(answer.contains(policy), "{answer}");
        let post = format!("POST {path} HTTP/1.1");
        let post = [&post, &to[..], &origin, "Content-Length: 0"];
        assert_status(&send(&saves.editors, &post), 405);
    }
}

#[test]
fn a_wrong_directory_of_saves_on_the_command_line_is_refused() {
    let demo = demo();
    let demo = demo.to_str().unwrap();
    for arguments in [&["--setting", demo, "--saves"][..], &["--saves", demo]] {
        let arguments: Vec<_> = arguments.iter().map(|text| text.as_ref()).collect();
        let started = Editors::launch(&arguments);
        assert_eq!(started.err(), Some(Some(2)), "{arguments:?}");
    }
}

/// The longest wait of the core, in macro ticks.
const MOST_TICKS: u64 = MOST_WAIT.0 / HOUR;

/// The seq, the time and the cause of these facts, as a page shows them.
fn starts(facts: &[Fact]) -> Vec<Vec<String>> {
    let cause = |cause: &Cause| match cause {
        Cause::Rule(rule) => format!("rule: {rule}"),
        _ => "player".to_owned(),
    };
    let start = |fact: &Fact| {
        vec![
            fact.seq().to_string(),
            fact.time().0.to_string(),
            cause(fact.cause()),
        ]
    };
    facts.iter().map(start).collect()
}

/// The good, the stock and the price of each market.
fn state(game: &Core) -> Vec<[String; 4]> {
    let ids = game.setting().records(RecordType::Market);
    let state = ids.map(|(id, _)| {
        let market = game.market(&id.parse().unwrap()).unwrap();
        let (stock, price) = (market.stock.to_string(), market.price.to_string());
        [id.to_owned(), market.good, stock, price]
    });
    state.collect()
}

/// A3: a run forward leaves the save as it is.
#[test]
fn a_run_forward_shows_what_it_adds_and_writes_nothing() {
    let saves = Saves::on("forward", &one_market());
    let mut half = new_game_of(&one_market());
    let duration = GameTime(HOUR / 2);
    half.command(GameCommand::Wait { duration }).unwrap();
    let mut long = new_game_of(&one_market());
    wait(&mut long, 2);
    // Its provider never answers, so its consult is still open.
    let mut open = new_game_of(&one_market());
    let silent = FakeProvider::from_transcript(r#"[{"reply":"never"}]"#).unwrap();
    open.set_provider(Some(Box::new(silent)));
    consult(&mut open);
    // Where the logs before and after differ: the wait of the first save becomes longer, and the
    // others get a fact of their own.
    for (mut game, ticks, from) in [
        (half, 1, 0),
        (long, 24, 3),
        (a_game(&one_market()), 5, 10),
        (open, 1, 1),
    ] {
        let save = game.save().unwrap();
        fs::write(saves.saves.join("one"), &save).unwrap();
        let before = state(&game);
        let html = page(&saves.editors, &format!("/forward?save=one&ticks={ticks}"));
        wait(&mut game, ticks);

        let what = "It shows what would change by itself in the next hours: the markets at each \
                    macro tick, and the outcome of a consult that is still open.";
        assert!(section(&html, "Run forward").contains(what), "{html}");
        let added = rows_below(&html, "Facts added");
        let shown: Vec<_> = added.iter().map(|row| row[..3].to_vec()).collect();
        assert_eq!(shown, starts(&game.facts()[from..]));
        // Only the last game has a consult to end.
        let ended = shown.iter().any(|row| row[2] == "rule: narrator-fallback");
        assert_eq!(ended, from == 1, "{shown:?}");
        let line = text_of(game.save().unwrap());
        let line = line.lines().last().unwrap();
        let line: Value = serde_json::from_str(line).unwrap();
        let changed = &line["fact"]["kind"]["markets"];
        assert_eq!(added.last().unwrap()[3], format!("markets: {changed}"));
        let longer = html.contains("makes that fact longer");
        assert_eq!(longer, from == 0, "{html}");

        let after = state(&game);
        assert_ne!(before, after);
        let both = before.iter().zip(&after).map(|(old, new)| {
            [&old[0], &old[1], &old[2], &new[2], &old[3], &new[3]]
                .map(String::clone)
                .to_vec()
        });
        assert_eq!(rows_below(&html, "Macro state"), both.collect::<Vec<_>>());
        assert!(!html.contains("No rule changed anything"), "{html}");

        assert_eq!(fs::read(saves.saves.join("one")).unwrap(), save);
        assert_eq!(fs::read_dir(&saves.saves).unwrap().count(), 1);
    }
}

#[test]
fn a_run_forward_of_too_many_ticks_or_none_is_refused() {
    let saves = Saves::start("forward-refused");
    let html = saves.page_of(new_game().save().unwrap());
    let limit = format!("a whole number from 1 to {MOST_TICKS}");
    assert!(section(&html, "Run forward").contains(&limit), "{html}");

    // The last one is so many that the number of time units starts again from 0.
    let around = u64::MAX / HOUR + 1;
    for ticks in [
        "",
        "0",
        "-1",
        "1.5",
        "one",
        "%3Ci%3E",
        &(MOST_TICKS + 1).to_string(),
        "99999999999999999999999",
        &around.to_string(),
    ] {
        let path = format!("/forward?save=one&ticks={ticks}");
        let (status, html) = get(&saves.editors, &path);
        assert_eq!(status, 422, "{ticks}: {html}");
        assert!(section(&html, "Not run").contains(&limit), "{html}");
        assert!(
            !html.contains("Facts added") && !html.contains("<i>"),
            "{html}"
        );
        assert_eq!(
            plain(&held(&html, "ticks")),
            ticks.replace("%3C", "<").replace("%3E", ">")
        );
    }
    assert_eq!(get(&saves.editors, "/forward?save=one").0, 422);

    let html = page(
        &saves.editors,
        &format!("/forward?save=one&ticks={MOST_TICKS}"),
    );
    let last = rows_below(&html, "Facts added").pop().unwrap();
    assert_eq!(last[1], (MOST_TICKS * HOUR).to_string());
}

#[test]
fn a_run_forward_in_which_no_rule_changes_anything_says_so() {
    let saves = Saves::on("forward-rest", &one_market());
    let mut game = new_game_of(&one_market());
    // Until the stock is used up, and with it the last thing that a tick changes. The fixture
    // needs two of these waits at most.
    let mut last = Vec::new();
    for _ in 0..10 {
        last = state(&game);
        wait(&mut game, MOST_TICKS);
    }
    assert_eq!(
        last,
        state(&game),
        "the market of the fixture does not come to rest"
    );
    fs::write(saves.saves.join("one"), game.save().unwrap()).unwrap();
    let html = page(&saves.editors, "/forward?save=one&ticks=3");
    assert!(html.contains("No rule changed anything"), "{html}");
    let markets = rows_below(&html, "Macro state");
    assert_eq!(markets.len(), last.len());
    for (row, [id, good, stock, price]) in markets.iter().zip(&last) {
        assert_eq!(
            row[..],
            [id, good, stock, stock, price, price].map(|text| text.clone())
        );
    }
    let added = rows_below(&html, "Facts added");
    assert!(added.iter().all(|row| row[2] == "player"), "{added:?}");
    assert_eq!(added.len(), 1);
}

#[test]
fn a_save_that_cannot_run_forward_says_why() {
    let saves = Saves::start("forward-none");
    fs::write(saves.copy.0.join("outside"), new_game().save().unwrap()).unwrap();
    for name in ["nowhere", "..%2Foutside", "."] {
        let answer = get(&saves.editors, &format!("/forward?save={name}&ticks=1"));
        assert_eq!(answer.0, 404, "{name}");
    }
    assert_eq!(get(&saves.editors, "/forward?ticks=1").0, 404);

    saves.page_of("no save\n");
    let html = page(&saves.editors, "/forward?save=one&ticks=1");
    assert_eq!(text(&html)[1], "The save does not load");

    // A game near the end of its time: the core refuses the wait.
    let mut game = new_game();
    let duration = GameTime(HOUR / 2);
    game.command(GameCommand::Wait { duration }).unwrap();
    let save = text_of(game.save().unwrap());
    let save = save.replace(&format!(":{}", HOUR / 2), &format!(":{}", u64::MAX - 1));
    let html = saves.page_of(save);
    assert!(html.contains("<h2>Fact log</h2>"), "{html}");
    let (status, html) = get(&saves.editors, "/forward?save=one&ticks=1");
    assert_eq!(status, 422, "{html}");
    assert!(
        section(&html, "Not run").contains("the clock cannot count so far"),
        "{html}"
    );
}

#[test]
fn the_environment_of_a_body_is_shown_and_changed() {
    let copy = Directory::new("body-environment");
    let mut cp = Command::new("cp");
    let from = fixture("environment").with_file_name(".");
    assert!(
        cp.arg("-r")
            .args([&from, &copy.0])
            .status()
            .unwrap()
            .success()
    );
    let file = copy.0.join("pack/records/world.toml");
    let before = fs::read_to_string(&file).unwrap();
    let editors = Editors::start(&copy.0.join("setting.toml"));
    let body = "type=body&id=auth:/place/system/planet";
    let has = |row: [&str; 3]| {
        let html = page(&editors, &format!("/record?{body}"));
        assert!(
            text(&html).windows(3).any(|cells| cells == row),
            "{row:?}: {html}"
        );
    };
    for (field, value) in [
        ("environment.pressure", "101325.0"),
        ("environment.oxygen", "0.21"),
        ("environment.temperature", "288.0"),
        ("environment.radiation", "0.0"),
        ("environment.toxicity", "0.0"),
    ] {
        has([field, value, "pack"]);
    }

    let edit = format!("/edit?pack=pack&{body}");
    let change = [("environment.temperature", "250.0")];
    assert_saved(&post(&editors, &edit, &form(&change)));
    let after = before.replace("temperature = 288.0", "temperature = 250.0");
    assert_ne!(after, before);
    assert_eq!(fs::read_to_string(&file).unwrap(), after);
    has(["environment.temperature", "250.0", "pack"]);
}

#[test]
fn ships_and_module_kinds_are_listed_and_a_module_kind_is_changed() {
    let (copy, setting) = Directory::with_demo("module-kind");
    let editors = Editors::start(&setting);
    let pack = page(&editors, "/pack?id=demo");
    assert!(section(&pack, "ship").contains("auth:/corrowan/tallow-wren"));
    assert!(section(&pack, "module_kind").contains("heavy-engine"));

    let file = copy.0.join("packs/demo/records/ship.toml");
    let before = fs::read_to_string(&file).unwrap();
    let kind = "type=module_kind&id=heavy-engine";
    let change = [("joins", "[\"front\", \"top\"]")];
    let edit = format!("/edit?pack=demo&{kind}");
    assert_saved(&post(&editors, &edit, &form(&change)));

    let after = fs::read_to_string(&file).unwrap();
    let changed: Vec<_> = before
        .lines()
        .zip(after.lines())
        .filter(|(old, new)| old != new)
        .map(|(_, new)| new)
        .collect();
    assert_eq!(changed, ["joins = [\"front\", \"top\"]"]);
    assert_eq!(before.lines().count(), after.lines().count());
    let html = page(&editors, &format!("/record?{kind}"));
    let row = ["joins", "[&quot;front&quot;, &quot;top&quot;]", "demo"];
    assert!(text(&html).windows(3).any(|cells| cells == row), "{html}");
}

// -- generated systems (#290) --------------------------------------------------------------

/// The form starts at a generated system, in the layer in which the game has it, and says that
/// it looks none up. No system of a pack has generated bodies.
#[test]
fn the_parent_of_a_system_is_in_the_layer_gen() {
    let (_copy, setting) = stars("preview-system-parent");
    let editors = Editors::start(&setting);
    let form = page(&editors, &preview("system", &[]));
    // The first realm that has generated systems, though another comes before it.
    assert_eq!(held(&form, "parent"), "gen:/rim/s0-0");
    let note = "The form does not look up whether the game has this system.";
    assert!(form.contains(note), "{form}");
    for (parent, expected) in [
        ("gen:/rim/s0-0", 200),
        ("auth:/rim/s0-0", 422),
        ("auth:/corrowan/dassery", 422),
    ] {
        let query = preview("system", &[("seed", "7"), ("parent", parent)]);
        let (status, html) = get(&editors, &query);
        assert_eq!(status, expected, "{parent}: {html}");
        let why = "field `parent`: must be the path ID of a system, in the layer gen";
        assert_eq!(html.contains(why), expected == 422, "{parent}: {html}");
    }
}

/// R2 of #290: the terrain and the regions of a generated body, which no record has. And of
/// #379, its species, and of #289, its port slots.
#[test]
fn the_preview_takes_a_generated_body_as_the_parent() {
    let (_copy, setting) = stars("preview-generated-body");
    let editors = Editors::start(&setting);
    let ours = Setting::load(&setting).unwrap();
    let params = Params::System {
        params: ours.generator_params().system.clone(),
    };
    let (Content::System(bodies), _) = made(7, "gen:/rim/s0-0", params) else {
        panic!("no bodies")
    };
    // The last one: at seed 8 its slot is empty.
    let body = bodies
        .iter()
        .rev()
        .find(|b| b.region_grid.is_some())
        .unwrap();
    let shape = Body {
        radius: body.radius,
        region_grid: body.region_grid.unwrap(),
    };
    let parent = body.id.to_string();
    let region = format!("{parent}/r0-0-0");
    let terrain = Params::Terrain {
        body: shape,
        params: ours.generator_params().terrain.clone(),
    };
    let sites = Params::Region {
        body: shape,
        params: ours.generator_params().region.clone(),
    };
    let ports = Params::Port {
        body: shape,
        params: ours.generator_params().port.clone(),
    };
    for (generator, parent, params) in [
        ("terrain", &parent, terrain),
        ("port", &parent, ports),
        ("region", &region, sites),
    ] {
        let fields = [("seed", "7"), ("parent", parent.as_str())];
        let html = page(&editors, &preview(generator, &fields));
        assert_hash(&html, &made(7, parent, params).1);
    }
    let site = format!("{region}/site-0");
    for generator in ["site", "resident"] {
        let fields = [("seed", "7"), ("parent", site.as_str())];
        page(&editors, &preview(generator, &fields));
    }
    // Issue 379: the species of a generated body, in the environment that `system` gives it. The
    // bodies of this system include one that has species and one that has none.
    let params = Params::System {
        params: ours.generator_params().system.clone(),
    };
    let (Content::System(wild), _) = made(7, "gen:/rim/s1-1", params) else {
        panic!("no bodies")
    };
    let mut with_species = [false; 2];
    for body in wild.iter().filter(|b| b.region_grid.is_some()) {
        let parent = body.id.to_string();
        let species = Params::Species {
            environment: body.environment,
            params: ours.generator_params().species.clone(),
        };
        let (Content::Species(wildlife), hash) = made(7, &parent, species) else {
            panic!("no species")
        };
        let fields = [("seed", "7"), ("parent", parent.as_str())];
        let html = page(&editors, &preview("species", &fields));
        assert_hash(&html, &hash);
        assert_eq!(rows_below(&html, "Species").len(), wildlife.species.len());
        with_species[usize::from(!wildlife.species.is_empty())] = true;
    }
    assert_eq!(with_species, [true; 2]);

    // A body of another seed, a slot that no body fills, and a star, which has no regions.
    let auth = parent.replacen("gen:", "auth:", 1);
    for generator in ["terrain", "species", "port"] {
        for (seed, parent) in [
            ("8", parent.as_str()),
            ("7", "gen:/rim/s0-0/planet-9"),
            ("7", "gen:/rim/s0-0/star"),
            // No pack has this body, so the game has it in the layer gen only.
            ("7", &auth),
        ] {
            let fields = [("seed", seed), ("parent", parent)];
            let (status, html) = get(&editors, &preview(generator, &fields));
            assert_eq!(status, 422, "{generator} {seed} {parent}: {html}");
        }
    }
}

/// Regions of a generated moon and planet of the demo in which a game of seed 7 has other kinds of
/// sites than the setting's chances give.
const MOON_REGION: &str = "gen:/corrowan/s3-4/planet-1-moon-1/r0-0-0";
const PLANET_REGION: &str = "gen:/corrowan/s3-4/planet-2/r1-2-2";

const CHANCES: [&str; 4] = [
    "params.settlement",
    "params.ruin",
    "params.cave",
    "params.wild",
];

/// The kind of each site in the table of a preview of a region, by its slot.
fn kinds(html: &str) -> BTreeMap<String, String> {
    let rows = cells(html).into_iter();
    rows.map(|row| (row[0].clone(), row[1].clone())).collect()
}

/// The kind of each site that the game has in a region, by its slot.
fn sites_of(game: &Core, region: &str) -> BTreeMap<String, String> {
    let sites = game.contents(&region.parse().unwrap()).unwrap();
    let sites = sites.into_iter().filter_map(|made| match made.kind {
        EntityKind::Site(kind) => Some((made.id.slot().to_owned(), kind.name().to_owned())),
        _ => None,
    });
    sites.collect()
}

/// What a browser sends of the form on a page when nothing in it is touched.
fn sent(html: &str) -> Vec<(String, String)> {
    let (_, rest) = html.split_once("<form ").unwrap();
    let (fields, _) = rest.split_once("</form>").unwrap();
    let inputs = fields.split("<input ").skip(1);
    let part = |input: &str, name: &str| {
        let (_, rest) = input.split_once(&format!("{name}=\"")).unwrap();
        plain(rest.split('"').next().unwrap())
    };
    inputs
        .map(|input| (part(input, "name"), part(input, "value")))
        .collect()
}

/// The page that a browser gets when these fields are changed in the form on `html` and it is sent.
#[track_caller]
fn send_form(editors: &Editors, html: &str, changed: &[(&str, &str)]) -> (u16, String) {
    let mut fields = sent(html);
    for (name, value) in changed {
        let field = fields.iter_mut().find(|(field, _)| field == name);
        field.unwrap_or_else(|| panic!("no field {name}: {html}")).1 = value.to_string();
    }
    let fields: Vec<_> = fields.iter().map(|(n, v)| (&n[..], &v[..])).collect();
    get(editors, &format!("/preview?{}", form(&fields)))
}

/// Issue 441, A1. The expected sites are those of a game of the seed.
#[test]
fn a_preview_of_a_region_of_a_generated_body_has_the_sites_of_the_game() {
    let editors = Editors::start(&demo());
    let setting = Setting::load(&demo()).unwrap();
    let game = new_game();
    for region in [MOON_REGION, PLANET_REGION] {
        let fields = [("seed", "7"), ("parent", region)];
        let html = page(&editors, &preview("region", &fields));
        assert_eq!(kinds(&html), sites_of(&game, region), "{region}");

        // With the setting's chances there would be another kind.
        let (body, _) = region.rsplit_once('/').unwrap();
        let body = setting.body_in_game(&GeneratorSet::standard(), 7, &body.parse().unwrap());
        let params = Params::Region {
            body: body.unwrap().unwrap(),
            params: setting.generator_params().region.clone(),
        };
        let (Content::Region(sites), _) = made(7, region, params) else {
            panic!("no sites")
        };
        let theirs = sites.iter().map(|site| {
            let kind = site.kind.name().to_owned();
            (site.id.slot().to_owned(), kind)
        });
        assert_ne!(kinds(&html), theirs.collect(), "{region}");
        let says = "for a generated body with the chances that the game uses there";
        assert!(html.contains(says), "{html}");
    }
    let terrain = page(&editors, &preview("terrain", &[]));
    assert!(!terrain.contains("for a generated body"), "{terrain}");
}

/// Issue 441: a browser sends every field, so a chance that comes back as the form filled it in by
/// itself is not a typed one.
#[test]
fn the_sent_form_shows_the_sites_of_the_game_when_only_the_seed_and_the_parent_are_changed() {
    let editors = Editors::start(&demo());
    let game = new_game();
    let opened = page(&editors, &preview("region", &[]));
    // It starts on a body of a pack, as before.
    let ours = Setting::load(&demo()).unwrap();
    let ours = &ours.generator_params().region;
    let ours = [ours.settlement, ours.ruin, ours.cave, ours.wild].map(|c| format!("{c:?}"));
    assert_eq!(CHANCES.map(|chance| held(&opened, chance)), ours);
    // Beside each chance the form holds, hidden, what it filled it with.
    for chance in CHANCES {
        let filled = held(&opened, &format!("filled.{chance}"));
        assert_eq!(filled, held(&opened, chance), "{chance}");
    }

    let changed = [("seed", "7"), ("parent", MOON_REGION)];
    let (status, moon) = send_form(&editors, &opened, &changed);
    assert_eq!(status, 200, "{moon}");
    assert_eq!(kinds(&moon), sites_of(&game, MOON_REGION));

    // Only the seed: the chances of that seed's body.
    let (status, six) = send_form(&editors, &moon, &[("seed", "6")]);
    assert_eq!(status, 200, "{six}");
    let of_six = Core::new_game(Setting::load(&demo()).unwrap(), 6).unwrap();
    assert_eq!(kinds(&six), sites_of(&of_six, MOON_REGION));
    assert_ne!(
        held(&six, "params.settlement"),
        held(&moon, "params.settlement")
    );

    // From one generated body to another, and back to one of a pack.
    let (status, planet) = send_form(&editors, &moon, &[("parent", PLANET_REGION)]);
    assert_eq!(status, 200, "{planet}");
    assert_eq!(kinds(&planet), sites_of(&game, PLANET_REGION));
    let pack = held(&opened, "parent");
    let (status, back) = send_form(&editors, &planet, &[("parent", &pack)]);
    assert_eq!(status, 200, "{back}");
    assert_eq!(CHANCES.map(|chance| held(&back, chance)), ours);

    // With a parent that is wrong the form has the setting's, and then the body's again.
    let (status, wrong) = send_form(&editors, &moon, &[("parent", "nowhere")]);
    assert_eq!(status, 422, "{wrong}");
    assert_eq!(CHANCES.map(|chance| held(&wrong, chance)), ours);
    let (status, html) = send_form(&editors, &wrong, &[("parent", MOON_REGION)]);
    assert_eq!(status, 200, "{html}");
    assert_eq!(kinds(&html), sites_of(&game, MOON_REGION));
}

/// Issue 441, R2.
#[test]
fn a_typed_chance_wins_on_a_generated_body_and_stays_when_the_form_is_sent_again() {
    let editors = Editors::start(&demo());
    let setting = Setting::load(&demo()).unwrap();
    let body = "gen:/corrowan/s3-4/planet-1-moon-1".parse().unwrap();
    let body = setting.body_in_game(&GeneratorSet::standard(), 7, &body);
    let body = body.unwrap().unwrap();
    // The hash of what the generator makes there with the chances that a form holds.
    let hash = |html: &str| {
        let [settlement, ruin, cave, wild] =
            CHANCES.map(|chance| held(html, chance).parse().unwrap());
        let params = RegionParams {
            settlement,
            ruin,
            cave,
            wild,
        };
        made(7, MOON_REGION, Params::Region { body, params }).1
    };
    let fields = [("seed", "7"), ("parent", MOON_REGION)];
    let moon = page(&editors, &preview("region", &fields));
    let bodys = CHANCES.map(|chance| held(&moon, chance));

    let typed = [("params.settlement", "0.3")];
    let (status, html) = send_form(&editors, &moon, &typed);
    assert_eq!(status, 200, "{html}");
    let mut expected = bodys.clone();
    expected[0] = "0.3".to_owned();
    assert_eq!(CHANCES.map(|chance| held(&html, chance)), expected);
    assert_hash(&html, &hash(&html));
    let (status, again) = send_form(&editors, &html, &[]);
    assert_eq!(status, 200, "{again}");
    assert_eq!(CHANCES.map(|chance| held(&again, chance)), expected);
    assert_hash(&again, &hash(&html));

    // On another body the typed one stays, and the others are that body's.
    let (status, planet) = send_form(&editors, &again, &[("parent", PLANET_REGION)]);
    assert_eq!(status, 200, "{planet}");
    let of_planet = [("seed", "7"), ("parent", PLANET_REGION)];
    let fresh = page(&editors, &preview("region", &of_planet));
    let mut expected = CHANCES.map(|chance| held(&fresh, chance));
    expected[0] = "0.3".to_owned();
    assert_eq!(CHANCES.map(|chance| held(&planet, chance)), expected);

    // A URL that does not say what a form was filled with is taken as typed, also where it has
    // the setting's value.
    let ours = format!("{:?}", setting.generator_params().region.settlement);
    assert_ne!(ours, bodys[0]);
    let fields = [&fields[..], &[("params.settlement", &ours[..])]].concat();
    let html = page(&editors, &preview("region", &fields));
    assert_eq!(held(&html, "params.settlement"), ours);
    assert_hash(&html, &hash(&html));

    // The text counts, not the number: the game's own, written otherwise, is typed.
    let written = format!("{}0", bodys[0]);
    let changed = [
        ("params.settlement", &written[..]),
        ("parent", PLANET_REGION),
    ];
    let (status, html) = send_form(&editors, &moon, &changed);
    assert_eq!(status, 200, "{html}");
    assert_eq!(held(&html, "params.settlement"), written);
}
