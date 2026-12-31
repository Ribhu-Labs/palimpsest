//! The ship: where it is, what it has, where it can land, and whether it can take off and land
//! (`docs/adr/0020-ships-flight-and-the-drive.md`, "Take-off and landing").

use crate::{
    clock::GameTime,
    command::{CommandError, Core, check_place},
    fact::{Place, Position, ShipPlace, StoredItem, StoredShip},
    flight::{self, arrival_radius},
    live,
    lookup::{Entity, LookupError, World, dot, unit, within},
    path_id::PathId,
    record::RecordType,
};

/// How far from the ship the player can be to take off in it, in metres.
pub const SHIP_REACH: f64 = 15.0;

/// The game time that a take-off takes, and a landing: 30 game minutes.
pub(crate) const SEQUENCE: GameTime = GameTime(GameTime::HOUR.0 / 2);

/// Where a ship lands, on the plane of its site, in metres from the centre. No lot of a
/// generated site reaches so far along the second axis.
const LANDING: [f64; 2] = [0.0, 50.0];

/// A ship takes off and lands only where it can push upwards with this much of the gravity.
const LIFT: f64 = 1.5;

/// The ship as a query gives it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ShipState {
    pub id: PathId,
    /// Where it stands, or where the player is who is aboard.
    pub position: Position,
    /// The site where it stands. `None` while it is flown.
    pub site: Option<PathId>,
    /// The IDs of its module kinds, in the order of the bays.
    pub modules: Vec<String>,
    /// In units of fuel.
    pub fuel: u32,
}

/// The flight of the ship as a query gives it, while the player is aboard (ADR 0020). The
/// velocity, the attitude and the assistance are live state: no save has them, and after a load
/// the ship is at rest, level, with assistance on.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FlightState {
    /// The body that the ship flies at.
    pub body: PathId,
    /// In metres per second, along the axes of that body.
    pub velocity: [f64; 3],
    /// As [`Motion::attitude`](crate::flight::Motion::attitude).
    pub attitude: [f64; 4],
    /// In metres from the ground straight under the ship, less than 0 below it. A body without
    /// regions has its radius as ground. `None` where the game has no such body, as for one that
    /// no pack has now, or where `f64` has no number for the height.
    pub height: Option<f64>,
    /// Whether the flight computer is on, as the last input has it.
    pub assistance: bool,
}

impl ShipState {
    /// Whether the player is aboard: there is no way to be in the ship while it stands.
    pub fn aboard(&self) -> bool {
        self.site.is_none()
    }
}

impl Core {
    /// The ship of the game: what is stored of it from its first take-off on, and until then
    /// what the packs give it. `None` if there is none.
    pub fn ship(&self) -> Result<Option<ShipState>, LookupError> {
        let Some((id, ship)) = self.current_ship()? else {
            return Ok(None);
        };
        let (position, site) = match ship.place {
            ShipPlace::Flown => (self.player().position.clone(), None),
            ShipPlace::Landed { site, position } => (position, Some(site)),
        };
        Ok(Some(ShipState {
            id,
            position,
            site,
            modules: ship.modules,
            fuel: ship.fuel,
        }))
    }

    /// The authored sites of the body that the ship is at, and the sites of the region that it
    /// is over, in the order of their IDs. Empty without a ship.
    pub fn landing_sites(&self) -> Result<Vec<Entity>, LookupError> {
        let Some(ship) = self.ship()? else {
            return Ok(Vec::new());
        };
        Ok(self.world().sites_to_land_at(&ship.position)?)
    }

    /// The ID of the ship.
    pub(crate) fn ship_id(&self) -> Option<PathId> {
        let stored = self.state().ship().map(|(id, _)| id.clone());
        stored.or_else(|| Some(self.setting().ship()?.id))
    }

    /// The ship as it is: the stored one, or else as the packs give it, with full tanks.
    /// shortcut: until the first take-off each query that looks at the ship works out its place
    /// again, which generates the sites of one region; keep it on the `Core` if that shows.
    pub(crate) fn current_ship(&self) -> Result<Option<(PathId, StoredShip)>, LookupError> {
        if let Some(stored) = self.state().ship() {
            return Ok(Some(stored.clone()));
        }
        // A changed pack can give it the ID of the saved player, which no save can have twice.
        let ship = self.setting().ship();
        let Some(ship) = ship.filter(|ship| ship.id != self.player().id) else {
            return Ok(None);
        };
        let Some(position) = self.world().on_site(&ship.site, ship.position)? else {
            return Ok(None);
        };
        let tanks = ship.modules.iter();
        let tanks = tanks.filter_map(|id| self.setting().module_kind(id)?.fuel_capacity);
        let stored = StoredShip {
            fuel: tanks.fold(0, u32::saturating_add),
            hull: 0,
            modules: ship.modules,
            place: ShipPlace::Landed {
                site: ship.site,
                position,
            },
        };
        Ok(Some((ship.id, stored)))
    }

    /// What the ship is in and where, in the form of a stored item, so that the queries give it
    /// as they give one. Its item kind is nothing.
    pub(crate) fn ship_thing(&self) -> Result<Option<(PathId, StoredItem)>, LookupError> {
        let Some((id, ship)) = self.current_ship()? else {
            return Ok(None);
        };
        let (parent, position) = match ship.place {
            ShipPlace::Landed { site, position } => (site, position),
            ShipPlace::Flown => {
                let position = self.player().position.clone();
                let region = self.region(&position);
                (region.unwrap_or_else(|| position.body.clone()), position)
            }
        };
        let thing = StoredItem {
            item_kind: String::new(),
            place: Place::In { parent, position },
        };
        Ok(Some((id, thing)))
    }

