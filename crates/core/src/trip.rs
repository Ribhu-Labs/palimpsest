//! A trip over the transport network, as a plan: the route, the times and the cost
//! (`docs/adr/0021-transport-network-and-fast-travel.md`).

use std::{collections::BTreeMap, fmt};

use crate::{
    clock::GameTime,
    command::{Core, MOST_WAIT},
    generators::{Content, Params},
    live::{STEP, walk_speed},
    lookup::{LookupError, World, dot, is_step, unit},
    path_id::{Layer, PathId},
    record::RecordType,
    region::Region,
    system::{Bodies, system_of},
    transport::{Line, Timetable, seats_taken},
};

/// The most stops that the lines of one system name for a plan, each as often as a line names it.
pub const MOST_STOPS: usize = 128;

/// The most ways that one plan keeps to compare.
pub const MOST_WAYS: usize = 10_000;

/// Two places at most this far apart, in metres, are one: rounding alone can set them so.
const SAME_PLACE: f64 = 1.0e-3;

/// A place on a body, as a walk needs it.
struct Place {
    body: PathId,
    /// From the centre of the body, a unit vector.
    direction: [f64; 3],
    /// The reference radius of the body.
    radius: f64,
    /// How fast the player walks on it, in metres per second of motion.
    speed: f64,
}

/// A site that the search can be at: a stop of a line, or where the trip goes.
struct Node {
    site: PathId,
    place: Place,
}

/// A walk, or a ride on the line with this number, to the node with this number. Both are
/// numbered in the order of their IDs, and a walk comes before a ride.
type Step = (Option<usize>, usize);

/// Of a step: the node that it starts at, none for the walk from where the player is, and when
/// it starts and ends. A leg is made of these only for the way that wins.
type Times = (Option<usize>, u64, u64);

/// A way from where the player is to a node. Its fields are what ways are compared by, in
/// this order.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Way {
    arrival: u64,
    fare: u64,
    /// How many steps it has.
    count: usize,
    steps: Vec<Step>,
    /// Where it ends.
    node: usize,
}

impl Way {
    /// Whether no way that goes on from `other` can be better than the same from `self`, which
    /// ends at the same node. A way that is there earlier can take every vehicle that a later
    /// one can, but it wins on the same vehicle only if it is no worse in all the rest.
    fn beats(&self, other: &Self) -> bool {
        self.arrival <= other.arrival
            && self.fare <= other.fare
            && self.count <= other.count
            && (self.fare < other.fare || self.count < other.count || self.steps <= other.steps)
    }
}

/// How long the walk takes, along the great circle on the reference sphere, in time units. `None`
/// between two bodies.
fn walk(from: &Place, to: &Place) -> Option<u64> {
    if from.body != to.body {
        return None;
    }
    let (a, b) = (from.direction, to.direction);
    let cross = [1, 2, 0].map(|k| a[k] * b[(k + 1) % 3] - a[(k + 1) % 3] * b[k]);
    // As exact near none and a half turn as between.
    let angle = libm::atan2(libm::sqrt(dot(cross, cross)), dot(a, b));
    let far = angle * from.radius;
    if far <= SAME_PLACE {
        return Some(0);
    }
    // A second of motion is 60 live steps.
    let units = libm::ceil(far / from.speed * (60 * STEP) as f64);
    // Too long for the number is the largest one: no trip takes so long.
    Some(units as u64)
}

/// A plan of a trip.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Trip {
    /// In order. None if the player is there already.
    pub legs: Vec<Leg>,
    /// The fares of the rides together.
    pub fare: u64,
    /// The fuel that the trip burns. A walk and a ride burn none.
    pub fuel: u64,
    /// The chance that something stops the trip on the way, in parts per thousand. It is not
    /// said what happens. It is 0 for a walk and a ride, also where the environment harms.
    pub risk: u32,
}

/// One walk or one ride of a trip.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Leg {
    /// The line that the player rides. `None` for a walk.
    pub line: Option<PathId>,
    /// The site that it starts at. `None` for a walk from where the player is.
    pub from: Option<PathId>,
    pub to: PathId,
    /// When the walk starts or the vehicle leaves.
    pub departure: GameTime,
    pub arrival: GameTime,
}

/// Why [`Core::trip`] has no plan.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TripError {
    /// The world has no site with this ID.
    NoSuchSite(PathId),
    /// The body that the player is on has no regions, or the game has no such body.
    NoSuchBody(PathId),
    /// No trip of at most the longest wait gets there.
    NoWay(PathId),
    /// The lines of the system name more than [`MOST_STOPS`] stops.
    TooManyStops,
    /// More than [`MOST_WAYS`] ways would have to be compared.
    TooManyWays,
    Lookup(LookupError),
}

