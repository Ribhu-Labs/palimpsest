//! Facts, and the state that they make. State has private fields, and outside this module
//! only `State::act`, `State::act_on_ship`, which applies the fact of a take-off or a refit, and
//! `State::tick` change them: code there that sets one itself does not compile. What
//! the types are known not to stop is listed in
//! `docs/adr/0005-core-api-facts-and-state.md`, D5 (AGENTS.md, rule 8).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize, Serializer, ser::Error};

use crate::{
    clock::GameTime,
    combat::Kills,
    command::CommandError,
    determinism::{ContentHasher, NonFinite},
    generators::Resident,
    life::{LEAST_SLEEP, Life},
    narrator::{self, AcceptedShift, ShiftDemand},
    path_id::{Layer, PathId},
    transport::Ticket,
};

/// A point on or above a body, or under its ground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub body: PathId,
    /// In metres from the centre of the body, along axes that turn with it.
    #[serde(serialize_with = "finite")]
    pub coordinates: [f64; 3],
}

/// `serde_json` writes a float that is not finite as `null`, which does not load.
fn finite<S: Serializer>(coordinates: &[f64; 3], serializer: S) -> Result<S::Ok, S::Error> {
    if coordinates.iter().all(|x| x.is_finite()) {
        coordinates.serialize(serializer)
    } else {
        Err(S::Error::custom(NonFinite))
    }
}

/// The one human playing, as an entity of the world.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Player {
    pub id: PathId,
    pub position: Position,
    /// The IDs of the items that the player carries. [`crate::command::Core::player`] leaves out
    /// one that is in the air, which a save still has as carried.
    pub carried: BTreeSet<PathId>,
}

/// The full state of a promoted item: the saved layer has it, and the layers below no
/// longer count for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredItem {
    pub item_kind: String,
    pub place: Place,
}

/// The full state of a killed resident, as [`StoredItem`] is that of a promoted item: what the
/// `resident` generator gave for them at the kill. No change of a generator or a pack changes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredResident {
    pub home: PathId,
    pub work: PathId,
    pub shift_start: u32,
    pub shift_length: u32,
}

impl From<&Resident> for StoredResident {
    fn from(resident: &Resident) -> Self {
        Self {
            home: resident.home.clone(),
            work: resident.work.clone(),
            shift_start: resident.shift_start,
            shift_length: resident.shift_length,
        }
    }
}

impl StoredResident {
    /// Whether the resident with the ID `id` can have this: they, their home and their work are
    /// directly in one generated site, and the shift starts in the day and ends on it. The world
    /// leaves out a resident for whom that is not so, and a load refuses their line.
    pub fn fits(&self, id: &PathId) -> bool {
        fn site(id: &PathId) -> Option<(Layer, &str)> {
            let (site, _) = id.path().rsplit_once('/')?;
            Some((id.layer(), site))
        }
        id.layer() == Layer::Gen
            && site(&self.home) == site(id)
            && site(&self.work) == site(id)
            && self.shift_start < 24
            && self.shift_length <= 24 - self.shift_start
    }
}

/// What a fact touches and does not say, which the state takes a copy of: the kind of the item
/// that is taken, or the resident who is killed. A command asks the world for it, and a load the
/// entity line.
pub(crate) enum Found<'a> {
    Item(&'a str),
    Resident(StoredResident),
}

/// A promoted item that the player has used up: it is nowhere any more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UsedItem {
    pub item_kind: String,
}

/// The full state of the ship from its first take-off or refit on, as [`StoredItem`] is that of
/// an item.
/// A field more would be another save format, so `hull` is here before anything changes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredShip {
    pub place: ShipPlace,
    /// The IDs of its module kinds, in the order of the bays.
    pub modules: Vec<String>,
    /// In units of fuel.
    pub fuel: u32,
    /// The damage that it has taken.
    pub hull: u32,
}

/// Where the ship is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ShipPlace {
    /// Where the player is, who is aboard.
    Flown,
    /// Landed at a site.
    Landed { site: PathId, position: Position },
}

/// Where a promoted item is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Place {
    /// With the player.
    Carried,
    /// In a building, a site or a region.
    In { parent: PathId, position: Position },
}

/// The state of a line that the rule `transport` has suspended. A line that runs has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredLine {
    /// The hour of the tick that suspended it.
    pub since: GameTime,
}

/// The state of a market once a macro tick has changed it. Until then it is what its record
/// gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredMarket {
    pub stock: u32,
    pub price: u32,
}

/// The shift that holds for a market: what it uses in a tick is this many percent more than its
/// record says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredDemand {
    pub percent: i32,
}

