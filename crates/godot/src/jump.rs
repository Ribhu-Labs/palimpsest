//! The jumps of the ship, for the page that chooses one (ADR 0016, D15).

use godot::prelude::*;
use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError},
    path_id::PathId,
};

use crate::{
    Core,
    shared::{answer, path_id},
};

/// The page lists the systems up to this many times the jump range of the ship, so that a person
/// sees what is just out of it, with the core's reason.
const FARTHER: f64 = 1.25;

#[godot_api(secondary)]
impl Core {
    /// The other systems of the player's realm that are at most `FARTHER` times the jump range of
    /// the ship from the player's and have a body to jump to, nearest first: an
    /// `Array[Dictionary]`, each with the path ID `id`, the `name`, the `distance` in light years
    /// and the path ID `body` of one of its bodies, for `jump_plan`. Without a jump drive the answer
    /// is the core's reason, a `String`, as where the map gives no systems.
    // shortcut: every system's bodies are generated at each opening, and each row planned: 16 ms for
    // the demo's 73 systems, 0.32 s for 1,760 (seed 1, `system_grid` 1000, a drive of 100 light
    // years, the ship at [2.5e19, 2.5e19, 0]; debug library, one aarch64 core). Keep the list while
    // the ship stays if a setting gets so many.
    #[func]
    fn systems_near(&self) -> Variant {
        let ship = self.game.ship().map_err(|error| error.to_string());
        let systems = ship.and_then(|ship| {
            // Before the map is asked, as `Core::jump_goals` has it.
            let range = ship.and_then(|ship| ship.jump_range);
            let range = range.ok_or_else(|| CommandError::NoJumpDrive.to_string())?;
            // The map reads only so many cells. Where the farther ones are too many, the systems in
            // the range are listed alone.
            let near = self.game.systems_near(FARTHER * range);
            let near = near.or_else(|_| self.game.systems_near(range));
            near.map_err(|error| error.to_string())
        });
        answer(systems.map(|systems| {
            let here = self.system_here();
            let others = systems
                .into_iter()
                .filter(|it| Some(&it.id) != here.as_ref());
            let others = others.filter_map(|it| {
                // As the core has it for a jump: a body that a ship can arrive at has a `gm`.
                let mut bodies = self.game.system(&it.id).into_iter();
                let body = bodies.find(|body| body.gm.is_some())?;
                Some(vdict! {
                    "id" => it.id.as_str(),
                    "name" => it.name.as_str(),
                    "distance" => it.distance,
                    "body" => body.id.as_str(),
                })
            });
            others.collect::<Array<VarDictionary>>()
        }))
    }

    /// The bodies of the system with this path ID, or, for an empty one, of the player's system,
    /// in the order of the IDs: an `Array[Dictionary]`, each with the path ID `id`, the `name` and
    /// the `kind` (`star`, `planet` or `moon`).
    #[func]
    fn system_bodies(&self, system: GString) -> Array<VarDictionary> {
        let system = if system.is_empty() {
            self.system_here()
        } else {
            path_id(&system).ok()
        };
        let bodies = system.map(|system| self.game.system(&system));
        let bodies = bodies.unwrap_or_default();
        let bodies = bodies.into_iter().map(|body| {
            vdict! {
                "id" => body.id.as_str(),
                "name" => body.name.as_str(),
                "kind" => body.kind.name(),
            }
        });
        bodies.collect()
    }

    /// What a jump of the ship to the body with this path ID takes: a `Dictionary` with the
    /// `time` in time units and the `fuel` in units of the tank. For too little fuel that the tank
    /// will have, the reason also says how long a wait brings it there, which the core's text leaves
    /// out.
    #[func]
    fn jump_plan(&self, body: GString) -> Variant {
        answer(path_id(&body).and_then(|body| {
            let plan = self.game.jump_plan(&body);
            let plan = plan.map_err(|error| self.why(&error))?;
            Ok::<_, String>(vdict! {
                "time" => plan.time.0.cast_signed(),
                "fuel" => i64::from(plan.fuel),
            })
        }))
    }

    /// Jumps the ship to the body with this path ID.
    #[func]
    fn jump_to(&mut self, body: GString) -> GString {
        self.act(path_id(&body).map(|body| Command::JumpTo { body }))
    }
}

impl Core {
    /// The core's reason, and for a tank that will have enough, how long until then.
    fn why(&self, error: &CommandError) -> String {
        let mut why = error.to_string();
        if let CommandError::TooLittleFuel {
            needed,
            ready: Some(ready),
            ..
        } = error
        {
            // Up to the next minute, so that a wait of what is said is long enough.
            let wait = ready.0.saturating_sub(self.game.time().0);
            let minutes = wait.div_ceil(60 * GameTime::SECOND.0);
            let (days, hours) = (minutes / 1440, minutes / 60 % 24);
            why += &format!(
                "; it has {needed} after a wait of {days} d {hours:02}:{:02}",
                minutes % 60
            );
        }
        why
    }

    /// The path ID of the system that the player is in.
    fn system_here(&self) -> Option<PathId> {
        let body = self.game.player().position.body.as_str();
        body.rsplit_once('/')?.0.parse().ok()
    }
}
