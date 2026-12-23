//! The core: one game, which changes only by commands and is read by queries
//! (`docs/adr/0005-core-api-facts-and-state.md`).

use std::fmt;

use crate::{
    clock::GameTime,
    fact::{EndOfTime, Fact, FactKind, Player, PlayerFact, Position, State},
    generators::{GenerateError, GeneratorSet},
    lookup::{Entity, LookupError, World},
    path_id::PathId,
    setting::Setting,
};

/// A game: all its truth, for one setting and one seed.
pub struct Core {
    setting: Setting,
    generators: GeneratorSet,
    state: State,
}

/// What the player does.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Command {
    /// Puts the player at `to`, in no time. It need not be on the ground.
    Teleport { to: Position },
    /// Lets `duration` pass.
    Wait { duration: GameTime },
}

/// What a command made happen.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    PlayerMoved { to: Position },
    TimePassed { now: GameTime },
}

/// Why a command did nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CommandError {
    /// The setting has no body with this ID that has regions.
    NoSuchBody(PathId),
    /// The coordinates are the centre of the body, or not all finite.
    NoSuchPlace,
    /// The clock cannot count so far.
    EndOfTime,
}

/// Why no game starts.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NewGameError {
    /// No pack of the setting has a `player` record.
    NoPlayer,
    /// The ground is too far from the centre of the body for a number.
    NoGround,
    Generate(GenerateError),
}

/// Why a fact log cannot be replayed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReplayError {
    NewGame(NewGameError),
    /// The game of this setting cannot have this fact after those before it.
    Fact {
        seq: u64,
    },
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoSuchBody(id) => write!(f, "no body with regions has the ID {id}"),
            Self::NoSuchPlace => {
                f.write_str("a place is three finite numbers that are not all zero")
            }
            Self::EndOfTime => f.write_str("the clock cannot count so far"),
        }
    }
}

impl std::error::Error for CommandError {}

impl fmt::Display for NewGameError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoPlayer => f.write_str("no pack of the setting has a player"),
            Self::NoGround => f.write_str("the player cannot stand on the ground of its body"),
            Self::Generate(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for NewGameError {}

impl From<GenerateError> for NewGameError {
    fn from(error: GenerateError) -> Self {
        Self::Generate(error)
    }
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NewGame(error) => error.fmt(f),
            Self::Fact { seq } => {
                write!(
                    f,
                    "fact {seq} cannot follow the facts before it in this game"
                )
            }
        }
    }
}

impl std::error::Error for ReplayError {}

impl Core {
    /// Starts a game. The player is on the ground, above or below the place that the
    /// `player` record gives: how high the ground is depends on the seed.
    pub fn new_game(setting: Setting, seed: u64) -> Result<Self, NewGameError> {
        let generators = GeneratorSet::standard();
        let (id, start) = setting.player().ok_or(NewGameError::NoPlayer)?;
        let world = World {
            setting: &setting,
            generators: &generators,
            seed,
        };
        let position = world.on_ground(&start)?;
        let position = position.filter(|position| world.region(position).is_some());
        let position = position.ok_or(NewGameError::NoGround)?;
        Ok(Self {
            state: State::new(seed, Player { id, position }),
            setting,
            generators,
        })
    }

    /// The game in which `facts` happened, from its start. They are the whole fact log
    /// of a game with this setting and this seed.
    pub fn replay(setting: Setting, seed: u64, facts: &[Fact]) -> Result<Self, ReplayError> {
        let mut core = Self::new_game(setting, seed).map_err(ReplayError::NewGame)?;
        for (seq, fact) in (0..).zip(facts) {
            match fact.kind() {
                FactKind::Player(kind) => {
                    // The same place in the log, and the same time. Its number too: a fact
                    // that takes the place of the one before it is the last one as well.
                    let done = core.act(kind.clone());
                    let made = core.facts().last();
                    if done.is_err() || made != Some(fact) || fact.seq() != seq {
                        return Err(ReplayError::Fact { seq });
                    }
                }
                FactKind::Macro(kind) => match *kind {},
            }
        }
        Ok(core)
    }

    /// Does what the player wants and says what happened, or changes nothing.
    pub fn command(&mut self, command: Command) -> Result<Vec<Event>, CommandError> {
        match command {
            Command::Teleport { to } => {
                self.act(PlayerFact::Moved { to: to.clone() })?;
                Ok(vec![Event::PlayerMoved { to }])
            }
            Command::Wait { duration } => {
                self.act(PlayerFact::Waited { duration })?;
                Ok(vec![Event::TimePassed { now: self.time() }])
            }
        }
    }

    /// Checks a fact of the player against the world, and adds it.
    fn act(&mut self, kind: PlayerFact) -> Result<(), CommandError> {
        if let PlayerFact::Moved { to } = &kind {
            if self.setting.body(to.body.as_str()).is_none() {
                return Err(CommandError::NoSuchBody(to.body.clone()));
            }
            if self.world().region(to).is_none() {
                return Err(CommandError::NoSuchPlace);
            }
        }
        let done = self.state.act(kind);
        done.map_err(|EndOfTime| CommandError::EndOfTime)
    }

    fn world(&self) -> World<'_> {
        World {
            setting: &self.setting,
            generators: &self.generators,
            seed: self.state.seed(),
        }
    }

    pub fn time(&self) -> GameTime {
        self.state.time()
    }

    pub fn player(&self) -> &Player {
        self.state.player()
    }

    /// The fact log, in order. A command can change the moves and waits at its end: with
    /// no other fact in between, they are at most a wait, a move and a wait.
    pub fn facts(&self) -> &[Fact] {
        self.state.facts()
    }

    /// The hash of all state that is stored but the fact log, which is how that state
    /// came about. It compares two games of one setting.
    pub fn state_hash(&self) -> String {
        let hash = self.state.hash();
        hash.expect("a position is checked before it is stored")
    }

    /// The ID of the region that a position is in, above or below its ground. `None` if
    /// it is the centre of its body, or if the setting has no such body with regions.
    pub fn region(&self, position: &Position) -> Option<PathId> {
        let region = self.world().region(position)?;
        position.body.child(&region.slot()).ok()
    }

    /// The site, building, container or item with this ID, if it is in the world.
    pub fn entity(&self, id: &PathId) -> Result<Option<Entity>, LookupError> {
        Ok(self.world().entity(id)?)
    }

    /// The sites, buildings, containers and items within `radius` metres of the player,
    /// in a straight line, in the order of their IDs.
    pub fn nearby(&self, radius: f64) -> Result<Vec<Entity>, LookupError> {
        self.world().nearby(&self.player().position, radius)
    }
}
