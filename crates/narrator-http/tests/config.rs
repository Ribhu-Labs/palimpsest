//! `narrator.toml`: what it can say, and what is said of a mistake. The rules are in
//! `docs/adr/0013-http-narrator-provider.md`. Nothing here makes a provider: the default endpoint
//! is a real model on some machines.

use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{self, Command},
    sync::mpsc,
    thread,
    time::Duration,
};

use palimpsest_narrator_http::Config;

const DEFAULTS: &str = r#"
endpoint = "http://127.0.0.1:8000/v1"
model = ""
timeout_ms = 20000
max_completion_tokens = 512
"#;

fn parse(text: &str) -> Config {
    toml::from_str(text).unwrap_or_else(|error| panic!("{error}"))
}

/// A path of this test and this run, because both can overlap with others.
fn scratch(end: &str) -> PathBuf {
    let test = thread::current();
    let name = format!("{}-{}.{end}", test.name().unwrap(), process::id());
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// What is said of a file with this text, without the path. The file is gone afterwards.
fn mistake(text: &str) -> String {
    let path = scratch("toml");
    fs::write(&path, text).unwrap();
    let loaded = Config::load(&path);
    fs::remove_file(&path).unwrap();
    let error = loaded.expect_err(text);
    let path = path.display().to_string();
    assert!(error.contains(&path), "{error:?} does not name the file");
    error.replace(&path, "")
}

#[test]
fn a_field_that_is_not_there_has_its_default() {
    assert_eq!(parse(""), parse(DEFAULTS));
    let other = [
        "endpoint = \"http://10.0.0.1:1/v1\"",
        "model = \"local\"",
        "timeout_ms = 1",
        "max_completion_tokens = 1",
    ];
    for text in other {
        assert_ne!(parse(text), parse(""), "{text}");
    }
}

#[test]
fn the_file_of_the_demo_has_the_default_endpoint_and_no_model() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/demo/narrator.toml");
    assert_eq!(Config::load(&demo), Ok(parse(DEFAULTS)));
    let text = fs::read_to_string(demo).unwrap();
    // Said there, so that a player finds what to change.
    assert!(text.contains("\nendpoint = \"http://127.0.0.1:8000/v1\"\n"));
}

#[test]
fn a_slash_at_the_end_of_the_endpoint_changes_nothing() {
    let slash = parse("endpoint = \"http://127.0.0.1:8000/v1/\"");
    assert_eq!(slash, parse(DEFAULTS));
}

#[test]
fn an_https_endpoint_is_refused_and_the_message_says_so() {
    for endpoint in ["https://127.0.0.1:8000/v1", "HTTPS://127.0.0.1/v1"] {
        let error = mistake(&format!("endpoint = \"{endpoint}\""));
        assert!(error.contains("https is not supported"), "{error}");
        assert!(error.contains("endpoint"), "{error}");
    }
}

#[test]
fn an_endpoint_has_a_host_and_can_have_a_port_and_a_path() {
    for endpoint in [
        "http://host",
        "HTTP://host/v1",
        "http://127.0.0.1/v1/",
        "http://[::1]/v1",
        "http://[::1]:8000/v1",
        "http://host:1/v1",
        "http://host:65535/a/@b",
    ] {
        parse(&format!("endpoint = \"{endpoint}\""));
    }
}

#[test]
fn an_endpoint_that_could_lead_elsewhere_is_refused() {
    let refused = [
        // No host.
        "http://",
        "http:///v1",
        "http://:1/v1",
        "http://[]:1/v1",
        // No port from 1 to 65535.
        "http://host:/v1",
        "http://[::1]:/v1",
        "http://host:0/v1",
        "http://host:65536/v1",
        "http://host:99999/v1",
        "http://host:abc/v1",
        "http://host:80a/v1",
        "http://host:+80/v1",
        "http://host:-1/v1",
        "http://[::1]80/v1",
        // Credentials.
        "http://user:password@host/v1",
        "http://user@host:1/v1",
        "http://:password@host/v1",
        "http://@host/v1",
        "http://host@host/v1",
        "http://host:1@host/v1",
        // A path is added at the end.
        "http://host/v1?a=b",
        "http://host/v1?",
        "http://host/v1#a",
        "http://host#",
        // No `http`.
        "ftp://host/v1",
        "host:1",
        "host",
        "",
    ];
    let text = |endpoint: &&str| format!("endpoint = \"{endpoint}\"");
    let taken = |endpoint: &&str| toml::from_str::<Config>(&text(endpoint)).is_ok();
    let wrong: Vec<_> = refused.into_iter().filter(taken).collect();
    assert!(wrong.is_empty(), "taken: {wrong:?}");
    for endpoint in refused {
        let error = mistake(&text(&endpoint));
        assert!(
            error.contains("line 1: endpoint: not an address"),
            "{error}"
        );
    }
}

