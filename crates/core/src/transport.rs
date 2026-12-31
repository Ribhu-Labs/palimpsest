//! The lines of the transport network, where their vehicles are, and the ports of a body
//! (`docs/adr/0021-transport-network-and-fast-travel.md`).

use std::iter;

use crate::{
    clock::GameTime,
    command::Core,
    determinism::{Rng, child_seed},
    fact::Position,
    generators::{Content, GenerateError, Params, Site, SiteKind},
    lookup::{Entity, EntityKind, Ground, LookupError, World, dot, is_step, plane, unit},
    path_id::{Layer, PathId},
    record::RecordType,
};

/// The most vehicles of one line.
pub const MOST_VEHICLES: u32 = 1_000;

/// The most departures that one query gives.
pub const MOST_DEPARTURES: usize = 1_000;

/// A line, as the packs together give it. The units are those of its fields, in `record.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Line {
    pub id: PathId,
    pub name: String,
    pub kind: LineKind,
    /// Authored sites, two or more.
    pub stops: Vec<PathId>,
    /// Game minutes of each leg.
    pub minutes: u32,
    /// From 1 to [`MOST_VEHICLES`].
    pub vehicles: u32,
    pub capacity: u32,
    pub fare: u32,
}

/// What runs on a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineKind {
    Tram,
    Train,
    Bus,
    Shuttle,
    Ferry,
}

impl LineKind {
    /// Its name in a pack file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tram => "tram",
            Self::Train => "train",
            Self::Bus => "bus",
            Self::Shuttle => "shuttle",
            Self::Ferry => "ferry",
        }
    }
}

pub(crate) const LINE_KINDS: [LineKind; 5] = [
    LineKind::Tram,
    LineKind::Train,
    LineKind::Bus,
    LineKind::Shuttle,
    LineKind::Ferry,
];

/// A settlement of a body where generated lines are to stop.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Port {
    /// The ID of the body plus the port slot.
    pub id: PathId,
    /// A settlement of the body.
    pub site: PathId,
}

/// A vehicle that leaves a stop.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Departure {
    pub line: PathId,
    /// The number of the vehicle on the line, from 0.
    pub vehicle: u32,
    pub time: GameTime,
    /// The stop that it goes to next.
    pub to: PathId,
    pub seats_taken: u32,
}

/// Where a vehicle is: on its way from one stop to the next.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct VehiclePlace {
    pub from: PathId,
    pub to: PathId,
    /// How much of the leg it has behind it, from 0 to below 1. At 0 it is at `from`.
    pub part: f64,
    /// On the ground. `None` on a leg between two bodies.
    pub position: Option<Position>,
}

impl Core {
    /// The line with this ID, if the game has it.
    pub fn line(&self, id: &PathId) -> Option<Line> {
        self.setting().line(id.as_str())
    }

    /// The ports of the body with this ID, in the order of their slots, and no site twice. Empty
    /// for an ID that is no body of the game, and for a body without regions.
    pub fn ports(&self, body: &PathId) -> Result<Vec<Port>, GenerateError> {
        let world = self.world();
        let (Some(shape), Some(ground)) = (world.bodies().try_shape(body)?, world.ground(body)?)
        else {
            return Ok(Vec::new());
        };
        let params = Params::Port {
            body: shape,
            params: world.setting.generator_params().port.clone(),
        };
        let Content::Port(slots) = world.generators.generate(world.seed, body, &params)? else {
            unreachable!("the port generator makes port slots");
        };
        let mut ports: Vec<Port> = Vec::new();
        for slot in slots {
            for region in slot.regions {
                // The sites are in the order of their paths, so the first settlement is fixed.
                let mut sites = world.sites(&ground, region)?.into_iter();
                if let Some(site) = sites.find(|site| site.kind == SiteKind::Settlement) {
                    if ports.iter().all(|port| port.site != site.id) {
                        ports.push(Port {
                            id: slot.id,
                            site: site.id,
                        });
                    }
                    break;
                }
            }
        }
        Ok(ports)
    }

    /// The next `count` departures at a stop, from now on, over all lines, in the order of their
    /// times, then of their lines and then of the stops that they go to. At most
    /// [`MOST_DEPARTURES`].
    pub fn departures(&self, stop: &PathId, count: usize) -> Vec<Departure> {
        let (now, seed) = (self.time().0, self.world().seed);
        let count = count.min(MOST_DEPARTURES);
        let mut found = Vec::new();
        let lines = self.setting().records(RecordType::Line);
        for line in lines.filter_map(|(id, _)| self.setting().line(id)) {
            let table = Timetable::of(&line);
            let (headway, cycle) = (table.headway, table.cycle());
            for leg in 0..table.legs {
                let (from, to) = table.ends(leg);
                if line.stops[from] != *stop {
                    continue;
                }
                let offset = leg * table.leg;
                found.extend(table.starts(leg, now).take(count).map(|time| Departure {
                    line: line.id.clone(),
                    // Below the vehicles of the line, which are a `u32`.
                    vehicle: ((time % cycle + cycle - offset) % cycle / headway) as u32,
                    time: GameTime(time),
                    to: line.stops[to].clone(),
                    seats_taken: seats_taken(seed, &line, leg, time),
                }));
            }
        }
        found.sort_by(|a, b| (a.time, &a.line, &a.to).cmp(&(b.time, &b.line, &b.to)));
        found.truncate(count);
        found
    }