/// A question to the narrator that has no outcome yet.
#[derive(Clone, Debug)]
pub(crate) struct Consult {
    /// That of its fact.
    pub number: u64,
    pub market: PathId,
    /// When the time for an answer is over. It is later than the consult, and the clock has not
    /// passed it, but while the facts of a wait are made.
    pub deadline: GameTime,
}

/// What happened, when, and who or what made it happen.
///
/// Only the player changes individual entities. The narrator makes macro facts
/// ([`Fact::by_narrator`]), and so does a simulation rule:
///
/// ```
/// use palimpsest_core::{clock::GameTime, fact::{Fact, MacroFact}};
///
/// fn a_rule_decides(kind: MacroFact) -> Fact {
///     Fact::by_rule(0, GameTime(0), "some-rule", kind)
/// }
/// ```
///
/// A rule that moves the player does not compile:
///
/// ```compile_fail,E0308
/// use palimpsest_core::{clock::GameTime, fact::{Fact, PlayerFact}};
///
/// fn a_rule_decides(kind: PlayerFact) -> Fact {
///     Fact::by_rule(0, GameTime(0), "some-rule", kind)
/// }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    seq: u64,
    time: GameTime,
    cause: Cause,
    kind: FactKind,
}

/// Who or what made a fact. A save has these as they are here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Cause {
    Player,
    /// The narrator, whose proposal the validator took.
    Narrator,
    /// A simulation rule, by its name.
    Rule(String),
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum FactKind {
    Player(PlayerFact),
    Macro(MacroFact),
}

/// What only the player causes. It may change an individual entity. A save has these as
/// they are here, so another name for one, or for a field of it, is another save format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum PlayerFact {
    /// The player is at `to` since the time of the fact.
    Moved { to: Position },
    /// The player let `duration` pass, from the time of the fact on: in waits, in live steps,
    /// or in both.
    Waited { duration: GameTime },
    /// The player carries `item` since the time of the fact.
    Took { item: PathId },
    /// The player put `item`, which they carried, at `position`. That is in `parent`: a
    /// building, a site or a region.
    Dropped {
        item: PathId,
        parent: PathId,
        position: Position,
    },
    /// The player asked for news at `market`. What came of it is a later fact.
    Consulted { market: PathId },
    /// The player used up `item`, which they carried. `feeds`, `waters` and `heals` are what its
    /// kind gave then, so that a change of a pack changes no old fact.
    Used {
        item: PathId,
        feeds: bool,
        waters: bool,
        heals: u32,
    },
    /// The player slept, and woke at the time of the fact. The time of the sleep passed in the
    /// `Waited` before it, which is one fact with the waits right before the sleep.
    Slept,
    /// `item`, which the player threw, came down at `position` at the time of the fact. That is
    /// in `parent`, as of a drop: a building, a site or a region.
    Threw {
        item: PathId,
        parent: PathId,
        position: Position,
    },
    /// What harms the player changed at the time of the fact, or an animal hurt them then, or the
    /// game started in a harm
    /// (`docs/adr/0022-life-wildlife-and-combat.md`, E3). `health` is what they had left then, in
    /// 216,000ths of a point, and the others what each takes from then on, in points of health
    /// per standard hour.
    Endured {
        health: u64,
        oxygen: u32,
        temperature: u32,
        radiation: u32,
        toxins: u32,
    },
    /// The player took off in the ship, which is at `to` since the time of the fact, with the
    /// player aboard. The time of the take-off passed in the `Waited` before it.
    TookOff { to: Position },
    /// The ship jumped, with the player aboard, and is at `to` since the time of the fact, with
    /// `fuel` left. The time of the jump passed in the `Waited` before it.
    Jumped { to: Position, fuel: u32 },
    /// The player landed the ship at `site`. It stands at `position` since the time of the fact,
    /// with `fuel` in its tanks, and so does the player. The time of the landing passed in the
    /// `Waited` before it.
    SetDown {
        site: PathId,
        position: Position,
        fuel: u32,
    },
    /// The player bought a ticket for one ride on `line` to its stop `to`, for `price`, and had
    /// `balance` left, both in the smallest unit of money.
    Bought {
        line: PathId,
        to: PathId,
        price: u32,
        balance: u64,
    },
    /// The player boarded the vehicle `vehicle` of `line`, which left their stop at the time of
    /// the fact, with their ticket to the stop `to`. It reaches `place`, that of `to`, at
    /// `arrival`.
    Boarded {
        line: PathId,
        vehicle: u32,
        to: PathId,
        arrival: GameTime,
        place: Position,
    },
    /// The ride is over: the player stands at the place of the `Boarded` before it since the time
    /// of the fact.
    Arrived,
    /// The player changed a module of the ship, which stands at `position` at `site`. It has
    /// `modules` since the time of the fact, front first, and `fuel`, what their tanks hold. The
    /// player paid `paid`, got `returned`, and had `balance` left, all in the smallest unit of
    /// money.
    Refitted {
        site: PathId,
        position: Position,
        modules: Vec<String>,
        fuel: u32,
        paid: u32,
        returned: u32,
        balance: u64,
    },
    /// The player killed `target`, a resident or an animal, who was at `position` (ADR 0022,
    /// C5): with `weapon`, an item that they carry, or with none. Of an animal `left` is the
    /// count that the kill left its herd with, from which it regrows (C6), and of a resident it
    /// is `None`. What such a kill copies of the resident is not in the fact: it is in their
    /// `dead` line, as what a take copies of an item is in the line of the item.
    Killed {
        target: PathId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weapon: Option<PathId>,
        ranged: bool,
        position: Position,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left: Option<u64>,
    },
}

