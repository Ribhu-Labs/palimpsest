//! The live level: the player's motion in steps of a fixed length, and what of it is stored
//! (`docs/adr/0008-live-level-and-gravity.md`).

use crate::{
    clock::GameTime,
    command::CommandError,
    fact::{FactKind, Player, PlayerFact, State},
    frame::Frame,
    lookup::{LookupError, World, dot, unit},
    record::RecordType,
};

/// The motion of one live step, in seconds.
const SECONDS: f64 = 1.0 / 60.0;

/// The game time of one live step: 24 times as long as its motion.
const STEP: GameTime = GameTime(24);

/// In metres per second.
const WALK_SPEED: f64 = 4.0;
const JUMP_SPEED: f64 = 3.0;

/// A player at rest is on the ground up to this height above it, and a fall ends there. In
/// metres.
const ON_GROUND: f64 = 1.0e-3;

/// What the steps since the last commit made, and what the next one does. None of it is stored
/// before [`Live::commit`] makes facts of it.
pub(crate) struct Live {
    /// Since the last commit.
    steps: u64,
    /// The stored one, but for the position.
    pub player: Player,
    /// Away from the centre of the body, in metres per second. 0 on the ground.
    speed: f64,
    /// The way to walk, along east and north of the player's region, at most 1 long.
    walk: [f64; 2],
    jump: bool,
}

impl Live {
    pub fn new(player: &Player) -> Self {
        Self {
            steps: 0,
            player: player.clone(),
            speed: 0.0,
            walk: [0.0; 2],
            jump: false,
        }
    }

    pub fn set_move_input(&mut self, [right, forward]: [f64; 2], heading: f64) {
        let (sin, cos) = libm::sincos(heading);
        let length = libm::hypot(right, forward);
        let part = if length > 1.0 { 1.0 / length } else { 1.0 };
        let walk = [forward * sin + right * cos, forward * cos - right * sin];
        let walk = walk.map(|x| x * part);
        self.walk = if walk.iter().all(|x| x.is_finite()) {
            walk
        } else {
            [0.0; 2]
        };
    }

    pub fn jump(&mut self) {
        self.jump = true;
    }

    /// The player is somewhere else, at rest.
    pub fn stop(&mut self) {
        self.speed = 0.0;
    }

    /// The time after the steps since the last commit, which was at `stored`.
    pub fn time(&self, stored: GameTime) -> GameTime {
        GameTime(stored.0 + self.steps * STEP.0)
    }

    /// Makes facts of the steps since the last commit, if there are any: the time that they
    /// took, and then where they brought the player. The motion goes on.
    pub fn commit(&mut self, state: &mut State) {
        self.log(state);
        self.steps = 0;
    }

    fn log(&self, state: &mut State) {
        if self.steps > 0 {
            let waited = PlayerFact::Waited {
                duration: self.time(GameTime(0)),
            };
            let moved = PlayerFact::Moved {
                to: self.player.position.clone(),
            };
            for fact in [waited, moved] {
                let done = state.act(fact, None);
                done.expect("a step past the end of time is refused");
            }
        }
    }

    /// What `read` says of the state as a commit now would leave `state`.
    /// shortcut: this makes a copy of the state from its facts; let `State` be cloned when a
    /// log is so long that this takes much of the time of a save.
    pub fn committed<T>(&self, state: &State, read: impl FnOnce(&State) -> T) -> T {
        if self.steps == 0 {
            return read(state);
        }
        // As a load does it. With no move in the log, the player is still at the start.
        let player = state.player();
        let mut copy = State::new(state.seed(), player.id.clone(), player.position.clone());
        for fact in state.facts() {
            let kind = match fact.kind() {
                FactKind::Player(kind) => kind,
                FactKind::Macro(kind) => match *kind {},
            };
            let item_kind = match kind {
                PlayerFact::Took { item } => state.items().get(item),
                _ => None,
            };
            let item_kind = item_kind.map(|item| item.item_kind.as_str());
            let done = copy.act(kind.clone(), item_kind);
            done.expect("the facts made this state before");
        }
        self.log(&mut copy);
        read(&copy)
    }

    /// Takes one step at the time `now`, or changes nothing. By semi-implicit Euler: the
    /// speed changes first, and the new speed moves the player. Says whether they landed.
    pub fn step(&mut self, world: &World, now: GameTime) -> Result<bool, CommandError> {
        if now.0.checked_add(STEP.0).is_none() {
            return Err(CommandError::EndOfTime);
        }
        let position = &self.player.position;
        let body = &position.body;
        let ground = world.ground(body).map_err(LookupError::from)?;
        let ground = ground.ok_or_else(|| CommandError::NoSuchBody(body.clone()))?;
        let record = world.setting.record(RecordType::Body, body.as_str());
        let gm = record.and_then(|record| record.float("gm"));
        let gm = gm.ok_or_else(|| CommandError::Lacks {
            body: body.clone(),
            field: "gm",
        })?;
        // Not by the square of the radius, which can be no number.
        let gravity = gm / ground.radius / ground.radius;

        let mut up = unit(position.coordinates);
        let height = dot(position.coordinates, up);
        let mut floor = ground.radius_at(up);
        let walks = self.walk != [0.0; 2];
        let stands = self.speed == 0.0 && height <= floor + ON_GROUND;
        // Not worked out again, or rounding would move whoever stands.
        if stands && !walks && !self.jump && height >= floor - ON_GROUND {
            self.steps += 1;
            return Ok(false);
        }
        // Whoever is below the ground is on it.
        let height = if stands { floor } else { height };

        if walks {
            let region = world.region(position).ok_or(CommandError::NoSuchPlace)?;
            let shape = world.setting.body(body.as_str());
            let frame = shape.and_then(|shape| Frame::surface(region, shape));
            let frame = frame.ok_or(CommandError::NoSuchPlace)?;
            let [east, north] = self.walk;
            let way = frame.out_of_axes([east, north, 0.0]);
            // Along the horizon of the player, not that of the middle of the region.
            let along = dot(way, up);
            let level = unit([0, 1, 2].map(|k| way[k] - along * up[k]));
            let far = libm::hypot(east, north) * WALK_SPEED * SECONDS;
            up = unit([0, 1, 2].map(|k| up[k] + level[k] * (far / height)));
            floor = ground.radius_at(up);
        }

        let (mut height, mut speed) = (height, self.speed);
        let jumps = stands && self.jump;
        if jumps {
            speed = JUMP_SPEED;
        }
        let flies = jumps || !stands;
        if flies {
            speed -= gravity * SECONDS;
            height += speed * SECONDS;
        }
        let lands = flies && height <= floor + ON_GROUND;
        if lands || !flies {
            (height, speed) = (floor, 0.0);
        }
        let coordinates = up.map(|x| x * height);
        // A teleport takes any finite place, and a pack nearly any radius and `gm`.
        if !coordinates.iter().all(|x| x.is_finite()) || coordinates == [0.0; 3] {
            return Err(CommandError::NoSuchPlace);
        }
        self.steps += 1;
        self.player.position.coordinates = coordinates;
        self.speed = speed;
        self.jump = false;
        Ok(lands)
    }
}