    /// Where the vehicle with this number of a line is at a game time, past or to come. `None` if
    /// there is no such vehicle.
    pub fn vehicle(
        &self,
        line: &PathId,
        number: u32,
        time: GameTime,
    ) -> Result<Option<VehiclePlace>, LookupError> {
        let Some(line) = self.line(line).filter(|line| number < line.vehicles) else {
            return Ok(None);
        };
        let (from, to, part) = Timetable::of(&line).way(&line, number, time);
        let world = self.world();
        let body = world.bodies().id_at(body_path(from)).ok();
        let ground = match body {
            Some(body) => world.ground(&body)?,
            None => None,
        };
        let position = ground.and_then(|ground| world.along(&ground, from, to, part));
        Ok(Some(VehiclePlace {
            from: from.clone(),
            to: to.clone(),
            part,
            position,
        }))
    }
}

/// The path of the body that a stop is on.
fn body_path(stop: &PathId) -> &str {
    let mut steps = stop.path().rsplitn(3, '/');
    steps.nth(2).unwrap_or_default()
}

/// How many seats of a departure are taken: there are no passengers yet, so it is drawn.
pub(crate) fn seats_taken(seed: u64, line: &Line, leg: u64, time: u64) -> u32 {
    let slot = format!("departure-{leg}-{time}");
    let mut rng = Rng::from_seed(child_seed(seed, line.id.as_str(), "seats", &slot));
    // At most the capacity, which is a `u32`.
    rng.below(u64::from(line.capacity) + 1) as u32
}

/// The timetable of a line. All times are in time units.
pub(crate) struct Timetable {
    /// How long each leg takes.
    pub(crate) leg: u64,
    /// The legs of a round: from the first stop to the last and back.
    pub(crate) legs: u64,
    /// The time between departures.
    headway: u64,
    vehicles: u64,
}

impl Timetable {
    /// No number here is too large: `minutes` is a `u32`, and the stops of a record fit in the
    /// text of a pack.
    pub(crate) fn of(line: &Line) -> Self {
        let leg = u64::from(line.minutes) * 60 * GameTime::SECOND.0;
        let legs = 2 * (line.stops.len() as u64 - 1);
        let vehicles = u64::from(line.vehicles);
        Self {
            leg,
            legs,
            // Rounded up, so that a vehicle is back before it starts again.
            headway: (leg * legs).div_ceil(vehicles),
            vehicles,
        }
    }

    /// The time from one start of a vehicle to its next.
    fn cycle(&self) -> u64 {
        self.headway * self.vehicles
    }

    /// The places in the stops of the line that a leg goes from and to.
    pub(crate) fn ends(&self, leg: u64) -> (usize, usize) {
        let (leg, legs) = (leg as usize, self.legs as usize);
        if leg < legs / 2 {
            (leg, leg + 1)
        } else {
            (legs - leg, legs - leg - 1)
        }
    }

    /// The times from `from` on at which a vehicle starts this leg, in order.
    pub(crate) fn starts(&self, leg: u64, from: u64) -> impl Iterator<Item = u64> + use<> {
        let headway = self.headway;
        // Every headway a vehicle starts this leg, this long after one starts a round.
        let offset = leg * self.leg;
        let first = from.checked_add((offset % headway + headway - from % headway) % headway);
        iter::successors(first, move |time| time.checked_add(headway))
    }

    /// The stops that the vehicle with this number is between at a time, and how much of the leg
    /// is behind it. Vehicle `n` starts a round when the time is `n` headways, and every cycle
    /// before and after that. Between two rounds it waits at the first stop.
    fn way<'a>(
        &self,
        line: &'a Line,
        number: u32,
        time: GameTime,
    ) -> (&'a PathId, &'a PathId, f64) {
        let cycle = self.cycle();
        let since = (time.0 % cycle + cycle - u64::from(number) * self.headway) % cycle;
        let since = if since < self.leg * self.legs {
            since
        } else {
            0
        };
        let (from, to) = self.ends(since / self.leg);
        let part = (since % self.leg) as f64 / self.leg as f64;
        (&line.stops[from], &line.stops[to], part)
    }
}