/// What changes macro state only. A save has these as they are here, as it has those of the
/// player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum MacroFact {
    /// The rule `market` in one macro tick: each market that it changed, in the order of the IDs.
    Markets(Vec<ChangedMarket>),
    /// The narrator, whose proposal the validator took. A text with it is read as a proposal, and
    /// has to pass the validator again.
    #[serde(skip_deserializing)]
    NarratorShift(AcceptedShift),
    /// The rule `narrator-fallback`, where the narrator had nothing that the validator took.
    FallbackShift(ShiftDemand),
    /// The rule `transport` in one macro tick: each line that it suspended or let run again, in
    /// the order of the IDs.
    Lines(Vec<ChangedLine>),
}

/// Whether a line is suspended since a macro tick, which changed that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangedLine {
    pub id: PathId,
    pub suspended: bool,
}

/// The state of a market since a macro tick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangedMarket {
    pub id: PathId,
    pub stock: u32,
    /// Of one unit of the good, in the smallest unit of money.
    pub price: u32,
}

impl Fact {
    pub fn by_player(seq: u64, time: GameTime, kind: PlayerFact) -> Self {
        Self {
            seq,
            time,
            cause: Cause::Player,
            kind: FactKind::Player(kind),
        }
    }

    /// Takes any name with any [`MacroFact`]. Why no wrong pair gets into a game is in
    /// `docs/adr/0005-core-api-facts-and-state.md`, D4.
    pub fn by_rule(seq: u64, time: GameTime, rule: &str, kind: MacroFact) -> Self {
        Self {
            seq,
            time,
            cause: Cause::Rule(rule.to_owned()),
            kind: FactKind::Macro(kind),
        }
    }

    /// The outcome of a consult that the narrator made. Only the validator gives an
    /// [`AcceptedShift`], so a proposal does not compile here:
    ///
    /// ```compile_fail,E0308
    /// use palimpsest_core::{clock::GameTime, fact::Fact, narrator::ShiftDemand};
    ///
    /// fn the_narrator_decides(proposal: ShiftDemand) -> Fact {
    ///     Fact::by_narrator(0, GameTime(0), proposal)
    /// }
    /// ```
    pub fn by_narrator(seq: u64, time: GameTime, shift: AcceptedShift) -> Self {
        Self {
            seq,
            time,
            cause: Cause::Narrator,
            kind: FactKind::Macro(MacroFact::NarratorShift(shift)),
        }
    }

    /// Its place in the fact log, from 0.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn time(&self) -> GameTime {
        #[cfg(test)]
        LOOKS.set(LOOKS.get() + 1);
        self.time
    }

    pub fn cause(&self) -> &Cause {
        &self.cause
    }

    pub fn kind(&self) -> &FactKind {
        #[cfg(test)]
        LOOKS.set(LOOKS.get() + 1);
        &self.kind
    }
}

#[cfg(test)]
thread_local! {
    /// How often this thread asked a fact for its time or its kind.
    pub(crate) static LOOKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The player's money and ticket, as a save has them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredPurse {
    /// What the player has, in the smallest unit of money.
    pub balance: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<Ticket>,
}

/// A herd that was hunted, as the last kill in it left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredHerd {
    pub count: u64,
    /// Of that kill.
    pub time: GameTime,
}

/// The ride that the player is on, as its `boarded` fact says it.
#[derive(Clone)]
pub(crate) struct StoredRide {
    pub line: PathId,
    pub vehicle: u32,
    pub to: PathId,
    pub arrival: GameTime,
    pub place: Position,
}

