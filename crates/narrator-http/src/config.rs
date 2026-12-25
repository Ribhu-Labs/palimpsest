use std::{
    fs,
    num::{NonZeroU32, NonZeroU64},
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
    /// Reads the file. An error names it, and can quote the line with the mistake.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|error| error.to_string());
        let config = text.and_then(|text| toml::from_str(&text).map_err(|error| error.to_string()));
        config.map_err(|error| format!("{}: {error}", path.display()))
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.endpoint)
    }

    pub(crate) fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.get())
    }
}

/// An address that a path can be added to.
fn endpoint<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    let text = String::deserialize(value)?;
    let uri = text.parse::<Uri>().ok();
    match uri.as_ref().and_then(Uri::scheme_str) {
        Some("http") if !text.contains(['?', '#']) => Ok(text.trim_end_matches('/').to_owned()),
        Some("https") => Err(D::Error::custom("https is not supported, only http://")),
        _ => Err(D::Error::custom(
            "not an address such as http://127.0.0.1:8000/v1",
        )),
    }
}
