//! The editors: a local web app for GMs and modders. It shows what the core computes
//! and has no rules of its own
//! (`docs/adr/0014-editors-front-end-and-browser-test.md`).

mod http;
mod pages;

use std::{
    env,
    ffi::OsString,
    io,
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
    thread,
    time::Duration,
};

use http::{Refusal, Request};

const USAGE: &str = "usage: palimpsest-editors --setting <setting.toml> [--port <n>]";

/// The longest body of a request, in bytes.
const MOST_BODY: u64 = 1 << 20;

fn main() -> ExitCode {
    let Some((setting, port)) = arguments(env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    // Never another address: the editors have no login.
    let listening = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .and_then(|listener| Ok((listener.local_addr()?.to_string(), listener)));
    let (host, listener) = match listening {
        Ok(listening) => listening,
        Err(error) => {
            eprintln!("palimpsest-editors: cannot listen on port {port}: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("http://{host}/");

    let shared = Arc::new((setting, host));
    loop {
        let shared = shared.clone();
        // In a thread, a client that stops halfway holds up only itself.
        let started = listener.accept().and_then(|(stream, _)| {
            let answer = move || answer(stream, &shared.0, &shared.1);
            thread::Builder::new().spawn(answer)
        });
        if started.is_err() {
            // Too many files or threads are open. Some connections have to end first.
            thread::sleep(Duration::from_millis(50));
        }
    }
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

/// An error means that the client is gone or stalls.
fn answer(stream: TcpStream, setting: &Path, host: &str) -> io::Result<()> {
    stream.set_read_timeout(Some(http::PATIENCE))?;
    stream.set_write_timeout(Some(http::PATIENCE))?;
    let request = Request::read(&stream)?.and_then(|request| {
        check(&request, host)?;
        Ok(request)
    });
    let (status, html) = match request {
        Ok(request) => pages::answer(setting, &request.url),
        Err((status, why)) => (status, pages::message("Refused", why)),
    };
    http::respond(stream, status, &html)
}

/// Refuses what no page of the editors sends. Any web page can make the user's browser
/// send requests here, and can give this address a host name of its own. The browser
/// then says so in `Host` and in `Origin`.
fn check(request: &Request, host: &str) -> Result<(), Refusal> {
    if !request.values("Host").eq([host]) {
        return Err((403, "Open the address that the editors printed."));
    }
    let get = request.method == "GET";
    let origin = format!("http://{host}");
    if !get && !request.values("Origin").eq([origin.as_str()]) {
        return Err((403, "This did not come from a page of the editors."));
    }
    let lengths: Vec<_> = request.values("Content-Length").collect();
    let digits = |length: &str| !length.is_empty() && length.bytes().all(|b| b.is_ascii_digit());
    if lengths.len() > 1 || !lengths.iter().all(|length| digits(length)) {
        return Err((400, "The length of the body is not a number."));
    }
    // Digits that do not parse are a number that is too large.
    let fits = |length: &&str| length.parse().is_ok_and(|n: u64| n <= MOST_BODY);
    if !lengths.iter().all(fits) || request.values("Transfer-Encoding").next().is_some() {
        let why = "The body has more than 1 MiB, or does not give its length.";
        return Err((413, why));
    }
    if !get {
        return Err((405, "This page can only be read."));
    }
    Ok(())
}
