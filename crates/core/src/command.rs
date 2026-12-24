//! The core: one game, which changes only by commands and is read by queries
//! (`docs/adr/0005-core-api-facts-and-state.md`; taking, dropping and saves:
//! `docs/adr/0006-save-format.md`).

use std::fmt;

use crate::{
    clock::GameTime,
    fact::{Fact, FactKind, Place, Player, PlayerFact, Position, State, StoredItem},
    generators::{GenerateError, GeneratorSet},
    lookup::{Entity, EntityKind, LookupError, World, distance},
    path_id::PathId,
    save::{self, LoadError, LoadReport, SaveError},
    setting::Setting,
};

/// How far the player reaches to take an item, in metres.
pub const REACH: f64 = 3.0;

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
    /// Takes an item at most [`REACH`] from the player, out of whatever it is in. The player
    /// then carries it.
    Take { item: PathId },
    /// Puts an item that the player carries where the player is: in the building there, or
    /// else in the site, or else in the region.
    Drop { item: PathId },
}

/// What a command made happen.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    PlayerMoved { to: Position },
    TimePassed { now: GameTime },
    ItemTaken { item: PathId },
    ItemDropped { item: PathId },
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
    /// Nothing in the world has this ID, or it is no item.
    NoSuchItem(PathId),
    /// The item is farther than [`REACH`] from the player, or on another body.
    OutOfReach(PathId),
    /// The player carries the item already.
    AlreadyCarried(PathId),
    /// The player does not carry the item.
    NotCarried(PathId),
    /// What the item of a take is, or what is at the place of a drop, cannot be told.
    Lookup(LookupError),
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
                f.write_str("a position has three finite coordinates that are not all zero")
            }
            Self::EndOfTime => f.write_str("the clock cannot count so far"),
            Self::NoSuchItem(id) => write!(f, "no item has the ID {id}"),
            Self::OutOfReach(id) => write!(f, "{id} is more than {REACH} m away"),
            Self::AlreadyCarried(id) => write!(f, "the player already carries {id}"),
            Self::NotCarried(id) => write!(f, "the player does not carry {id}"),
            Self::Lookup(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for CommandError {}

impl From<LookupError> for CommandError {
    fn from(error: LookupError) -> Self {
        Self::Lookup(error)
    }
}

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
            state: State::new(seed, id, position),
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
                    let command = match kind.clone() {
                        PlayerFact::Moved { to } => Command::Teleport { to },
                        PlayerFact::Waited { duration } => Command::Wait { duration },
                        PlayerFact::Took { item } => Command::Take { item },
                        PlayerFact::Dropped { item, .. } => Command::Drop { item },
                    };
                    // The same place in the log, and the same time. Its number too: a fact
                    // that takes the place of the one before it is the last one as well.
                    let done = core.command(command);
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
        let event = match command {
            Command::Teleport { to } => {
                check_place(&self.world(), &to)?;
                self.state.act(PlayerFact::Moved { to: to.clone() }, None)?;
                Event::PlayerMoved { to }
            }
            Command::Wait { duration } => {
                self.state.act(PlayerFact::Waited { duration }, None)?;
                Event::TimePassed { now: self.time() }
            }
            Command::Take { item } => {
                let Some(Entity {
                    kind: EntityKind::Item(kind),
                    position,
                    ..
                }) = self.entity(&item)?
                else {
                    return Err(CommandError::NoSuchItem(item));
                };
                if !in_reach(&position, &self.player().position) {
                    return Err(CommandError::OutOfReach(item));
                }
                let fact = PlayerFact::Took { item: item.clone() };
                self.state.act(fact, Some(&kind))?;
                Event::ItemTaken { item }
            }
            Command::Drop { item } => {
                if !self.player().carried.contains(&item) {
                    return Err(CommandError::NotCarried(item));
                }
                let position = self.player().position.clone();
                let parent = self.world().building_or_site(&position)?;
                let parent = parent.or_else(|| self.region(&position));
                let fact = PlayerFact::Dropped {
                    item: item.clone(),
                    parent: parent.expect("a position is checked before it is stored"),
                    position,
                };
                self.state.act(fact, None)?;
                Event::ItemDropped { item }
            }
        };
        Ok(vec![event])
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
        if let Some(item) = self.state.items().get(id) {
            return Ok(Some(self.stored(id, item)));
        }
        Ok(self.world().entity(id)?)
    }

    /// The sites, buildings, containers and items within `radius` metres of the player,
    /// in a straight line, in the order of their IDs. What the player carries is not among
    /// them: [`Player::carried`] has it.
    pub fn nearby(&self, radius: f64) -> Result<Vec<Entity>, LookupError> {
        let here = &self.player().position;
        let below = self.world().nearby(here, radius)?;
        Ok(self.with_stored(below, |item, entity| {
            item.place != Place::Carried
                && entity.position.body == here.body
                && distance(entity.position.coordinates, here.coordinates) <= radius
        }))
    }

    /// What is directly in the region, site, building or container with this ID, in the
    /// order of the IDs. For the ID of the player, what they carry.
    pub fn contents(&self, id: &PathId) -> Result<Vec<Entity>, LookupError> {
        let below = self.world().contents(id)?;
        Ok(self.with_stored(below, |_, entity| entity.parent == *id))
    }

    /// A promoted item, as its stored state has it.
    fn stored(&self, id: &PathId, item: &StoredItem) -> Entity {
        let player = self.player();
        let (parent, position) = match &item.place {
            Place::Carried => (&player.id, &player.position),
            Place::In { parent, position } => (parent, position),
        };
        Entity {
            id: id.clone(),
            kind: EntityKind::Item(item.item_kind.clone()),
            parent: parent.clone(),
            position: position.clone(),
        }
    }

    /// Puts the saved layer over what the layers below give: the promoted items go, and the
    /// `wanted` ones of them come back as they are stored.
    /// shortcut: this looks at every promoted item; index them by region when a player has
    /// touched hundreds of thousands.
    fn with_stored(
        &self,
        mut found: Vec<Entity>,
        wanted: impl Fn(&StoredItem, &Entity) -> bool,
    ) -> Vec<Entity> {
        let items = self.state.items();
        found.retain(|entity| !items.contains_key(&entity.id));
        for (id, item) in items {
            let entity = self.stored(id, item);
            if wanted(item, &entity) {
                found.push(entity);
            }
        }
        found.sort_by(|a, b| a.id.cmp(&b.id));
        found
    }

    /// The save of this game (`docs/adr/0006-save-format.md`). The caller decides where the
    /// bytes live.
    pub fn save(&self) -> Result<Vec<u8>, SaveError> {
        save::write(&self.setting, &self.generators, &self.state)
    }

    /// The game of a save, which can be any bytes. A save of another setting, or one whose
    /// packs or generators are not the same now, is an error.
    pub fn load(setting: Setting, bytes: &[u8]) -> Result<(Self, LoadReport), LoadError> {
        let generators = GeneratorSet::standard();
        let state = save::read(&setting, &generators, bytes)?;
        let core = Self {
            setting,
            generators,
            state,
        };
        Ok((core, LoadReport {}))
    }
}

/// Whether a player who is `here` can take what lies at `position`.
pub(crate) fn in_reach(position: &Position, here: &Position) -> bool {
    position.body == here.body && distance(position.coordinates, here.coordinates) <= REACH
}

/// Refuses a place that the player cannot be at.
pub(crate) fn check_place(world: &World, place: &Position) -> Result<(), CommandError> {
    if world.setting.body(place.body.as_str()).is_none() {
        return Err(CommandError::NoSuchBody(place.body.clone()));
    }
    world
        .region(place)
        .map(|_| ())
        .ok_or(CommandError::NoSuchPlace)
}