impl fmt::Display for TripError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoSuchSite(id) => write!(f, "no site has the ID {id}"),
            Self::NoSuchBody(id) => write!(f, "no body with regions has the ID {id}"),
            Self::NoWay(id) => {
                let days = MOST_WAIT.0 / GameTime::DAY.0;
                write!(
                    f,
                    "no trip of at most {days} standard days gets to {id}: it is not in that \
                     walk, nor in one from a stop that a line can take the player to"
                )
            }
            Self::TooManyStops => {
                write!(
                    f,
                    "the lines of the system name more than {MOST_STOPS} stops"
                )
            }
            Self::TooManyWays => {
                write!(f, "the trip has more than {MOST_WAYS} ways to compare")
            }
            Self::Lookup(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for TripError {}

impl From<LookupError> for TripError {
    fn from(error: LookupError) -> Self {
        Self::Lookup(error)
    }
}

/// The ways that the search has found: those still to go on from, and at each node those that
/// none found there before beats.
struct Ways {
    queue: BTreeMap<Way, Vec<Times>>,
    kept: Vec<Vec<Way>>,
    /// How many `kept` has in all.
    count: usize,
}

impl Ways {
    fn add(&mut self, way: Way, times: Vec<Times>) -> Result<(), TripError> {
        let kept = &mut self.kept[way.node];
        if !kept.iter().any(|other| other.beats(&way)) {
            if self.count == MOST_WAYS {
                return Err(TripError::TooManyWays);
            }
            self.count += 1;
            kept.push(way.clone());
            self.queue.insert(way, times);
        }
        Ok(())
    }
}

impl Core {
    /// The trip from where and when the player is to the site `to`.
    pub fn trip(&self, to: &PathId) -> Result<Trip, TripError> {
        // One view, so that a generated system is made once for the whole plan.
        let world = self.world();
        let bodies = world.bodies();
        let no_site = || TripError::NoSuchSite(to.clone());
        let (body, direction) = self.site_at(&world, to)?.ok_or_else(no_site)?;
        let goal = place(bodies, &body, direction)?.ok_or_else(no_site)?;
        // How high the player is does not matter: they set out from the place below.
        let player = &self.player().position;
        let start = place(bodies, &player.body, unit(player.coordinates))?;
        let start = start.ok_or_else(|| TripError::NoSuchBody(player.body.clone()))?;

        let system = system_of(&player.body);
        let under = |id: &str| system.as_ref().is_some_and(|s| is_step(s.as_str(), id));
        let lines = self.setting().records(RecordType::Line);
        let lines: Vec<Line> = lines
            .filter(|(id, _)| under(id))
            .filter_map(|(id, _)| self.setting().line(id))
            // A line without a seat takes nobody, and every departure of it would be asked.
            .filter(|line| line.capacity > 0)
            .collect();
        if lines.iter().map(|line| line.stops.len()).sum::<usize>() > MOST_STOPS {
            return Err(TripError::TooManyStops);
        }

        // A `BTreeMap`, so that the numbers of the nodes are in the order of their IDs.
        let mut places = BTreeMap::new();
        for stop in lines.iter().flat_map(|line| &line.stops) {
            // The loader refuses a line with a stop that is no site, and a site without a place.
            if let Some((body, direction)) = self.site_at(&world, stop)?
                && let Some(place) = place(bodies, &body, direction)?
            {
                places.insert(stop.clone(), place);
            }
        }
        places.entry(to.clone()).or_insert(goal);
        let nodes: Vec<Node> = places
            .into_iter()
            .map(|(site, place)| Node { site, place })
            .collect();
        let number = |site: &PathId| nodes.binary_search_by(|node| node.site.cmp(site)).ok();
        let goal = number(to).expect("put among the nodes");

        let now = self.time().0;
        let deadline = now.saturating_add(MOST_WAIT.0);
        let seed = world.seed;
        let tables: Vec<Timetable> = lines.iter().map(Timetable::of).collect();

        let mut ways = Ways {
            queue: BTreeMap::new(),
            kept: vec![Vec::new(); nodes.len()],
            count: 0,
        };
        for (node, it) in nodes.iter().enumerate() {
            let Some(units) = walk(&start, &it.place) else {
                continue;
            };
            let Some(arrival) = now.checked_add(units).filter(|a| *a <= deadline) else {
                continue;
            };
            // Whoever is there already takes no step.
            let (steps, times) = if units == 0 {
                (Vec::new(), Vec::new())
            } else {
                (vec![(None, node)], vec![(None, now, arrival)])
            };
            let count = steps.len();
            let way = Way {
                arrival,
                fare: 0,
                count,
                steps,
                node,
            };
            ways.add(way, times)?;
        }

        // The least way comes out first, and no way can get less by going on.
        while let Some((way, times)) = ways.queue.pop_first() {
            if way.node == goal {
                let legs = way.steps.iter().zip(times);
                let legs = legs.map(|(&(line, to), (from, departure, arrival))| Leg {
                    line: line.map(|line| lines[line].id.clone()),
                    from: from.map(|node| nodes[node].site.clone()),
                    to: nodes[to].site.clone(),
                    departure: GameTime(departure),
                    arrival: GameTime(arrival),
                });
                return Ok(Trip {
                    fare: way.fare,
                    legs: legs.collect(),
                    fuel: 0,
                    risk: 0,
                });
            }
            let here = &nodes[way.node];
            let mut next = |line: Option<usize>, node: usize, departure: u64, arrival: u64| {
                if arrival > deadline {
                    return Ok(());
                }
                let fare = line.map_or(0, |line| u64::from(lines[line].fare));
                let mut steps = way.steps.clone();
                steps.push((line, node));
                let mut times = times.clone();
                times.push((Some(way.node), departure, arrival));
                let way = Way {
                    arrival,
                    fare: way.fare + fare,
                    count: steps.len(),
                    steps,
                    node,
                };
                ways.add(way, times)
            };
            for (node, it) in nodes.iter().enumerate() {
                let units = walk(&here.place, &it.place);
                if let Some(arrival) = units.and_then(|units| way.arrival.checked_add(units)) {
                    next(None, node, way.arrival, arrival)?;
                }
            }
            for (number_of_line, (line, table)) in lines.iter().zip(&tables).enumerate() {
                for first in 0..table.legs {
                    if line.stops[table.ends(first).0] != here.site {
                        continue;
                    }
                    // The first vehicle with a free seat. A later one is nowhere earlier.
                    let departure = table
                        .starts(first, way.arrival)
                        .take_while(|time| *time <= deadline)
                        .find(|&time| seats_taken(seed, line, first, time) < line.capacity);
                    let Some(departure) = departure else {
                        continue;
                    };
                    // The stops that this vehicle still comes to before it turns round.
                    let turn = if first < table.legs / 2 {
                        table.legs / 2
                    } else {
                        table.legs
                    };
                    for on in first..turn {
                        let stop = number(&line.stops[table.ends(on).1]);
                        let ride = (on - first + 1).checked_mul(table.leg);
                        let arrival = ride.and_then(|ride| departure.checked_add(ride));
                        if let (Some(node), Some(arrival)) = (stop, arrival) {
                            next(Some(number_of_line), node, departure, arrival)?;
                        }
                    }
                }
            }
        }
        Err(TripError::NoWay(to.clone()))
    }

    /// The body of the site with this ID, and the direction of the site from its centre. `None`
    /// if the world has no such site. Not through `Core::entity`, which takes far longer for a
    /// site the more sites a pack has in its region.
    fn site_at(
        &self,
        world: &World,
        id: &PathId,
    ) -> Result<Option<(PathId, [f64; 3])>, LookupError> {
        let body = id.as_str().rsplitn(3, '/').nth(2);
        let Some(Ok(body)) = body.map(str::parse::<PathId>) else {
            return Ok(None);
        };
        if let Some(site) = self.setting().site(id.as_str()) {
            return Ok(Some((body, site.direction)));
        }
        // A generated one, unless a pack puts its own at the path (`Setting::sites`).
        let authored = PathId::new(Layer::Auth, id.path());
        if authored.is_ok_and(|id| self.setting().site(id.as_str()).is_some()) {
            return Ok(None);
        }
        // The body of a pack, if a pack has one at the path, or else a generated one.
        let bodies = world.bodies();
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
            params: self.setting().generator_params().region.clone(),
        };
        let Content::Region(sites) = world.generators.generate(world.seed, &parent, &params)?
        else {
            unreachable!("the region generator makes sites");
        };
        let site = sites.into_iter().find(|site| site.id == *id);
        Ok(site.map(|site| (body, site.direction)))
    }
}

/// `None` if the game has no such body with regions.
fn place(bodies: Bodies, body: &PathId, direction: [f64; 3]) -> Result<Option<Place>, LookupError> {
    let shape = bodies.try_shape(body)?;
    Ok(shape.map(|shape| Place {
        body: body.clone(),
        direction,
        radius: shape.radius,
        speed: walk_speed(bodies, body),
    }))
}
