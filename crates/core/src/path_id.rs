//! Path IDs: the identity of every entity, made from where it sits in the
//! hierarchy (`docs/adr/0003-path-ids-generators-and-world-scale.md`).

use std::{fmt, str::FromStr};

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
}

/// An entity's ID, such as `gen:/prime/sol-7/planet-3`. The first segment is the
/// realm. IDs are ordered as their text is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PathId(String);

impl PathId {
    /// `path` is the slots from the realm down, joined by `/`.
    pub fn new(layer: Layer, path: &str) -> Result<Self, InvalidPathId> {
        let text = format!("{}:/{path}", layer.name());
        if path.split('/').all(is_segment) {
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

/// `[a-z0-9]+(-[a-z0-9]+)*`: one segment, and a plain name in a content pack.
pub(crate) fn is_segment(text: &str) -> bool {
    text.split('-').all(|word| {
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
