//! The ship: where it is, what it has, where it can land, whether it can take off and land, and
//! what a change of its modules gives (`docs/adr/0020-ships-flight-and-the-drive.md`, "Take-off
//! and landing" and "Refit").

use std::borrow::Borrow;

use crate::{
    clock::GameTime,
    command::{CommandError, Core, check_place},
    fact::{Place, PlayerFact, Position, ShipPlace, StoredItem, StoredShip},
    flight::{self, arrival_radius},
    generators::{GenerateError, SiteKind},
    live,
    lookup::{Entity, EntityKind, LookupError, World, dot, unit, within},
    path_id::PathId,
    record::RecordType,
    setting::ModuleKind,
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

/// The length of a cell of the size of a module, in metres.
pub const CELL: f64 = 3.0;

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
    /// Of the hull and the modules, in kg.
    pub mass: f64,
    /// Of the modules together, in newtons.
    pub thrust: f64,
    /// Of the tanks of the modules together, in units of fuel.
    pub fuel_capacity: u32,
    /// The longest of the modules, in light years. `None` where no module has one.
    pub jump_range: Option<f64>,
    /// Where each module sits, in the order of `modules` (ADR 0020, D33).
    pub layout: Vec<ModulePlace>,
}

/// The room that a module takes in its ship, along the ship's right, forward and up.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ModulePlace {
    /// In cells of 3 m. All 0 for a kind that no pack has now.
    pub size: [u32; 3],
    /// From the place of the ship to the middle of its base, in metres: the up is 0.
    pub offset: [f64; 3],
}

/// What a refit gives (ADR 0020, D34).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RefitPlan {
    /// What the new module costs, in the smallest unit of money.
    pub paid: u32,
    /// What the module that is taken out brings.
    pub returned: u32,
    /// What the player then has.
    pub balance: u64,
    /// This and the next three are as in [`ShipState`], after the change.
    pub mass: f64,
    pub thrust: f64,
    pub fuel_capacity: u32,
    pub jump_range: Option<f64>,
    /// How far the drive jumps then from a full tank, in light years: the smaller of the range and
    /// of one light year for each unit of fuel that the tanks hold. `None` without a drive.
    pub reach: Option<f64>,
    /// Whether the ship could then take off from the body that it stands on.
    pub can_take_off: bool,
}

/// A refit that can be done: what it gives, its fact, and the ship as it is until then.
pub(crate) struct Refit {
    pub plan: RefitPlan,
    pub fact: PlayerFact,
    pub ship: (PathId, StoredShip),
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
    /// The ship of the game: what is stored of it from its first take-off or refit on, and until
    /// then what the packs give it. `None` if there is none.
    pub fn ship(&self) -> Result<Option<ShipState>, LookupError> {
        let Some((id, ship)) = self.current_ship()? else {
            return Ok(None);
        };
        let kinds = self.kinds(&ship.modules);
        let flight::Ship { mass, thrust } = self.weigh(&id, kinds.iter().flatten());
        let capacity = fuel_capacity(&kinds);
        let fuel = self.fuel_at(&ship, capacity, self.time());
        let (position, site) = match ship.place {
            ShipPlace::Flown => (self.player().position.clone(), None),
            ShipPlace::Landed { site, position } => (position, Some(site)),
        };
        Ok(Some(ShipState {
            id,
            position,
            site,
            fuel,
            mass,
            thrust,
            fuel_capacity: capacity,
            jump_range: jump_range(&kinds),
            layout: layout(&kinds),
            modules: ship.modules,
        }))
    }

    /// Whether the site with this ID is a settlement now.
    fn settlement(&self, site: &PathId) -> Result<bool, LookupError> {
        let found = self.world().entity(site, self.now())?;
        let settlement = EntityKind::Site(SiteKind::Settlement);
        Ok(found.is_some_and(|found| found.kind == settlement))
    }

    /// What the tanks of the ship, which hold `capacity` together, have at `time`, which is not
    /// before the last fact that holds their fuel.
    pub(crate) fn fuel_at(&self, ship: &StoredShip, capacity: u32, time: GameTime) -> u32 {
        let since = time.0.saturating_sub(self.state().fuelled().0);
        filled(ship.fuel, capacity, since)
    }

    /// When the tanks of the ship have `needed` units, which they do not have now: never if
    /// they cannot hold so much, or if the clock cannot count so far.
    pub(crate) fn fuel_ready(&self, ship: &StoredShip, needed: u32) -> Option<GameTime> {
        let capacity = fuel_capacity(&self.kinds(&ship.modules));
        if needed > capacity {
            return None;
        }
        // At most `REFILL`, as `needed` is at most the capacity.
        let more = u128::from(needed.saturating_sub(ship.fuel));
        let time = (more * u128::from(REFILL)).div_ceil(u128::from(capacity));
        let since = self.state().fuelled().0;
        since.checked_add(u64::try_from(time).ok()?).map(GameTime)
    }

