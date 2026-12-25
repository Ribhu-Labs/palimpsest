//! The provider against a server of the test: what it asks, what it takes as an answer, and what it
//! does when requests overlap. The rules are in `docs/adr/0013-http-narrator-provider.md`.

use std::{
    env,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use palimpsest_core::narrator::{Answer, Provider, Request};
use palimpsest_narrator_http::HttpProvider;
use serde_json::json;

#[allow(dead_code)]
#[path = "support/server.rs"]
mod server;

use server::{Exchange, LIMIT, Server, completion, refusing};

/// How long a test looks for a request that may not come. A slow machine can hide one that comes
/// later, and cannot make a test red.
const QUIET: Duration = Duration::from_millis(300);

/// The provider for this endpoint, with these lines of `narrator.toml` besides.
fn provider(endpoint: &str, more: &str) -> HttpProvider {
    let config = toml::from_str(&format!("endpoint = \"{endpoint}\"\n{more}")).unwrap();
    HttpProvider::new(config).unwrap()
}

/// With a model, so that the first request is for a completion.
fn with_model(server: &Server) -> HttpProvider {
    provider(&server.endpoint(), "model = \"local\"")
}

fn request(consult: u64) -> Request {
    Request {
        consult,
        system: "You are a voice.".to_owned(),
        prompt: format!("News, please: {consult}."),
        schema: json!({"type": "object", "properties": {"b": {}, "a": {}}}),
    }
}

fn answer(provider: &mut HttpProvider) -> Answer {
    let start = Instant::now();
    loop {
        if let Some(answer) = provider.poll() {
            return answer;
        }
        assert!(start.elapsed() < LIMIT, "no answer came");
        thread::sleep(Duration::from_millis(1));
    }
}

/// The next answer is an error of this consult, and its text has this in it.
fn fails(provider: &mut HttpProvider, consult: u64, reason: &str) {
    let answer = answer(provider);
    assert_eq!(answer.consult, consult);
    let error = answer.result.unwrap_err();
    assert!(error.contains(reason), "{error:?} has no {reason:?}");
}

fn says(consult: u64, text: &str) -> Answer {
    Answer {
        consult,
        result: Ok(text.to_owned()),
    }
}

/// The consult that the request is for, from its prompt.
fn is_for(exchange: &Exchange, consult: u64) -> bool {
    let prompt = &exchange.json()["messages"][1]["content"];
    *prompt == *request(consult).prompt
}

#[test]
fn a_request_has_what_the_core_asks_and_the_configuration_and_no_more() {
    let server = Server::start();
    let mut provider = with_model(&server);
    provider.submit(request(3)).unwrap();
    let exchange = server.next();
    let expected = json!({
        "model": "local",
        "messages": [
            {"role": "system", "content": "You are a voice."},
            {"role": "user", "content": "News, please: 3."},
        ],
        "max_completion_tokens": 512,
        "temperature": 0,
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": "proposal", "schema": request(3).schema},
        },
    });
    assert_eq!(exchange.json(), expected);
    let headers = exchange.headers.iter();
    let headers: Vec<_> = headers
        .map(|(name, value)| (&name[..], &value[..]))
        .collect();
    let (host, length) = (
        server.address().to_string(),
        exchange.body.len().to_string(),
    );
    let expected = [
        ("accept", "*/*"),
        ("content-length", &length[..]),
        ("content-type", "application/json; charset=utf-8"),
        ("host", &host[..]),
        ("user-agent", "ureq/3.6.0"),
    ];
    assert_eq!(headers, expected);
}

#[test]
fn an_answer_is_the_text_of_the_first_choice_with_the_number_of_the_consult_once() {
    let server = Server::start();
    let mut provider = with_model(&server);
    for consult in [5, 8] {
        provider.submit(request(consult)).unwrap();
        let exchange = server.next();
        assert_eq!(provider.poll(), None);
        // Whether it is a proposal is for the core to say.
        exchange.answer(200, &completion(" not JSON\n"));
        assert_eq!(answer(&mut provider), says(consult, " not JSON\n"));
        assert_eq!(provider.poll(), None);
    }
}

