//! The generator `line`: the ground lines that join the ports of a body. The decisions behind it
//! are in `docs/adr/0021-transport-network-and-fast-travel.md`.

use super::{Content, GenerateError, Generator, Params};
use crate::{
    determinism::ContentHasher,
    lookup::dot,
    path_id::PathId,
    transport::{Line, LineKind},
};

pub(super) const LINE: &str = "line";

/// Where the distance along the ground from one port to the other is at least this many metres, a
/// line is a train.
const LONG: f64 = 50_000.0;
/// A shorter line is a tram where its two ports have at least this many buildings together, and
/// else a bus.
const BUSY: u32 = 16;
/// The kinds of line that the generator makes, each with the metres that its vehicles go in a
/// second. It picks a kind from these alone.
pub(crate) const KINDS: [(LineKind, f64); 3] = [
    (LineKind::Tram, 15.0),
    (LineKind::Bus, 25.0),
    (LineKind::Train, 100.0),
];
/// The longest time between departures that the generator aims at, as it chooses the number of
/// vehicles, is this many game minutes over the buildings of the two ports, in whole minutes, but
/// not under `LEAST_HEADWAY`. A line has whole vehicles, one or more, so its departures can be much
/// closer (`Timetable`). They are farther apart only where `MOST_LINE_VEHICLES` are too few.
const DAY_MINUTES: u32 = 24 * 60;
/// The least that this aim is, in game minutes. It is no bound on the time between departures.
const LEAST_HEADWAY: u32 = 30;
/// The most vehicles of a generated line, so that a query that looks at each ends soon.
const MOST_LINE_VEHICLES: u64 = 100;
/// The fare is [`LineParams::fare`] for each of these many metres that are begun.
const FARE_METRES: f64 = 100_000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct LineParams {
    /// The seats of a vehicle for each building of the two ports of its line.
    pub seats: u32,
    /// The fare for each 100 km along the ground that a line has begun, in the smallest unit of
    /// money.
    pub fare: u32,
}

impl Default for LineParams {
    fn default() -> Self {
        Self { seats: 4, fare: 10 }
    }
}

/// What `line` takes of one port of a body.
#[derive(Clone, Debug, PartialEq)]
pub struct LinePort {
    /// The number of its port slot: that of `port-<number>`.
    pub slot: u32,
    /// The settlement.
    pub site: PathId,
    /// The body-fixed unit vector to the centre of the settlement.
    pub direction: [f64; 3],
    /// How many buildings the settlement has.
    pub buildings: u32,
}

pub(super) fn write(line: &Line, hasher: &mut ContentHasher) {
    hasher.str(line.id.as_str());
    hasher.str(&line.name);
    hasher.str(line.kind.name());
    hasher.len(line.stops.len());
    for stop in &line.stops {
        hasher.str(stop.as_str());
    }
    for value in [line.minutes, line.vehicles, line.capacity, line.fare] {
        hasher.u64(value.into());
    }
}

pub(super) struct LineGenerator;

impl Generator for LineGenerator {
    fn name(&self) -> &'static str {
        LINE
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        _world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        let Params::Line {
            radius,
            ports,
            params,
        } = params
        else {
            return Err(GenerateError::wrong_params(LINE, params));
        };
        // The port with the lowest slot, which each other one is joined to.
        let Some(hub) = ports.iter().min_by_key(|port| port.slot) else {
            return Ok(Content::Line(Vec::new()));
        };
        let mut others: Vec<_> = ports.iter().filter(|port| port.slot != hub.slot).collect();
        others.sort_by_key(|port| port.slot);
        let lines = others
            .into_iter()
            .map(|port| line(parent, *radius, hub, port, params));
        Ok(Content::Line(lines.collect::<Result<_, _>>()?))
    }
}

/// The line from the lowest port to another one. Nothing of it is drawn.
fn line(
    body: &PathId,
    radius: f64,
    hub: &LinePort,
    port: &LinePort,
    params: &LineParams,
) -> Result<Line, GenerateError> {
    let metres = radius * angle(hub.direction, port.direction);
    let buildings = hub.buildings.saturating_add(port.buildings);
    let (kind, speed) = KINDS[match () {
        () if metres >= LONG => 2,
        () if buildings >= BUSY => 0,
        () => 1,
    }];
    // The cast stops at the largest number.
    let minutes = (libm::ceil(metres / speed / 60.0) as u32).max(1);
    let headway = (DAY_MINUTES / buildings.max(1)).max(LEAST_HEADWAY);
    let vehicles = (2 * u64::from(minutes)).div_ceil(headway.into());
    let fares = (libm::ceil(metres / FARE_METRES) as u32).max(1);
    Ok(Line {
        id: body.child(&format!("line-{}", port.slot))?,
        name: format!("Line {}", port.slot),
        kind,
        stops: vec![hub.site.clone(), port.site.clone()],
        minutes,
        // At most `MOST_LINE_VEHICLES`, which is a `u32`.
        vehicles: vehicles.clamp(1, MOST_LINE_VEHICLES) as u32,
        capacity: params.seats.saturating_mul(buildings),
        fare: params.fare.saturating_mul(fares),
    })
}

/// The angle between two unit vectors, as exact near none and a half turn as between.
fn angle(a: [f64; 3], b: [f64; 3]) -> f64 {
    let cross = [1, 2, 0].map(|k| a[k] * b[(k + 1) % 3] - a[(k + 1) % 3] * b[k]);
    libm::atan2(libm::sqrt(dot(cross, cross)), dot(a, b))
}