    /// What [`Command::Refit`](crate::command::Command::Refit) with these would give now, or why
    /// it would refuse. It changes nothing.
    pub fn refit_plan(&self, bay: u32, module: &str) -> Result<RefitPlan, CommandError> {
        Ok(self.refit(bay, module)?.plan)
    }

    /// The module kinds with these IDs. `None` for one that no pack has now.
    pub(crate) fn kinds(&self, modules: &[String]) -> Vec<Option<ModuleKind>> {
        let kinds = modules.iter().map(|id| self.setting().module_kind(id));
        kinds.collect()
    }

    /// What a refit of `bay` gives, or why it is refused: the one rule of the command and of
    /// [`Core::refit_plan`] (ADR 0020, D30 to D32). `module` is empty to take one out.
    pub(crate) fn refit(&self, bay: u32, module: &str) -> Result<Refit, CommandError> {
        if self.dead() {
            return Err(CommandError::Dead);
        }
        self.state().on_foot()?;
        if self.state().aboard() {
            return Err(CommandError::Aboard);
        }
        let (id, ship) = self.current_ship()?.ok_or(CommandError::NoShip)?;
        let ShipPlace::Landed { site, position } = ship.place.clone() else {
            unreachable!("a flown ship has the player aboard");
        };
        if !within(&position, &self.player().position, SHIP_REACH) {
            return Err(CommandError::TooFarFromShip);
        }
        if !self.settlement(&site)? {
            return Err(CommandError::NotAtSettlement);
        }

        let at = bay as usize;
        let mut modules = ship.modules.clone();
        // A ship whose record is gone has no empty bay.
        let record = self.setting().record(RecordType::Ship, id.as_str());
        let bays = record.and_then(|record| record.integer("bays"));
        let adds = at == modules.len() && bays.is_some_and(|bays| bay < bays);
        if at >= modules.len() && !(adds && !module.is_empty()) {
            return Err(CommandError::NoSuchBay(bay));
        }
        let price = |id: &str| self.setting().module_kind(id).map(|kind| kind.price);
        let returned = modules.get(at).and_then(|old| price(old)).unwrap_or(0);
        let paid = if module.is_empty() {
            modules.remove(at);
            0
        } else {
            let unknown = || CommandError::NoSuchModuleKind(module.to_owned());
            let paid = price(module).ok_or_else(unknown)?;
            match modules.get_mut(at) {
                Some(old) if old == module => {
                    return Err(CommandError::AlreadyFitted(module.to_owned()));
                }
                Some(old) => module.clone_into(old),
                None => modules.push(module.to_owned()),
            }
            paid
        };

        let kinds = self.kinds(&modules);
        // The pairs that the change makes, each by the bay of its front module: the one in front
        // of the changed bay, and for a module that is put there the one behind it too. A kind
        // that no pack has joins nothing.
        let end = if module.is_empty() { at } else { at + 1 };
        for front in at.saturating_sub(1)..end {
            let Some(rear) = modules.get(front + 1) else {
                continue;
            };
            let joins = |k: usize, side: &str| {
                let kind: Option<&ModuleKind> = kinds[k].as_ref();
                kind.is_some_and(|kind| kind.joins.iter().any(|joint| joint == side))
            };
            if !joins(front, "back") || !joins(front + 1, "front") {
                return Err(CommandError::NoJoint {
                    front: modules[front].clone(),
                    rear: rear.clone(),
                });
            }
        }

        let balance = if returned >= paid {
            let balance = self.money().checked_add(u64::from(returned - paid));
            balance.ok_or(CommandError::TooMuchMoney)?
        } else {
            let balance = self.money().checked_sub(u64::from(paid - returned));
            balance.ok_or_else(|| CommandError::CannotPayFor(module.to_owned()))?
        };

        let fuel = fuel_capacity(&kinds);
        let new = StoredShip {
            modules: modules.clone(),
            fuel,
            ..ship.clone()
        };
        let flight::Ship { mass, thrust } = self.weigh(&id, kinds.iter().flatten());
        let plan = RefitPlan {
            paid,
            returned,
            balance,
            mass,
            thrust,
            fuel_capacity: fuel,
            jump_range: jump_range(&kinds),
            reach: jump_range(&kinds).map(|range| reach(range, fuel)),
            can_take_off: self.can_lift(&id, &new, &position.body).is_ok(),
        };
        let fact = PlayerFact::Refitted {
            site,
            position,
            modules,
            fuel,
            paid,
            returned,
            balance,
        };
        Ok(Refit {
            plan,
            fact,
            ship: (id, ship),
        })
    }

    /// The bay and the module of a refit that leaves the ship with these modules, for a replay: a
    /// fact holds the whole list, and neither of the two. Several can lead to one list; all of
    /// them give one fact.
    pub(crate) fn refit_to(&self, modules: &[String]) -> Result<(u32, String), CommandError> {
        let Some((_, ship)) = self.current_ship()? else {
            return Err(CommandError::NoShip);
        };
        let mut refused = CommandError::NoShip;
        // shortcut: this tries every bay, which takes time in proportion to the square of their
        // number; compare the two lists if a ship gets many.
        for bay in 0..=ship.modules.len() {
            let put = modules.get(bay).map_or("", String::as_str);
            for module in ["", put] {
                match self.refit(bay as u32, module) {
                    Ok(Refit {
                        fact: PlayerFact::Refitted { modules: made, .. },
                        ..
                    }) if made == modules => return Ok((bay as u32, module.to_owned())),
                    Ok(_) => {}
                    Err(error) => refused = error,
                }
            }
        }
        Err(refused)
    }

