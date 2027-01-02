//! The live level: the motion of the player, of the ship that they fly and of what they throw, in
//! steps of a fixed length, and what of it is stored (`docs/adr/0008-live-level-and-gravity.md`; a
//! throw: `docs/adr/0022-life-wildlife-and-combat.md`; flight:
//! `docs/adr/0020-ships-flight-and-the-drive.md`).

use std::collections::BTreeMap;

use crate::{
    clock::GameTime,
    combat::{Attack, Wounds},
    command::CommandError,
    fact::{Player, PlayerFact, Position, State},
    flight::{self, Attractor, Input, Motion},
    frame::Frame,
    lookup::{Ground, LookupError, World, dot, has_direction, unit, within},
    path_id::PathId,
    system::Bodies,
    wildlife::{ANIMAL_DISTANCE, Acting},
};

/// The motion of one live step, in seconds.
pub(crate) const SECONDS: f64 = 1.0 / 60.0;

/// The time units of one live step: 24 times as long as its motion.
pub(crate) const STEP: u64 = 24;

/// In metres per second, as is [`LEAST_WALK_SPEED`].
const WALK_SPEED: f64 = 4.0;
const LEAST_WALK_SPEED: f64 = 1.5;
/// From this gravity on, in metres per second squared, walking is at [`WALK_SPEED`].
const FULL_WALK_GRAVITY: f64 = 6.0;
const JUMP_SPEED: f64 = 3.0;
/// In metres per second, at the start of a throw.
const THROW_SPEED: f64 = 10.0;

/// A player at rest is on the ground up to this height above it, and a fall ends there. In
/// metres.
const ON_GROUND: f64 = 1.0e-3;

/// The gravity of a body, in metres per second squared.
pub(crate) fn gravity(bodies: Bodies, body: &PathId) -> Result<f64, CommandError> {
    let shape = bodies.shape(body);
    let shape = shape.ok_or_else(|| CommandError::NoSuchBody(body.clone()))?;
    let gm = gm_of(bodies, body)?;
    // Not by the square of the radius, which can be no number.
    Ok(gm / shape.radius / shape.radius)
}

/// The `gm` of a body, without which it has no gravity.
pub(crate) fn gm_of(bodies: Bodies, body: &PathId) -> Result<f64, CommandError> {
    bodies.gm(body).ok_or_else(|| CommandError::Lacks {
        body: body.clone(),
        field: "gm",
    })
}

