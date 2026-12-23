//! Path IDs: the identity of every entity, made from where it sits in the
//! hierarchy (`docs/adr/0003-path-ids-generators-and-world-scale.md`).

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// What made an entity. Its ID names this for life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// A generator.
    Gen,
    /// A content pack.
    Auth,
}

impl Layer {
    fn name(self) -> &'static str {
        match self {
            Self::Gen => "gen",
            Self::Auth => "auth",
        }
    }

    /// The most bytes in an ID of this layer, as text. A generated ID has more, so
    /// that generators have room under the longest authored one (ADR 0003, D12).
    pub(crate) const fn most_text(self) -> usize {
        match self {
            Self::Gen => 511,
            Self::Auth => 255,
        }
    }
}

/// The most bytes in one segment (ADR 0003, D12).
pub(crate) const MOST_SEGMENT: usize = 64;

/// An entity's ID, such as `gen:/prime/sol-7/planet-3`. The first segment is the
/// realm. IDs are ordered as their text is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PathId(String);

impl PathId {
    /// `path` is the slots from the realm down, joined by `/`.
    pub fn new(layer: Layer, path: &str) -> Result<Self, InvalidPathId> {
        let text = format!("{}:/{path}", layer.name());
        if text.len() <= layer.most_text() && path.split('/').all(is_segment) {
            Ok(Self(text))
        } else {
            Err(InvalidPathId(text))
        }
    }

    /// The ID of what a generator makes in `slot` of this entity. Its layer is
    /// `gen`, also when a pack made the parent: a pack writes its IDs in full. An
    /// authored parent replaces the generated one at its path, so only one of the
    /// two may have children (ADR 0003, D2).
    pub fn child(&self, slot: &str) -> Result<Self, InvalidPathId> {
        let path = format!("{}/{slot}", self.path());
        if slot.contains('/') {
            return Err(InvalidPathId(format!("gen:/{path}")));
        }
        Self::new(Layer::Gen, &path)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn layer(&self) -> Layer {
        if self.0.starts_with("gen:") {
            Layer::Gen
        } else {
            Layer::Auth
        }
    }

    /// The ID without its layer: `prime/sol-7/planet-3`.
    pub fn path(&self) -> &str {
        &self.0[self.layer().name().len() + 2..]
    }

    /// The last segment.
    pub fn slot(&self) -> &str {
        &self.0[self.0.rfind('/').map_or(0, |slash| slash + 1)..]
    }
}

/// `[a-z0-9]+(-[a-z0-9]+)*`, at most [`MOST_SEGMENT`] bytes: one segment, and a plain
/// name in a content pack.
pub(crate) fn is_segment(text: &str) -> bool {
    text.len() <= MOST_SEGMENT
        && text.split('-').all(|word| {
            let valid = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
            !word.is_empty() && word.bytes().all(valid)
        })
}

impl fmt::Display for PathId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for PathId {
    type Err = InvalidPathId;

    fn from_str(text: &str) -> Result<Self, InvalidPathId> {
        let (layer, path) = match text.split_once(":/") {
            Some(("gen", path)) => (Layer::Gen, path),
            Some(("auth", path)) => (Layer::Auth, path),
            _ => return Err(InvalidPathId(text.to_owned())),
        };
        Self::new(layer, path)
    }
}

impl TryFrom<String> for PathId {
    type Error = InvalidPathId;

    fn try_from(text: String) -> Result<Self, InvalidPathId> {
        text.parse()
    }
}

impl From<PathId> for String {
    fn from(id: PathId) -> Self {
        id.0
    }
}

/// The text that is not a path ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidPathId(String);

impl fmt::Display for InvalidPathId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?} is not a path ID", self.0)
    }
}