/// Everything about a game that is stored. What follows from it is computed.
#[derive(Clone)]
pub(crate) struct State {
    seed: u64,
    time: GameTime,
    player: Player,
    /// The promoted items.
    items: BTreeMap<PathId, StoredItem>,
    /// The items that the player has used up. None of them is in `items`.
    used: BTreeMap<PathId, UsedItem>,
    /// The ship, from its first take-off or refit on.
    ship: Option<(PathId, StoredShip)>,
    /// The markets that a macro tick has changed.
    markets: BTreeMap<PathId, StoredMarket>,
    /// The shifts, by market. A pack need not have the market any more.
    demand: BTreeMap<PathId, StoredDemand>,
    /// The suspended lines. A pack need not have the line any more.
    suspended: BTreeMap<PathId, StoredLine>,
    /// From the first fact of money or of a ticket on. Until then the money is what the
    /// player's record says.
    purse: Option<StoredPurse>,
    /// From a boarding to its arrival. It follows from the facts.
    ride: Option<StoredRide>,
    facts: Vec<Fact>,
    /// It follows from the facts, and is kept so that no step has to look for it.
    consult: Option<Consult>,
    /// When the narrator last changed each market. It follows from the facts too, and is kept so
    /// that no proposal has to look for it.
    narrated: BTreeMap<PathId, GameTime>,
    /// It follows from the facts too: `condition` would else look over the whole log.
    life: Life,
    /// The time of the last fact that holds the fuel of the ship, or the start of the game. The
    /// tank refills from then on.
    fuelled: GameTime,
    /// It follows from the facts.
    kills: Kills,
}

impl State {
    /// The state at the start of a game.
    pub fn new(seed: u64, player: PathId, position: Position) -> Self {
        Self {
            seed,
            time: GameTime::default(),
            player: Player {
                id: player,
                position,
                carried: BTreeSet::new(),
            },
            items: BTreeMap::new(),
            used: BTreeMap::new(),
            ship: None,
            markets: BTreeMap::new(),
            demand: BTreeMap::new(),
            suspended: BTreeMap::new(),
            purse: None,
            ride: None,
            facts: Vec::new(),
            consult: None,
            narrated: BTreeMap::new(),
            life: Life::default(),
            fuelled: GameTime::default(),
            kills: Kills::default(),
        }
    }

