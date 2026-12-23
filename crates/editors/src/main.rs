//! The editors: a local web app for GMs and modders. It shows what the core computes
//! and has no rules of its own
//! (`docs/adr/0014-editors-front-end-and-browser-test.md`).

mod pages;

use std::{
    env,
    ffi::OsString,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
    thread,
};

use tiny_http::{Header, Method, Request, Response, Server};

const USAGE: &str = "usage: palimpsest-editors --setting <setting.toml> [--port <n>]";

/// The longest body of a request, in bytes.
const MOST_BODY: usize = 1 << 20;

fn main() -> ExitCode {
    let Some((setting, port)) = arguments(env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    // Never another address: the editors have no login.
    let server = match Server::http((Ipv4Addr::LOCALHOST, port)) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("palimpsest-editors: cannot listen on port {port}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let host = server.server_addr().to_string();
    println!("http://{host}/");

    let shared = Arc::new((setting, host));
    for request in server.incoming_requests() {
        let shared = shared.clone();
        // `tiny_http` reads what is left of a body when the request is dropped. In a
        // thread, a client that never sends it holds up only itself.
        thread::spawn(move || answer(request, &shared.0, &shared.1));
    }
    eprintln!("palimpsest-editors: cannot accept connections any more");
    ExitCode::FAILURE
}

/// The setting's file and the port. Port 0 takes a free one.
fn arguments(mut arguments: impl Iterator<Item = OsString>) -> Option<(PathBuf, u16)> {
    let (mut setting, mut port) = (None, 0);
    while let Some(name) = arguments.next() {
        let value = arguments.next()?;
        match name.to_str()? {
            "--setting" => setting = Some(value.into()),
            "--port" => port = value.to_str()?.parse().ok()?,
            _ => return None,
        }
    }
    Some((setting?, port))
}

fn answer(request: Request, setting: &Path, host: &str) {
    let (status, html) = match refusal(&request, host) {
        Some((status, why)) => (status, pages::message("Refused", why)),
        None => pages::answer(setting, request.url()),
    };
    let header = |text: &str| text.parse::<Header>().expect("a valid header");
    let mut response = Response::from_string(html)
        .with_status_code(status)
        .with_header(header("Content-Type: text/html; charset=utf-8"));
    if status == 405 {
        response.add_header(header("Allow: GET"));
    }
    // An error here means that the client is gone.
    _ = request.respond(response);
}

/// Why a request is not served, if it is not. Any web page can make the user's browser
/// send requests here, and can give this address a host name of its own. The browser
/// then says so in `Host` and in `Origin`.
fn refusal(request: &Request, host: &str) -> Option<(u16, &'static str)> {
    // Exactly one header of this name, with exactly this value.
    let has = |name, value: &str| {
        let mut found = request.headers().iter().filter(|h| h.field.equiv(name));
        found.next().is_some_and(|h| h.value == value) && found.next().is_none()
    };
    if !has("Host", host) {
        return Some((403, "Open the address that the editors printed."));
    }
    let get = *request.method() == Method::Get;
    if !get && !has("Origin", &format!("http://{host}")) {
        return Some((403, "This did not come from a page of the editors."));
    }
    let too_long = match request.body_length() {
        Some(length) => length > MOST_BODY,
        None => request
            .headers()
            .iter()
            .any(|h| h.field.equiv("Transfer-Encoding")),
    };
    if too_long {
        let why = "The body has more than 1 MiB, or does not give its length.";
        return Some((413, why));
    }
    (!get).then_some((405, "This page can only be read."))
}
