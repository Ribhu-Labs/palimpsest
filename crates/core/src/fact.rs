//! Facts, and the state that they make. State has private fields, and outside this module
//! only `State::act` changes them: code there that sets one itself does not compile. Code
//! in the core that replaces the whole state by that of a new game still does (AGENTS.md,
//! rule 8; `docs/adr/0005-core-api-facts-and-state.md`, D5).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize, Serializer, ser::Error};

use crate::{
    clock::GameTime,
    command::CommandError,
    determinism::{ContentHasher, NonFinite},
    path_id::PathId,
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
    /// The IDs of the items that the player carries.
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

/// Where a promoted item is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Place {
    /// With the player.
    Carried,
    /// In a building, a site or a region.
    In { parent: PathId, position: Position },
}

/// What happened, when, and who or what made it happen.
///
/// Only the player changes individual entities. A simulation rule makes macro facts:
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

/// Who or what made a fact.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Cause {
    Player,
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
    /// The player let `duration` pass, from the time of the fact on, in one command or
    /// in several.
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
}

/// What changes macro state only. There is no macro state yet, and so no such fact.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum MacroFact {}

impl Fact {
    pub fn by_player(seq: u64, time: GameTime, kind: PlayerFact) -> Self {
        Self {
            seq,
            time,
            cause: Cause::Player,
            kind: FactKind::Player(kind),
        }
    }

    pub fn by_rule(seq: u64, time: GameTime, rule: &str, kind: MacroFact) -> Self {
        Self {
            seq,
            time,
            cause: Cause::Rule(rule.to_owned()),
            kind: FactKind::Macro(kind),
        }
    }

    /// Its place in the fact log, from 0.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn time(&self) -> GameTime {
        self.time
    }

    pub fn cause(&self) -> &Cause {
        &self.cause
    }

    pub fn kind(&self) -> &FactKind {
        &self.kind
    }
}

/// Everything about a game that is stored. What follows from it is computed.
pub(crate) struct State {
    seed: u64,
    time: GameTime,
    player: Player,
    /// The promoted items.
    items: BTreeMap<PathId, StoredItem>,
    facts: Vec<Fact>,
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
            facts: Vec::new(),
        }
    }

    /// Makes the change of a fact of the player, at the time it is now, and puts the fact
    /// in the log, or does nothing if the fact cannot follow those before it.
    ///
    /// The first take of an item promotes it. For that, `item_kind` is what the item is: for
    /// a command what the layers below say, and in a load what the entity line of the item
    /// says, which is taken on trust (`docs/adr/0006-save-format.md`, D13). Its place, the
    /// rest of its state, is what the take changes.
    ///
    /// Moves and waits touch nothing. Those at the end of the log become at most a wait, a
    /// move and a wait, so that a player who only looks around does not make it grow.
    pub fn act(&mut self, kind: PlayerFact, item_kind: Option<&str>) -> Result<(), CommandError> {
        let time = self.time;
        match &kind {
            PlayerFact::Moved { to } => {
                self.player.position = to.clone();
                // Only a wait can be behind the last move with nothing else in between.
                let wait = self.facts.pop_if(|last| {
                    matches!(last.kind, FactKind::Player(PlayerFact::Waited { .. }))
                });
                self.facts
                    .pop_if(|last| matches!(last.kind, FactKind::Player(PlayerFact::Moved { .. })));
                if let Some(Fact {
                    time,
                    kind: FactKind::Player(wait),
                    ..
                }) = wait
                {
                    self.log(time, wait);
                }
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
                match (self.items.get_mut(item), item_kind) {
                    (Some(stored), _) => stored.place = Place::Carried,
                    (None, Some(item_kind)) => {
                        let stored = StoredItem {
                            item_kind: item_kind.to_owned(),
                            place: Place::Carried,
                        };
                        self.items.insert(item.clone(), stored);
                    }
                    (None, None) => return Err(CommandError::NoSuchItem(item.clone())),
                }
                self.player.carried.insert(item.clone());
            }
            PlayerFact::Dropped {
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
        }
        self.log(time, kind);
        Ok(())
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

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn time(&self) -> GameTime {
        self.time
    }

    pub fn player(&self) -> &Player {
        &self.player
    }

    /// The promoted items.
    pub fn items(&self) -> &BTreeMap<PathId, StoredItem> {
        &self.items
    }

    pub fn facts(&self) -> &[Fact] {
        &self.facts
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
        Ok(hasher.finish())
    }
}

fn hash_position(hasher: &mut ContentHasher, position: &Position) -> Result<(), NonFinite> {
    hasher.str(position.body.as_str());
    position.coordinates.iter().try_for_each(|x| hasher.f64(*x))
}
