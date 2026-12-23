//! Facts, and the state that they make. State has private fields, and only
//! [`State::act`] changes one, so a change without a fact does not compile (AGENTS.md,
//! rule 8; `docs/adr/0005-core-api-facts-and-state.md`).

use crate::{
    clock::GameTime,
    determinism::{ContentHasher, NonFinite},
    path_id::PathId,
};

/// A point on or above a body, or under its ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Position {
    pub body: PathId,
    /// In metres from the centre of the body, along axes that turn with it.
    pub coordinates: [f64; 3],
}

/// The one human playing, as an entity of the world.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Player {
    pub id: PathId,
    pub position: Position,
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

/// What only the player causes. It may change an individual entity.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PlayerFact {
    /// The player is at `to` since the time of the fact.
    Moved { to: Position },
    /// The player let `duration` pass, from the time of the fact on.
    Waited { duration: GameTime },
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
    facts: Vec<Fact>,
}

/// The clock would pass the end of game time.
#[derive(Debug)]
pub(crate) struct EndOfTime;

impl State {
    pub fn new(seed: u64, player: Player) -> Self {
        Self {
            seed,
            time: GameTime::default(),
            player,
            facts: Vec::new(),
        }
    }

    /// Adds a fact of the player, at the time it is now, and makes its change.
    pub fn act(&mut self, kind: PlayerFact) -> Result<(), EndOfTime> {
        let time = self.time;
        match &kind {
            PlayerFact::Moved { to } => {
                self.player.position = to.clone();
                // Moves with nothing in between are one fact, so that a player who only
                // looks around does not make the log grow.
                let moved =
                    |fact: &Fact| matches!(fact.kind, FactKind::Player(PlayerFact::Moved { .. }));
                self.facts.pop_if(|last| moved(last));
            }
            PlayerFact::Waited { duration } => {
                let end = time.0.checked_add(duration.0).ok_or(EndOfTime)?;
                self.time = GameTime(end);
            }
        }
        let seq = self.facts.len() as u64;
        self.facts.push(Fact::by_player(seq, time, kind));
        Ok(())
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

    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }

    /// The hash of the state that the facts made, without the facts: one long wait and
    /// two short ones make the same state.
    pub fn hash(&self) -> Result<String, NonFinite> {
        let mut hasher = ContentHasher::default();
        hasher.u64(self.seed);
        hasher.u64(self.time.0);
        let Player { id, position } = &self.player;
        hasher.str(id.as_str());
        hasher.str(position.body.as_str());
        for x in position.coordinates {
            hasher.f64(x)?;
        }
        Ok(hasher.finish())
    }
}
