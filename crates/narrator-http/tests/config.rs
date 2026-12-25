//! `narrator.toml`: what it can say, and what is said of a mistake. The rules are in
//! `docs/adr/0013-http-narrator-provider.md`. Nothing here makes a provider: the default endpoint
//! is a real model on some machines.

use std::{fs, path::Path, process, thread};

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

/// What is said of a file with this text. The file is gone afterwards.
fn mistake(text: &str) -> String {
    // Of this test and this run, because both can overlap with others.
    let test = thread::current();
    let name = format!("{}-{}.toml", test.name().unwrap(), process::id());
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, text).unwrap();
    let loaded = Config::load(&path);
    fs::remove_file(&path).unwrap();
    let error = loaded.expect_err(text);
    let path = path.display().to_string();
    assert!(error.contains(&path), "{error:?} does not name the file");
    error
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
fn a_mistake_names_the_file_and_the_field() {
    let cases = [
        ("endpoint = \"127.0.0.1:8000\"", "endpoint", "http://"),
        ("endpoint = \"\"", "endpoint", "http://"),
        ("endpoint = \"ftp://127.0.0.1/v1\"", "endpoint", "http://"),
        ("endpoint = \"http:///v1\"", "endpoint", "http://"),
        (
            "endpoint = \"http://127.0.0.1/v1?a=b\"",
            "endpoint",
            "http://",
        ),
        (
            "endpoint = \"http://127.0.0.1/v1#a\"",
            "endpoint",
            "http://",
        ),
        ("endpoint = 8000", "endpoint", "string"),
        ("model = 1", "model", "string"),
        ("timeout_ms = 0", "timeout_ms", "nonzero"),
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
        ("api_key = \"x\"", "api_key", "unknown field"),
    ];
    for (text, field, reason) in cases {
        let error = mistake(&format!("# A comment.\n{text}\n"));
        assert!(error.contains(field), "{text}: {error}");
        assert!(error.contains(reason), "{text}: {error}");
    }
    mistake("not TOML");
}

#[test]
fn a_file_that_is_not_there_is_named() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-such-narrator.toml");
    let error = Config::load(&path).unwrap_err();
    assert!(error.contains("no-such-narrator.toml"), "{error}");
}
