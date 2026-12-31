//! The drive: a jump of the ship to another body (`docs/adr/0020-ships-flight-and-the-drive.md`,
//! "The jump").

use crate::{
    clock::GameTime,
    command::{CommandError, Core},
    fact::{Position, ShipPlace},
    lookup::{LookupError, dot, unit},
    path_id::PathId,
    ship::arrival_place,
    sky,
    system::{Bodies, system_of},
};

/// The game time of a jump inside a system.
pub const IN_SYSTEM: GameTime = GameTime(2 * GameTime::HOUR.0);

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
    /// [`Command::JumpTo`](crate::command::Command::JumpTo) refuses of the ship, the body and the
    /// clock. A player on the ground, or a dead one, can ask too, so that a trip can be planned
    /// before the take-off. It changes nothing.
    pub fn jump_plan(&self, body: &PathId) -> Result<JumpPlan, CommandError> {
        self.course(body, self.after_a_jump()?)?;
        Ok(JumpPlan {
            time: IN_SYSTEM,
            fuel: 0,
        })
    }

    /// The time at which a jump that starts now ends.
    pub(crate) fn after_a_jump(&self) -> Result<GameTime, CommandError> {
        let ends = self.time().0.checked_add(IN_SYSTEM.0);
        ends.map(GameTime).ok_or(CommandError::EndOfTime)
    }

    /// Where a jump to `body` that ends at `arrives` puts the ship, and the fuel that the ship
    /// has left then; or why there can be none.
    pub(crate) fn course(
        &self,
        body: &PathId,
        arrives: GameTime,
    ) -> Result<(Position, u32), CommandError> {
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
        if system_of(body) != system_of(&here.body) {
            return Err(CommandError::NotInSystem(body.clone()));
        }
        let radius = found.radius.ok_or_else(no_body)?;
        let gm = found.gm.ok_or_else(|| CommandError::Lacks {
            body: body.clone(),
            field: "gm",
        })?;
        // Where the line cannot be told, over the same place of the body as of the one before.
        let up = towards(bodies, body, &here.body, arrives);
        let over = Position {
            body: body.clone(),
            coordinates: up.unwrap_or_else(|| unit(here.coordinates)),
        };
        Ok((arrival_place(&world, &over, gm, radius)?, ship.fuel))
    }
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
