use std::{
    fs,
    io::{self, Read},
    num::{NonZeroU16, NonZeroU32, NonZeroU64},
    panic::resume_unwind,
    path::Path,
    thread,
    time::Duration,
};

use serde::{Deserialize, Deserializer, de::Error};
use ureq::http::Uri;

/// The longest `narrator.toml`, in bytes.
const MOST_TEXT: u64 = 64 << 10;

/// The stack of the thread that parses it, in bytes: the one that the core has for a pack
/// (`with_large_stack` in `crates/core/src/pack.rs`, which says why).
const STACK: usize = 128 << 20;

/// What a `narrator.toml` says. A field that is not there has its default.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    #[serde(deserialize_with = "endpoint")]
    endpoint: String,
    /// If it is empty, the first model that the endpoint lists is used.
    pub(crate) model: String,
    /// For all that one request of the core causes.
    timeout_ms: NonZeroU64,
    pub(crate) max_completion_tokens: NonZeroU32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            endpoint: "http://127.0.0.1:8000/v1".to_owned(),
            model: String::new(),
            timeout_ms: const { NonZeroU64::new(20_000).unwrap() },
            max_completion_tokens: const { NonZeroU32::new(512).unwrap() },
        }
    }
}

impl Config {
    /// Reads the file, which has to be a regular file or a link to one. An error has the file and
    /// the reason, and for a mistake in the text also the line, and the field if the line starts
    /// with one. It quotes no line and no value, because a secret can be there, but it does quote
    /// the name of a field that is not known, with control characters, bidirectional controls,
    /// combining accents and invisible characters such as U+200B escaped.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = read(path).map_err(|error| error.to_string());
        let config = text.and_then(|text| parse(&text));
        config.map_err(|error| format!("{}: {error}", path.display()))
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.endpoint)
    }

    pub(crate) fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.get())
    }
}

fn read(path: &Path) -> io::Result<String> {
    // Opening a FIFO to read it waits for a writer, if it has none. `metadata` follows a link.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("is not a regular file"));
    }
    let mut text = Vec::new();
    let file = fs::File::open(path)?;
    file.take(MOST_TEXT + 1).read_to_end(&mut text)?;
    if text.len() as u64 > MOST_TEXT {
        let most = MOST_TEXT >> 10;
        return Err(io::Error::other(format!("has more than {most} KiB")));
    }
    String::from_utf8(text).map_err(io::Error::other)
}

fn parse(text: &str) -> Result<Config, String> {
    let parse = || toml::from_str(text).map_err(|error| mistake(text, &error));
    thread::scope(|scope| {
        let thread = thread::Builder::new().stack_size(STACK);
        let thread = thread.spawn_scoped(scope, parse);
        let thread =
            thread.map_err(|error| format!("cannot start a thread to read it: {error}"))?;
        thread.join().unwrap_or_else(|panic| resume_unwind(panic))
    })
}

/// Not the text of the error itself, which quotes the line.
fn mistake(text: &str, error: &toml::de::Error) -> String {
    let start = error.span().map_or(0, |span| span.start);
    let before = text.bytes().take(start).filter(|b| *b == b'\n').count();
    let line = text.lines().nth(before).unwrap_or_default();
    let key = line.split('=').next().unwrap_or_default();
    let key = key.trim().trim_matches(['"', '\'']);
    // Only a name from here: anything else in the file can be a secret.
    let fields = ["endpoint", "model", "timeout_ms", "max_completion_tokens"];
    let field = fields.into_iter().find(|field| *field == key);
    let field = field.map_or(String::new(), |field| format!("{field}: "));
    // For a wrong value `serde` quotes it, and then says what fits.
    let message = error.message();
    let quotes = ["invalid type: ", "invalid value: "];
    let reason = match message.rsplit_once(", expected ") {
        Some((start, fits)) if quotes.iter().any(|quote| start.starts_with(quote)) => {
            format!("not {fits}")
        }
        _ => visible(message),
    };
    format!("line {}: {field}{reason}", before + 1)
}

/// The message with each character that `char::escape_debug` escapes written that way, but for
/// quotes and `\`: a name in it can be from the file. Control characters, bidirectional controls,
/// U+200B and combining accents are among those that it escapes.
fn visible(message: &str) -> String {
    let escaped = |c: char| match c {
        '"' | '\'' | '\\' => c.to_string(),
        _ => c.escape_debug().to_string(),
    };
    message.chars().map(escaped).collect()
}

/// An address that a path can be added to.
fn endpoint<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    let text = String::deserialize(value)?;
    let uri = text.parse::<Uri>().unwrap_or_default();
    match uri.scheme_str() {
        Some("http") if is_base(&uri) && !text.contains(['?', '#']) => {
            Ok(text.trim_end_matches('/').to_owned())
        }
        Some("https") => Err(D::Error::custom("https is not supported, only http://")),
        _ => Err(D::Error::custom(
            "not an address such as http://127.0.0.1:8000/v1: it has a host, can have a port from 1 \
             to 65535, and has no user, `?` or `#`",
        )),
    }
}

/// Whether there is a host, no user, and a port or nothing after the host. `Uri` takes any text as a
/// port, such as `host:abc`, and the request would go to port 80.
fn is_base(uri: &Uri) -> bool {
    let Some(authority) = uri.authority() else {
        return false;
    };
    let host = authority.host();
    // A user stands in front of the host.
    let Some(after) = authority.as_str().strip_prefix(host) else {
        return false;
    };
    let port = match after.strip_prefix(':') {
        // `parse` takes a sign too.
        Some(port) => {
            port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<NonZeroU16>().is_ok()
        }
        None => after.is_empty(),
    };
    port && !["", "[]"].contains(&host)
}