/// The unit vector that is `part` of the way along the great circle from that of one site to that
/// of another. Between two opposite ones every great circle is as short.
fn great_circle(from: &Site, to: &Site, part: f64) -> [f64; 3] {
    let (a, b) = (from.direction, to.direction);
    let along = dot(a, b);
    let off = [0, 1, 2].map(|k| b[k] - a[k] * along);
    let sine = dot(off, off).sqrt();
    // Under the bound `off` can be all rounding; over it, the part of `a` it still has goes.
    let towards = if sine > 1e-12 {
        let left = dot(off, a);
        unit([0, 1, 2].map(|k| off[k] - a[k] * left))
    } else {
        plane(from)[0]
    };
    let angle = libm::atan2(sine, along) * part;
    let (cos, sin) = (libm::cos(angle), libm::sin(angle));
    [0, 1, 2].map(|k| a[k] * cos + towards[k] * sin)
}

/// The vehicles as entities: those on a body are in the world there.
impl World<'_> {
    /// Where on this ground a vehicle is that has `part` of the leg between two stops behind it.
    /// `None` if a stop is on another body.
    fn along(&self, ground: &Ground, from: &PathId, to: &PathId, part: f64) -> Option<Position> {
        let body = ground.body.as_str();
        let here = |stop: &PathId| is_step(body, stop.as_str());
        if !here(from) || !here(to) {
            return None;
        }
        let site = |stop: &PathId| self.setting.site(stop.as_str());
        let (from, to) = (site(from)?, site(to)?);
        Some(ground.at(great_circle(&from, &to, part)))
    }

    /// The vehicle with this number of a line, if it is on this ground at this time.
    fn on_line(
        &self,
        ground: &Ground,
        line: &Line,
        number: u32,
        time: GameTime,
    ) -> Result<Option<Entity>, GenerateError> {
        let (from, to, part) = Timetable::of(line).way(line, number, time);
        let Some(position) = self.along(ground, from, to, part) else {
            return Ok(None);
        };
        Ok(Some(Entity {
            id: line.id.child(&format!("vehicle-{number}"))?,
            kind: EntityKind::Vehicle(line.kind),
            parent: line.id.clone(),
            position,
            direction: None,
        }))
    }

    /// Every vehicle that is on this ground at this time.
    /// shortcut: this looks at every vehicle of every line of the setting; index the lines by
    /// their bodies when a setting has thousands of vehicles.
    pub(crate) fn vehicles_near(
        &self,
        ground: &Ground,
        time: GameTime,
    ) -> Result<Vec<Entity>, GenerateError> {
        let mut found = Vec::new();
        for (id, _) in self.setting.records(RecordType::Line) {
            let line = self
                .setting
                .line(id)
                .expect("checked when the setting loaded");
            for number in 0..line.vehicles {
                found.extend(self.on_line(ground, &line, number, time)?);
            }
        }
        Ok(found)
    }

    /// The vehicles of the line with this ID that are on a ground at this time. Empty if it is no
    /// line.
    pub(crate) fn vehicles_of(
        &self,
        id: &PathId,
        time: GameTime,
    ) -> Result<Vec<Entity>, GenerateError> {
        let Some(line) = self.setting.line(id.as_str()) else {
            return Ok(Vec::new());
        };
        let numbers = 0..line.vehicles;
        let found = numbers.map(|number| self.vehicle_entity(&line, number, time));
        found.filter_map(Result::transpose).collect()
    }

    /// The vehicle with this ID, if it is on a ground at this time. Its ID is that of its line in
    /// the generated layer, with its number as a slot.
    pub(crate) fn vehicle_with_id(
        &self,
        id: &PathId,
        time: GameTime,
    ) -> Result<Option<Entity>, GenerateError> {
        let parts = id.path().rsplit_once('/');
        let Some((under, slot)) = parts.filter(|_| id.layer() == Layer::Gen) else {
            return Ok(None);
        };
        let number = slot.strip_prefix("vehicle-").and_then(|n| n.parse().ok());
        // `vehicle-00` is no slot of a vehicle.
        let number = number.filter(|number: &u32| slot == format!("vehicle-{number}"));
        let line = self.setting.line(&format!("auth:/{under}"));
        match (line, number) {
            (Some(line), Some(number)) if number < line.vehicles => {
                self.vehicle_entity(&line, number, time)
            }
            _ => Ok(None),
        }
    }

    /// The vehicle with this number of a line, on whatever ground it is.
    fn vehicle_entity(
        &self,
        line: &Line,
        number: u32,
        time: GameTime,
    ) -> Result<Option<Entity>, GenerateError> {
        let (from, ..) = Timetable::of(line).way(line, number, time);
        let Ok(body) = self.bodies().id_at(body_path(from)) else {
            return Ok(None);
        };
        let Some(ground) = self.ground(&body)? else {
            return Ok(None);
        };
        self.on_line(&ground, line, number, time)
    }
}