    /// Where [`Command::Land`](crate::command::Command::Land) puts a ship at the site with this
    /// ID, whether or not the ship of the game can land there. `None` if it is no site.
    pub fn landing_place(&self, site: &PathId) -> Result<Option<Position>, GenerateError> {
        self.world().on_site(site, LANDING)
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
    /// shortcut: until the first take-off or refit, each query that looks at the ship works out its
    /// place again, which generates the sites of one region; keep it on the `Core` if that shows.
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
        let stored = StoredShip {
            fuel: fuel_capacity(&self.kinds(&ship.modules)),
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

    /// Where a landing at `site` would put the ship, and the fuel that it would have then; or why
    /// there can be none. The landing starts now, or, for a replay, which has let its time pass
    /// already, it ends now.
    pub(crate) fn arrival(
        &self,
        site: &PathId,
        replayed: bool,
    ) -> Result<(Position, u32), CommandError> {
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
        let lands = match replayed {
            true => self.time(),
            false => GameTime(self.time().0.saturating_add(SEQUENCE.0)),
        };
        let capacity = fuel_capacity(&self.kinds(&ship.modules));
        let mut fuel = self.fuel_at(&ship, capacity, lands);
        // A landing at a settlement fills the tank.
        if self.settlement(site)? {
            fuel = fuel.max(capacity);
        }
        Ok((position, fuel))
    }

    /// What the ship is to its motion. A module that no pack has now weighs and pushes nothing,
    /// and the hull weighs nothing where no pack has the ship's record now.
    pub(crate) fn mass_and_thrust(&self, id: &PathId, ship: &StoredShip) -> flight::Ship {
        // Not by way of `kinds`, which would allocate in each live step.
        let modules = ship.modules.iter();
        self.weigh(id, modules.filter_map(|id| self.setting().module_kind(id)))
    }

    /// [`Core::mass_and_thrust`] of the ship `id` with modules of these kinds.
    fn weigh(
        &self,
        id: &PathId,
        modules: impl Iterator<Item = impl Borrow<ModuleKind>>,
    ) -> flight::Ship {
        let hull = self.setting().record(RecordType::Ship, id.as_str());
        let hull = hull.and_then(|record| record.float("mass")).unwrap_or(0.0);
        let (mass, thrust) = modules.fold((hull, 0.0), |(mass, thrust), module| {
            let module = module.borrow();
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

/// An empty tank fills in this long (ADR 0020, D38).
const REFILL: u64 = 10 * GameTime::DAY.0;

/// What tanks of `capacity` that held `fuel` have `time` units later. More than they can hold
/// stays as it is.
fn filled(fuel: u32, capacity: u32, time: u64) -> u32 {
    let more = u128::from(time) * u128::from(capacity) / u128::from(REFILL);
    let all = (u128::from(fuel) + more).min(u128::from(capacity.max(fuel)));
    u32::try_from(all).expect("it is at most a number of 32 bits")
}

/// How far a drive of `range` jumps from a full tank of `capacity`: a light year takes a unit.
pub(crate) fn reach(range: f64, capacity: u32) -> f64 {
    let full = f64::from(capacity);
    if range < full { range } else { full }
}

/// What the tanks of these modules hold together, in units of fuel.
pub(crate) fn fuel_capacity(kinds: &[Option<ModuleKind>]) -> u32 {
    let tanks = kinds.iter().flatten().filter_map(|kind| kind.fuel_capacity);
    tanks.fold(0, u32::saturating_add)
}

/// The longest jump range of these modules.
pub(crate) fn jump_range(kinds: &[Option<ModuleKind>]) -> Option<f64> {
    let ranges = kinds.iter().flatten().filter_map(|kind| kind.jump_range);
    // By comparing, as in `live`: `f64::max` is banned in the core.
    ranges.reduce(|a, b| if b > a { b } else { a })
}

/// Where the modules sit: a row along the ship's forward axis, the first in front, with the
/// middle of the row at the place of the ship.
fn layout(kinds: &[Option<ModuleKind>]) -> Vec<ModulePlace> {
    let sizes = kinds
        .iter()
        .map(|kind| kind.as_ref().map_or([0; 3], |k| k.size));
    let length = |size: [u32; 3]| CELL * f64::from(size[1]);
    // Where the next module starts.
    let mut front = sizes.clone().map(length).sum::<f64>() / 2.0;
    let places = sizes.map(|size| {
        let offset = [0.0, front - length(size) / 2.0, 0.0];
        front -= length(size);
        ModulePlace { size, offset }
    });
    places.collect()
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