/// What a file says can be a password, also in the wrong place.
#[test]
fn an_error_quotes_neither_a_line_nor_an_address_nor_a_model() {
    let cases = [
        "api_key = \"31337\"",
        "api_key = 31337",
        "[headers]\nkey = \"31337\"",
        "endpoint = \"http://user:31337@host/v1\"",
        "endpoint = \"https://user:31337@host/v1\"",
        "endpoint = \"http://host:31337a/v1\"",
        "endpoint = \"http://user:31337@host/v1",
        "endpoint = http://user:31337@host/v1",
        "endpoint = 31337",
        "endpoint = 31337.5",
        "endpoint = [\"31337\"]",
        "model = 31337",
        "model = \"31337",
        "model = \"a\" 31337",
        "timeout_ms = \"31337\"",
        "timeout_ms = \"31337, expected 31337\"",
        "timeout_ms = 31337.5",
        "timeout_ms = 31337x",
        "timeout_ms = [\"31337\"]",
        "timeout_ms = 3133731337313373133731337",
        "max_completion_tokens = \"31337\"",
        "max_completion_tokens = 31337000000",
        "31337",
    ];
    let errors = cases.map(|text| mistake(&format!("# A comment.\n{text}\n")));
    let quoted: Vec<_> = errors
        .iter()
        .filter(|error| error.contains("31337"))
        .collect();
    assert!(quoted.is_empty(), "{quoted:#?}");
    for error in errors {
        assert!(error.contains("line 2: "), "{error}");
    }
}

#[test]
fn a_mistake_names_the_file_and_the_field() {
    let cases = [
        ("endpoint = \"127.0.0.1:8000\"", "endpoint", "http://"),
        ("endpoint = 8000", "endpoint", "string"),
        ("model = 1", "model", "string"),
        ("timeout_ms = 0", "timeout_ms", "nonzero"),
        ("\"timeout_ms\" = 0", "timeout_ms", "nonzero"),
        ("timeout_ms = -1", "timeout_ms", "nonzero"),
        ("timeout_ms = \"1\"", "timeout_ms", "nonzero"),
        (
            "max_completion_tokens = 0",
            "max_completion_tokens",
            "nonzero",
        ),
        (
            "max_completion_tokens = 1.5",
            "max_completion_tokens",
            "nonzero",
        ),
        ("model = \"x", "model", "string"),
        ("api_key = \"x\"", "api_key", "unknown field"),
    ];
    for (text, field, reason) in cases {
        let error = mistake(&format!("# A comment.\n{text}\n"));
        assert!(error.contains("line 2: "), "{text}: {error}");
        assert!(error.contains(field), "{text}: {error}");
        assert!(error.contains(reason), "{text}: {error}");
    }
    mistake("not TOML");
}

#[test]
fn the_deepest_file_gives_an_error_and_does_not_overflow_the_stack() {
    let check = || {
        // `toml` allows 80 parts in a key.
        let keys = ["a"; 80].join(".");
        let nested = |tables| {
            let open = format!("{{{keys} = ");
            format!("{}1{}", open.repeat(tables), "}".repeat(tables))
        };
        let error = mistake(&format!("[{keys}]\n{keys} = {}", nested(80)));
        assert!(error.contains("unknown field `a`"), "{error}");
        let error = mistake(&format!("model = {}", nested(80)));
        assert!(error.contains("line 1: model: "), "{error}");
        // One more is too deep for `toml`.
        let error = mistake(&format!("model = {}", nested(81)));
        assert!(error.contains("recursion"), "{error}");
    };
    // An overflow ends the process, so no assertion shows it. This is the stack that Rust gives a
    // thread, whatever RUST_MIN_STACK says.
    let thread = thread::Builder::new().name("deepest".to_owned());
    let thread = thread.stack_size(2 << 20).spawn(check);
    thread.unwrap().join().unwrap();
}