    /// How the landed ship, given as [`Core::ship_thing`] gives it, is turned: level on the plane
    /// of its site, or where it stands if the world has no such site. Its nose follows the rule
    /// that levels it after a take-off, the one for where it stands, so that a take-off does not
    /// swing it round at the equator, where the rule changes.
    pub(crate) fn landed_attitude(&self, ship: &StoredItem) -> Result<[f64; 4], LookupError> {
        let Place::In { parent, position } = &ship.place else {
            unreachable!("the ship is in a place");
        };
        let centre = self.world().on_site(parent, [0.0; 2])?;
        let up = unit(centre.as_ref().unwrap_or(position).coordinates);
        Ok(flight::level_as(up, position.coordinates[2] < 0.0))
    }

    /// Where a take-off now would bring the ship, and what the ship is until then; or why there
    /// can be none.
    pub(crate) fn departure(&self) -> Result<(Position, (PathId, StoredShip)), CommandError> {
        if self.state().aboard() {
            return Err(CommandError::Aboard);
        }
        let (id, ship) = self.current_ship()?.ok_or(CommandError::NoShip)?;
        let ShipPlace::Landed { position, .. } = &ship.place else {
            unreachable!("a flown ship has the player aboard");
        };
        if !within(position, &self.player().position, SHIP_REACH) {
            return Err(CommandError::TooFarFromShip);
        }
        let body = position.body.clone();
        self.can_lift(&id, &ship, &body)?;
        let world = self.world();
        let bodies = world.bodies();
        let shape = bodies.shape(&body).expect("the ship has a gravity there");
        let gm = bodies.gm(&body).expect("the ship has a gravity there");
        let to = arrival_place(&world, position, gm, shape.radius)?;
        Ok((to, (id, ship)))
    }

    /// Where a landing at `site` now would put the ship, and the fuel that it would have left;
    /// or why there can be none.
    pub(crate) fn arrival(&self, site: &PathId) -> Result<(Position, u32), CommandError> {
        if !self.state().aboard() {
            return Err(CommandError::NotAboard);
        }
        let (id, ship) = self.current_ship()?.ok_or(CommandError::NoShip)?;
        let body = &self.player().position.body;
        let position = self.world().on_site(site, LANDING);
        let position = position.map_err(LookupError::from)?;
        let position = position.filter(|position| position.body == *body);
        let position = position.ok_or_else(|| CommandError::NoSuchSite(site.clone()))?;
        self.can_lift(&id, &ship, body)?;
        Ok((position, ship.fuel))
    }

    /// What the ship is to its motion. A module that no pack has now weighs and pushes nothing,
    /// and the hull weighs nothing where no pack has the ship's record now.
    pub(crate) fn mass_and_thrust(&self, id: &PathId, ship: &StoredShip) -> flight::Ship {
        let hull = self.setting().record(RecordType::Ship, id.as_str());
        let hull = hull.and_then(|record| record.float("mass")).unwrap_or(0.0);
        let modules = ship.modules.iter();
        let modules = modules.filter_map(|id| self.setting().module_kind(id));
        let (mass, thrust) = modules.fold((hull, 0.0), |(mass, thrust), module| {
            (mass + module.mass, thrust + module.thrust.unwrap_or(0.0))
        });
        flight::Ship { mass, thrust }
    }

    /// Refuses a body that the ship could not take off from, by what it has upwards.
    fn can_lift(&self, id: &PathId, ship: &StoredShip, body: &PathId) -> Result<(), CommandError> {
        let gravity = live::gravity(self.world().bodies(), body)?;
        let flight::Ship { mass, thrust } = self.mass_and_thrust(id, ship);
        // Not by `<`: without a module and a hull this is no number, which is refused.
        let lifts = flight::off_the_nose(thrust / mass) >= LIFT * gravity;
        if lifts {
            Ok(())
        } else {
            Err(CommandError::TooHeavy(body.clone()))
        }
    }
}

/// Where a ship arrives from outside at the body of `over`, straight above or below it: at the
/// arrival radius, or at the floor of a flown ship there where that is higher (ADR 0020, D7 and
/// D8). A body without regions has its radius as ground.
pub(crate) fn arrival_place(
    world: &World,
    over: &Position,
    gm: f64,
    radius: f64,
) -> Result<Position, CommandError> {
    let up = unit(over.coordinates);
    let shape = world.bodies().try_shape(&over.body);
    // On a small body with rough ground the ground can be above the arrival radius.
    let ground = match shape.map_err(LookupError::from)? {
        Some(_) => {
            let ground = world.on_ground(over).map_err(LookupError::from)?;
            let ground = ground.ok_or(CommandError::NoSuchPlace)?;
            dot(ground.coordinates, up)
        }
        None => radius,
    };
    let floor = flight::floor(ground, radius);
    let arrival = arrival_radius(gm, radius);
    let height = if floor > arrival { floor } else { arrival };
    let to = Position {
        coordinates: up.map(|x| x * height),
        body: over.body.clone(),
    };
    // A body can be so large that this is more than any number, which no save holds.
    check_place(world, &to, true)?;
    Ok(to)
}
