//! Saves: what is stored of a game, as lines of JSON (`docs/adr/0006-save-format.md`).
//! The core reads and writes no file: its caller has the bytes.

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize, de::IgnoredAny};

use crate::{
    clock::GameTime,
    command::{CommandError, check_place, in_reach},
    fact::{Fact, FactKind, Place, PlayerFact, Position, State, StoredItem},
    generators::GeneratorSet,
    lookup::World,
    pack::{Version, shown},
    path_id::{MOST_SEGMENT, PathId, is_segment},
    setting::Setting,
};

/// The format that this version writes, and the only one that it reads.
const FORMAT: u32 = 1;

/// The most bytes in a save.
pub const MOST_BYTES: usize = 256 << 20;

/// The most bytes in one line of a save, without its line end.
pub const MOST_LINE: usize = 1 << 20;

/// Why a game has no save.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SaveError {
    /// A coordinate is NaN or infinite, which JSON cannot hold.
    NonFinite,
    /// The save would have more than [`MOST_BYTES`], or a line of it more than
    /// [`MOST_LINE`], and would not load.
    TooLong,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NonFinite => f.write_str("a coordinate is NaN or infinite"),
            Self::TooLong => f.write_str("the save would be too long to load"),
        }
    }
}

impl std::error::Error for SaveError {}

/// Why a save does not load. The fields can hold text of the save, whole; [`fmt::Display`]
/// escapes its control characters and bounds it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    /// It has more than [`MOST_BYTES`].
    TooLong,
    /// It does not end with the end of a line, so a part of it is missing.
    Cut,
    /// It has this format, which this version does not read.
    Format(u32),
    /// Its setting, generators or packs are not those of the game that loads it.
    Differs {
        what: &'static str,
        saved: String,
        here: String,
    },
    /// A line, counted from 1, is no line of a save, or cannot follow those before it.
    Line { line: usize, message: String },
    /// It has no line of the player.
    NoPlayer,
    /// The facts end with something else than the header or an entity line says.
    Facts { what: &'static str },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the save has more than {} MiB", MOST_BYTES >> 20),
            Self::Cut => f.write_str("the save does not end with the end of a line"),
            Self::Format(format) => {
                write!(f, "the save has format {format}, and only {FORMAT} is read")
            }
            Self::Differs { what, saved, here } => {
                let (saved, here) = (shown(saved), shown(here));
                write!(f, "the save has the {what} {saved}, and here it is {here}")
            }
            Self::Line { line, message } => write!(f, "line {line}: {}", shown(message)),
            Self::NoPlayer => f.write_str("the save has no line of the player"),
            Self::Facts { what } => {
                write!(f, "the facts of the save do not lead to the {what} in it")
            }
        }
    }
}

impl std::error::Error for LoadError {}

/// What a load found that is no error. Nothing yet: a save that differs from the game that
/// loads it does not load.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LoadReport {}

/// Line 1.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    format: u32,
    setting: String,
    /// As text: JavaScript has no exact integers above 2^53.
    seed: String,
    time: GameTime,
    /// The version of each, by name.
    generators: BTreeMap<String, u32>,
    /// In load order.
    packs: Vec<PackLine>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackLine {
    id: String,
    version: Version,
    hash: String,
}

/// What every format has in line 1.
#[derive(Deserialize)]
struct AnyHeader {
    format: u32,
}

/// Every other line. The kind of an entity says what its state `S` is.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line<S> {
    Entity(EntityLine<S>),
    Fact(FactLine),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EntityLine<S> {
    id: PathId,
    kind: String,
    state: S,
}

const PLAYER: &str = "player";
const ITEM: &str = "item";