    /// Makes the change of a fact of the player, at the time it is now, and puts the fact
    /// in the log, or does nothing if the fact cannot follow those before it.
    ///
    /// The first take of an item promotes it. For that, `found` is what the item is: for
    /// a command what the layers below say, and in a load what the entity line of the item
    /// says, which is taken on trust (`docs/adr/0006-save-format.md`, D13). Its place, the
    /// rest of its state, is what the take changes. A kill of a resident promotes them in the
    /// same way: `found` is what they are, for a command what the generator gives, and in a load
    /// what their `dead` line says. A kill of one without it is refused.
    ///
    /// Moves, waits and `endured`s touch no item. Those at the end of the log have at most one
    /// move, one `endured` and no two waits side by side, so that a player who only looks around,
    /// or who steps in and out of a harm, does not make it grow.
    ///
    /// Of a dead player it takes a move, a wait, an `endured` and the landing of a thrown item
    /// alone (ADR 0022, E5). Of a player on a ride it takes no move, take, drop, consult,
    /// take-off, purchase, boarding, refit or kill.
    pub fn act(&mut self, kind: PlayerFact, found: Option<Found>) -> Result<(), CommandError> {
        let time = self.time;
        let does = !matches!(
            kind,
            PlayerFact::Moved { .. }
                | PlayerFact::Waited { .. }
                | PlayerFact::Endured { .. }
                | PlayerFact::Threw { .. }
        );
        if does && self.life.dead(time) {
            return Err(CommandError::Dead);
        }
        if matches!(
            kind,
            PlayerFact::Moved { .. }
                | PlayerFact::Took { .. }
                | PlayerFact::Dropped { .. }
                | PlayerFact::Consulted { .. }
                | PlayerFact::TookOff { .. }
                | PlayerFact::Bought { .. }
                | PlayerFact::Boarded { .. }
                | PlayerFact::Refitted { .. }
                | PlayerFact::Killed { .. }
        ) {
            self.on_foot()?;
        }
        match &kind {
            PlayerFact::Killed {
                target,
                weapon,
                ranged,
                left,
                ..
            } => {
                match weapon {
                    Some(item) if !self.player.carried.contains(item) => {
                        return Err(CommandError::NotCarried(item.clone()));
                    }
                    // Without a weapon nobody attacks at range.
                    None if *ranged => return Err(CommandError::BadKill(target.clone())),
                    _ => {}
                }
                let resident = match found {
                    Some(Found::Resident(resident)) => Some(resident),
                    _ => None,
                };
                if !self.kills.add(target, *left, time, resident) {
                    return Err(CommandError::BadKill(target.clone()));
                }
            }
            PlayerFact::Moved { to } => {
                self.player.position = to.clone();
                self.replace(|kind| matches!(kind, PlayerFact::Moved { .. }));
            }
            &PlayerFact::Endured {
                health,
                oxygen,
                temperature,
                radiation,
                toxins,
            } => {
                let harm = [oxygen, temperature, radiation, toxins];
                if !self.life.endured(time, health, harm) {
                    return Err(CommandError::BadCondition);
                }
                self.replace(|kind| matches!(kind, PlayerFact::Endured { .. }));
            }
            PlayerFact::Waited { duration } => {
                let end = time
                    .0
                    .checked_add(duration.0)
                    .ok_or(CommandError::EndOfTime)?;
                self.time = GameTime(end);
            }
            PlayerFact::Took { item } => {
                if self.player.carried.contains(item) {
                    return Err(CommandError::AlreadyCarried(item.clone()));
                }
                if self.used.contains_key(item) {
                    return Err(CommandError::NoSuchItem(item.clone()));
                }
                match (self.items.get_mut(item), found) {
                    (Some(stored), _) => stored.place = Place::Carried,
                    (None, Some(Found::Item(item_kind))) => {
                        let stored = StoredItem {
                            item_kind: item_kind.to_owned(),
                            place: Place::Carried,
                        };
                        self.items.insert(item.clone(), stored);
                    }
                    (None, _) => return Err(CommandError::NoSuchItem(item.clone())),
                }
                self.player.carried.insert(item.clone());
            }
            PlayerFact::Dropped {
                item,
                parent,
                position,
            }
            | PlayerFact::Threw {
                item,
                parent,
                position,
            } => {
                let stored = self.items.get_mut(item);
                let Some(stored) = stored.filter(|stored| stored.place == Place::Carried) else {
                    return Err(CommandError::NotCarried(item.clone()));
                };
                stored.place = Place::In {
                    parent: parent.clone(),
                    position: position.clone(),
                };
                self.player.carried.remove(item);
            }
            PlayerFact::Consulted { market } => {
                if let Some(open) = &self.consult {
                    return Err(CommandError::ConsultOpen(open.market.clone()));
                }
                if time == GameTime(u64::MAX) {
                    return Err(CommandError::EndOfTime);
                }
                self.consult = Some(Consult {
                    number: self.facts.len() as u64,
                    market: market.clone(),
                    deadline: GameTime(time.0.saturating_add(narrator::ANSWER_TIME.0)),
                });
            }
            PlayerFact::Used {
                item,
                feeds,
                waters,
                heals,
            } => {
                if !self.player.carried.contains(item) {
                    return Err(CommandError::NotCarried(item.clone()));
                }
                if !feeds && !waters && *heals == 0 {
                    return Err(CommandError::GivesNothing(item.clone()));
                }
                let stored = self.items.remove(item).expect("a carried item is stored");
                let used = UsedItem {
                    item_kind: stored.item_kind,
                };
                self.used.insert(item.clone(), used);
                self.player.carried.remove(item);
                self.life.used(time, *feeds, *waters, *heals);
            }
            PlayerFact::Slept => {
                if !self.waited(LEAST_SLEEP) {
                    return Err(CommandError::SleepTooShort);
                }
                self.life.slept(time);
            }
            // What else a take-off or a landing asks of the facts before it is in
            // `save::follow`: a command and a replay have checked more.
            PlayerFact::TookOff { to } => {
                let (_, ship) = self.ship.as_mut().ok_or(CommandError::NoShip)?;
                ship.place = ShipPlace::Flown;
                self.player.position = to.clone();
            }
            PlayerFact::Jumped { to, fuel } => {
                let (_, ship) = self.ship.as_mut().ok_or(CommandError::NoShip)?;
                ship.fuel = *fuel;
                self.fuelled = time;
                self.player.position = to.clone();
            }
            PlayerFact::SetDown {
                site,
                position,
                fuel,
            } => {
                let (_, ship) = self.ship.as_mut().ok_or(CommandError::NoShip)?;
                ship.place = ShipPlace::Landed {
                    site: site.clone(),
                    position: position.clone(),
                };
                ship.fuel = *fuel;
                self.fuelled = time;
                self.player.position = position.clone();
            }
            PlayerFact::Bought {
                line, to, balance, ..
            } => {
                // A held ticket of a suspended line does not stand in the way of another.
                if let Some(ticket) = self.purse.as_ref().and_then(|p| p.ticket.as_ref())
                    && self.runs(&ticket.line).is_ok()
                {
                    return Err(CommandError::TicketHeld(ticket.line.clone()));
                }
                self.runs(line)?;
                self.purse = Some(StoredPurse {
                    balance: *balance,
                    ticket: Some(Ticket {
                        line: line.clone(),
                        to: to.clone(),
                    }),
                });
            }
            PlayerFact::Boarded {
                line,
                vehicle,
                to,
                arrival,
                place,
            } => {
                self.runs(line)?;
                let held = self.purse.as_mut().filter(|purse| {
                    let ticket = purse.ticket.as_ref();
                    ticket.is_some_and(|ticket| ticket.line == *line && ticket.to == *to)
                });
                held.ok_or(CommandError::NoTicket)?.ticket = None;
                self.ride = Some(StoredRide {
                    line: line.clone(),
                    vehicle: *vehicle,
                    to: to.clone(),
                    arrival: *arrival,
                    place: place.clone(),
                });
            }
            PlayerFact::Arrived => {
                let ride = self.ride.take().ok_or(CommandError::NotRiding)?;
                self.player.position = ride.place;
            }
            // The place too: a ship that the load of a save promotes by this fact has that of
            // its line, which a later fact can have changed.
            PlayerFact::Refitted {
                site,
                position,
                modules,
                fuel,
                balance,
                ..
            } => {
                let (_, ship) = self.ship.as_mut().ok_or(CommandError::NoShip)?;
                ship.place = ShipPlace::Landed {
                    site: site.clone(),
                    position: position.clone(),
                };
                ship.modules.clone_from(modules);
                ship.fuel = *fuel;
                self.fuelled = time;
                let ticket = self.purse.take().and_then(|purse| purse.ticket);
                self.purse = Some(StoredPurse {
                    balance: *balance,
                    ticket,
                });
            }
        }
        self.log(time, kind);
        Ok(())
    }

