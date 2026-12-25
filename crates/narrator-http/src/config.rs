use std::{
    fs,
    num::{NonZeroU16, NonZeroU32, NonZeroU64},
    path::Path,
    time::Duration,
};

use serde::{Deserialize, Deserializer, de::Error};
use ureq::http::Uri;

/// What a `narrator.toml` says. A field that is not there has its default.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    #[serde(deserialize_with = "endpoint")]
    endpoint: String,
    /// If it is empty, the first model that the endpoint lists is used.
    #[serde(deserialize_with = "string")]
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
    /// Reads the file. An error has the file, the line, the field if the line starts with one, and
    /// the reason. It quotes no line and no value but that of a limit, because a secret can be there.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|error| error.to_string());
        let config =
            text.and_then(|text| toml::from_str(&text).map_err(|error| mistake(&text, &error)));
        config.map_err(|error| format!("{}: {error}", path.display()))
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.endpoint)
    }

    pub(crate) fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.get())
    }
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
    format!("line {}: {field}{}", before + 1, error.message())
}

/// A text. The error of `String` quotes a number that is there instead.
fn string<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    String::deserialize(value).map_err(|_| D::Error::custom("not a string"))
}

/// An address that a path can be added to.
fn endpoint<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    let text = string(value)?;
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