/// What the player carries is in the lines of the items.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlayerState {
    position: Position,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FactLine {
    seq: u64,
    time: GameTime,
    cause: CauseLine,
    kind: PlayerFact,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CauseLine {
    Player,
}

fn header(setting: &Setting, generators: &GeneratorSet, seed: u64, time: GameTime) -> Header {
    let hash = |id: &str| setting.content_hash(id).expect("hashed when it was read");
    let packs = setting.packs().iter().map(|pack| PackLine {
        id: pack.manifest.id.clone(),
        version: pack.manifest.version,
        hash: hash(&pack.manifest.id).to_owned(),
    });
    let generators = generators.iter();
    Header {
        format: FORMAT,
        setting: setting.id().to_owned(),
        seed: seed.to_string(),
        time,
        generators: generators
            .map(|g| (g.name().to_owned(), g.version()))
            .collect(),
        packs: packs.collect(),
    }
}

pub(crate) fn write(
    setting: &Setting,
    generators: &GeneratorSet,
    state: &State,
) -> Result<Vec<u8>, SaveError> {
    let mut save = Vec::new();
    add(
        &mut save,
        &header(setting, generators, state.seed(), state.time()),
    )?;
    let player = state.player();
    let item = |save: &mut _, (id, item): (&PathId, &StoredItem)| {
        let (id, kind) = (id.clone(), ITEM.to_owned());
        let state = item;
        add(save, &Line::Entity(EntityLine { id, kind, state }))
    };
    let mut before = state.items().range(..&player.id);
    before.try_for_each(|entry| item(&mut save, entry))?;
    let line = EntityLine {
        id: player.id.clone(),
        kind: PLAYER.to_owned(),
        state: PlayerState {
            position: player.position.clone(),
        },
    };
    add(&mut save, &Line::Entity(line))?;
    let mut after = state.items().range(&player.id..);
    after.try_for_each(|entry| item(&mut save, entry))?;
    for fact in state.facts() {
        let kind = match fact.kind() {
            FactKind::Player(kind) => kind.clone(),
            FactKind::Macro(kind) => match *kind {},
        };
        let line = FactLine {
            seq: fact.seq(),
            time: fact.time(),
            cause: CauseLine::Player,
            kind,
        };
        add(&mut save, &Line::<()>::Fact(line))?;
    }
    Ok(save)
}

/// Adds a line, if the save can still be loaded with it.
fn add(save: &mut Vec<u8>, line: &impl Serialize) -> Result<(), SaveError> {
    let start = save.len();
    // The one value here that has no JSON is a coordinate that is not finite.
    serde_json::to_writer(&mut *save, line).map_err(|_| SaveError::NonFinite)?;
    let length = save.len() - start;
    save.push(b'\n');
    if length > MOST_LINE || save.len() > MOST_BYTES {
        return Err(SaveError::TooLong);
    }
    Ok(())
}

fn wrong(line: usize, message: impl Into<String>) -> LoadError {
    let message = message.into();
    LoadError::Line { line, message }
}

fn parse<'a, T: Deserialize<'a>>(line: usize, text: &'a [u8]) -> Result<T, LoadError> {
    serde_json::from_slice(text).map_err(|error| {
        // It ends with a line and a column, and for `serde_json` this is always line 1.
        let message = error
            .to_string()
            .replace(" at line 1 column ", " at column ");
        wrong(line, message)
    })
}

/// Reads any bytes. It takes memory in proportion to their number, and nothing in a save
/// makes it call itself: no type of a line holds itself, and `serde_json` skips the state
/// of an entity without recursion.
pub(crate) fn read(
    setting: &Setting,
    generators: &GeneratorSet,
    bytes: &[u8],
) -> Result<State, LoadError> {
    if bytes.len() > MOST_BYTES {
        return Err(LoadError::TooLong);
    }
    let bytes = bytes.strip_suffix(b"\n").ok_or(LoadError::Cut)?;
    let mut lines = (1..)
        .zip(bytes.split(|byte| *byte == b'\n'))
        .map(|(line, text)| {
            if text.len() > MOST_LINE {
                return Err(wrong(line, format!("has more than {MOST_LINE} bytes")));
            }
            Ok((line, text))
        });

    let (line, text) = lines.next().expect("a split gives at least one part")?;
    let AnyHeader { format } = parse(line, text)?;
    if format != FORMAT {
        return Err(LoadError::Format(format));
    }
    let saved: Header = parse(line, text)?;
    // Written back, `+7` and `07` differ from the text.
    let seed = saved.seed.parse::<u64>().ok();
    let seed = seed.filter(|seed| seed.to_string() == saved.seed);
    let seed = seed.ok_or_else(|| wrong(line, format!("{:?} is no seed", saved.seed)))?;
    let here = header(setting, generators, seed, saved.time);
    check_same("setting", &saved.setting, &here.setting)?;
    check_same("generators", &saved.generators, &here.generators)?;
    check_same("packs", &saved.packs, &here.packs)?;

    let world = World {
        setting,
        generators,
        seed,
    };
    let mut last_id = None;
    let mut items = BTreeMap::new();
    // The state starts with the line of the player, and the facts change it. The player's
    // place is that of the save from the start, until a fact says where they were, which
    // is `here`.
    let mut start: Option<(Position, State)> = None;
    let mut here = None;
    let mut seq = 0;
    for next in lines {
        let (line, text) = next?;
        let fact = match parse::<Line<IgnoredAny>>(line, text)? {
            Line::Fact(fact) => fact,
            Line::Entity(EntityLine { id, kind, .. }) => {
                if seq > 0 {
                    return Err(wrong(line, "an entity comes after a fact"));
                }
                if last_id.as_ref().is_some_and(|last| *last >= id) {
                    return Err(wrong(
                        line,
                        "the entities are not in the order of their IDs",
                    ));
                }
                match kind.as_str() {
                    PLAYER => {
                        let PlayerState { position } = state_of(line, text)?;
                        if setting.player().is_none_or(|(player, _)| player != id) {
                            return Err(wrong(line, format!("{id} is not the player here")));
                        }
                        let here = check_place(&world, &position);
                        here.map_err(|error| wrong(line, error.to_string()))?;
                        let state = State::new(seed, id.clone(), position.clone());
                        start = Some((position, state));
                    }
                    ITEM => {
                        let item: StoredItem = state_of(line, text)?;
                        if !is_segment(&item.item_kind) {
                            let kind = item.item_kind;
                            let message = format!(
                                "{kind:?} is no plain name of at most {MOST_SEGMENT} bytes"
                            );
                            return Err(wrong(line, message));
                        }
                        items.insert(id.clone(), item);
                    }
                    _ => {
                        let message = format!("there is no kind of entity {kind:?}");
                        return Err(wrong(line, message));
                    }
                }
                last_id = Some(id);
                continue;
            }
        };

        let Some((_, state)) = &mut start else {
            return Err(wrong(line, "a fact comes before the line of the player"));
        };
        let FactLine {
            seq: saved_seq,
            time,
            cause: CauseLine::Player,
            kind,
        } = fact;
        let item_kind = match &kind {
            PlayerFact::Took { item } => items.get(item).map(|item| item.item_kind.as_str()),
            _ => None,
        };
        let can_follow = follow(&mut here, state, &kind);
        can_follow.map_err(|message| wrong(line, message))?;
        let done = state.act(kind.clone(), item_kind);
        done.map_err(|error: CommandError| wrong(line, error.to_string()))?;
        // As in a replay: the fact that this made, at the end of the log.
        let fact = Fact::by_player(saved_seq, time, kind);
        if state.facts().last() != Some(&fact) || saved_seq != seq {
            return Err(wrong(line, CANNOT_FOLLOW));
        }
        seq += 1;
    }

    let Some((position, state)) = start else {
        return Err(LoadError::NoPlayer);
    };
    for (what, same) in [
        ("time", state.time() == saved.time),
        (
            "place of the player",
            here.is_none_or(|here| here == position),
        ),
        ("items", *state.items() == items),
    ] {
        if !same {
            return Err(LoadError::Facts { what });
        }
    }
    Ok(state)
}

const CANNOT_FOLLOW: &str = "the fact cannot follow those before it";

/// Refuses a fact whose place is not what the facts before it lead to. In a game
/// `Core::command` takes these places from the state, so [`State::act`] does not check them.
/// What a command works out from the world is not checked: ADR 0006, D13. `here` is where the
/// log has the player, from its first move or drop on.
fn follow(here: &mut Option<Position>, state: &State, kind: &PlayerFact) -> Result<(), String> {
    let place = match kind {
        PlayerFact::Moved { to } => to,
        PlayerFact::Dropped { position, .. } => {
            if here.as_ref().is_some_and(|here| here != position) {
                return Err(CANNOT_FOLLOW.into());
            }
            position
        }
        PlayerFact::Took { item } => {
            // Whoever dropped it was somewhere, so `here` is known.
            if let Some(Place::In { position, .. }) = state.items().get(item).map(|i| &i.place)
                && let Some(here) = here
                && !in_reach(position, here)
            {
                return Err(CommandError::OutOfReach(item.clone()).to_string());
            }
            return Ok(());
        }
        PlayerFact::Waited { .. } => return Ok(()),
    };
    // The centre of a body.
    if place.coordinates == [0.0; 3] {
        return Err(CommandError::NoSuchPlace.to_string());
    }
    *here = Some(place.clone());
    Ok(())
}

/// The state in an entity line whose kind is known.
fn state_of<'a, S: Deserialize<'a>>(line: usize, text: &'a [u8]) -> Result<S, LoadError> {
    match parse(line, text)? {
        Line::Entity(EntityLine { state, .. }) => Ok(state),
        Line::Fact(_) => unreachable!("it was the line of an entity"),
    }
}

fn check_same<T: Serialize>(what: &'static str, saved: &T, here: &T) -> Result<(), LoadError> {
    let json = |value| serde_json::to_string(value).expect("text and integers only");
    let (saved, here) = (json(saved), json(here));
    if saved == here {
        Ok(())
    } else {
        Err(LoadError::Differs { what, saved, here })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coordinate_that_is_not_finite_is_not_written() {
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let position = Position {
                body: "auth:/rim/moon".parse().unwrap(),
                coordinates: [0.0, x, 0.0],
            };
            let state = PlayerState { position };
            assert_eq!(add(&mut Vec::new(), &state), Err(SaveError::NonFinite));
        }
    }

    /// What is written loads again: the limits are those of a load.
    #[test]
    fn a_line_or_a_save_that_is_too_long_is_not_written() {
        let two_quotes = 2;
        let mut save = Vec::new();
        let line = "a".repeat(MOST_LINE - two_quotes);
        assert_eq!(add(&mut save, &line), Ok(()));
        assert_eq!(save.len(), MOST_LINE + 1);
        assert_eq!(add(&mut save, &(line + "a")), Err(SaveError::TooLong));

        // `0` and its line end.
        let mut save = vec![0; MOST_BYTES - 2];
        assert_eq!(add(&mut save, &0), Ok(()));
        save.truncate(MOST_BYTES - 1);
        assert_eq!(add(&mut save, &0), Err(SaveError::TooLong));
    }
}