#[test]
fn no_more_of_a_file_is_read_than_the_bound() {
    const MOST: usize = 64 << 10;
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("bound-{}.toml", process::id()));
    fs::write(&path, "#".repeat(MOST)).unwrap();
    assert_eq!(Config::load(&path), Ok(parse("")));
    let error = mistake(&"#".repeat(MOST + 1));
    assert!(error.contains("more than 64 KiB"), "{error}");
    // 1 TiB, as a hole: a bound that is asked after all is read needs the memory for it.
    let file = fs::File::create(&path).unwrap();
    file.set_len(1 << 40).unwrap();
    let error = Config::load(&path);
    fs::remove_file(&path).unwrap();
    assert!(error.unwrap_err().contains("more than 64 KiB"));
}

#[test]
fn a_file_that_is_not_there_is_named() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-such-narrator.toml");
    let error = Config::load(&path).unwrap_err();
    assert!(error.contains("no-such-narrator.toml"), "{error}");
}

#[test]
fn a_fifo_is_refused_and_so_is_a_link_to_one() {
    let (fifo, link) = (scratch("fifo"), scratch("link"));
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    symlink(&fifo, &link).unwrap();
    for path in [&fifo, &link] {
        // Nobody opens the FIFO to write, so opening it to read would wait: hence the bound.
        let (sender, receiver) = mpsc::channel();
        let loaded = path.clone();
        thread::spawn(move || sender.send(Config::load(&loaded)));
        let loaded = receiver.recv_timeout(Duration::from_secs(10));
        let refused = format!("{}: is not a regular file", path.display());
        assert_eq!(loaded.expect("the load gave no answer"), Err(refused));
    }
    fs::remove_file(link).unwrap();
    fs::remove_file(fifo).unwrap();
}

#[test]
fn a_directory_is_refused() {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let refused = format!("{}: is not a regular file", directory.display());
    assert_eq!(Config::load(directory), Err(refused));
}

#[test]
fn a_link_to_a_regular_file_is_read() {
    let (file, link) = (scratch("toml"), scratch("link"));
    fs::write(&file, "model = \"linked\"").unwrap();
    symlink(&file, &link).unwrap();
    let loaded = Config::load(&link);
    fs::remove_file(link).unwrap();
    fs::remove_file(file).unwrap();
    assert_eq!(loaded, Ok(parse("model = \"linked\"")));
}

/// What is said of a file that is `{key} = 1`, where the key names no field.
fn unknown(key: &str) -> String {
    mistake(&format!("{key} = 1"))
}

/// The message that is expected for it, with the name as it is to be shown.
fn said_of(name: &str) -> String {
    let fields = "`endpoint`, `model`, `timeout_ms`, `max_completion_tokens`";
    format!(": line 1: unknown field `{name}`, expected one of {fields}")
}

/// A message can have the name of an unknown field, which is text of the file.
#[test]
fn what_could_turn_break_or_hide_a_line_is_escaped_in_a_name() {
    // The name as the file has it in a basic string, and as the message is to show it.
    let cases = [
        (r"a\nMoney 99\u202E", r"a\nMoney 99\u{202e}"),
        (r"a\rb", r"a\rb"),
        (r"a\u001Bb", r"a\u{1b}b"),
        (r"a\u200Bb", r"a\u{200b}b"),
        (r"a\u2066b", r"a\u{2066}b"),
        (r"a\uFEFFb", r"a\u{feff}b"),
        // A combining accent too, though it can be seen.
        (r"e\u0301", r"e\u{301}"),
    ];
    for (written, shown) in cases {
        assert_eq!(unknown(&format!("\"{written}\"")), said_of(shown));
    }
}

#[test]
fn an_ordinary_message_reads_as_before() {
    assert_eq!(unknown("api_key"), said_of("api_key"));
    let accents = "clé-für-Straße";
    assert_eq!(unknown(&format!("\"{accents}\"")), said_of(accents));
    let quotes = unknown(r#""a \"b\" 'c' `d` \\e""#);
    assert_eq!(quotes, said_of(r#"a "b" 'c' `d` \e"#));
    // A message of the TOML parser, which has a `"` and a `\` in it.
    let error = mistake(r#"model = "\q""#);
    let expected = r#"`b`, `e`, `f`, `n`, `r`, `\`, `"`, `x`, `u`, `U`"#;
    let reason = format!("missing escaped value, expected {expected}");
    assert_eq!(error, format!(": line 1: model: {reason}"));
}
