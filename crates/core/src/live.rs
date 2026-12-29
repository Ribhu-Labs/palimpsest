//! The live level: the player's motion in steps of a fixed length, and what of it is stored
//! (`docs/adr/0008-live-level-and-gravity.md`).

use crate::{
    clock::GameTime,
    command::CommandError,
    fact::{Player, PlayerFact, Position, State},
    frame::Frame,
    lookup::{LookupError, World, dot, unit},
    path_id::PathId,
    record::RecordType,
    setting::Setting,
};

/// The motion of one live step, in seconds.
const SECONDS: f64 = 1.0 / 60.0;

/// The time units of one live step: 24 times as long as its motion.
pub(crate) const STEP: u64 = 24;

/// In metres per second, as is [`LEAST_WALK_SPEED`].
const WALK_SPEED: f64 = 4.0;
const LEAST_WALK_SPEED: f64 = 1.5;
/// From this gravity on, in metres per second squared, walking is at [`WALK_SPEED`].
const FULL_WALK_GRAVITY: f64 = 6.0;
const JUMP_SPEED: f64 = 3.0;

/// A player at rest is on the ground up to this height above it, and a fall ends there. In
/// metres.
const ON_GROUND: f64 = 1.0e-3;

/// The gravity of a body, in metres per second squared.
pub(crate) fn gravity(setting: &Setting, body: &PathId) -> Result<f64, CommandError> {
    let shape = setting.body(body.as_str());
    let shape = shape.ok_or_else(|| CommandError::NoSuchBody(body.clone()))?;
    let record = setting.record(RecordType::Body, body.as_str());
    let gm = record.and_then(|record| record.float("gm"));
    let gm = gm.ok_or_else(|| CommandError::Lacks {
        body: body.clone(),
        field: "gm",
    })?;
    // Not by the square of the radius, which can be no number.
    Ok(gm / shape.radius / shape.radius)
}

/// The walking speed on a body, in metres per second (ADR 0008, D5).
pub(crate) fn walk_speed(setting: &Setting, body: &PathId) -> f64 {
    let Ok(gravity) = gravity(setting, body) else {
        return WALK_SPEED;
    };
    // By comparing: `f64::min` and `f64::max` are banned in the core.
    let gravity = if gravity < FULL_WALK_GRAVITY {
        gravity
    } else {
        FULL_WALK_GRAVITY
    };
    let speed = WALK_SPEED * libm::sqrt(gravity / FULL_WALK_GRAVITY);
    if speed > LEAST_WALK_SPEED {
        speed
    } else {
        LEAST_WALK_SPEED
    }
}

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
        // Half the length, and both parts scaled before they are added: with two very large
        // parts the whole length and the sums would be infinite.
        let half = libm::hypot(right / 2.0, forward / 2.0);
        let part = if half > 0.5 { 0.5 / half } else { 1.0 };
        let [right, forward] = [right * part, forward * part];
        let walk = [forward * sin + right * cos, forward * cos - right * sin];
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
        GameTime(stored.0 + self.steps * STEP)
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
    pub fn committed<T>(&self, state: &State, read: impl FnOnce(&State) -> T) -> T {
        if self.steps == 0 {
            return read(state);
        }
        let mut copy = state.clone();
        self.log(&mut copy);
        read(&copy)
    }

    /// Takes one step at the time `now`, or changes nothing. By semi-implicit Euler: the
    /// speed changes first, and the new speed moves the player. Says whether they landed.
    pub fn step(&mut self, world: &World, now: GameTime) -> Result<bool, CommandError> {
        if now.0.checked_add(STEP).is_none() {
            return Err(CommandError::EndOfTime);
        }
        let position = &self.player.position;
        let body = &position.body;
        let ground = world.ground(body).map_err(LookupError::from)?;
        let ground = ground.ok_or_else(|| CommandError::NoSuchBody(body.clone()))?;
        let gravity = gravity(world.setting, body)?;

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
            let far = libm::hypot(east, north) * walk_speed(world.setting, body) * SECONDS;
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
        let to = Position {
            body: body.clone(),
            coordinates: up.map(|x| x * height),
        };
        // A teleport takes any finite place, and a pack nearly any radius and `gm`.
        if world.region(&to).is_none() {
            return Err(CommandError::NoSuchPlace);
        }
        self.steps += 1;
        self.player.position = to;
        self.speed = speed;
        self.jump = false;
        Ok(lands)
    }
}
