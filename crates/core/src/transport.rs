//! The lines of the transport network, those of the packs and the generated ones, where their
//! vehicles are, and the ports of a body (`docs/adr/0021-transport-network-and-fast-travel.md`).

use std::{cell::RefCell, collections::BTreeMap, iter};

use serde::{Deserialize, Serialize};

use crate::{
    clock::GameTime,
    command::{CommandError, Core, MOST_WAIT},
    determinism::{Rng, child_seed},
    fact::{ChangedLine, Position, State, StoredLine},
    generators::{Content, GenerateError, GeneratorSet, LinePort, Params, Site, SiteKind},
    lookup::{Entity, EntityKind, Ground, LookupError, World, dot, is_step, plane, unit, within},
    path_id::{Layer, PathId},
    record::RecordType,
    region::Region,
    schedule::Now,
    setting::{Record, Setting},
    wildlife::facing,
};

/// The most vehicles of one line.
pub const MOST_VEHICLES: u32 = 1_000;

/// The most departures that one query gives.
pub const MOST_DEPARTURES: usize = 1_000;

/// How near the player has to be to the centre of a stop, in metres, to be at it.
pub const STOP_REACH: f64 = 5.0;

/// A ticket that the player holds, for one ride on `line` to its stop `to`. A save has it as it
/// is here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Ticket {
    pub line: PathId,
    pub to: PathId,
}

/// What [`Command::Board`](crate::command::Command::Board) would do now, unless a tick of its
/// wait suspends the line.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Boarding {
    /// The departure that it takes. Its `to` is the next stop.
    pub departure: Departure,
    /// When the vehicle reaches the destination of the ticket.
    pub arrival: GameTime,
    /// Where the destination is.
    pub place: Position,
}

/// The ride that the player is on.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Ride {
    pub line: PathId,
    /// The number of the vehicle on the line, from 0.
    pub vehicle: u32,
    /// The stop that the player leaves the vehicle at.
    pub to: PathId,
    pub arrival: GameTime,
    /// Where the vehicle is now, which is where the player is.
    pub position: Position,
}

/// A line, as the packs together give it, or as the generator `line` makes it. The units are
/// those of its fields, in `record.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Line {
    pub id: PathId,
    pub name: String,
    pub kind: LineKind,
    /// Sites of the world, two or more. Those of a line of a pack are authored.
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

/// The generated lines that were made last, those of one body, which a [`Core`] keeps for its
/// views of the world. They follow from its setting, generators and seed, none of which it ever
/// changes, and from the body.
pub(crate) type KeptLines = RefCell<Option<(PathId, Vec<Line>)>>;

