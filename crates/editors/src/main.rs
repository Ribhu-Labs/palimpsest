//! The editors: a local web app for GMs and modders. It shows what the core computes
//! from a setting, changes the files of its packs, and has no rules of its own for settings
//! (`docs/adr/0014-editors-front-end-and-browser-test.md`).

mod edit;
mod http;
mod inspector;
mod pages;
mod preview;

use std::{
    env,
    ffi::OsString,
    io::{self, BufReader},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    thread,
    time::Duration,
};

use http::{Answer, Refusal, Request};

const USAGE: &str =
    "usage: palimpsest-editors --setting <setting.toml> [--saves <directory>] [--port <n>]";

/// The longest body of a request, in bytes.
const MOST_BODY: u64 = 1 << 20;

/// The stack of the thread of a connection, in bytes. `toml_edit` takes tables that are some
/// thousands deep, and for them the 2 MiB of a thread are too few. This is address space:
/// only what is used takes memory.
const STACK: usize = 128 << 20;

fn main() -> ExitCode {
    let Some((places, port)) = arguments(env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    // Never another address: the editors have no login.
    let listening = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .and_then(|listener| Ok((host(listener.local_addr()?), listener)));
    let (host, listener) = match listening {
        Ok(listening) => listening,
        Err(error) => {
            eprintln!("palimpsest-editors: cannot listen on port {port}: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("http://{host}/");

    let shared = Arc::new((places, host));
    loop {
        let shared = shared.clone();
        // In a thread, a client that stops halfway holds up only itself.
        let started = listener.accept().and_then(|(stream, _)| {
            let answer = move || answer(stream, &shared.0, &shared.1);
            thread::Builder::new().stack_size(STACK).spawn(answer)
        });
        if started.is_err() {
            // Most likely too many files or threads are open, and some connections have to
            // end first. One that was not accepted still waits for its turn. One that got
            // no thread is closed without an answer.
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// The address as a browser names it in `Host` and `Origin`: without port 80, the default.
fn host(address: SocketAddr) -> String {
    let host = address.to_string();
    host.strip_suffix(":80").unwrap_or(&host).to_owned()
}

/// What the command line names on the disk.
struct Places {
    /// The setting's file.
    setting: PathBuf,
    /// The directory of the saves.
    saves: Option<PathBuf>,
}

/// The places and the port. Port 0 takes a free one.
fn arguments(mut arguments: impl Iterator<Item = OsString>) -> Option<(Places, u16)> {
    let (mut setting, mut saves, mut port) = (None, None, 0);
    while let Some(name) = arguments.next() {
        let value = arguments.next()?;
        match name.to_str()? {
            "--setting" => setting = Some(value.into()),
            "--saves" => saves = Some(value.into()),
            "--port" => port = value.to_str()?.parse().ok()?,
            _ => return None,
        }
    }
    let setting = setting?;
    Some((Places { setting, saves }, port))
}

/// An error means that the connection broke or that the client stalls.
fn answer(stream: TcpStream, places: &Places, host: &str) -> io::Result<()> {
    stream.set_read_timeout(Some(http::PATIENCE))?;
    stream.set_write_timeout(Some(http::PATIENCE))?;
    let mut reader = BufReader::new(&stream);
    let request = Request::read(&mut reader)?;
    let answer = request.and_then(|request| {
        check(&request, host)?;
        let takes_form = pages::takes_form(&request.url);
        let form = match request.method.as_str() {
            "GET" => None,
            "POST" if takes_form => Some(request.read_body(&mut reader)?),
            _ => {
                let html = pages::message("Refused", "The page does not take this method.");
                let mut answer = Answer::new(405, html);
                let methods = if takes_form { "GET, POST" } else { "GET" };
                answer.headers = format!("Allow: {methods}\r\n");
                return Ok(answer);
            }
        };
        Ok(pages::answer(
            &places.setting,
            places.saves.as_deref(),
            &request.url,
            form.as_deref(),
        ))
    });
    let refused = |(status, why)| Answer::new(status, pages::message("Refused", why));
    http::respond(stream, &answer.unwrap_or_else(refused))
}

/// Refuses what other web pages can make the user's browser send here, but for a plain
/// GET, which changes nothing. A page can also give this address a host name of its own.
/// The browser then says that name in `Host`, and where a form came from in `Origin`.
fn check(request: &Request, host: &str) -> Result<(), Refusal> {
    if !request.values("Host").eq([host]) {
        return Err((403, "Open the address that the editors printed."));
    }
    let origin = format!("http://{host}");
    if request.method != "GET" && !request.values("Origin").eq([origin.as_str()]) {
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not every user can listen on port 80, so no test starts the editors on it.
    #[test]
    fn the_host_has_no_port_80() {
        let named = |port| host((Ipv4Addr::LOCALHOST, port).into());
        assert_eq!(named(80), "127.0.0.1");
        for port in [1, 180, 8080, 65535] {
            assert_eq!(named(port), format!("127.0.0.1:{port}"));
        }
    }
}