#[test]
fn what_is_no_answer_is_an_error() {
    let server = Server::start();
    let mut provider = with_model(&server);
    let valid = completion("x");
    let choice = |message, finish_reason| {
        json!({"choices": [{"message": message, "finish_reason": finish_reason}]}).to_string()
    };
    let cases = [
        (500, valid.clone(), "status 500"),
        (404, valid.clone(), "status 404"),
        (201, valid.clone(), "status 201"),
        (200, "<html>".to_owned(), "json"),
        (200, format!("{valid}}}"), "json"),
        (200, "{}".to_owned(), "no text"),
        (200, r#"{"choices": []}"#.to_owned(), "no text"),
        (200, choice(json!({}), "stop"), "no text"),
        (200, choice(json!({"content": null}), "stop"), "no text"),
        (200, choice(json!({"content": ["x"]}), "stop"), "no text"),
        (200, choice(json!({"content": "x"}), "length"), "cut off"),
    ];
    for (consult, (status, body, reason)) in (1..).zip(cases) {
        provider.submit(request(consult)).unwrap();
        server.next().answer(status, &body);
        fails(&mut provider, consult, reason);
    }

    // The connection ends in the middle, and there is none.
    provider.submit(request(20)).unwrap();
    server
        .next()
        .send("HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\n{");
    fails(&mut provider, 20, "");
    let (_taken, refusing) = refusing();
    let mut provider = self::provider(&refusing, "model = \"local\"");
    provider.submit(request(21)).unwrap();
    fails(&mut provider, 21, "refused");
}

#[test]
fn a_redirect_is_not_followed() {
    let (server, other) = (Server::start(), Server::start());
    let mut provider = with_model(&server);
    for (consult, status) in [(1, 302), (2, 307), (3, 308)] {
        provider.submit(request(consult)).unwrap();
        let location = format!("{}/chat/completions", other.endpoint());
        server.next().send(&format!(
            "HTTP/1.1 {status} Test\r\nlocation: {location}\r\ncontent-length: 0\r\n\r\n"
        ));
        fails(&mut provider, consult, &format!("status {status}"));
        // The request is over, so nothing more can come.
        assert!(other.within(Duration::ZERO).is_none());
    }
}

#[test]
fn the_body_of_an_answer_has_a_limit() {
    let server = Server::start();
    let mut provider = with_model(&server);
    let mut body = completion("x");
    body += &" ".repeat((1 << 20) - body.len());
    provider.submit(request(1)).unwrap();
    server.next().answer(200, &body);
    assert_eq!(answer(&mut provider), says(1, "x"));

    body.push(' ');
    provider.submit(request(2)).unwrap();
    server.next().answer(200, &body);
    fails(&mut provider, 2, "larger");
    // It does not say how long it is.
    provider.submit(request(3)).unwrap();
    server.next().send(&format!(
        "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{body}"
    ));
    fails(&mut provider, 3, "larger");
}

#[test]
fn without_a_model_the_first_one_listed_is_used_and_asked_for_once() {
    let server = Server::start();
    for more in ["", "model = \"\""] {
        let mut provider = provider(&server.endpoint(), more);
        provider.submit(request(1)).unwrap();
        let exchange = server.next();
        assert_eq!(exchange.method, "GET");
        assert_eq!(exchange.path, "/v1/models");
        assert_eq!(exchange.body, "");
        let names: Vec<_> = exchange.headers.keys().collect();
        assert_eq!(names, ["accept", "host", "user-agent"]);
        exchange.answer(
            200,
            r#"{"object": "list", "data": [{"id": "one"}, {"id": "two"}]}"#,
        );
        for consult in [1, 2] {
            let exchange = server.next();
            assert_eq!(exchange.method, "POST");
            assert_eq!(exchange.json()["model"], "one");
            exchange.answer(200, &completion("x"));
            assert_eq!(answer(&mut provider), says(consult, "x"));
            if consult == 1 {
                provider.submit(request(2)).unwrap();
            }
        }
    }
}

#[test]
fn without_a_list_of_models_the_request_fails_and_the_next_one_asks_again() {
    let server = Server::start();
    let mut provider = provider(&server.endpoint(), "");
    let list = r#"{"data": [{"id": "one"}]}"#;
    let cases = [
        (500, list, "status 500"),
        (200, "<html>", "json"),
        (200, "{}", "no model"),
        (200, r#"{"data": []}"#, "no model"),
        (200, r#"{"data": [{"id": 1}]}"#, "no model"),
    ];
    for (consult, (status, body, reason)) in (1..).zip(cases) {
        provider.submit(request(consult)).unwrap();
        let exchange = server.next();
        assert_eq!(exchange.path, "/v1/models");
        exchange.answer(status, body);
        fails(&mut provider, consult, reason);
    }
    provider.submit(request(9)).unwrap();
    server.next().answer(200, list);
    assert!(is_for(&server.next(), 9));
}

#[test]
fn there_is_no_connection_before_the_first_request() {
    let server = Server::start();
    let mut provider = provider(&server.endpoint(), "");
    assert!(server.within(QUIET).is_none());
    provider.submit(request(1)).unwrap();
    assert_eq!(server.next().path, "/v1/models");
}

#[test]
fn the_time_limit_covers_all_that_a_request_causes() {
    let server = Server::start();
    let start = Instant::now();
    let mut provider = provider(&server.endpoint(), "timeout_ms = 3000");
    provider.submit(request(1)).unwrap();
    let models = server.next();
    thread::sleep(Duration::from_millis(1500));
    models.answer(200, r#"{"data": [{"id": "one"}]}"#);
    let exchange = server.next();
    // It begins an answer, and never ends it.
    exchange.send("HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\n{");
    fails(&mut provider, 1, "timeout");
    let time = start.elapsed();
    assert!(time >= Duration::from_millis(3000), "{time:?}");
    // With a limit of its own the second request would end at 4.5 s.
    assert!(time < Duration::from_millis(4200), "{time:?}");
}

#[test]
fn the_time_that_a_request_waits_counts_too() {
    let server = Server::start();
    let more = "model = \"local\"\ntimeout_ms = 3000";
    let mut provider = provider(&server.endpoint(), more);
    provider.submit(request(1)).unwrap();
    let _first = server.next();
    thread::sleep(Duration::from_millis(1000));
    provider.submit(request(2)).unwrap();
    let start = Instant::now();
    fails(&mut provider, 1, "timeout");
    let _second = server.next();
    fails(&mut provider, 2, "timeout");
    let time = start.elapsed();
    assert!(time >= Duration::from_millis(3000), "{time:?}");
    // It waits 2 s for the first one. With 3 s after that it would end at 5 s.
    assert!(time < Duration::from_millis(4200), "{time:?}");
}

#[test]
fn of_the_requests_that_wait_only_the_newest_is_sent() {
    let server = Server::start();
    let mut provider = with_model(&server);
    provider.submit(request(1)).unwrap();
    let first = server.next();
    for consult in [2, 3, 4] {
        provider.submit(request(consult)).unwrap();
    }
    first.answer(200, &completion("first"));
    let last = server.next();
    assert!(is_for(&last, 4));
    last.answer(200, &completion("last"));
    assert_eq!(answer(&mut provider), says(1, "first"));
    assert_eq!(answer(&mut provider), says(4, "last"));
    assert!(server.within(QUIET).is_none());
    assert_eq!(provider.poll(), None);
}

#[test]
fn dropping_the_provider_does_not_wait_and_sends_nothing_more() {
    let server = Server::start();
    let mut provider = with_model(&server);
    provider.submit(request(1)).unwrap();
    let open = server.next();
    provider.submit(request(2)).unwrap();
    let start = Instant::now();
    drop(provider);
    // The server still holds the request, which has 20 s.
    assert!(start.elapsed() < Duration::from_secs(5));
    open.answer(200, &completion("x"));
    assert!(server.within(QUIET).is_none());
}

/// The variable is for a process of its own, which is this test again with the endpoint in
/// [`ENDPOINT`].
#[test]
fn a_proxy_of_the_environment_is_not_used() {
    const ENDPOINT: &str = "PALIMPSEST_TEST_ENDPOINT";
    if let Ok(endpoint) = env::var(ENDPOINT) {
        let mut provider = provider(&endpoint, "model = \"local\"");
        provider.submit(request(1)).unwrap();
        assert_eq!(answer(&mut provider), says(1, "x"));
        return;
    }
    let (server, proxy) = (Server::start(), Server::start());
    let mut again = Command::new(env::current_exe().unwrap());
    again.args(["--exact", "a_proxy_of_the_environment_is_not_used"]);
    again.env(ENDPOINT, server.endpoint());
    again.env_remove("NO_PROXY").env_remove("no_proxy");
    for name in ["ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"] {
        again.env(name, format!("http://{}", proxy.address()));
    }
    let mut again = again.spawn().unwrap();
    let start = Instant::now();
    let exchange = loop {
        assert!(proxy.within(Duration::ZERO).is_none(), "it asked the proxy");
        assert!(start.elapsed() < LIMIT, "it asked nobody");
        if let Some(exchange) = server.within(Duration::from_millis(10)) {
            break exchange;
        }
    };
    exchange.answer(200, &completion("x"));
    assert!(again.wait().unwrap().success());
}