    /// A take-off or a refit. The first of these promotes the ship: `found` is its ID and what it
    /// has until then, for a command what the layers below say, and in a load what the entity
    /// line of the ship says.
    pub fn act_on_ship(
        &mut self,
        kind: PlayerFact,
        found: Option<(PathId, StoredShip)>,
    ) -> Result<(), CommandError> {
        if self.ship.is_none() {
            self.ship = Some(found.ok_or(CommandError::NoShip)?);
        }
        self.act(kind, None)
    }

    /// Whether the last fact of the player is a wait of `duration` or more, as before a sleep, a
    /// take-off, a jump and a landing: behind it are at most the ticks and the fallback that it
    /// reached.
    pub fn waited(&self, duration: GameTime) -> bool {
        let last = self.facts.iter().rev().find_map(|fact| match &fact.kind {
            FactKind::Player(kind) => Some(kind),
            FactKind::Macro(_) => None,
        });
        matches!(last, Some(PlayerFact::Waited { duration: waited }) if *waited >= duration)
    }

    /// Refuses with `Riding` what a player on a ride cannot do (ADR 0021, D35). A command asks
    /// this before it does anything.
    pub fn on_foot(&self) -> Result<(), CommandError> {
        match self.ride {
            Some(_) => Err(CommandError::Riding),
            None => Ok(()),
        }
    }

    pub fn fuelled(&self) -> GameTime {
        self.fuelled
    }

    pub fn ride(&self) -> Option<&StoredRide> {
        self.ride.as_ref()
    }

    /// Whether the player is on a ride whose arrival the clock has reached, and lived to it: then
    /// the next fact of the player is `Arrived`.
    pub fn arrival_due(&self) -> bool {
        let ride = self.ride.as_ref();
        ride.is_some_and(|ride| ride.arrival <= self.time && !self.life.dead(ride.arrival))
    }

    /// The ship, if it has ever taken off or been refitted.
    pub fn ship(&self) -> Option<&(PathId, StoredShip)> {
        self.ship.as_ref()
    }

    /// Whether the player is aboard the ship, which is then flown.
    pub fn aboard(&self) -> bool {
        matches!(&self.ship, Some((_, ship)) if ship.place == ShipPlace::Flown)
    }

    /// Takes out of the moves, waits and `endured`s at the end of the log the one that `is` says,
    /// if there is one: the fact that is to follow them says what it said (D13 of ADR 0005).
    fn replace(&mut self, is: fn(&PlayerFact) -> bool) {
        let ends = |fact: &Fact| {
            !matches!(
                fact.kind,
                FactKind::Player(
                    PlayerFact::Moved { .. }
                        | PlayerFact::Waited { .. }
                        | PlayerFact::Endured { .. }
                )
            )
        };
        let tail = self.facts.iter().rposition(ends).map_or(0, |at| at + 1);
        let found = self.facts[tail..]
            .iter()
            .position(|fact| matches!(&fact.kind, FactKind::Player(kind) if is(kind)));
        let Some(at) = found else { return };
        // Those behind it are put back one by one, so that waits that now meet become one.
        for fact in self.facts.split_off(tail + at).into_iter().skip(1) {
            if let FactKind::Player(kind) = fact.kind {
                self.log(fact.time, kind);
            }
        }
    }