/// A settlement of a body that generated lines join.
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
    /// What the player has, in the smallest unit of money.
    pub fn money(&self) -> u64 {
        let start = || self.setting().start_money().into();
        self.state()
            .purse()
            .map_or_else(start, |purse| purse.balance)
    }

    /// The departure and the arrival that [`Command::Board`](crate::command::Command::Board)
    /// would give now, or why it would refuse. A tick of the wait can still suspend the line.
    pub fn boarding(&self) -> Result<Boarding, CommandError> {
        if self.condition().dead {
            return Err(CommandError::Dead);
        }
        self.state().on_foot()?;
        if self.state().aboard() {
            return Err(CommandError::Aboard);
        }
        let ticket = self.ticket().ok_or(CommandError::NoTicket)?;
        self.state().runs(&ticket.line)?;
        self.world()
            .boarding_at(&self.player().position, &ticket, self.time().0)
    }

    /// The ride that the player is on, if any.
    pub fn ride(&self) -> Option<Ride> {
        let ride = self.state().ride()?;
        Some(Ride {
            line: ride.line.clone(),
            vehicle: ride.vehicle,
            to: ride.to.clone(),
            arrival: ride.arrival,
            position: self.player().position.clone(),
        })
    }

    /// The ticket that the player holds, if any.
    pub fn ticket(&self) -> Option<Ticket> {
        self.state().purse()?.ticket.clone()
    }

    /// The line with this ID, if the game has it. A generated one is at its path only while no
    /// pack has a line there. `None` too where a generator fails.
    pub fn line(&self, id: &PathId) -> Option<Line> {
        self.world().line(id).ok().flatten()
    }

    /// The ports of the body with this ID, in the order of their slots, and no site twice. Empty
    /// for an ID that is no body of the game, and for a body without regions.
    pub fn ports(&self, body: &PathId) -> Result<Vec<Port>, GenerateError> {
        let ports = self.world().ports(body)?;
        Ok(ports.into_iter().map(|(port, _)| port).collect())
    }

    /// The lines that stop at the site with this ID: those of packs in the order of their IDs, and
    /// then the generated ones of its body in that of their port slots. Empty for a site without a
    /// line, and for an ID that is no stop.
    pub fn lines_at(&self, stop: &PathId) -> Result<Vec<Line>, GenerateError> {
        let world = self.world();
        // Generated lines stop only on their own body.
        let generated = match world.bodies().id_at(body_path(stop)) {
            Ok(body) => world.generated_lines(&body)?,
            Err(_) => Vec::new(),
        };
        let lines = world.lines_of_packs().chain(generated);
        Ok(lines.filter(|line| line.stops.contains(stop)).collect())
    }

    /// The next `count` departures at a stop, from now on, over all lines that run, in the order
    /// of their times, then of their lines and then of the stops that they go to. At most
    /// [`MOST_DEPARTURES`]. The generated lines are not among them where a generator fails.
    pub fn departures(&self, stop: &PathId, count: usize) -> Vec<Departure> {
        let world = self.world();
        let (now, seed) = (self.time().0, world.seed);
        let count = count.min(MOST_DEPARTURES);
        let mut found = Vec::new();
        // Generated lines stop only on their own body, so those of the body of the stop.
        let body = world.bodies().id_at(body_path(stop)).ok();
        let generated = body.and_then(|body| world.generated_lines(&body).ok());
        for line in world
            .lines_of_packs()
            .chain(generated.into_iter().flatten())
            .filter(|line| self.state().runs(&line.id).is_ok())
        {
            let table = Timetable::of(&line);
            for leg in 0..table.legs {
                let (from, to) = table.ends(leg);
                if line.stops[from] != *stop {
                    continue;
                }
                found.extend(
                    table
                        .starts(leg, now)
                        .take(count)
                        .map(|time| departure(seed, &line, &table, leg, to, time)),
                );
            }
        }
        found.sort_by(|a, b| (a.time, &a.line, &a.to).cmp(&(b.time, &b.line, &b.to)));
        found.truncate(count);
        found
    }

    /// Where the vehicle with this number of a line is at a game time, past or to come. `None` if
    /// there is no such vehicle. While the line is suspended, a time behind the end of the run
    /// that it was on gives where it stays then.
    pub fn vehicle(
        &self,
        line: &PathId,
        number: u32,
        time: GameTime,
    ) -> Result<Option<VehiclePlace>, LookupError> {
        let world = self.world();
        let line = world.line(line)?.filter(|line| number < line.vehicles);
        let Some(line) = line else {
            return Ok(None);
        };
        let time = moving_time(self.state().suspended(), &line, number, time);
        let (from, to, part) = Timetable::of(&line).way(number, time);
        let (from, to) = (&line.stops[from], &line.stops[to]);
        let body = world.bodies().id_at(body_path(from)).ok();
        let ground = match body {
            Some(body) => world.ground(&body)?,
            None => None,
        };
        let position = match ground {
            Some(ground) => {
                let ends = [from, to].map(|stop| world.stop_on(&ground, stop));
                let [a, b] = ends;
                a?.zip(b?)
                    .map(|(a, b)| ground.at(great_circle(&a, &b, part)[0]))
            }
            None => None,
        };
        Ok(Some(VehiclePlace {
            from: from.clone(),
            to: to.clone(),
            part,
            position,
        }))
    }
}