impl std::error::Error for InvalidPathId {}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::{prop_assert, prop_assert_eq, proptest};

    const SEGMENT: &str = "[a-z0-9]{1,4}(-[a-z0-9]{1,4}){0,2}";
    const PATH: &str =
        "[a-z0-9]{1,4}(-[a-z0-9]{1,4}){0,2}(/[a-z0-9]{1,4}(-[a-z0-9]{1,4}){0,2}){0,4}";

    #[test]
    fn valid_text_is_read_into_its_parts() {
        let id: PathId = "gen:/prime/sol-7/planet-3".parse().unwrap();
        assert_eq!(id.layer(), Layer::Gen);
        assert_eq!(id.path(), "prime/sol-7/planet-3");
        assert_eq!(id.slot(), "planet-3");
        let realm: PathId = "auth:/2nd".parse().unwrap();
        assert_eq!(realm.layer(), Layer::Auth);
        assert_eq!((realm.path(), realm.slot()), ("2nd", "2nd"));
    }

    #[test]
    fn invalid_text_is_refused() {
        for text in [
            "",
            "prime",
            "/prime",
            "gen:",
            "gen:/",
            "gen:prime",
            "gen://prime",
            "gen:/prime/",
            "gen:/prime//sol",
            "gen:/Prime",
            "gen:/prime/sol_7",
            "gen:/prime/-sol",
            "gen:/prime/sol-",
            "gen:/prime/sol--7",
            "gen:/prime/s\u{f6}l",
            "gen:/prime/so l",
            "gen:/prime\0",
            "gen:/prime\n",
            "save:/prime",
            "GEN:/prime",
            " gen:/prime",
        ] {
            let error = text.parse::<PathId>().unwrap_err();
            assert_eq!(error.to_string(), format!("{text:?} is not a path ID"));
        }
    }

    /// A path of this many bytes, in short segments.
    fn path_of(length: usize) -> String {
        let slots = "a/".repeat((length - 1) / 2);
        format!("{slots}{}", &"aa"[..length - slots.len()])
    }

    #[test]
    fn a_segment_has_at_most_64_bytes() {
        let parent = PathId::new(Layer::Gen, "prime").unwrap();
        for (length, fits) in [(64, true), (65, false)] {
            let segment = "a".repeat(length);
            assert_eq!(is_segment(&segment), fits, "{length}");
            assert_eq!(parent.child(&segment).is_ok(), fits, "{length}");
            for layer in [Layer::Gen, Layer::Auth] {
                for path in [segment.clone(), format!("prime/{segment}/site-1")] {
                    assert_eq!(PathId::new(layer, &path).is_ok(), fits, "{path}");
                    let text = format!("{}:/{path}", layer.name());
                    assert_eq!(text.parse::<PathId>().is_ok(), fits, "{text}");
                }
            }
        }
    }

    #[test]
    fn an_authored_id_has_at_most_255_bytes_and_a_generated_one_511() {
        for (layer, most) in [(Layer::Auth, 255), (Layer::Gen, 511)] {
            for (length, fits) in [(most, true), (most + 1, false)] {
                let prefix = format!("{}:/", layer.name());
                let path = path_of(length - prefix.len());
                let text = format!("{prefix}{path}");
                assert_eq!(text.len(), length);
                assert_eq!(PathId::new(layer, &path).is_ok(), fits, "{text}");
                assert_eq!(text.parse::<PathId>().is_ok(), fits, "{text}");
            }
        }
    }

    #[test]
    fn a_child_that_would_be_too_long_is_an_error() {
        let parent = PathId::new(Layer::Gen, &path_of(500 - "gen:/".len())).unwrap();
        assert_eq!(parent.child(&"a".repeat(10)).unwrap().as_str().len(), 511);
        assert!(parent.child(&"a".repeat(11)).is_err());

        // The layer of the child counts, not that of its parent.
        let parent = PathId::new(Layer::Auth, &path_of(255 - "auth:/".len())).unwrap();
        assert_eq!(parent.child("site-1").unwrap().as_str().len(), 261);
    }

    #[test]
    fn a_child_is_one_slot_below_and_made_by_a_generator() {
        let planet = PathId::new(Layer::Auth, "prime/sol/planet").unwrap();
        let child = planet.child("site-1").unwrap();
        assert_eq!(child.as_str(), "gen:/prime/sol/planet/site-1");
        for slot in ["", "a/b", "/a", "a/", "A", "a-", ".."] {
            assert!(planet.child(slot).is_err(), "{slot:?}");
        }
    }

    #[test]
    fn ids_are_ordered_as_their_text() {
        let mut ids = ["gen:/b", "gen:/a/b", "auth:/z", "gen:/a-b", "gen:/a"]
            .map(|text| text.parse::<PathId>().unwrap());
        ids.sort();
        assert_eq!(
            ids.each_ref().map(PathId::as_str),
            ["auth:/z", "gen:/a", "gen:/a-b", "gen:/a/b", "gen:/b"]
        );
    }

    proptest! {
        #[test]
        fn text_round_trips(path in PATH, authored: bool) {
            let layer = if authored { Layer::Auth } else { Layer::Gen };
            let id = PathId::new(layer, &path).unwrap();
            prop_assert_eq!(id.layer(), layer);
            prop_assert_eq!(id.path(), &path);
            prop_assert_eq!(id.to_string().parse::<PathId>().unwrap(), id);
        }

        #[test]
        fn a_child_adds_its_slot(path in PATH, slot in SEGMENT) {
            let child = PathId::new(Layer::Gen, &path).unwrap().child(&slot).unwrap();
            prop_assert_eq!(child.slot(), &slot);
            prop_assert_eq!(child.path(), format!("{path}/{slot}"));
        }

        #[test]
        fn no_text_is_read_and_written_differently(text in "(gen|auth):/[a-z/-]{0,8}") {
            if let Ok(id) = text.parse::<PathId>() {
                prop_assert_eq!(id.as_str(), &text);
                prop_assert!(!text.contains("//") && !text.ends_with(['/', '-']));
            }
        }
    }
}
