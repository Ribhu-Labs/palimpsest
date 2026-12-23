//! The little of HTTP/1.1 that the editors need: one request on each connection.
//!
//! A web page can make the browser send a request here that declares far more than any
//! memory holds. So nothing takes memory by a length that the client gives, and what
//! follows a request is never read as another one.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpStream},
    time::Duration,
};

/// The longest wait for a client, for each read and each write.
pub const PATIENCE: Duration = Duration::from_secs(10);

/// The longest request line and headers, in bytes. A browser sends the cookies of every
/// program on this address.
const MOST_HEAD: u64 = 64 << 10;

/// How much of what follows a request is thrown away before the connection is cut.
const MOST_SKIPPED: u64 = 64 << 20;

/// A status, and for a person why it is not 200.
pub type Refusal = (u16, &'static str);

const MALFORMED: Refusal = (400, "This is not a request that the editors can read.");

/// The request line and the headers.
pub struct Request {
    pub method: String,
    pub url: String,
    headers: Vec<(String, String)>,
}

impl Request {
    /// Reads the head of a request. The start of a body can be read with it and is then
    /// lost: only the rest stays in `stream`. An error means that the connection broke or
    /// that the client stalls. It gets no answer, because it has not asked for anything.
    pub fn read(stream: &TcpStream) -> io::Result<Result<Self, Refusal>> {
        let mut stream = BufReader::new(stream).take(MOST_HEAD);
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read_until(b'\n', &mut head)? == 0 {
                let long = (431, "The request line and headers have more than 64 KiB.");
                let cut = if stream.limit() == 0 { long } else { MALFORMED };
                return Ok(Err(cut));
            }
        }
        let request = str::from_utf8(&head).ok().and_then(Self::parse);
        Ok(request.ok_or(MALFORMED))
    }

    fn parse(head: &str) -> Option<Self> {
        // A space in the name of a header is a folded line, or a name that others may read
        // as another.
        let visible = |word: &str| !word.is_empty() && word.bytes().all(|b| b.is_ascii_graphic());
        let mut lines = head.strip_suffix("\r\n\r\n")?.split("\r\n");
        let line = lines.next()?;
        let mut words = line.split(' ');
        let (method, url, version) = (words.next()?, words.next()?, words.next()?);
        let known = matches!(version, "HTTP/1.1" | "HTTP/1.0");
        if words.next().is_some() || !known || !visible(method) || !visible(url) {
            return None;
        }
        let headers = lines.map(|line| {
            let (name, value) = line.split_once(':')?;
            let clean = !value.contains(|c: char| c.is_control() && c != '\t');
            let value = value.trim_matches([' ', '\t']);
            (visible(name) && clean).then(|| (name.to_owned(), value.to_owned()))
        });
        Some(Self {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: headers.collect::<Option<_>>()?,
        })
    }

    /// The value of each header with this name.
    pub fn values(&self, name: &str) -> impl Iterator<Item = &str> {
        let named = self
            .headers
            .iter()
            .filter(move |(found, _)| found.eq_ignore_ascii_case(name));
        named.map(|(_, value)| value.as_str())
    }
}

/// Sends a page, throws away what the client still sends, and closes the connection.
pub fn respond(mut stream: TcpStream, status: u16, html: &str) -> io::Result<()> {
    let allow = if status == 405 { "Allow: GET\r\n" } else { "" };
    let length = html.len();
    // The reason after the status may be empty.
    write!(
        stream,
        "HTTP/1.1 {status} \r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {length}\r\n\
         Connection: close\r\n\
         {allow}\r\n\
         {html}"
    )?;
    stream.shutdown(Shutdown::Write)?;
    // Closed with a body that nobody has read, the connection is reset, and the client
    // can lose the answer. A web page can send hundreds of GiB, so this has a limit.
    io::copy(&mut stream.take(MOST_SKIPPED), &mut io::sink())?;
    Ok(())
}