/// Each line of the setting, in the order of the IDs, and with it the market that supplies it,
/// if one does, and the stock that this market starts with.
pub(crate) fn supplies(setting: &Setting) -> Vec<(PathId, Option<(PathId, u32)>)> {
    let checked = "checked when the setting loaded";
    let supply = |(id, record): (&str, &Record)| {
        let market = record.get("supplied_by").map(|market| {
            let market = market.as_str().expect(checked);
            let record = setting.record(RecordType::Market, market);
            let stock = record.and_then(|record| record.integer("stock"));
            (market.parse().expect(checked), stock.expect(checked))
        });
        (id.parse().expect(checked), market)
    };
    setting.records(RecordType::Line).map(supply).collect()
}

/// What the rule `transport` changes in a macro tick, once the rule `market` has run: a line is
/// suspended while the market that supplies it has no stock. A line that no market supplies any
/// more runs again.
pub(crate) fn changes(
    supplies: &[(PathId, Option<(PathId, u32)>)],
    state: &State,
) -> Vec<ChangedLine> {
    let change = |(id, market): &(PathId, Option<(PathId, u32)>)| {
        let suspended = market.as_ref().is_some_and(|(market, start)| {
            let stored = state.markets().get(market);
            stored.map_or(*start, |market| market.stock) == 0
        });
        let changed = suspended != state.suspended().contains_key(id);
        changed.then(|| ChangedLine {
            id: id.clone(),
            suspended,
        })
    };
    supplies.iter().filter_map(change).collect()
}

/// The time that the place of a vehicle is worked out for: `time`, but for a suspended line no
/// later than the first time from its suspension on at which the vehicle would start a run. So a
/// vehicle that was on its way finishes its run, and then stays at that end of the line.
fn moving_time(
    suspended: &BTreeMap<PathId, StoredLine>,
    line: &Line,
    number: u32,
    time: GameTime,
) -> GameTime {
    let Some(stored) = suspended.get(&line.id) else {
        return time;
    };
    let table = Timetable::of(line);
    time.min(table.next_run(number, stored.since))
}

/// Whether the stop is on the body of this ground. By their paths: a generated site of a body of
/// a pack has another layer than the body.
fn is_on(ground: &Ground, stop: &PathId) -> bool {
    is_step(ground.body.path(), stop.path())
}