    /// Puts a fact of the player at the end of the log. A wait right after a wait makes
    /// that one longer.
    fn log(&mut self, time: GameTime, kind: PlayerFact) {
        if let PlayerFact::Waited { duration } = &kind
            && let Some(last) = self.facts.last_mut()
            && let FactKind::Player(PlayerFact::Waited { duration: before }) = &mut last.kind
        {
            // The clock has counted both, so the sum is not past the end of time.
            before.0 += duration.0;
            return;
        }
        let seq = self.facts.len() as u64;
        self.facts.push(Fact::by_player(seq, time, kind));
    }

    /// Makes the change of a macro fact and puts the fact in the log: that of a simulation rule
    /// in the macro tick of a whole hour, or the outcome of the open consult. What its cause is
    /// follows from its kind. The caller has checked that the clock has reached that time, what
    /// the fact holds, and for an outcome that a consult about this market is open.
    pub fn tick(&mut self, time: GameTime, kind: MacroFact) {
        let cause = match &kind {
            MacroFact::Markets(changed) => {
                for ChangedMarket { id, stock, price } in changed {
                    let (stock, price) = (*stock, *price);
                    self.markets
                        .insert(id.clone(), StoredMarket { stock, price });
                }
                Cause::Rule("market".to_owned())
            }
            MacroFact::NarratorShift(accepted) => {
                let shift = accepted.shift();
                self.shift(shift);
                self.narrated.insert(shift.market.clone(), time);
                Cause::Narrator
            }
            MacroFact::FallbackShift(shift) => {
                self.shift(shift);
                Cause::Rule(narrator::FALLBACK.to_owned())
            }
            MacroFact::Lines(changed) => {
                for ChangedLine { id, suspended } in changed {
                    if *suspended {
                        self.suspended
                            .insert(id.clone(), StoredLine { since: time });
                    } else {
                        self.suspended.remove(id);
                    }
                }
                Cause::Rule("transport".to_owned())
            }
        };
        self.facts.push(Fact {
            seq: self.facts.len() as u64,
            time,
            cause,
            kind: FactKind::Macro(kind),
        });
    }

    /// The last shift of a market holds, and the consult about it is over.
    fn shift(&mut self, shift: &ShiftDemand) {
        let percent = shift.percent;
        self.demand
            .insert(shift.market.clone(), StoredDemand { percent });
        self.consult = None;
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn time(&self) -> GameTime {
        self.time
    }

    pub fn player(&self) -> &Player {
        &self.player
    }

    pub fn kills(&self) -> &Kills {
        &self.kills
    }

    /// The promoted items.
    pub fn items(&self) -> &BTreeMap<PathId, StoredItem> {
        &self.items
    }

    /// The items that are used up.
    pub fn used(&self) -> &BTreeMap<PathId, UsedItem> {
        &self.used
    }

    pub fn purse(&self) -> Option<&StoredPurse> {
        self.purse.as_ref()
    }

    pub fn life(&self) -> &Life {
        &self.life
    }

    /// The markets that a macro tick has changed.
    pub fn markets(&self) -> &BTreeMap<PathId, StoredMarket> {
        &self.markets
    }

    /// The shifts, by market.
    pub fn demand(&self) -> &BTreeMap<PathId, StoredDemand> {
        &self.demand
    }

    /// The suspended lines.
    pub fn suspended(&self) -> &BTreeMap<PathId, StoredLine> {
        &self.suspended
    }

    /// Refuses a suspended line.
    pub fn runs(&self, line: &PathId) -> Result<(), CommandError> {
        if self.suspended.contains_key(line) {
            return Err(CommandError::LineSuspended(line.clone()));
        }
        Ok(())
    }

    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }

    /// The consult that is open.
    pub fn consult(&self) -> Option<&Consult> {
        self.consult.as_ref()
    }

    /// When the narrator last changed this market.
    pub fn narrated(&self, market: &PathId) -> Option<GameTime> {
        self.narrated.get(market).copied()
    }

