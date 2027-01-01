//! The drive: a jump of the ship to another body, of its system or of another
//! (`docs/adr/0020-ships-flight-and-the-drive.md`, "The jump" and "Between systems").

use crate::{
    clock::GameTime,
    command::{CommandError, Core},
    fact::{Position, ShipPlace, StoredShip},
    galaxy_map::{LightYears, MapError, NearSystem, light_years, place},
    lookup::{LookupError, dot, unit},
    path_id::{Layer, PathId},
    ship::{arrival_place, fuel_capacity, jump_range, reach},
    sky,
    system::{Bodies, system_of},
};

/// The game time of a jump inside a system.
pub const IN_SYSTEM: GameTime = GameTime(2 * GameTime::HOUR.0);

/// A jump between systems takes this, and [`PER_LIGHT_YEAR`] for each light year.
const BETWEEN: u64 = 12 * GameTime::HOUR.0;
const PER_LIGHT_YEAR: u64 = 6 * GameTime::HOUR.0;

/// What a jump takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct JumpPlan {
    pub time: GameTime,
    /// In units of the tank.
    pub fuel: u32,
}

impl Core {
    /// What a jump of the ship to `body` takes, or why there can be none. It refuses what
    /// [`Command::JumpTo`](crate::command::Command::JumpTo) refuses of the ship, the body, the
    /// fuel and the clock. A player on the ground, or a dead one, can ask too, so that a trip can
    /// be planned before the take-off. It changes nothing.
    pub fn jump_plan(&self, body: &PathId) -> Result<JumpPlan, CommandError> {
        Ok(self.course(body, false)?.0)
    }

    /// The systems that the drive of the ship reaches with a full tank from the system of the
    /// ship, each with a body to jump to, nearest first; or why there is none.
    pub fn jump_goals(&self) -> Result<Vec<NearSystem>, CommandError> {
        let (_, ship) = self.current_ship()?.ok_or(CommandError::NoShip)?;
        let kinds = self.kinds(&ship.modules);
        let range = jump_range(&kinds).ok_or(CommandError::NoJumpDrive)?;
        let reach = reach(range, fuel_capacity(&kinds));
        let body = match &ship.place {
            ShipPlace::Flown => &self.player().position.body,
            ShipPlace::Landed { position, .. } => &position.body,
        };
        let off_map = || CommandError::Map(MapError::NotOnMap);
        let from = system_of(body).ok_or_else(off_map)?;
        let found = self.systems_from(&from, reach);
        let mut found = found.map_err(CommandError::Map)?;
        // A generated system has its star; one of a pack needs a body that a ship can arrive at.
        let goal = |id: &PathId| id.layer() == Layer::Gen || self.setting().has_goal(id.as_str());
        found.retain(|near| near.id != from && goal(&near.id));
        if found.is_empty() {
            return Err(CommandError::NothingInReach {
                reach: LightYears(reach),
            });
        }
        Ok(found)
    }