/// The path of the body that a stop is on.
pub(crate) fn body_path(stop: &PathId) -> &str {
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

/// The departure of `leg` at `time`, which goes to the stop in the place `to` of the line.
fn departure(
    seed: u64,
    line: &Line,
    table: &Timetable,
    leg: u64,
    to: usize,
    time: u64,
) -> Departure {
    Departure {
        line: line.id.clone(),
        vehicle: table.vehicle(leg, time),
        time: GameTime(time),
        to: line.stops[to].clone(),
        seats_taken: seats_taken(seed, line, leg, time),
    }
}

/// The first time from `from` up to `deadline` at which a vehicle with a free seat starts this
/// leg: the departure that the trip planner and `Board` both take.
pub(crate) fn first_free(
    seed: u64,
    line: &Line,
    table: &Timetable,
    leg: u64,
    from: u64,
    deadline: u64,
) -> Option<u64> {
    table
        .starts(leg, from)
        .take_while(|time| *time <= deadline)
        .find(|&time| seats_taken(seed, line, leg, time) < line.capacity)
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

    /// The first leg that a vehicle which starts `leg` does not make before it turns round.
    pub(crate) fn turn(&self, leg: u64) -> u64 {
        if leg < self.legs / 2 {
            self.legs / 2
        } else {
            self.legs
        }
    }

    /// The number of the vehicle that starts `leg` at `time`, which is one of `starts`.
    fn vehicle(&self, leg: u64, time: u64) -> u32 {
        let cycle = self.cycle();
        // Below the vehicles of the line, which are a `u32`.
        ((time % cycle + cycle - leg * self.leg) % cycle / self.headway) as u32
    }

    /// The times from `from` on at which a vehicle starts this leg, in order.
    pub(crate) fn starts(&self, leg: u64, from: u64) -> impl Iterator<Item = u64> + use<> {
        let headway = self.headway;
        // Every headway a vehicle starts this leg, this long after one starts a round.
        let offset = leg * self.leg;
        let first = from.checked_add((offset % headway + headway - from % headway) % headway);
        iter::successors(first, move |time| time.checked_add(headway))
    }

    /// The first time from `from` on at which the vehicle with this number starts a run: from
    /// one end of the line to the other.
    fn next_run(&self, number: u32, from: GameTime) -> GameTime {
        let cycle = self.cycle();
        let since = (from.0 % cycle + cycle - u64::from(number) * self.headway) % cycle;
        let run = self.leg * self.legs / 2;
        let left = match since {
            0 => 0,
            _ if since <= run => run - since,
            _ => cycle - since,
        };
        GameTime(from.0.saturating_add(left))
    }

    /// The places in the stops of the line that the vehicle with this number is between at a
    /// time, and how much of the leg is behind it. Vehicle `n` starts a round when the time is
    /// `n` headways, and every cycle before and after that. Between two rounds it waits at the
    /// first stop.
    fn way(&self, number: u32, time: GameTime) -> (usize, usize, f64) {
        let cycle = self.cycle();
        let since = (time.0 % cycle + cycle - u64::from(number) * self.headway) % cycle;
        let since = if since < self.leg * self.legs {
            since
        } else {
            0
        };
        let (from, to) = self.ends(since / self.leg);
        let part = (since % self.leg) as f64 / self.leg as f64;
        (from, to, part)
    }
}

/// The unit vector that is `part` of the way along the great circle from that of one site to that
/// of another, and the way that the circle goes there, which is a unit vector at a right angle to
/// it. Between two opposite ones every great circle is as short.
fn great_circle(from: &Site, to: &Site, part: f64) -> [[f64; 3]; 2] {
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
    [
        [0, 1, 2].map(|k| a[k] * cos + towards[k] * sin),
        [0, 1, 2].map(|k| towards[k] * cos - a[k] * sin),
    ]
}

/// What of a line is about a player who stands at one of its stops.
struct AtStop {
    line: Line,
    /// Of the body that the player is on.
    ground: Ground,
    /// The stops of the line that are on it, in their places.
    stops: Vec<Option<Site>>,
    /// Which of them the player is at.
    near: Vec<bool>,
}

/// The way of one vehicle over one body, so that a ride need not ask the world for its line
/// again in each live step.
pub(crate) struct Track {
    table: Timetable,
    ground: Ground,
    stops: Vec<Option<Site>>,
    number: u32,
}

impl Track {
    /// Where the vehicle is at `time`. `None` on a leg that is not on this body.
    pub(crate) fn at(&self, time: GameTime) -> Option<Position> {
        let found = place_on(&self.ground, &self.stops, &self.table, self.number, time);
        found.map(|(position, _)| position)
    }
}

/// Where the vehicle with this number is at `time`, and the direction that it faces, if it is
/// between two stops on this ground. `stops` are what `World::stops_on` gives.
fn place_on(
    ground: &Ground,
    stops: &[Option<Site>],
    table: &Timetable,
    number: u32,
    time: GameTime,
) -> Option<(Position, [f64; 4])> {
    let (from, to, part) = table.way(number, time);
    let (from, to) = (stops[from].as_ref()?, stops[to].as_ref()?);
    let [up, ahead] = great_circle(from, to, part);
    Some((ground.at(up), facing(ahead, up)))
}

/// The lines of a world, and their vehicles as entities: those on a body are in the world there.
impl World<'_> {
    /// The line with this ID and what of it is about a player at `here`, who has its stop `to`
    /// to go to, or why they cannot set out: no such line or stop, no stop of it in reach, or
    /// `to` itself in reach, or no seats.
    fn at_stop(&self, here: &Position, line: &PathId, to: &PathId) -> Result<AtStop, CommandError> {
        let found = self.line(line).map_err(LookupError::from)?;
        let found = found.ok_or_else(|| CommandError::NoSuchLine(line.clone()))?;
        if !found.stops.contains(to) {
            return Err(CommandError::NoSuchStop(to.clone()));
        }
        let ground = self.ground(&here.body).map_err(LookupError::from)?;
        let mut stops = Vec::with_capacity(found.stops.len());
        let mut near = Vec::with_capacity(found.stops.len());
        for stop in &found.stops {
            let site = match &ground {
                Some(ground) => self.stop_on(ground, stop).map_err(LookupError::from)?,
                None => None,
            };
            near.push(
                ground
                    .as_ref()
                    .zip(site.as_ref())
                    .is_some_and(|(g, s)| within(&g.at(s.direction), here, STOP_REACH)),
            );
            stops.push(site);
        }
        let ground = match ground {
            Some(ground) if near.contains(&true) => ground,
            _ => return Err(CommandError::NotAtStop(line.clone())),
        };
        if found
            .stops
            .iter()
            .zip(&near)
            .any(|(stop, near)| *near && stop == to)
        {
            return Err(CommandError::AtDestination(to.clone()));
        }
        if found.capacity == 0 {
            return Err(CommandError::NoSeats(line.clone()));
        }
        Ok(AtStop {
            line: found,
            ground,
            stops,
            near,
        })
    }

    /// The fare of `line`, if a player at `here` can buy a ticket of it to its stop `to`,
    /// whatever their money, the ticket that they hold and whether the line runs.
    pub(crate) fn fare_at(
        &self,
        here: &Position,
        line: &PathId,
        to: &PathId,
    ) -> Result<u32, CommandError> {
        Ok(self.at_stop(here, line, to)?.line.fare)
    }

    /// What a player at `here` who holds `ticket` boards at `now` or after it, if the line runs.
    pub(crate) fn boarding_at(
        &self,
        here: &Position,
        ticket: &Ticket,
        now: u64,
    ) -> Result<Boarding, CommandError> {
        let Ticket { line, to } = ticket;
        let AtStop {
            line: found,
            ground,
            stops,
            near,
        } = self.at_stop(here, line, to)?;
        let table = Timetable::of(&found);
        let deadline = now.saturating_add(MOST_WAIT.0);
        // Of the departure that is taken: its time, the legs of the ride, its leg and the place
        // of the destination in the stops.
        let mut taken: Option<(u64, u64, u64, usize)> = None;
        let mut between = false;
        for first in (0..table.legs).filter(|&leg| near[table.ends(leg).0]) {
            let mut on = first..table.turn(first);
            let Some(last) = on.find(|&leg| found.stops[table.ends(leg).1] == *to) else {
                continue;
            };
            let mut ridden = (first..=last).map(|leg| table.ends(leg));
            if !ridden.all(|(a, b)| [a, b].iter().all(|&k| is_on(&ground, &found.stops[k]))) {
                between = true;
                continue;
            }
            let Some(time) = first_free(self.seed, &found, &table, first, now, deadline) else {
                continue;
            };
            let this = (time, last - first + 1, first, table.ends(last).1);
            if taken.is_none_or(|taken| this < taken) {
                taken = Some(this);
            }
        }
        let Some((time, legs, first, end)) = taken else {
            return Err(if between {
                CommandError::BetweenBodies(line.clone())
            } else {
                CommandError::NoDeparture(line.clone())
            });
        };
        let site = stops[end].as_ref();
        let site = site.ok_or_else(|| CommandError::NoSuchStop(to.clone()))?;
        let ride = legs.checked_mul(table.leg);
        let arrival = ride.and_then(|ride| time.checked_add(ride));
        let next = table.ends(first).1;
        Ok(Boarding {
            departure: departure(self.seed, &found, &table, first, next, time),
            arrival: GameTime(arrival.ok_or(CommandError::EndOfTime)?),
            place: ground.at(site.direction),
        })
    }

    /// The way of the vehicle with this number of a line over the body of this ID. `None` where
    /// the world has no such line or vehicle, or no leg of the line is on that body.
    pub(crate) fn track(
        &self,
        body: &PathId,
        line: &PathId,
        number: u32,
    ) -> Result<Option<Track>, GenerateError> {
        let line = self.line(line)?.filter(|line| number < line.vehicles);
        let Some((line, ground)) = line.zip(self.ground(body)?) else {
            return Ok(None);
        };
        let stops = self.stops_on(&ground, &line)?;
        Ok(stops.map(|stops| Track {
            table: Timetable::of(&line),
            ground,
            stops,
            number,
        }))
    }

    /// The ports of a body as [`Core::ports`] has them, each with its site.
    fn ports(&self, body: &PathId) -> Result<Vec<(Port, Site)>, GenerateError> {
        let (Some(shape), Some(ground)) = (self.bodies().try_shape(body)?, self.ground(body)?)
        else {
            return Ok(Vec::new());
        };
        let params = Params::Port {
            body: shape,
            params: self.setting.generator_params().port.clone(),
        };
        let Content::Port(slots) = self.generators.generate(self.seed, body, &params)? else {
            unreachable!("the port generator makes port slots");
        };
        let mut ports: Vec<(Port, Site)> = Vec::new();
        for slot in slots {
            for region in slot.regions {
                // The sites are in the order of their paths, so the first settlement is fixed.
                let mut sites = self.sites(&ground, region)?.into_iter();
                if let Some(site) = sites.find(|site| site.kind == SiteKind::Settlement) {
                    if ports.iter().all(|(port, _)| port.site != site.id) {
                        let port = Port {
                            id: slot.id,
                            site: site.id.clone(),
                        };
                        ports.push((port, site));
                    }
                    break;
                }
            }
        }
        Ok(ports)
    }

    /// What the generator `line` takes of the ports of a body.
    fn line_ports(&self, body: &PathId) -> Result<Vec<LinePort>, GenerateError> {
        let ports = self.ports(body)?;
        // With one port there is no line, whatever its size.
        if ports.len() < 2 {
            return Ok(Vec::new());
        }
        let line_port = |(port, site): (Port, Site)| {
            let slot = port.id.slot().strip_prefix("port-");
            Ok(LinePort {
                slot: slot
                    .and_then(|number| number.parse().ok())
                    .expect("a port slot is `port-<number>`"),
                buildings: self.buildings_of(&site)?,
                site: port.site,
                direction: site.direction,
            })
        };
        ports.into_iter().map(line_port).collect()
    }

    /// The lines that the generator `line` makes between the ports of a body, but for those at
    /// the path of a line of a pack, which takes their place. A view of a [`Core`] takes them
    /// from what the core keeps, where that is of this body.
    pub(crate) fn generated_lines(&self, body: &PathId) -> Result<Vec<Line>, GenerateError> {
        let Some(kept) = self.kept_lines else {
            return self.make_lines(body);
        };
        if let Some((of, lines)) = &*kept.borrow()
            && of == body
        {
            return Ok(lines.clone());
        }
        let lines = self.make_lines(body)?;
        kept.replace(Some((body.clone(), lines.clone())));
        Ok(lines)
    }

    /// [`World::generated_lines`], made anew.
    fn make_lines(&self, body: &PathId) -> Result<Vec<Line>, GenerateError> {
        let Some(shape) = self.bodies().try_shape(body)? else {
            return Ok(Vec::new());
        };
        let ports = self.line_ports(body)?;
        if ports.is_empty() {
            return Ok(Vec::new());
        }
        let params = Params::Line {
            radius: shape.radius,
            ports,
            params: self.setting.generator_params().line.clone(),
        };
        let Content::Line(mut lines) = self.generators.generate(self.seed, body, &params)? else {
            unreachable!("the line generator makes lines");
        };
        lines.retain(|line| {
            let authored = PathId::new(Layer::Auth, line.id.path());
            authored.is_ok_and(|id| self.setting.line(id.as_str()).is_none())
        });
        Ok(lines)
    }

    /// The line with this ID: that of a pack, or else a generated one.
    pub(crate) fn line(&self, id: &PathId) -> Result<Option<Line>, GenerateError> {
        if let Some(line) = self.setting.line(id.as_str()) {
            return Ok(Some(line));
        }
        // Only an ID that a generated line can have costs a look at the ports of a body.
        let parts = id.path().rsplit_once('/');
        let Some((body, _)) =
            parts.filter(|(_, slot)| id.layer() == Layer::Gen && slot.starts_with("line-"))
        else {
            return Ok(None);
        };
        let Ok(body) = self.bodies().id_at(body) else {
            return Ok(None);
        };
        let lines = self.generated_lines(&body)?;
        Ok(lines.into_iter().find(|line| line.id == *id))
    }

    /// Every line of a pack, in the order of the IDs.
    pub(crate) fn lines_of_packs(&self) -> impl Iterator<Item = Line> {
        let records = self.setting.records(RecordType::Line);
        records.filter_map(|(id, _)| self.setting.line(id))
    }

    /// The stop on this ground with this ID. `None` if it is on another body.
    fn stop_on(&self, ground: &Ground, stop: &PathId) -> Result<Option<Site>, GenerateError> {
        if !is_on(ground, stop) {
            return Ok(None);
        }
        Ok(self.site_with_id(stop)?.map(|(_, site)| site))
    }

    /// The site with this ID and its body, if the world has it. Not through `World::entity`,
    /// which takes far longer for a site the more sites a pack has in its region.
    pub(crate) fn site_with_id(
        &self,
        id: &PathId,
    ) -> Result<Option<(PathId, Site)>, GenerateError> {
        let body = id.as_str().rsplitn(3, '/').nth(2);
        let Some(Ok(body)) = body.map(str::parse::<PathId>) else {
            return Ok(None);
        };
        if let Some(site) = self.setting.site(id.as_str()) {
            return Ok(Some((body, site)));
        }
        // A generated one, unless a pack puts its own at the path (`Setting::sites`).
        let authored = PathId::new(Layer::Auth, id.path());
        if authored.is_ok_and(|id| self.setting.site(id.as_str()).is_some()) {
            return Ok(None);
        }
        // The body of a pack, if a pack has one at the path, or else a generated one.
        let bodies = self.bodies();
        let Ok(body) = bodies.id_at(body.path()) else {
            return Ok(None);
        };
        let region = id.as_str().rsplit('/').nth(1).unwrap_or_default();
        let Some(surface) = bodies.try_shape(&body)? else {
            return Ok(None);
        };
        let Some(region) = Region::from_slot(region, surface.region_grid) else {
            return Ok(None);
        };
        let Ok(parent) = body.child(&region.slot()) else {
            return Ok(None);
        };
        let params = Params::Region {
            body: surface,
            params: bodies.region_chances(&body)?,
        };
        let Content::Region(sites) = self.generators.generate(self.seed, &parent, &params)? else {
            unreachable!("the region generator makes sites");
        };
        let site = sites.into_iter().find(|site| site.id == *id);
        Ok(site.map(|site| (body, site)))
    }

    /// The stops of a line that are on this ground, in the places that they have in its stops.
    /// `None` if no leg of the line has both ends here, so that no vehicle of it is ever here.
    fn stops_on(
        &self,
        ground: &Ground,
        line: &Line,
    ) -> Result<Option<Vec<Option<Site>>>, GenerateError> {
        let here = |leg: &[PathId]| leg.iter().all(|stop| is_on(ground, stop));
        if !line.stops.windows(2).any(here) {
            return Ok(None);
        }
        let stops = line.stops.iter().map(|stop| self.stop_on(ground, stop));
        stops.collect::<Result<_, _>>().map(Some)
    }

    /// The vehicle with this number of a line, if it is on this ground at this time. `stops` are
    /// what `World::stops_on` gives.
    fn on_line(
        &self,
        ground: &Ground,
        line: &Line,
        stops: &[Option<Site>],
        number: u32,
        time: GameTime,
    ) -> Result<Option<Entity>, GenerateError> {
        let table = Timetable::of(line);
        let Some((position, direction)) = place_on(ground, stops, &table, number, time) else {
            return Ok(None);
        };
        Ok(Some(Entity {
            id: line.id.child(&format!("vehicle-{number}"))?,
            kind: EntityKind::Vehicle(line.kind),
            parent: line.id.clone(),
            position,
            direction: Some(direction),
        }))
    }

    /// Every vehicle that is on this ground at this time.
    /// shortcut: this looks at every vehicle of every line of the setting and of every generated
    /// line of the body; index the lines by their bodies when a setting has thousands of
    /// vehicles.
    pub(crate) fn vehicles_near(
        &self,
        ground: &Ground,
        now: Now,
    ) -> Result<Vec<Entity>, GenerateError> {
        let mut found = Vec::new();
        let generated = self.generated_lines(&ground.body)?;
        for line in self.lines_of_packs().chain(generated) {
            let Some(stops) = self.stops_on(ground, &line)? else {
                continue;
            };
            for number in 0..line.vehicles {
                let time = moving_time(now.suspended, &line, number, now.time);
                found.extend(self.on_line(ground, &line, &stops, number, time)?);
            }
        }
        Ok(found)
    }

    /// The vehicles of the line with this ID that are on a ground at this time. Empty if it is no
    /// line.
    pub(crate) fn vehicles_of(&self, id: &PathId, now: Now) -> Result<Vec<Entity>, GenerateError> {
        let Some(line) = self.line(id)? else {
            return Ok(Vec::new());
        };
        let numbers = 0..line.vehicles;
        let found = numbers.map(|number| self.vehicle_entity(&line, number, now));
        found.filter_map(Result::transpose).collect()
    }

    /// The vehicle with this ID, if it is on a ground at this time. Its ID is that of its line in
    /// the generated layer, with its number as a slot.
    pub(crate) fn vehicle_with_id(
        &self,
        id: &PathId,
        now: Now,
    ) -> Result<Option<Entity>, GenerateError> {
        let parts = id.path().rsplit_once('/');
        let Some((under, slot)) = parts.filter(|_| id.layer() == Layer::Gen) else {
            return Ok(None);
        };
        let number = slot.strip_prefix("vehicle-").and_then(|n| n.parse().ok());
        // `vehicle-00` is no slot of a vehicle.
        let number = number.filter(|number: &u32| slot == format!("vehicle-{number}"));
        let Some(number) = number else {
            return Ok(None);
        };
        let line = match self.setting.line(&format!("auth:/{under}")) {
            Some(line) => Some(line),
            None => match PathId::new(Layer::Gen, under) {
                Ok(id) => self.line(&id)?,
                Err(_) => None,
            },
        };
        match line {
            Some(line) if number < line.vehicles => self.vehicle_entity(&line, number, now),
            _ => Ok(None),
        }
    }

    /// The vehicle with this number of a line, on whatever ground it is.
    fn vehicle_entity(
        &self,
        line: &Line,
        number: u32,
        now: Now,
    ) -> Result<Option<Entity>, GenerateError> {
        let time = moving_time(now.suspended, line, number, now.time);
        let (from, ..) = Timetable::of(line).way(number, time);
        let Ok(body) = self.bodies().id_at(body_path(&line.stops[from])) else {
            return Ok(None);
        };
        let Some(ground) = self.ground(&body)? else {
            return Ok(None);
        };
        let Some(stops) = self.stops_on(&ground, line)? else {
            return Ok(None);
        };
        self.on_line(&ground, line, &stops, number, time)
    }

    /// How many buildings the site has.
    fn buildings_of(&self, site: &Site) -> Result<u32, GenerateError> {
        let made = self.in_site(site)?.into_iter();
        let buildings = made.filter(|made| matches!(made.kind, EntityKind::Building(_)));
        Ok(buildings.count().try_into().unwrap_or(u32::MAX))
    }
}

impl Setting {
    /// What the generator `line` takes of the ports that a game of this seed has on this body:
    /// [`Core::ports`], each with its direction and its number of buildings. Empty with fewer
    /// than two ports. The editors' preview asks this.
    pub fn line_ports(
        &self,
        generators: &GeneratorSet,
        world_seed: u64,
        body: &PathId,
    ) -> Result<Vec<LinePort>, GenerateError> {
        World::new(self, generators, world_seed).line_ports(body)
    }
}
