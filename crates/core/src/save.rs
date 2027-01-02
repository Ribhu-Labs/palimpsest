//! Saves: what is stored of a game, as lines of JSON (`docs/adr/0006-save-format.md`).
//! The core reads and writes no file: its caller has the bytes.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Serialize, de::IgnoredAny};

use crate::{
    clock::GameTime,
    command::{CommandError, REACH, in_reach},
    fact::{
        Cause, ChangedLine, ChangedMarket, Fact, FactKind, Found, MacroFact, Place, PlayerFact,
        Position, ShipPlace, State, StoredDemand, StoredHerd, StoredItem, StoredLine, StoredMarket,
        StoredPurse, StoredResident, StoredShip, UsedItem,
    },
    generators::{GenerateError, GeneratorSet},
    jump,
    lookup::{Parents, World, within},
    market::before_last_hour,
    narrator::{self, ShiftDemand},
    pack::{Version, shown},
    path_id::{Layer, MOST_SEGMENT, PathId, is_segment},
    setting::Setting,
    ship::{SEQUENCE, SHIP_REACH},
    transport::MOST_VEHICLES,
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
/// bounds it, and escapes what rule 4 of D3 in ADR 0011 refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    /// It has more than [`MOST_BYTES`].
    TooLong,
    /// It does not end with the end of a line, so a part of it is missing.
    Cut,
    /// It has this format, which this version does not read.
    Format(u32),
    /// Its setting is not that of the game that loads it.
    Differs { saved: String, here: String },
    /// A line, counted from 1, is no line of a save, or cannot follow those before it.
    Line { line: usize, message: String },
    /// It has no line of the player.
    NoPlayer,
    /// The facts end with something else than the header or an entity line says.
    Facts { what: &'static str },
    /// A generator gave an error while the load looked for what an item is in now. The
    /// standard generators do not, for a setting that loaded.
    Generate(GenerateError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the save has more than {} MiB", MOST_BYTES >> 20),
            Self::Cut => f.write_str("the save does not end with the end of a line"),
            Self::Format(format) => {
                write!(f, "the save has format {format}, and only {FORMAT} is read")
            }
            Self::Differs { saved, here } => {
                let (saved, here) = (shown(saved), shown(here));
                write!(f, "the save has the setting {saved}, and here it is {here}")
            }
            Self::Line { line, message } => write!(f, "line {line}: {}", shown(message)),
            Self::NoPlayer => f.write_str("the save has no line of the player"),
            Self::Facts { what } => {
                write!(f, "the facts of the save do not lead to the {what} in it")
            }
            Self::Generate(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for LoadError {}

/// What a load found that is no error.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LoadReport {
    /// In the order of the variants of [`Difference`], but for the packs of the save: of
    /// these it says one after the other what became of each. An empty list says that this
    /// world has the generators and packs of the save, its player, the body of the player, with
    /// regions if the player is on foot, and what each item was dropped in or landed in. One that
    /// is not empty does not
    /// always say that the world has changed since the save: see [`Difference`].
    pub differences: Vec<Difference>,
}

/// One thing that a save has, `saved`, and that is not the same in the world that it is loaded
/// into, `here`. The lines of generators and packs are gone when the next save is loaded here.
/// The others come back at every load until the game or this world changes; until when is in
/// `docs/adr/0006-save-format.md`, "A save in a changed world". The names of generators and
/// packs are as the save or the setting has them, whole and with any character in them.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Difference {
    /// A generator has another version. `None` where there is no generator with this name.
    Generator {
        name: String,
        saved: Option<u32>,
        here: Option<u32>,
    },
    /// The save has this pack, and the setting does not.
    PackMissing { id: String, version: Version },
    /// The pack has another version. Whether its files differ is not said.
    PackVersion {
        id: String,
        saved: Version,
        here: Version,
    },
    /// The pack has the same version, and its files have other text or other names.
    PackContent { id: String, version: Version },
    /// The setting has this pack, and the save does not.
    PackAdded { id: String, version: Version },
    /// The packs that both have, by their IDs, in the load order of each.
    PackOrder {
        saved: Vec<String>,
        here: Vec<String>,
    },
    /// The setting has another player, or none. The game keeps that of the save.
    Player { saved: PathId, here: Option<PathId> },
    /// The player is on this body, and the game does not have it, or, for a player on foot, not
    /// with regions.
    PlayerBody { body: PathId },
    /// The item was dropped or thrown into `saved`, which is not in the world. It is at the same
    /// place, in `here`. With `None` the game has no such body, and it is only in the save.
    ItemParent {
        item: PathId,
        saved: PathId,
        here: Option<PathId>,
    },
}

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

/// Every other line. The kind of an entity says what its state is, and the cause of a fact what
/// its kind is: `T` is one of these.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line<T> {
    Entity(EntityLine<T>),
    Fact(FactLine<T>),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EntityLine<S> {
    id: PathId,
    kind: String,
    state: S,
}

/// Lines with one ID are in the order of these.
const DEAD: &str = "dead";
const DEMAND: &str = "demand";
const HERD: &str = "herd";
const ITEM: &str = "item";
const SUSPENDED: &str = "line";
const MARKET: &str = "market";
const PLAYER: &str = "player";
const PURSE: &str = "purse";
const SHIP: &str = "ship";
const USED: &str = "used";

/// What the player carries is in the lines of the items.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlayerState {
    position: Position,
}

/// The state of any entity, to write it.
#[derive(Serialize)]
#[serde(untagged)]
enum AnyState<'a> {
    Item(&'a StoredItem),
    Market(&'a StoredMarket),
    Demand(&'a StoredDemand),
    Line(&'a StoredLine),
    Herd(&'a StoredHerd),
    Dead(&'a StoredResident),
    Used(&'a UsedItem),
    Ship(&'a StoredShip),
    Player(PlayerState),
    Purse(&'a StoredPurse),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FactLine<K> {
    seq: u64,
    time: GameTime,
    cause: Cause,
    kind: K,
}

/// The kind in a line with the cause `narrator`, as [`MacroFact`] writes it: a proposal, which has
/// to pass the validator again.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum NarratorKind {
    NarratorShift(ShiftDemand),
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
    let position = player.position.clone();
    let mut entities = vec![(
        &player.id,
        PLAYER,
        AnyState::Player(PlayerState { position }),
    )];
    let items = state.items().iter();
    entities.extend(items.map(|(id, item)| (id, ITEM, AnyState::Item(item))));
    let markets = state.markets().iter();
    entities.extend(markets.map(|(id, market)| (id, MARKET, AnyState::Market(market))));
    let demand = state.demand().iter();
    entities.extend(demand.map(|(id, demand)| (id, DEMAND, AnyState::Demand(demand))));
    let lines = state.suspended().iter();
    entities.extend(lines.map(|(id, line)| (id, SUSPENDED, AnyState::Line(line))));
    let kills = state.kills();
    let herds = kills.herds.iter();
    entities.extend(herds.map(|(id, herd)| (id, HERD, AnyState::Herd(herd))));
    let dead = kills.dead.iter();
    entities.extend(dead.map(|(id, resident)| (id, DEAD, AnyState::Dead(resident))));
    let used = state.used().iter();
    entities.extend(used.map(|(id, used)| (id, USED, AnyState::Used(used))));
    let ship = state.ship().into_iter();
    entities.extend(ship.map(|(id, ship)| (id, SHIP, AnyState::Ship(ship))));
    let purse = state.purse().into_iter();
    entities.extend(purse.map(|purse| (&player.id, PURSE, AnyState::Purse(purse))));
    entities.sort_by_key(|(id, kind, _)| (*id, *kind));
    for (id, kind, state) in entities {
        let (id, kind) = (id.clone(), kind.to_owned());
        add(&mut save, &Line::Entity(EntityLine { id, kind, state }))?;
    }
    for fact in state.facts() {
        match fact.kind() {
            FactKind::Player(kind) => add_fact(&mut save, fact, kind)?,
            FactKind::Macro(kind) => add_fact(&mut save, fact, kind)?,
        }
    }
    Ok(save)
}

fn add_fact(save: &mut Vec<u8>, fact: &Fact, kind: impl Serialize) -> Result<(), SaveError> {
    let line = FactLine {
        seq: fact.seq(),
        time: fact.time(),
        cause: fact.cause().clone(),
        kind,
    };
    add(save, &Line::Fact(line))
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
) -> Result<(State, LoadReport), LoadError> {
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
    let (seed, saved_time, mut differences) = read_header(setting, generators, line, text)?;
    let mut last: Option<(PathId, String)> = None;
    let mut items = BTreeMap::new();
    let mut markets = BTreeMap::new();
    let mut demand = BTreeMap::new();
    let mut suspended = BTreeMap::new();
    let mut used = BTreeMap::new();
    let mut herds = BTreeMap::new();
    let mut dead = BTreeMap::new();
    let mut ship: Option<(PathId, StoredShip)> = None;
    let mut purse = None;
    // A tick of a rule can come next for the whole hours after the first of these and up to the
    // second, and one of `transport` also at the first, behind the fact of `market` there.
    let mut hours: Option<(GameTime, GameTime)> = None;
    // The state starts with the line of the player, and the facts change it. The player's
    // place is that of the save from the start, until a fact says where they were, which
    // is `last_place`.
    let mut start: Option<(Position, State)> = None;
    let mut last_place = None;
    let mut seq = 0;
    // The ship's line is the ship at the end. A take-off or a refit promotes the ship with it, and
    // what a fact says of the ship counts from that fact on: no check of a fact takes from the line
    // what a later fact could have changed (ADR 0006, D13). The fuel is unknown until the first
    // fact that holds it, and `follow` holds a later one against it.
    let mut fuel: Option<u32> = None;
    // A jump that is the only fact so far that holds the fuel, by its line and what it says.
    // While no later fact holds the fuel, the ship's line has that of the jump.
    let mut unchecked_jump: Option<(usize, u32)> = None;
    // Where the ship was refitted before the log said where the player was: at the start.
    let mut refit_at_the_start: Option<Position> = None;
    // The modules that the last refit left: before the first, the log does not say them.
    let mut fitted: Option<Vec<String>> = None;
    for next in lines {
        let (line, text) = next?;
        let fact = match parse::<Line<IgnoredAny>>(line, text)? {
            Line::Fact(fact) => fact,
            Line::Entity(EntityLine { id, kind, .. }) => {
                if seq > 0 {
                    return Err(wrong(line, "an entity comes after a fact"));
                }
                // An item can be where a market was before the packs changed, and a market has a
                // line for its shift too. The line of the player shares its ID with that of the
                // purse alone, and the line of the purse with none behind it.
                let two = |last: &str| {
                    let alone = kind != PLAYER && last != PLAYER && last != PURSE;
                    last < kind.as_str() && (alone || (last == PLAYER && kind == PURSE))
                };
                let in_order = |(last_id, last_kind): &(PathId, String)| {
                    *last_id < id || *last_id == id && two(last_kind)
                };
                if !last.as_ref().is_none_or(in_order) {
                    return Err(wrong(
                        line,
                        "the entities are not in the order of their IDs",
                    ));
                }
                match kind.as_str() {
                    PLAYER => {
                        let PlayerState { position } = state_of(line, text)?;
                        // A player is directly under a realm, whose ID has one segment. If
                        // it could be the ID of an item, a take would give two lines one ID.
                        if !in_a_realm(&id) {
                            return Err(wrong(line, format!("{id} is no ID of a player")));
                        }
                        check_centre(&position).map_err(|message| wrong(line, message))?;
                        if start.is_some() {
                            return Err(wrong(line, "there is a second line of the player"));
                        }
                        let state = State::new(seed, id.clone(), position.clone());
                        start = Some((position, state));
                    }
                    PURSE => {
                        let stored: StoredPurse = state_of(line, text)?;
                        // It is the player's, so it comes behind their line.
                        if !matches!(&start, Some((_, state)) if state.player().id == id) {
                            let message = format!("there is no line of the player {id} before it");
                            return Err(wrong(line, message));
                        }
                        purse = Some(stored);
                    }
                    ITEM => {
                        let item: StoredItem = state_of(line, text)?;
                        check_name(&item.item_kind).map_err(|message| wrong(line, message))?;
                        items.insert(id.clone(), item);
                    }
                    USED => {
                        let item: UsedItem = state_of(line, text)?;
                        check_name(&item.item_kind).map_err(|message| wrong(line, message))?;
                        used.insert(id.clone(), item);
                    }
                    MARKET => {
                        let market: StoredMarket = state_of(line, text)?;
                        markets.insert(id.clone(), market);
                    }
                    SUSPENDED => {
                        let stored: StoredLine = state_of(line, text)?;
                        suspended.insert(id.clone(), stored);
                    }
                    HERD => {
                        let herd: StoredHerd = state_of(line, text)?;
                        herds.insert(id.clone(), herd);
                    }
                    DEAD => {
                        let resident: StoredResident = state_of(line, text)?;
                        if !resident.fits(&id) {
                            let message = format!("no resident has the state of {id}");
                            return Err(wrong(line, message));
                        }
                        dead.insert(id.clone(), resident);
                    }
                    DEMAND => {
                        let shift: StoredDemand = state_of(line, text)?;
                        demand.insert(id.clone(), shift);
                    }
                    SHIP => {
                        let stored: StoredShip = state_of(line, text)?;
                        // As a player, a ship is directly under a realm.
                        if !in_a_realm(&id) {
                            return Err(wrong(line, format!("{id} is no ID of a ship")));
                        }
                        for module in &stored.modules {
                            check_name(module).map_err(|message| wrong(line, message))?;
                        }
                        if ship.is_some() {
                            return Err(wrong(line, "there is a second line of the ship"));
                        }
                        ship = Some((id.clone(), stored));
                    }
                    _ => {
                        let message = format!("there is no kind of entity {kind:?}");
                        return Err(wrong(line, message));
                    }
                }
                last = Some((id, kind));
                continue;
            }
        };

        let Some((_, state)) = &mut start else {
            return Err(wrong(line, "a fact comes before the line of the player"));
        };
        let FactLine {
            seq: saved_seq,
            time,
            cause,
            ..
        } = fact;
        // The clock has reached the deadline of this consult, so its outcome comes before anything
        // later: behind the wait, or behind that and a move, if a step made them. Then nothing but
        // the ticks up to the deadline can be between. `Core::replay` does the same.
        let now = state.time();
        let consult = state.consult().cloned();
        let late = consult.as_ref().map(|consult| consult.deadline);
        let late = late.filter(|deadline| *deadline <= now);
        let cannot_follow = || wrong(line, CANNOT_FOLLOW);
        // An outcome takes the time of the clock, or the deadline that this has passed.
        let is_due = time == late.unwrap_or(now);
        let fact = match cause {
            Cause::Player => {
                let kind: PlayerFact = kind_of(line, text)?;
                if state.arrival_due() && kind != PlayerFact::Arrived {
                    return Err(cannot_follow());
                }
                // What the fact does not say of what it touches, its entity line has.
                let found = match &kind {
                    PlayerFact::Took { item } => {
                        let kind = items.get(item).map(|item| item.item_kind.as_str());
                        // Of an item that the player used up later, its `used` line has it.
                        let kind =
                            kind.or_else(|| used.get(item).map(|item| item.item_kind.as_str()));
                        kind.map(Found::Item)
                    }
                    PlayerFact::Killed { target, .. } => {
                        dead.get(target).cloned().map(Found::Resident)
                    }
                    _ => None,
                };
                let can_follow = follow(&mut last_place, state, fuel, fitted.as_deref(), &kind);
                can_follow.map_err(|message| wrong(line, message))?;
                match kind {
                    PlayerFact::Jumped { fuel: said, .. } => {
                        unchecked_jump = fuel.is_none().then_some((line, said));
                        fuel = Some(said);
                    }
                    PlayerFact::SetDown { fuel: said, .. } => {
                        fuel = Some(said);
                        unchecked_jump = None;
                    }
                    PlayerFact::Refitted {
                        fuel: said,
                        ref position,
                        ref modules,
                        ..
                    } => {
                        fitted = Some(modules.clone());
                        fuel = Some(said);
                        unchecked_jump = None;
                        if last_place.is_none() {
                            refit_at_the_start = Some(position.clone());
                        }
                    }
                    _ => {}
                }
                let after_a_wait = matches!(
                    state.facts().last().map(Fact::kind),
                    Some(FactKind::Player(PlayerFact::Waited { .. }))
                );
                let stepped = after_a_wait && matches!(kind, PlayerFact::Moved { .. });
                if late.is_some() && !stepped {
                    return Err(cannot_follow());
                }
                let done = match &kind {
                    // The first of these in the log promotes the ship.
                    PlayerFact::TookOff { .. } | PlayerFact::Refitted { .. } => {
                        let found = state.ship().is_none().then(|| ship.clone()).flatten();
                        state.act_on_ship(kind.clone(), found)
                    }
                    _ => state.act(kind.clone(), found),
                };
                done.map_err(|error: CommandError| wrong(line, error.to_string()))?;
                let now = state.time();
                hours = match (&kind, hours) {
                    (PlayerFact::Waited { .. }, _) => Some((time, now)),
                    (_, Some((from, to))) if stepped => Some((from.max(before_last_hour(to)), to)),
                    _ => None,
                };
                Fact::by_player(saved_seq, time, kind)
            }
            Cause::Narrator => {
                let NarratorKind::NarratorShift(proposal) = kind_of(line, text)?;
                // Nor does a shift come before the `arrived` that is due: a game makes that first.
                let consult = consult.filter(|_| late.is_none() && is_due && !state.arrival_due());
                let consult = consult.ok_or_else(cannot_follow)?;
                let accepted = narrator::validate(proposal, &consult, state, now);
                let accepted = accepted.map_err(|error| wrong(line, error.to_string()))?;
                hours = hours.map(|(from, to)| (from.max(time), to));
                state.tick(time, MacroFact::NarratorShift(accepted.clone()));
                Fact::by_narrator(saved_seq, time, accepted)
            }
            Cause::Rule(rule) => {
                let kind: MacroFact = kind_of(line, text)?;
                let can_follow = match &kind {
                    MacroFact::Markets(changed) => {
                        let whole = time.0 % GameTime::HOUR.0 == 0;
                        let in_wait = hours.is_some_and(|(from, to)| from < time && time <= to);
                        let in_order = late.is_none_or(|deadline| time <= deadline);
                        whole && in_wait && in_order && changes(state, changed)
                    }
                    MacroFact::FallbackShift(shift) => {
                        let can_be = |consult| narrator::can_be_fallback(shift, consult);
                        is_due && consult.as_ref().is_some_and(can_be)
                    }
                    MacroFact::NarratorShift(_) => false,
                    MacroFact::Lines(changed) => {
                        let whole = time.0 % GameTime::HOUR.0 == 0;
                        // The rule `transport` runs after the rule `market`, so where the
                        // markets of its hour have a fact, the clock of the log is there.
                        let last = state.facts().last();
                        let behind_market = last.is_some_and(|fact| {
                            fact.time() == time
                                && matches!(fact.kind(), FactKind::Macro(MacroFact::Markets(_)))
                        });
                        let in_wait = hours
                            .is_some_and(|(from, to)| (from < time || behind_market) && time <= to);
                        let in_order = late.is_none_or(|deadline| time <= deadline);
                        whole && in_wait && in_order && changes_lines(state, changed)
                    }
                };
                if !can_follow {
                    return Err(cannot_follow());
                }
                hours = hours.map(|(from, to)| (from.max(time), to));
                state.tick(time, kind.clone());
                Fact::by_rule(saved_seq, time, &rule, kind)
            }
        };
        // As in a replay: the fact that this made, at the end of the log.
        if state.facts().last() != Some(&fact) || saved_seq != seq {
            return Err(wrong(line, CANNOT_FOLLOW));
        }
        seq += 1;
    }

    let Some((position, state)) = start else {
        return Err(LoadError::NoPlayer);
    };
    if let (Some((line, said)), Some((_, ship))) = (unchecked_jump, &ship)
        && said != ship.fuel
    {
        return Err(wrong(line, CANNOT_FOLLOW));
    }
    // With no move in the log, the player has been where their line has them all along.
    let by_the_ship = refit_at_the_start
        .is_none_or(|at| last_place.is_some() || within(&at, &position, SHIP_REACH));
    // A ride stays on its body. While `last_place` is `None`, the player's line says where they
    // boarded.
    let by_the_ride = last_place.is_some()
        || state
            .ride()
            .is_none_or(|ride| ride.place.body == position.body);
    let consult = state.consult();
    let is_late = consult.is_some_and(|consult| consult.deadline <= state.time());
    for (what, same) in [
        ("time", state.time() == saved_time),
        ("outcome of the last consult", !is_late),
        ("arrival of the ride", !state.arrival_due()),
        (
            "place of the player",
            by_the_ship && by_the_ride && last_place.is_none_or(|place| place == position),
        ),
        ("items", *state.items() == items),
        ("markets", *state.markets() == markets),
        ("demand", *state.demand() == demand),
        ("suspended lines", *state.suspended() == suspended),
        ("used items", *state.used() == used),
        ("ship", state.ship() == ship.as_ref()),
        ("purse", state.purse() == purse.as_ref()),
        ("herds", state.kills().herds == herds),
        ("the dead", state.kills().dead == dead),
    ] {
        if !same {
            return Err(LoadError::Facts { what });
        }
    }
    let world = World::new(setting, generators, seed);
    differences.extend(not_here(world, &state).map_err(LoadError::Generate)?);
    Ok((state, LoadReport { differences }))
}

/// What a game holds and `world` does not have, of what the report says: the player, regions
/// under them, and what each item was dropped in or landed in.
fn not_here(world: World, state: &State) -> Result<Vec<Difference>, GenerateError> {
    let mut found = Vec::new();
    let player = state.player();
    let here = world.setting.player().map(|(id, _)| id);
    if here.as_ref() != Some(&player.id) {
        let saved = player.id.clone();
        found.push(Difference::Player { saved, here });
    }
    // An error of a generator is not a body that is gone.
    let body = world.bodies().find(&player.position.body)?;
    // A ship can be at a body without regions. A player on foot cannot.
    let there = if state.aboard() {
        body.is_some()
    } else {
        world.region(&player.position).is_some()
    };
    if !there {
        let body = player.position.body.clone();
        found.push(Difference::PlayerBody { body });
    }
    let parents = Parents::new(&world, state.items().values())?;
    for (id, item) in state.items() {
        if let Place::In { parent, position } = &item.place {
            let here = parents.now(parent, &position.body);
            if here.as_ref() != Some(parent) {
                found.push(Difference::ItemParent {
                    item: id.clone(),
                    saved: parent.clone(),
                    here,
                });
            }
        }
    }
    Ok(found)
}

/// Reads line 1: the seed, the time, and what differs in the generators and the packs.
fn read_header(
    setting: &Setting,
    generators: &GeneratorSet,
    line: usize,
    text: &[u8],
) -> Result<(u64, GameTime, Vec<Difference>), LoadError> {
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
    if saved.setting != here.setting {
        let json = |text| serde_json::to_string(text).expect("a text");
        return Err(LoadError::Differs {
            saved: json(&saved.setting),
            here: json(&here.setting),
        });
    }
    let mut ids = BTreeSet::new();
    if let Some(twice) = saved.packs.iter().find(|pack| !ids.insert(&pack.id)) {
        return Err(wrong(line, format!("the pack {} is there twice", twice.id)));
    }
    Ok((seed, saved.time, differences(&saved, &here)))
}

/// What differs in the generators and the packs of two headers.
fn differences(saved: &Header, here: &Header) -> Vec<Difference> {
    let mut found = Vec::new();
    let names = saved.generators.keys().chain(here.generators.keys());
    for name in BTreeSet::from_iter(names) {
        let [saved, here] = [saved, here].map(|header| header.generators.get(name).copied());
        if saved != here {
            let name = name.clone();
            found.push(Difference::Generator { name, saved, here });
        }
    }
    let of = |header: &Header, id: &str| header.packs.iter().position(|pack| pack.id == id);
    for PackLine { id, version, hash } in &saved.packs {
        let (id, version) = (id.clone(), *version);
        match of(here, &id).map(|k| &here.packs[k]) {
            None => found.push(Difference::PackMissing { id, version }),
            Some(pack) if pack.version != version => found.push(Difference::PackVersion {
                id,
                saved: version,
                here: pack.version,
            }),
            Some(pack) if pack.hash != *hash => {
                found.push(Difference::PackContent { id, version });
            }
            Some(_) => {}
        }
    }
    for PackLine { id, version, .. } in &here.packs {
        if of(saved, id).is_none() {
            let (id, version) = (id.clone(), *version);
            found.push(Difference::PackAdded { id, version });
        }
    }
    let common = |header: &Header, other: &Header| -> Vec<String> {
        let ids = header.packs.iter().map(|pack| &pack.id);
        ids.filter(|id| of(other, id).is_some()).cloned().collect()
    };
    let (saved, here) = (common(saved, here), common(here, saved));
    if saved != here {
        found.push(Difference::PackOrder { saved, here });
    }
    found
}

const CANNOT_FOLLOW: &str = "the fact cannot follow those before it";

/// Refuses a fact whose place is not what the facts before it lead to, a ride that no game can
/// have, and what a player aboard the ship, or one on the ground, cannot do. In a game
/// `Core::command` takes these from the state, so [`State::act`] does not check them. What a
/// command works out from the world is not checked: ADR 0006, D13. `last_place` is where the log
/// has the player, from its first move, drop, take-off, landing or arrival on. Until then a
/// refit has them by the ship. `fuel` is that of the ship as the facts before say it, `None`
/// while none has, and `fitted` the modules that the last refit left.
fn follow(
    last_place: &mut Option<Position>,
    state: &State,
    fuel: Option<u32>,
    fitted: Option<&[String]>,
    kind: &PlayerFact,
) -> Result<(), String> {
    if state.aboard()
        && matches!(
            kind,
            PlayerFact::Took { .. }
                | PlayerFact::Dropped { .. }
                | PlayerFact::Consulted { .. }
                | PlayerFact::Bought { .. }
                | PlayerFact::Boarded { .. }
                | PlayerFact::Refitted { .. }
                | PlayerFact::Killed { .. }
        )
    {
        return Err(CommandError::Aboard.to_string());
    }
    let place = match kind {
        PlayerFact::Moved { to } => to,
        PlayerFact::Dropped { position, .. } => {
            let away = match last_place {
                Some(last) => last != position,
                None => standing(state).is_some_and(|at| !within(position, at, SHIP_REACH)),
            };
            if away {
                return Err(CANNOT_FOLLOW.into());
            }
            position
        }
        PlayerFact::Took { item } => {
            // Whoever dropped it was somewhere, so the last place is known. A throw says no
            // place of the player, but behind it a refit can still have them by the ship.
            if let Some(Place::In { position, .. }) = state.items().get(item).map(|i| &i.place) {
                let near = match last_place {
                    Some(last) => in_reach(position, last),
                    None => {
                        standing(state).is_none_or(|at| within(position, at, SHIP_REACH + REACH))
                    }
                };
                if !near {
                    return Err(CommandError::OutOfReach(item.clone()).to_string());
                }
            }
            return Ok(());
        }
        PlayerFact::Consulted { market } => {
            // A market is under a site. With the ID of the player its shift would have it too, and
            // the next save two lines with one ID.
            return if *market == state.player().id {
                Err(CANNOT_FOLLOW.into())
            } else {
                Ok(())
            };
        }
        // Where the item landed is not where the player was.
        PlayerFact::Threw { position, .. } => return check_centre(position),
        // Where the target was is not where the player was.
        PlayerFact::Killed { position, .. } => return check_centre(position),
        PlayerFact::Waited { .. }
        | PlayerFact::Used { .. }
        | PlayerFact::Slept
        | PlayerFact::Endured { .. } => return Ok(()),
        // Which vehicle left when, and where it goes, is the world's, and is not asked. A ride
        // takes time, and stays on its body. The player does not move until it arrives.
        PlayerFact::Boarded {
            vehicle,
            arrival,
            place,
            ..
        } => {
            let body = body_of_player(last_place.as_ref(), state);
            let elsewhere = body.is_some_and(|body| *body != place.body);
            if *arrival <= state.time() || *vehicle >= MOST_VEHICLES || elsewhere {
                return Err(CANNOT_FOLLOW.into());
            }
            return check_centre(place);
        }
        PlayerFact::Arrived => {
            let ride = state.ride();
            let ride = ride.ok_or_else(|| CommandError::NotRiding.to_string())?;
            if ride.arrival != state.time() {
                return Err(CANNOT_FOLLOW.into());
            }
            &ride.place
        }
        PlayerFact::TookOff { to } => {
            if state.aboard() {
                return Err(CommandError::Aboard.to_string());
            }
            if let (Some(stands), Some(last)) = (standing(state), &last_place)
                && !within(stands, last, SHIP_REACH)
            {
                return Err(CommandError::TooFarFromShip.to_string());
            }
            let body = body_of_player(last_place.as_ref(), state);
            if !state.waited(SEQUENCE) || body.is_some_and(|body| *body != to.body) {
                return Err(CANNOT_FOLLOW.into());
            }
            to
        }
        PlayerFact::Jumped { to, fuel: left } => {
            if !state.aboard() {
                return Err(CommandError::NotAboard.to_string());
            }
            // To another body than the log has the ship at. Which system a body is in is the
            // world's, and so is what the tanks hold; the log shows how long the jump and the
            // filling before it had (ADR 0020, D38).
            let here = last_place.as_ref().is_some_and(|last| last.body == to.body);
            let follows = fuel.is_none_or(|had| match had.checked_sub(*left) {
                // More than then: the tank has filled, before a jump that took this long at least.
                None => state.time().0 - state.fuelled().0 > jump::IN_SYSTEM.0,
                Some(0) => true,
                // Units that are gone: a jump between systems, long enough for them.
                Some(used) => state.waited(jump::least_time(used)),
            });
            if !state.waited(jump::IN_SYSTEM) || here || !follows {
                return Err(CANNOT_FOLLOW.into());
            }
            to
        }
        // Only the world says what the fare was. The price and the balance add up to what the
        // facts before left, or, while none has touched the money, to no more than a record can
        // give.
        PlayerFact::Bought { price, balance, .. } => {
            let had = balance.checked_add(u64::from(*price));
            let follows = match state.purse() {
                Some(purse) => had == Some(purse.balance),
                None => had.is_some_and(|had| had <= u64::from(u32::MAX)),
            };
            return if follows {
                Ok(())
            } else {
                Err(CANNOT_FOLLOW.into())
            };
        }
        PlayerFact::SetDown {
            site,
            position,
            fuel: left,
        } => {
            if !state.aboard() {
                return Err(CommandError::NotAboard.to_string());
            }
            let body = last_place.as_ref().map(|last| &last.body);
            // A landing takes no fuel.
            let lost = fuel.is_some_and(|had| *left < had);
            if !state.waited(SEQUENCE) || body.is_some_and(|body| *body != position.body) || lost {
                return Err(CANNOT_FOLLOW.into());
            }
            check_site(site, position)?;
            position
        }
        // What the modules are, what their tanks hold and what they cost are the world's, and are
        // not asked. The player does not move, and the ship does not.
        PlayerFact::Refitted {
            site,
            position,
            modules,
            paid,
            returned,
            balance,
            ..
        } => {
            modules.iter().try_for_each(|module| check_name(module))?;
            if fitted.is_some_and(|before| !one_bay(before, modules)) {
                return Err(CANNOT_FOLLOW.into());
            }
            check_centre(position)?;
            check_site(site, position)?;
            // Where the ship stands is in the log from its first landing or refit on.
            if let Some((_, ship)) = state.ship()
                && let ShipPlace::Landed {
                    site: stands_in,
                    position: stands,
                } = &ship.place
                && (stands_in != site || stands != position)
            {
                return Err(CANNOT_FOLLOW.into());
            }
            if let Some(last) = last_place
                && !within(position, last, SHIP_REACH)
            {
                return Err(CommandError::TooFarFromShip.to_string());
            }
            // As for a purchase, with what the old module brought.
            let had = u128::from(*balance) + u128::from(*paid);
            let had = had.checked_sub(u128::from(*returned));
            let follows = match state.purse() {
                Some(purse) => had == Some(purse.balance.into()),
                None => had.is_some_and(|had| had <= u128::from(u32::MAX)),
            };
            return if follows {
                Ok(())
            } else {
                Err(CANNOT_FOLLOW.into())
            };
        }
    };
    check_centre(place)?;
    *last_place = Some(place.clone());
    Ok(())
}

/// Whether one refit can make `after` of `before`: it puts another module in one bay, takes
/// one out, or puts one in the first empty bay.
fn one_bay(before: &[String], after: &[String]) -> bool {
    let same = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    match (&before[same..], &after[same..]) {
        ([_, old @ ..], [_, new @ ..]) if old == new => true,
        ([_, old @ ..], new) => old == new,
        ([], new) => new.len() == 1,
    }
}

/// Where the ship stands, once the log has landed or refitted it.
fn standing(state: &State) -> Option<&Position> {
    match &state.ship()?.1.place {
        ShipPlace::Landed { position, .. } => Some(position),
        ShipPlace::Flown => None,
    }
}

/// The body that the log has the player on: that of their last place, or, while there is none,
/// that of the ship that stands, which a refit has had them by.
fn body_of_player<'a>(last: Option<&'a Position>, state: &'a State) -> Option<&'a PathId> {
    last.or_else(|| standing(state)).map(|at| &at.body)
}

/// Refuses what can be no site of the body of `position`: a site is a region and a slot under it.
fn check_site(site: &PathId, position: &Position) -> Result<(), String> {
    let below = site.path().strip_prefix(position.body.path());
    if below.is_none_or(|rest| !rest.starts_with('/') || rest.split('/').count() != 3) {
        return Err(CommandError::NoSuchSite(site.clone()).to_string());
    }
    Ok(())
}

/// Whether a tick can have made this: it names a market at least, in the order of the IDs, and
/// none that is as it was, as far as the log says that.
fn changes(state: &State, changed: &[ChangedMarket]) -> bool {
    let is_new = |market: &ChangedMarket| {
        let ChangedMarket { id, stock, price } = market;
        let (stock, price) = (*stock, *price);
        state.markets().get(id) != Some(&StoredMarket { stock, price })
    };
    !changed.is_empty() && changed.is_sorted_by(|a, b| a.id < b.id) && changed.iter().all(is_new)
}

/// Whether a tick can have changed these lines: one or more, in the order of the IDs, and each
/// suspended or let run again that was not so before.
fn changes_lines(state: &State, changed: &[ChangedLine]) -> bool {
    let is_new = |line: &ChangedLine| line.suspended != state.suspended().contains_key(&line.id);
    !changed.is_empty() && changed.is_sorted_by(|a, b| a.id < b.id) && changed.iter().all(is_new)
}

/// Refuses an item kind or a module kind that no pack can give.
fn check_name(name: &str) -> Result<(), String> {
    if is_segment(name) {
        Ok(())
    } else {
        Err(format!(
            "{name:?} is no plain name of at most {MOST_SEGMENT} bytes"
        ))
    }
}

/// Whether this can be the ID of a player or a ship: a pack puts them directly under a realm,
/// whose ID has one segment.
fn in_a_realm(id: &PathId) -> bool {
    id.layer() == Layer::Auth && id.path().split('/').count() == 2
}

/// Refuses the centre of a body, which is no place in any world.
fn check_centre(place: &Position) -> Result<(), String> {
    if place.coordinates == [0.0; 3] {
        return Err(CommandError::NoSuchPlace.to_string());
    }
    Ok(())
}

/// The state in an entity line whose kind is known.
fn state_of<'a, S: Deserialize<'a>>(line: usize, text: &'a [u8]) -> Result<S, LoadError> {
    match parse(line, text)? {
        Line::Entity(EntityLine { state, .. }) => Ok(state),
        Line::Fact(_) => unreachable!("it was the line of an entity"),
    }
}

/// The kind in the line of a fact whose cause is known.
fn kind_of<'a, K: Deserialize<'a>>(line: usize, text: &'a [u8]) -> Result<K, LoadError> {
    match parse(line, text)? {
        Line::Fact(FactLine { kind, .. }) => Ok(kind),
        Line::Entity(_) => unreachable!("it was the line of a fact"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fact::LOOKS;
    use std::path::Path;

    /// The log need not name markets that a pack has, so a small save can have a shift for each of
    /// very many on one day. What the game and the load ask of the log grows with its length only.
    /// It counts the looks through `Fact::time` and `Fact::kind`. A scan inside `fact.rs` is not
    /// seen.
    #[test]
    fn no_shift_of_the_narrator_looks_back_over_the_log() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-narrator");
        let setting = Setting::load(&root.join("setting.toml")).unwrap_or_else(|e| panic!("{e}"));
        let generators = GeneratorSet::standard();
        let position = Position {
            body: "auth:/rim/lode/pebble".parse().unwrap(),
            coordinates: [0.0, 0.0, 1500.0],
        };
        let mut state = State::new(7, "auth:/rim/player".parse().unwrap(), position);
        let looks = LOOKS.get();
        for n in 0..1000 {
            let market: PathId = format!("auth:/rim/market-{n}").parse().unwrap();
            let consulted = PlayerFact::Consulted {
                market: market.clone(),
            };
            state.act(consulted, None).unwrap();
            let text = "x".to_owned();
            let proposal = ShiftDemand {
                market,
                percent: 5,
                text,
            };
            let consult = state.consult().unwrap();
            let accepted = narrator::validate(proposal, consult, &state, GameTime(0));
            state.tick(GameTime(0), MacroFact::NarratorShift(accepted.unwrap()));
        }
        let made = LOOKS.get() - looks;
        let save = write(&setting, &generators, &state).unwrap();
        let looks = LOOKS.get();
        let (loaded, _) = read(&setting, &generators, &save).unwrap_or_else(|e| panic!("{e}"));
        let read = LOOKS.get() - looks;
        assert_eq!(loaded.facts(), state.facts());
        let facts = 2000;
        assert_eq!(loaded.facts().len(), facts);
        for looks in [made, read] {
            assert!(
                looks <= 5 * facts as u64,
                "{made} and {read} looks at {facts} facts"
            );
        }
    }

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