    /// What a jump to `body` takes, where it puts the ship, and the fuel that the ship has left
    /// then; or why there can be none. The jump starts now, or, for a replay, which has let its
    /// time pass already, it ends now.
    pub(crate) fn course(
        &self,
        body: &PathId,
        replayed: bool,
    ) -> Result<(JumpPlan, Position, u32), CommandError> {
        let (_, ship) = self.current_ship()?.ok_or(CommandError::NoShip)?;
        let here = match &ship.place {
            ShipPlace::Flown => &self.player().position,
            ShipPlace::Landed { position, .. } => position,
        };
        let world = self.world();
        let bodies = world.bodies();
        let found = bodies.find(body).map_err(LookupError::from)?;
        let no_body = || CommandError::NoSuchBody(body.clone());
        let found = found.ok_or_else(no_body)?;
        if here.body == *body {
            return Err(CommandError::AlreadyThere(body.clone()));
        }
        let inside = system_of(body) == system_of(&here.body);
        let plan = if inside {
            JumpPlan {
                time: IN_SYSTEM,
                fuel: 0,
            }
        } else {
            self.between(&ship, &here.body, body)?
        };
        let radius = found.radius.ok_or_else(no_body)?;
        let gm = found.gm.ok_or_else(|| CommandError::Lacks {
            body: body.clone(),
            field: "gm",
        })?;
        let now = self.time();
        let starts = if replayed {
            GameTime(now.0.saturating_sub(plan.time.0))
        } else {
            now
        };
        let arrives = starts.0.checked_add(plan.time.0).map(GameTime);
        let arrives = arrives.ok_or(CommandError::EndOfTime)?;
        // The tank does not fill in the jump: the fuel is taken at its start.
        let capacity = fuel_capacity(&self.kinds(&ship.modules));
        let there = self.fuel_at(&ship, capacity, starts);
        let left = there.checked_sub(plan.fuel);
        let left = left.ok_or_else(|| CommandError::TooLittleFuel {
            needed: plan.fuel,
            there,
            ready: self.fuel_ready(&ship, plan.fuel),
        })?;
        // The places of two systems are not in one frame, so no line leads from one to the other.
        let up = inside.then(|| towards(bodies, body, &here.body, arrives));
        // Where there is no line, over the same place of the body as of the one before.
        let over = Position {
            body: body.clone(),
            coordinates: up.flatten().unwrap_or_else(|| unit(here.coordinates)),
        };
        Ok((plan, arrival_place(&world, &over, gm, radius)?, left))
    }

    /// What a jump from the system of the body `from` to that of `body` takes, or why the drive
    /// of `ship` cannot make it (ADR 0020, D36 and D39).
    fn between(
        &self,
        ship: &StoredShip,
        from: &PathId,
        body: &PathId,
    ) -> Result<JumpPlan, CommandError> {
        let range = jump_range(&self.kinds(&ship.modules)).ok_or(CommandError::NoJumpDrive)?;
        let world = self.world();
        let place = |system: &PathId| place(&world, system).map_err(LookupError::from);
        let off_here = || CommandError::Map(MapError::NotOnMap);
        let from = system_of(from).ok_or_else(off_here)?;
        let here = place(&from)?.ok_or_else(off_here)?;
        let off_there = || CommandError::OffTheMap(body.clone());
        let goal = system_of(body).ok_or_else(off_there)?;
        // Another realm has another frame.
        if realm(&goal) != realm(&from) {
            return Err(off_there());
        }
        let there = place(&goal)?.ok_or_else(off_there)?;
        let distance = light_years(here, there);
        if distance > range {
            return Err(CommandError::OutOfRange {
                body: body.clone(),
                distance: LightYears(distance),
                range: LightYears(range),
            });
        }
        let on_the_way = libm::ceil(distance * PER_LIGHT_YEAR as f64) as u64;
        Ok(JumpPlan {
            time: GameTime(BETWEEN + on_the_way),
            fuel: libm::ceil(distance) as u32,
        })
    }
}

/// The realm of a system, which is the first step of its path.
fn realm(system: &PathId) -> &str {
    system.path().split('/').next().unwrap_or_default()
}

/// The least time that a jump which takes `fuel` units, at least one, can take: it is longer
/// than one light year less.
pub(crate) fn least_time(fuel: u32) -> GameTime {
    GameTime(BETWEEN + PER_LIGHT_YEAR * u64::from(fuel - 1))
}

/// The unit vector from the centre of `target` to that of `from` at `time`, along the axes of
/// `target`. `None` where either place or those axes cannot be told, or the two are at one place.
fn towards(bodies: Bodies, target: &PathId, from: &PathId, time: GameTime) -> Option<[f64; 3]> {
    let here = sky::position_of(bodies, target, time).ok()?.position;
    let there = sky::position_of(bodies, from, time).ok()?.position;
    let way = [0, 1, 2].map(|k| there[k] - here[k]);
    let axes = sky::orientation_of(bodies, target, time).ok()?;
    let up = unit(axes.map(|axis| dot(way, axis)));
    up.iter().all(|x| x.is_finite()).then_some(up)
}