    /// The hash of the state that the facts made, without the facts: a move and then a
    /// wait make the same state as the wait and then the move.
    pub fn hash(&self) -> Result<String, NonFinite> {
        let mut hasher = ContentHasher::default();
        hasher.u64(self.seed);
        hasher.u64(self.time.0);
        // What the player carries is in the state of the items.
        let Player { id, position, .. } = &self.player;
        hasher.str(id.as_str());
        hash_position(&mut hasher, position)?;
        hasher.len(self.items.len());
        for (id, StoredItem { item_kind, place }) in &self.items {
            hasher.str(id.as_str());
            hasher.str(item_kind);
            match place {
                Place::Carried => hasher.u64(0),
                Place::In { parent, position } => {
                    hasher.u64(1);
                    hasher.str(parent.as_str());
                    hash_position(&mut hasher, position)?;
                }
            }
        }
        // Without one the hash is that of a game before there were uses.
        if !self.used.is_empty() {
            hasher.str("used");
            hasher.len(self.used.len());
        }
        for (id, UsedItem { item_kind }) in &self.used {
            hasher.str(id.as_str());
            hasher.str(item_kind);
        }
        // Without one the hash is that of a game before there was a ship.
        if let Some((id, ship)) = &self.ship {
            let StoredShip {
                place,
                modules,
                fuel,
                hull,
            } = ship;
            hasher.str("ship");
            hasher.str(id.as_str());
            match place {
                ShipPlace::Flown => hasher.u64(0),
                ShipPlace::Landed { site, position } => {
                    hasher.u64(1);
                    hasher.str(site.as_str());
                    hash_position(&mut hasher, position)?;
                }
            }
            hasher.len(modules.len());
            for module in modules {
                hasher.str(module);
            }
            hasher.u64((*fuel).into());
            hasher.u64((*hull).into());
        }
        // Without one the hash is that of a game before there were markets.
        if !self.markets.is_empty() {
            hasher.len(self.markets.len());
        }
        for (id, StoredMarket { stock, price }) in &self.markets {
            hasher.str(id.as_str());
            hasher.u64((*stock).into());
            hasher.u64((*price).into());
        }
        // As with the markets. The text keeps the two lists apart.
        if !self.demand.is_empty() {
            hasher.str("demand");
            hasher.len(self.demand.len());
        }
        for (id, StoredDemand { percent }) in &self.demand {
            hasher.str(id.as_str());
            hasher.i64((*percent).into());
        }
        // As with the markets.
        if !self.suspended.is_empty() {
            hasher.str("suspended");
            hasher.len(self.suspended.len());
        }
        for (id, StoredLine { since }) in &self.suspended {
            hasher.str(id.as_str());
            hasher.u64(since.0);
        }
        // Without one the hash is that of a game before there was money.
        if let Some(StoredPurse { balance, ticket }) = &self.purse {
            hasher.str("purse");
            hasher.u64(*balance);
            hasher.len(ticket.is_some().into());
            if let Some(Ticket { line, to }) = ticket {
                hasher.str(line.as_str());
                hasher.str(to.as_str());
            }
        }
        // Without one the hash is that of a game without a ride.
        if let Some(StoredRide {
            line,
            vehicle,
            to,
            arrival,
            place,
        }) = &self.ride
        {
            hasher.str("ride");
            hasher.str(line.as_str());
            hasher.u64((*vehicle).into());
            hasher.str(to.as_str());
            hasher.u64(arrival.0);
            hash_position(&mut hasher, place)?;
        }
        // Without a kill the hash is that of a game before there were kills.
        let Kills {
            herds,
            numbers,
            dead,
        } = &self.kills;
        if !herds.is_empty() {
            hasher.str("herds");
            hasher.len(herds.len());
        }
        for (id, StoredHerd { count, time }) in herds {
            hasher.str(id.as_str());
            hasher.u64(*count);
            hasher.u64(time.0);
        }
        for (herd, killed) in numbers {
            hasher.str(herd.as_str());
            hasher.len(killed.len());
            killed.iter().for_each(|&k| hasher.u64(k));
        }
        if !dead.is_empty() {
            hasher.str("dead");
            hasher.len(dead.len());
        }
        for (id, resident) in dead {
            let StoredResident {
                home,
                work,
                shift_start,
                shift_length,
            } = resident;
            hasher.str(id.as_str());
            hasher.str(home.as_str());
            hasher.str(work.as_str());
            hasher.u64((*shift_start).into());
            hasher.u64((*shift_length).into());
        }
        Ok(hasher.finish())
    }
}

fn hash_position(hasher: &mut ContentHasher, position: &Position) -> Result<(), NonFinite> {
    hasher.str(position.body.as_str());
    position.coordinates.iter().try_for_each(|x| hasher.f64(*x))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wait of a player is shorter ([`crate::command::MOST_WAIT`]), but not the fact of one.
    #[test]
    fn a_wait_can_end_at_the_end_of_time_and_not_later() {
        let position = Position {
            body: "auth:/rim/moon".parse().unwrap(),
            coordinates: [1.0, 0.0, 0.0],
        };
        let mut state = State::new(7, "auth:/rim/player".parse().unwrap(), position);
        let waited = |units| PlayerFact::Waited {
            duration: GameTime(units),
        };
        state.act(waited(5), None).unwrap();
        let error = state.act(waited(u64::MAX - 4), None);
        assert_eq!(error, Err(CommandError::EndOfTime));
        assert_eq!(state.time(), GameTime(5));
        let log = |units| [Fact::by_player(0, GameTime(0), waited(units))];
        assert_eq!(state.facts(), log(5));
        state.act(waited(u64::MAX - 5), None).unwrap();
        assert_eq!(state.time(), GameTime(u64::MAX));
        assert_eq!(state.facts(), log(u64::MAX));
    }
}