/// The walking speed on a body, in metres per second (ADR 0008, D5).
pub(crate) fn walk_speed(bodies: Bodies, body: &PathId) -> f64 {
    let Ok(gravity) = gravity(bodies, body) else {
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

/// What the steps since the last commit made, and what the next one does. The state of the game
/// has none of it before [`Live::commit`]. A save has the facts of the steps
/// ([`Live::committed`]), but no speed, input, velocity or attitude, and not how an item flies.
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
    /// What the pilot asks for. It stays until the next call.
    pub input: Input,
    /// Of the ship that the player is aboard, in metres per second along the axes of its body.
    pub velocity: [f64; 3],
    /// Of that ship, as [`Motion::attitude`]. `None` is level where the ship is.
    attitude: Option<[f64; 4]>,
    /// The items in the air. The stored state has each as carried until it lands.
    thrown: BTreeMap<PathId, Flight>,
    /// What the next step resolves.
    pub attack: Option<Attack>,
    pub wounds: Wounds,
    pub acting: Acting,
}

/// An item in the air.
pub(crate) struct Flight {
    pub at: Position,
    /// Of the body that it was thrown on.
    gravity: f64,
    /// Away from the centre of the body, in metres per second.
    speed: f64,
    /// Up crossed with the velocity over the ground. It turns the item along one great circle,
    /// and is zero for a throw straight up or down, which has no way over the ground.
    turn: [f64; 3],
}

impl Flight {
    /// Where the next step brings the item, and whether that is on the ground. By the rule of a
    /// fall: the speed changes first, and the new speed moves it.
    fn next(&self, world: &World) -> Result<(Self, bool), CommandError> {
        let body = &self.at.body;
        let ground = ground(world, body)?;
        let up = unit(self.at.coordinates);
        let height = dot(self.at.coordinates, up);
        let way = cross(self.turn, up);
        let up = unit([0, 1, 2].map(|k| up[k] + way[k] * (SECONDS / height)));
        let floor = ground.radius_at(up);
        let speed = self.speed - self.gravity * SECONDS;
        let height = height + speed * SECONDS;
        let lands = height <= floor + ON_GROUND;
        let height = if lands { floor } else { height };
        let at = Position {
            body: body.clone(),
            coordinates: up.map(|x| x * height),
        };
        if world.region(&at).is_none() {
            return Err(CommandError::NoSuchPlace);
        }
        let flight = Self { at, speed, ..*self };
        Ok((flight, lands))
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn ground(world: &World, body: &PathId) -> Result<Ground, CommandError> {
    let ground = world.ground(body).map_err(LookupError::from)?;
    ground.ok_or_else(|| CommandError::NoSuchBody(body.clone()))
}

/// The unit vector along the horizon of whoever is at `position`, with the zenith `up`, in the
/// way that `east` and `north` give along the axes of the middle of their region.
fn level(
    world: &World,
    position: &Position,
    up: [f64; 3],
    [east, north]: [f64; 2],
) -> Result<[f64; 3], CommandError> {
    let region = world.region(position).ok_or(CommandError::NoSuchPlace)?;
    let shape = world.bodies().shape(&position.body);
    let frame = shape.and_then(|shape| Frame::surface(region, shape));
    let frame = frame.ok_or(CommandError::NoSuchPlace)?;
    let way = frame.out_of_axes([east, north, 0.0]);
    // Along the horizon at the place, not that of the middle of the region.
    let along = dot(way, up);
    Ok(unit([0, 1, 2].map(|k| way[k] - along * up[k])))
}

impl Live {
    pub fn new(player: &Player) -> Self {
        Self {
            steps: 0,
            player: player.clone(),
            speed: 0.0,
            walk: [0.0; 2],
            jump: false,
            input: Input {
                thrust: [0.0; 3],
                turn: [0.0; 3],
                assistance: true,
            },
            velocity: [0.0; 3],
            attitude: None,
            thrown: BTreeMap::new(),
            attack: None,
            wounds: Wounds::default(),
            acting: Acting::new(),
        }
    }

    /// Ends the fight: no attack is to come, everything is whole, and no animal acts.
    pub fn calm(&mut self) {
        self.attack = None;
        self.wounds = Wounds::default();
        self.acting.clear();
    }

    /// Ends what the player has left behind: wounds, and the acting of animals.
    pub fn keep_near(&mut self) {
        let at = &self.player.position;
        self.wounds.keep_near(at);
        self.acting
            .retain(|_, one| within(&one.position, at, ANIMAL_DISTANCE));
    }

    /// The gravity at the player, their zenith, and the unit vector along their horizon toward
    /// `heading`, which is as that of [`Live::set_move_input`]. An error where no step on foot
    /// is taken.
    fn bearing(
        &self,
        world: &World,
        heading: f64,
    ) -> Result<(f64, [f64; 3], [f64; 3]), CommandError> {
        let at = &self.player.position;
        let gravity = gravity(world.bodies(), &at.body)?;
        let up = unit(at.coordinates);
        let (sin, cos) = libm::sincos(heading);
        Ok((gravity, up, level(world, at, up, [sin, cos])?))
    }

    /// The unit vector along which the player aims, who looks toward `heading` and `pitch`
    /// radians above their horizon.
    pub fn aim(&self, world: &World, heading: f64, pitch: f64) -> Result<[f64; 3], CommandError> {
        let (_, up, way) = self.bearing(world, heading)?;
        let (rise, run) = libm::sincos(pitch);
        Ok([0, 1, 2].map(|k| way[k] * run + up[k] * rise))
    }

    /// Takes the stored player, who still has what is in the air.
    pub fn follow(&mut self, stored: &Player) {
        self.player = stored.clone();
        for item in self.thrown.keys() {
            self.player.carried.remove(item);
        }
    }

    pub fn flight(&self, item: &PathId) -> Option<&Flight> {
        self.thrown.get(item)
    }

    /// The items in the air, in the order of their IDs.
    pub fn flights(&self) -> impl Iterator<Item = (&PathId, &Flight)> {
        self.thrown.iter()
    }

    /// Throws `item`, which the player carries, from where they are. `heading` is as that of
    /// [`Live::set_move_input`], and `pitch` the angle from their horizon, upwards. Both are
    /// finite.
    pub fn throw(
        &mut self,
        world: &World,
        item: PathId,
        heading: f64,
        pitch: f64,
    ) -> Result<(), CommandError> {
        let at = self.player.position.clone();
        let (gravity, up, way) = self.bearing(world, heading)?;
        let (rise, run) = libm::sincos(pitch);
        let flight = Flight {
            gravity,
            speed: THROW_SPEED * rise,
            turn: cross(up, way.map(|x| x * (THROW_SPEED * run))),
            at,
        };
        // A teleport takes any finite place. An item that could not take its first step would
        // have every later step refused.
        flight.next(world)?;
        self.player.carried.remove(&item);
        self.thrown.insert(item, flight);
        Ok(())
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

    /// The player is somewhere else, at rest, and a ship with them is level. The inputs stay.
    pub fn stop(&mut self) {
        self.speed = 0.0;
        self.velocity = [0.0; 3];
        self.attitude = None;
    }

    /// How the ship that the player is aboard is turned.
    pub fn attitude(&self) -> [f64; 4] {
        let level = || flight::level(unit(self.player.position.coordinates));
        self.attitude.unwrap_or_else(level)
    }

    /// The time after the steps since the last commit, which was at `stored`.
    pub fn time(&self, stored: GameTime) -> GameTime {
        GameTime(stored.0 + self.steps * STEP)
    }

    /// The time that the steps since the last commit took, which the caller then stores: they are
    /// no steps any more.
    pub fn take_time(&mut self) -> GameTime {
        let passed = self.time(GameTime(0));
        self.steps = 0;
        passed
    }

    /// Makes facts of the steps since the last commit, if there are any: the time that they
    /// took, and then, on foot or aboard, where they brought the player. A ride moves nobody in
    /// the log. The motion goes on.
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
            let moved = state.ride().is_none().then_some(moved);
            for fact in [waited].into_iter().chain(moved) {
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

    /// Takes one step at the time `now`, or changes nothing. Says whether the player landed,
    /// and gives the facts of the items that did, in the order of their IDs. For a player aboard,
    /// `aboard` is the ship, and in place of the motion on foot the step does what
    /// [`Live::flown`] makes of it. For a player on a ride, `ride` is where the vehicle is at the
    /// end of the step, and the player is there.
    pub fn step(
        &mut self,
        world: &World,
        now: GameTime,
        aboard: Option<flight::Ship>,
        ride: Option<Position>,
    ) -> Result<(bool, Vec<PlayerFact>), CommandError> {
        if now.0.checked_add(STEP).is_none() {
            return Err(CommandError::EndOfTime);
        }
        // All of the step is worked out before any of it is kept.
        let mut flown = None;
        let (to, speed, lands) = match aboard {
            Some(ship) => {
                flown = self.flown(world, ship)?;
                let mut to = self.player.position.clone();
                if let Some(motion) = &flown {
                    to.coordinates = motion.place;
                }
                (to, 0.0, false)
            }
            None => match ride {
                Some(place) => (place, 0.0, false),
                None => self.motion(world)?,
            },
        };
        let mut thrown = BTreeMap::new();
        let mut threw = Vec::new();
        for (item, flight) in &self.thrown {
            let (flight, down) = flight.next(world)?;
            if down {
                let parent = world.parent_at(&flight.at)?;
                threw.push(PlayerFact::Threw {
                    item: item.clone(),
                    parent: parent.ok_or(CommandError::NoSuchPlace)?,
                    position: flight.at,
                });
            } else {
                thrown.insert(item.clone(), flight);
            }
        }
        self.thrown = thrown;
        self.steps += 1;
        self.player.position = to;
        self.speed = speed;
        self.jump = false;
        if let Some(motion) = flown {
            self.velocity = motion.velocity;
            self.attitude = Some(motion.attitude);
        }
        Ok((lands, threw))
    }

    /// What the next step makes of the motion of the ship (ADR 0020). `None` where it holds
    /// still, as a changed pack or generator can leave it: its body is gone, or has no `gm`, or
    /// the ship has no thrust. A ship without mass has none: each module that a pack has weighs
    /// something.
    fn flown(&self, world: &World, ship: flight::Ship) -> Result<Option<Motion>, CommandError> {
        let position = &self.player.position;
        let body = &position.body;
        let bodies = world.bodies();
        let radius = bodies.radius(body).map_err(LookupError::from)?;
        let (Some(radius), Some(gm)) = (radius, bodies.gm(body)) else {
            return Ok(None);
        };
        if ship.thrust <= 0.0 {
            return Ok(None);
        }
        let from = Motion {
            place: position.coordinates,
            velocity: self.velocity,
            attitude: self.attitude(),
        };
        // Without terrain the radius is the ground (ADR 0020, D7).
        let ground = world.ground(body).map_err(LookupError::from)?;
        let up = unit(position.coordinates);
        let attractor = Attractor {
            gm,
            radius,
            ground: ground.map_or(radius, |ground| ground.radius_at(up)),
        };
        let to = flight::step(from, ship, attractor, self.input, SECONDS);
        let place = Position {
            body: body.clone(),
            coordinates: to.place,
        };
        // A pack takes nearly any radius, `gm`, ground and thrust.
        if !has_direction(place.coordinates) || !to.velocity.iter().all(|x| x.is_finite()) {
            return Err(CommandError::NoSuchPlace);
        }
        Ok(Some(to))
    }

    /// Where the next step puts the player, their vertical speed there, and whether they land.
    /// By semi-implicit Euler: the speed changes first, and the new speed moves the player.
    fn motion(&self, world: &World) -> Result<(Position, f64, bool), CommandError> {
        let position = &self.player.position;
        let body = &position.body;
        let ground = ground(world, body)?;
        let gravity = gravity(world.bodies(), body)?;

        let mut up = unit(position.coordinates);
        let height = dot(position.coordinates, up);
        let mut floor = ground.radius_at(up);
        let walks = self.walk != [0.0; 2];
        let stands = self.speed == 0.0 && height <= floor + ON_GROUND;
        // Not worked out again, or rounding would move whoever stands.
        if stands && !walks && !self.jump && height >= floor - ON_GROUND {
            return Ok((position.clone(), 0.0, false));
        }
        // Whoever is below the ground is on it.
        let height = if stands { floor } else { height };

        if walks {
            let [east, north] = self.walk;
            let level = level(world, position, up, self.walk)?;
            let far = libm::hypot(east, north) * walk_speed(world.bodies(), body) * SECONDS;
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
        Ok((to, speed, lands))
    }
}
