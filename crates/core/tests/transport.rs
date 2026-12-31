//! The lines of the transport network through the public API: the timetable, where the vehicles
//! are, what leaves a stop, and the vehicles near the player. And the ports of a body
//! (`docs/adr/0021-transport-network-and-fast-travel.md`).

use std::{collections::BTreeSet, path::Path};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    determinism::{Rng, child_seed},
    fact::Position,
    generators::{Body, Content, GeneratorSet, MOST_PORTS, Params, PortParams, PortSlot, SiteKind},
    lookup::{Entity, EntityKind},
    path_id::PathId,
    region::Region,
    setting::Setting,
    transport::{Departure, LineKind, Port, VehiclePlace},
};
use proptest::prelude::*;

const SEED: u64 = 7;
const PLANET: &str = "auth:/corrowan/dassery/tannerow";
const SYSTEM: &str = "auth:/corrowan/dassery";
const HOME: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
/// Game time units of a game minute.
const MINUTE: u64 = 60 * GameTime::SECOND.0;

/// Sites of the test: three on the planet of the demo, near Gantry Nine, and one on its moon.
const STOPS: [&str; 4] = [
    "auth:/corrowan/dassery/tannerow/r2-1100-960/stop-a",
    "auth:/corrowan/dassery/tannerow/r2-1101-960/stop-b",
    "auth:/corrowan/dassery/tannerow/r2-1100-961/stop-c",
    "auth:/corrowan/dassery/tannerow/r2-1103-962/stop-d",
];
const PAD: &str = "auth:/corrowan/dassery/pellerby/r0-1-1/pad";

fn sites() -> String {
    let all = STOPS.iter().chain([&PAD]);
    let site = |id: &&str| {
        format!("[[site]]\nid = '{id}'\nname = 'Stop'\nkind = 'wild'\nposition = [0.5, 0.5]\n")
    };
    all.map(site).collect()
}

/// The record of a line under `parent`.
fn line_text(parent: &str, slot: &str, stops: &[&str], numbers: [u32; 3]) -> String {
    let [minutes, vehicles, capacity] = numbers;
    let stops: Vec<_> = stops.iter().map(|stop| format!("'{stop}'")).collect();
    format!(
        "[[line]]\nid = '{parent}/{slot}'\nname = 'Test line'\nkind = 'bus'\nstops = [{}]\n\
         minutes = {minutes}\nvehicles = {vehicles}\ncapacity = {capacity}\nfare = 4\n",
        stops.join(", ")
    )
}

/// The demo with these records in place of its lines, and the sites of the test.
fn demo_with(lines: &str) -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("settings/demo/setting.toml");
    let text = format!("{}{lines}", sites());
    let setting = Setting::load_with_text(&path, "demo", "records/transport.toml", &text);
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn game(lines: &str) -> Core {
    Core::new_game(demo_with(lines), SEED).unwrap_or_else(|e| panic!("{e}"))
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn entity(core: &Core, id: &PathId) -> Option<Entity> {
    core.entity(id).unwrap()
}

fn vehicle(core: &Core, line: &str, number: u32, time: u64) -> VehiclePlace {
    let found = core.vehicle(&id(line), number, GameTime(time)).unwrap();
    found.unwrap_or_else(|| panic!("{line} has no vehicle {number}"))
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.map(|x| x / length)
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|k| a[k] - b[k]);
    (x * x + y * y + z * z).sqrt()
}

/// The direction of the centre of a site from the centre of its body.
fn direction(core: &Core, site: &str) -> [f64; 3] {
    unit(entity(core, &id(site)).unwrap().position.coordinates)
}

/// Where the ground of a body is in a direction, from what the terrain generator gives.
fn on_ground(core: &Core, body: &str, direction: [f64; 3]) -> [f64; 3] {
    let setting = core.setting();
    let params = Params::Terrain {
        body: setting.body(body).unwrap(),
        params: setting.generator_params().terrain.clone(),
    };
    let set = GeneratorSet::standard();
    let Content::Terrain(terrain) = set.generate(SEED, &id(body), &params).unwrap() else {
        panic!("not a terrain");
    };
    let radius = setting.body(body).unwrap().radius + terrain.height(direction);
    direction.map(|x| x * radius)
}

/// The angle between two unit vectors, as exact near none and a half turn as between.
fn angle(a: [f64; 3], b: [f64; 3]) -> f64 {
    let cross = [1, 2, 0].map(|k| a[k] * b[(k + 1) % 3] - a[(k + 1) % 3] * b[k]);
    let along: f64 = (0..3).map(|k| a[k] * b[k]).sum();
    distance(cross, [0.0; 3]).atan2(along)
}

/// The place that is `part` of the way along the great circle from `a` to `b`.
fn great_circle(a: [f64; 3], b: [f64; 3], part: f64) -> [f64; 3] {
    let angle = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).acos();
    let weight = |part: f64| (part * angle).sin() / angle.sin();
    [0, 1, 2].map(|k| a[k] * weight(1.0 - part) + b[k] * weight(part))
}

// -- a vehicle that is stepped, one time unit after the other -------------------

/// What a vehicle of a line does, stepped: the reference of the formula. A vehicle goes from the
/// first stop to the last and back, and then waits at the first until it is its time again.
struct Stepped {
    /// The stops of the leg and how many units of it are behind. `None` while it waits.
    on: Option<(usize, usize, u64)>,
    clock: i64,
    next_start: i64,
    leg: u64,
    last: usize,
    cycle: u64,
}

impl Stepped {
    /// The vehicle leaves the first stop when the clock is at `number` headways, and has done so
    /// for ever: this one starts one cycle before.
    fn new(stops: usize, minutes: u32, vehicles: u32, number: u32) -> Self {
        let leg = u64::from(minutes) * MINUTE;
        let round = leg * 2 * (stops as u64 - 1);
        // The least number of units that gives all vehicles of the line a round.
        let mut headway = round / u64::from(vehicles);
        while headway * u64::from(vehicles) < round {
            headway += 1;
        }
        let cycle = headway * u64::from(vehicles);
        let first = (u64::from(number) * headway) as i64;
        Self {
            on: Some((0, 1, 0)),
            clock: first - cycle as i64,
            next_start: first,
            leg,
            last: stops - 1,
            cycle,
        }
    }

    /// Passes one time unit.
    fn step(&mut self) {
        self.clock += 1;
        self.on = self.on.and_then(|(from, to, into)| {
            if into + 1 < self.leg {
                Some((from, to, into + 1))
            } else if to == 0 {
                None
            } else if to > from && to < self.last {
                Some((to, to + 1, 0))
            } else {
                Some((to, to - 1, 0))
            }
        });
        if self.on.is_none() && self.clock >= self.next_start {
            self.on = Some((0, 1, 0));
            self.next_start += self.cycle as i64;
        }
    }

    fn run_to(&mut self, time: u64) {
        while self.clock < time as i64 {
            self.step();
        }
    }
}

/// The minutes of a leg, the vehicles and the stops of a line, and a time within three cycles.
fn any_line() -> impl Strategy<Value = (u32, u32, usize, u64)> {
    (1..=3_u32, 1..=9_u32, 2..=4_usize).prop_flat_map(|(minutes, vehicles, stops)| {
        let round = u64::from(minutes) * MINUTE * 2 * (stops as u64 - 1);
        (Just(minutes), Just(vehicles), Just(stops), 0..3 * round)
    })
}

proptest! {
    /// Lazy equals stepped: A2 of issue 277.
    #[test]
    fn a_vehicle_is_where_stepping_puts_it((minutes, vehicles, stops, time) in any_line()) {
        let stops = &STOPS[..stops];
        let line = format!("{PLANET}/test");
        let core = game(&line_text(PLANET, "test", stops, [minutes, vehicles, 9]));
        for number in 0..vehicles {
            let mut stepped = Stepped::new(stops.len(), minutes, vehicles, number);
            stepped.run_to(time);
            let (from, to, into) = stepped.on.unwrap_or((0, 1, 0));
            let part = into as f64 / stepped.leg as f64;
            let found = vehicle(&core, &line, number, time);
            prop_assert_eq!(&found.from, &id(stops[from]));
            prop_assert_eq!(&found.to, &id(stops[to]));
            prop_assert_eq!(found.part, part);
            let [a, b] = [from, to].map(|k| direction(&core, stops[k]));
            let expected = on_ground(&core, PLANET, great_circle(a, b, part));
            let position = found.position.unwrap();
            prop_assert_eq!(position.body, id(PLANET));
            let off = distance(position.coordinates, expected);
            prop_assert!(off < 0.01, "{off} m off the great circle");
        }
    }

    /// Lazy equals stepped: what leaves a stop from now on is what stepped vehicles do there.
    #[test]
    fn what_leaves_a_stop_is_what_stepping_sees(
        (minutes, vehicles, stops, now) in any_line(),
        at in 0..4_usize,
        count in 0..12_usize,
    ) {
        let stops = &STOPS[..stops];
        let stop = at % stops.len();
        let line = format!("{PLANET}/test");
        let mut core = game(&line_text(PLANET, "test", stops, [minutes, vehicles, 9]));
        wait(&mut core, now);

        // Each vehicle leaves the stop at least once in a cycle, which is at most this long.
        let cycle = Stepped::new(stops.len(), minutes, vehicles, 0).cycle;
        let until = now + cycle * (count as u64 + 1);
        let mut seen = Vec::new();
        for number in 0..vehicles {
            let mut stepped = Stepped::new(stops.len(), minutes, vehicles, number);
            while stepped.clock < until as i64 {
                if let Some((from, to, 0)) = stepped.on
                    && from == stop
                    && stepped.clock >= now as i64
                {
                    seen.push((GameTime(stepped.clock as u64), number, id(stops[to])));
                }
                stepped.step();
            }
        }
        // Two can leave at one time, to two sides.
        seen.sort_by(|a, b| (a.0, &a.2).cmp(&(b.0, &b.2)));
        seen.truncate(count);
        let found = core.departures(&id(stops[stop]), count);
        prop_assert!(found.iter().all(|d| d.line == id(&line) && d.seats_taken <= 9));
        let found: Vec<_> = found.into_iter().map(|d| (d.time, d.vehicle, d.to)).collect();
        prop_assert_eq!(found, seen);
    }
}

// -- the timetable ------------------------------------------------------------

#[test]
fn the_core_gives_a_line_as_the_packs_have_it() {
    let core = game(&line_text(PLANET, "test", &STOPS[..3], [5, 2, 30]));
    let line = core.line(&id(&format!("{PLANET}/test"))).unwrap();
    assert_eq!(line.id, id(&format!("{PLANET}/test")));
    assert_eq!(line.name, "Test line");
    assert_eq!(line.kind, LineKind::Bus);
    assert_eq!(
        line.stops,
        STOPS[..3].iter().map(|s| id(s)).collect::<Vec<_>>()
    );
    assert_eq!(
        [line.minutes, line.vehicles, line.capacity, line.fare],
        [5, 2, 30, 4]
    );
    assert_eq!(core.line(&id(PLANET)), None);
    assert_eq!(core.line(&id(&format!("{PLANET}/other"))), None);
}

#[test]
fn each_name_of_a_kind_gives_its_kind() {
    let kinds = [
        ("tram", LineKind::Tram),
        ("train", LineKind::Train),
        ("bus", LineKind::Bus),
        ("shuttle", LineKind::Shuttle),
        ("ferry", LineKind::Ferry),
    ];
    for (name, kind) in kinds {
        let text = line_text(PLANET, "test", &STOPS[..2], [5, 1, 30]);
        let core = game(&text.replace("'bus'", &format!("'{name}'")));
        let line = core.line(&id(&format!("{PLANET}/test"))).unwrap();
        assert_eq!(line.kind, kind);
    }
}

/// A round of two legs of a minute is 7,200 units, which 7 vehicles do not divide: the headway
/// is 1,029 units, so a vehicle has 3 units to wait at the first stop before its next round.
#[test]
fn the_headway_is_rounded_up_and_a_vehicle_waits_at_the_first_stop() {
    let mut core = game(&line_text(PLANET, "test", &STOPS[..2], [1, 7, 30]));
    let line = format!("{PLANET}/test");
    for time in [7_200, 7_202, 7_203] {
        let found = vehicle(&core, &line, 0, time);
        assert_eq!((found.from, found.part), (id(STOPS[0]), 0.0), "{time}");
    }
    assert_eq!(vehicle(&core, &line, 0, 7_204).part, 1.0 / 3_600.0);
    let leaves = core.departures(&id(STOPS[0]), 3);
    let leaves: Vec<_> = leaves.iter().map(|d| (d.time.0, d.vehicle)).collect();
    assert_eq!(leaves, [(0, 0), (1_029, 1), (2_058, 2)]);
    wait(&mut core, 7_202);
    assert_eq!(core.departures(&id(STOPS[0]), 1)[0].time, GameTime(7_203));
}

/// With four vehicles and two legs each way, two leave the middle stop at one time, one to each
/// side. The one to the stop with the first ID is first, and each has its own seats.
#[test]
fn two_that_leave_at_one_time_are_in_the_order_of_where_they_go() {
    let stops = [STOPS[0], STOPS[1], STOPS[3]];
    let core = game(&line_text(PLANET, "test", &stops, [1, 4, 1_000_000]));
    let found = core.departures(&id(STOPS[1]), 40);
    let order: Vec<_> = found[..4]
        .iter()
        .map(|d| (d.time.0, d.to.clone()))
        .collect();
    let [back, out] = [STOPS[0], STOPS[3]].map(id);
    let expected = [
        (0, back.clone()),
        (0, out.clone()),
        (3_600, back),
        (3_600, out),
    ];
    assert_eq!(order, expected);
    let same = found
        .chunks(2)
        .filter(|two| two[0].seats_taken == two[1].seats_taken);
    assert_eq!(same.count(), 0);
}

#[test]
fn there_is_a_place_only_for_a_vehicle_of_the_line() {
    let core = game(&line_text(PLANET, "test", &STOPS[..2], [5, 2, 30]));
    let place = |line: &str, number| core.vehicle(&id(line), number, GameTime(0)).unwrap();
    let line = format!("{PLANET}/test");
    assert!(place(&line, 1).is_some());
    assert_eq!(place(&line, 2), None);
    assert_eq!(place(&format!("{PLANET}/other"), 0), None);
}

#[test]
fn a_stop_is_at_the_centre_of_its_site() {
    let core = game(&line_text(PLANET, "test", &STOPS[..2], [5, 1, 30]));
    let line = format!("{PLANET}/test");
    for (time, stop) in [(0, STOPS[0]), (5 * MINUTE, STOPS[1])] {
        let found = vehicle(&core, &line, 0, time);
        assert_eq!((found.from, found.part), (id(stop), 0.0));
        let centre = entity(&core, &id(stop)).unwrap().position;
        let off = distance(found.position.unwrap().coordinates, centre.coordinates);
        assert!(off < 1e-6, "{off} m from the centre");
    }
}

/// No query steps: one for the last time there is comes at once, and says what one for the same
/// time of the cycle says.
#[test]
fn a_place_at_any_time_is_worked_out_from_the_time_alone() {
    let core = game(&line_text(PLANET, "test", &STOPS[..2], [5, 2, 30]));
    let line = format!("{PLANET}/test");
    let cycle = 10 * MINUTE;
    let same = u64::MAX % cycle;
    assert_eq!(
        vehicle(&core, &line, 1, u64::MAX),
        vehicle(&core, &line, 1, same)
    );
}

/// The longest legs there are, at the last time there is: no number on the way is too large.
#[test]
fn the_longest_legs_give_places_and_departures() {
    let core = game(&line_text(PLANET, "test", &STOPS, [u32::MAX, 1_000, 1]));
    let line = format!("{PLANET}/test");
    assert!(vehicle(&core, &line, 999, u64::MAX).position.is_some());
    assert_eq!(core.departures(&id(STOPS[1]), 3).len(), 3);
}

#[test]
fn between_two_bodies_a_vehicle_is_on_no_ground() {
    let lines = line_text(SYSTEM, "hop", &[HOME, PAD], [30, 1, 8]);
    let mut core = game(&lines);
    let line = format!("{SYSTEM}/hop");
    let found = vehicle(&core, &line, 0, 0);
    assert_eq!((found.from, found.to, found.part), (id(HOME), id(PAD), 0.0));
    assert_eq!(found.position, None);
    let half = vehicle(&core, &line, 0, 15 * MINUTE);
    assert_eq!((half.part, half.position), (0.5, None));
    // Nor on the way back, from the moon to the planet.
    let back = vehicle(&core, &line, 0, 45 * MINUTE);
    assert_eq!(
        (back.from, back.to, back.position),
        (id(PAD), id(HOME), None)
    );
    // The player is at Gantry Nine, which the vehicle has just left.
    let the_vehicle = id(&format!("gen:/{}/vehicle-0", &line["auth:/".len()..]));
    assert_eq!(entity(&core, &the_vehicle), None);
    assert_eq!(core.contents(&id(&line)).unwrap(), []);
    let near = core.nearby(100.0).unwrap();
    assert!(
        near.iter()
            .all(|it| !matches!(it.kind, EntityKind::Vehicle(_)))
    );
    wait(&mut core, 1);
    assert_eq!(core.departures(&id(HOME), 1)[0].to, id(PAD));
    // A time unit before it arrives, it is still not on the planet.
    wait(&mut core, 60 * MINUTE - 2);
    let near = core.nearby(1_000.0).unwrap();
    assert!(
        near.iter()
            .all(|it| !matches!(it.kind, EntityKind::Vehicle(_)))
    );
}

/// Lines that go round a stop give one list, in the order of the times and then of the lines.
#[test]
fn the_departures_of_all_lines_at_a_stop_are_one_list() {
    let first = line_text(PLANET, "first", &STOPS[..2], [6, 1, 30]);
    let second = line_text(SYSTEM, "second", &[STOPS[0], PAD], [4, 1, 30]);
    let mut core = game(&format!("{second}{first}"));
    wait(&mut core, 1);
    let found = core.departures(&id(STOPS[0]), 4);
    let found: Vec<_> = found
        .iter()
        .map(|d| (d.time.0 / MINUTE, d.line.clone()))
        .collect();
    let (first, second) = (
        id(&format!("{PLANET}/first")),
        id(&format!("{SYSTEM}/second")),
    );
    // The line under the system is first of the two by ID.
    let expected = [
        (8, second.clone()),
        (12, first.clone()),
        (16, second.clone()),
        (24, second),
    ];
    assert_eq!(found, expected);
    assert_eq!(core.departures(&id(STOPS[3]), 4), []);
    let both: BTreeSet<_> = core
        .departures(&id(STOPS[0]), 7)
        .into_iter()
        .map(|d| d.line)
        .collect();
    assert_eq!(both.len(), 2);
}

/// The seats of 200 departures at the first stop of a line of this ID.
fn seats(core: &Core) -> Vec<u32> {
    let found = core.departures(&id(STOPS[0]), 200);
    found.into_iter().map(|d| d.seats_taken).collect()
}

#[test]
fn the_seats_taken_are_a_draw_for_the_line_and_the_departure() {
    let lines = |slot, capacity| line_text(PLANET, slot, &STOPS[..2], [1, 1, capacity]);
    let core = game(&lines("test", 3));
    let drawn = seats(&core);
    // Each number from none to all seats, and the same when asked again.
    assert_eq!(
        BTreeSet::from_iter(drawn.clone()),
        BTreeSet::from([0, 1, 2, 3])
    );
    assert_eq!(seats(&core), drawn);
    assert_ne!(seats(&game(&lines("other", 3))), drawn);
    let another_world = Core::new_game(demo_with(&lines("test", 3)), SEED + 1).unwrap();
    assert_ne!(seats(&another_world), drawn);
    assert_eq!(seats(&game(&lines("test", 0))), vec![0; 200]);
    let full = seats(&game(&lines("test", u32::MAX)));
    assert!(full.iter().any(|&taken| taken > u32::MAX / 2), "{full:?}");
}

/// A departure that is still to come keeps its seats when time passes.
#[test]
fn a_departure_stays_the_same_until_it_is_gone() {
    let mut core = game(&line_text(PLANET, "test", &STOPS[..2], [1, 1, 40]));
    let ahead = core.departures(&id(STOPS[0]), 5);
    // What leaves now is among what leaves from now on.
    assert_eq!(ahead[0].time, GameTime(0));
    wait(&mut core, ahead[0].time.0 + 1);
    let later: Vec<Departure> = core.departures(&id(STOPS[0]), 4);
    assert_eq!(later, ahead[1..]);
}

#[test]
fn one_query_gives_at_most_1000_departures() {
    let core = game(&line_text(PLANET, "test", &STOPS[..2], [1, 1, 40]));
    assert_eq!(core.departures(&id(STOPS[0]), usize::MAX).len(), 1_000);
}

/// A body with one region on each face, two sites on it and a line between them, of one vehicle
/// that takes 8 minutes for the way.
fn ball(body: &str, sites: [&str; 2]) -> String {
    ball_with(body, sites.map(|site| (site, [0.5, 0.5])))
}

/// The same with each site at its own place in its region, which is a whole face.
fn ball_with(body: &str, sites: [(&str, [f64; 2]); 2]) -> String {
    let site = |(id, [u, v]): (&str, [f64; 2])| {
        format!("[[site]]\nid = '{id}'\nname = 'Stop'\nkind = 'wild'\nposition = [{u}, {v}]\n")
    };
    format!(
        "[[body]]\nid = '{body}'\nname = 'Ball'\nkind = 'moon'\nradius = 1_000_000.0\n\
         region_grid = 1\n{}{}{}",
        site(sites[0]),
        site(sites[1]),
        line_text(body, "over", &sites.map(|(id, _)| id), [8, 1, 4])
    )
}

/// Sites on opposite sides of a body: every great circle between them is as short, and the
/// vehicle takes one.
#[test]
fn between_two_opposite_stops_a_vehicle_stays_on_the_ground() {
    let body = "auth:/corrowan/dassery/ball";
    let [near, far] = ["r0-0-0/a", "r1-0-0/b"].map(|slot| format!("{body}/{slot}"));
    let core = game(&ball(body, [&near, &far]));
    let line = format!("{body}/over");
    let [start, quarter] = [0, 2 * MINUTE].map(|time| {
        let place = vehicle(&core, &line, 0, time).position.unwrap();
        unit(place.coordinates)
    });
    // A quarter of a half turn.
    let angle = (0..3).map(|k| start[k] * quarter[k]).sum::<f64>().acos();
    assert!(
        (angle - std::f64::consts::FRAC_PI_4).abs() < 1e-6,
        "{angle}"
    );
}

/// A face and a place on it.
type Place = (u8, [f64; 2]);

/// Two places anywhere on the ball: any two, two on opposite sides, two that are nearly so, and
/// two that are nearly one. Faces 0 and 1 are opposite, as are 2 and 3, and 4 and 5.
fn any_two_places() -> impl Strategy<Value = [Place; 2]> {
    let place = || (0..6_u8, [0.01..0.99, 0.01..0.99_f64]);
    // From far above to below what rounding leaves.
    let near = (prop::bool::ANY, 4..=17_i32);
    (place(), place(), 0..4_u8, near).prop_map(|(a, other, how, (less, digits))| {
        let (face, [u, v]) = a;
        let off = if less { -1.0 } else { 1.0 } * 10_f64.powi(-digits);
        let b = match how {
            0 => other,
            1 => (face ^ 1, [1.0 - u, 1.0 - v]),
            2 => (face ^ 1, [1.0 - u + off, 1.0 - v]),
            _ => (face, [u + off, v]),
        };
        [a, b]
    })
}

/// On every leg a vehicle is on the ground, on a shortest way from stop to stop, and as far along
/// it as the leg is old.
fn goes_a_shortest_way_on_the_ground(places: [Place; 2]) -> Result<(), TestCaseError> {
    let body = "auth:/corrowan/dassery/ball";
    let [(a, at_a), (b, at_b)] = places;
    let ids = [format!("{body}/r{a}-0-0/a"), format!("{body}/r{b}-0-0/b")];
    let core = game(&ball_with(body, [(&ids[0], at_a), (&ids[1], at_b)]));
    let line = format!("{body}/over");
    let leg = 8 * MINUTE;
    // Eighths of the way out and back, and the last time unit of each leg.
    for time in (0..16).map(|k| k * leg / 8).chain([leg - 1, 2 * leg - 1]) {
        let place = vehicle(&core, &line, 0, time);
        let [from, to] = [&place.from, &place.to].map(|stop| direction(&core, stop.as_str()));
        let found = place.position.unwrap().coordinates;
        let ground = on_ground(&core, body, unit(found));
        // A micrometre is 1e-12 of the radius, thousands of times what rounding leaves in an f64.
        let up = distance(found, ground);
        prop_assert!(up < 1e-6, "{up} m off the ground at {time}");
        // 1e-11 radians is 10 micrometres here, and five times what `great_circle` may miss a stop
        // by under its bound, which is twice the bound.
        let whole = angle(from, to);
        let [behind, ahead] = [angle(from, unit(found)), angle(unit(found), to)];
        let off = (behind - place.part * whole).abs();
        let off = off.max((ahead - (1.0 - place.part) * whole).abs());
        prop_assert!(
            off < 1e-11,
            "{off} rad off at {time}, {whole} rad between the stops"
        );
    }
    Ok(())
}

proptest! {
    #[test]
    fn between_any_two_stops_a_vehicle_goes_a_shortest_way_on_the_ground(places in any_two_places()) {
        goes_a_shortest_way_on_the_ground(places)?;
    }
}

/// Opposite stops from a search for those that need the bound of `great_circle`: a few in a
/// million, too few for the property to meet.
#[test]
fn opposite_stops_that_rounding_sets_apart_are_opposite_too() {
    for (face, u, v) in [
        (1, 0.49909931322259526, 0.5002676158537428),
        (2, 0.49002018504155154, 0.5018277596095235),
        (3, 0.5199397952874617, 0.46032033895669877),
        (1, 0.6558992592606653, 0.579148921965508),
        (3, 0.49828228796783747, 0.5791862216912976),
        (3, 0.5098920104825349, 0.5003110371533791),
    ] {
        let places = [(face, [u, v]), (face ^ 1, [1.0 - u, 1.0 - v])];
        goes_a_shortest_way_on_the_ground(places).unwrap();
    }
}

/// Stops a quarter turn apart, on two faces of a body with one region on each. A quarter of the
/// way along the great circle is a quarter of that turn, and not where the straight line is.
#[test]
fn a_vehicle_goes_along_the_great_circle() {
    let body = "auth:/corrowan/dassery/ball";
    let [near, far] = ["r0-0-0/a", "r2-0-0/b"].map(|slot| format!("{body}/{slot}"));
    let core = game(&ball(body, [&near, &far]));
    let place = vehicle(&core, &format!("{body}/over"), 0, 2 * MINUTE);
    let found = unit(place.position.unwrap().coordinates);
    let angle = std::f64::consts::FRAC_PI_8;
    // The stops are along the first and the second axis.
    let off = distance(found, [angle.cos(), angle.sin(), 0.0]);
    assert!(off < 1e-9, "{found:?}");
}

/// A line under a system with both stops on the planet has its vehicles there too, and they are
/// among the entities in the order of the IDs.
#[test]
fn the_vehicles_of_a_line_under_a_system_are_near_and_in_the_order_of_their_ids() {
    let core = game(&line_text(SYSTEM, "low", &[HOME, STOPS[3]], [5, 11, 30]));
    let near = core.nearby(20_000.0).unwrap().into_iter();
    let near: Vec<_> = near
        .filter(|it| matches!(it.kind, EntityKind::Vehicle(_)))
        .map(|it| it.id.slot().to_owned())
        .collect();
    let mut expected: Vec<_> = (0..11).map(|n| format!("vehicle-{n}")).collect();
    expected.sort();
    assert_eq!(near, expected);
}

// -- near the player ------------------------------------------------------------

#[test]
fn a_vehicle_near_the_player_is_an_entity_under_its_line() {
    // Two vehicles, half a round apart: one at each end at the start.
    let mut core = game(&line_text(PLANET, "test", &[HOME, STOPS[3]], [5, 2, 30]));
    let line = id(&format!("{PLANET}/test"));
    let slot = |n: u32| id(&format!("gen:/corrowan/dassery/tannerow/test/vehicle-{n}"));
    let vehicles = |core: &Core, radius| {
        let near = core.nearby(radius).unwrap();
        let sorted = near.windows(2).all(|pair| pair[0].id < pair[1].id);
        assert!(sorted, "{near:?}");
        let near = near.into_iter();
        near.filter(|it| matches!(it.kind, EntityKind::Vehicle(_)))
            .collect::<Vec<_>>()
    };
    let near = vehicles(&core, 100.0);
    assert_eq!(near.len(), 1, "{near:?}");
    let found = &near[0];
    assert_eq!(found.id, slot(0));
    assert_eq!(found.kind, EntityKind::Vehicle(LineKind::Bus));
    assert_eq!(found.parent, line);
    let place = vehicle(&core, line.as_str(), 0, 0).position.unwrap();
    assert_eq!(found.position, place);
    assert_eq!(entity(&core, &slot(0)).as_ref(), Some(found));
    // It is in its line, and so is the one at the other end.
    let in_line = core.contents(&line).unwrap();
    let ids: Vec<_> = in_line.iter().map(|it| it.id.clone()).collect();
    assert_eq!(ids, [slot(0), slot(1)]);
    assert_eq!(in_line[0], *found);
    assert_eq!(entity(&core, &slot(1)).as_ref(), Some(&in_line[1]));

    // What is no vehicle of the line.
    for other in [
        "gen:/corrowan/dassery/tannerow/test/vehicle-2",
        "gen:/corrowan/dassery/tannerow/test/vehicle-00",
        "gen:/corrowan/dassery/tannerow/test/seat-0",
        "gen:/corrowan/dassery/tannerow/other/vehicle-0",
        "auth:/corrowan/dassery/tannerow/test/vehicle-0",
    ] {
        assert_eq!(entity(&core, &id(other)), None, "{other}");
    }

    // A quarter of the way it is far from the player, and near again when it is back.
    wait(&mut core, 5 * MINUTE / 2);
    let at = |core: &Core, n| {
        vehicle(core, line.as_str(), n, core.time().0)
            .position
            .unwrap()
    };
    let here = core.player().position.coordinates;
    let off = distance(at(&core, 0).coordinates, here);
    assert!(off > 100.0, "{off}");
    assert_eq!(vehicles(&core, off - 1.0), []);
    let ids: Vec<_> = vehicles(&core, off + 1.0)
        .into_iter()
        .map(|it| it.id)
        .collect();
    assert!(ids.contains(&slot(0)), "{ids:?}");
    // It moved, and the entity with it.
    assert_eq!(entity(&core, &slot(0)).unwrap().position, at(&core, 0));
}

/// A line of another body has no vehicle here, also not where the same coordinates are.
#[test]
fn a_vehicle_of_another_body_is_not_near() {
    let pads = format!(
        "{}[[site]]\nid = '{PAD}-2'\nname = 'Pad'\nkind = 'wild'\nposition = [0.6, 0.5]\n",
        ""
    );
    let line = line_text(
        "auth:/corrowan/dassery/pellerby",
        "crawler",
        &[PAD, &format!("{PAD}-2")],
        [5, 1, 4],
    );
    let mut core = game(&format!("{pads}{line}"));
    let moon = id("auth:/corrowan/dassery/pellerby");
    let near = |core: &Core| {
        let near = core.nearby(100.0).unwrap().into_iter();
        near.filter(|it| matches!(it.kind, EntityKind::Vehicle(_)))
            .count()
    };
    assert_eq!(near(&core), 0);
    let to = entity(&core, &id(PAD)).unwrap().position;
    assert_eq!(to.body, moon);
    core.command(Command::Teleport { to }).unwrap();
    assert_eq!(near(&core), 1);
    let up = Position {
        body: moon,
        coordinates: core.player().position.coordinates.map(|x| x * 2.0),
    };
    core.command(Command::Teleport { to: up }).unwrap();
    assert_eq!(near(&core), 0);
}

// -- ports ---------------------------------------------------------------------

/// What the generator `port` makes of a body with these regions.
fn port_slots(seed: u64, body: &str, shape: Body, ports: u32) -> Vec<PortSlot> {
    let params = Params::Port {
        body: shape,
        params: PortParams { ports },
    };
    let made = GeneratorSet::standard().generate(seed, &id(body), &params);
    let Content::Port(slots) = made.unwrap() else {
        panic!("not port slots");
    };
    slots
}

proptest! {
    /// A2 of #289. The reference knows the seed, the body, the grid and the one slot, and nothing
    /// of any other slot.
    #[test]
    fn the_candidates_of_a_port_slot_come_from_its_own_child_seed(
        seed: u64,
        body in "(auth|gen):/[a-z]{1,8}/[a-z]{1,8}/[a-z]{1,8}",
        radius in 1.0..1e9_f64,
        grid in 1..=u32::MAX,
        ports in 0..=MOST_PORTS,
    ) {
        let shape = Body {
            radius,
            region_grid: grid.try_into().unwrap(),
        };
        let made = port_slots(seed, &body, shape, ports);
        prop_assert_eq!(made.len(), ports as usize);
        for (k, slot) in (1..).zip(&made) {
            let name = format!("port-{k}");
            prop_assert_eq!(&slot.id, &id(&body).child(&name).unwrap());
            let mut rng = Rng::from_seed(child_seed(seed, &body, "port", &name));
            let own: Vec<_> = (0..32)
                .map(|_| Region {
                    face: rng.below(6) as u8,
                    i: rng.below(grid.into()) as u32,
                    j: rng.below(grid.into()) as u32,
                })
                .collect();
            prop_assert_eq!(&slot.regions, &own);
        }
    }
}

const MOON: &str = "auth:/corrowan/dassery/pellerby";
/// A body that the tests give few regions.
const KNOT: &str = "auth:/corrowan/dassery/knot";

/// A game of the demo with a body of `grid` regions along each side of a face, this chance of a
/// generated settlement in a site slot, these authored settlements, each as `<region>/<slot>` of
/// that body, and this many port slots. The other three kinds of site are never generated.
fn knot(grid: u32, chance: f64, settlements: &[&str], ports: u32) -> Core {
    let mut text = format!(
        "[[body]]\nid = '{KNOT}'\nname = 'Knot'\nkind = 'moon'\nradius = 500_000.0\n\
         region_grid = {grid}\n\
         [[generator_params]]\nid = 'region'\nparams.settlement = {chance:?}\n\
         params.ruin = 0.0\nparams.cave = 0.0\nparams.wild = 0.0\n\
         [[generator_params]]\nid = 'port'\nparams.ports = {ports}\n"
    );
    for site in settlements {
        text += &format!(
            "[[site]]\nid = '{KNOT}/{site}'\nname = 'Camp'\nkind = 'settlement'\n\
             position = [0.5, 0.5]\n"
        );
    }
    // The demo sets the chances of `region` in this file, so these records take its place. The
    // demo's other parameters are then the defaults.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("settings/demo/setting.toml");
    let setting = Setting::load_with_text(&path, "demo", "records/generators.toml", &text);
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    Core::new_game(setting, SEED).unwrap_or_else(|e| panic!("{e}"))
}

/// The ports of [`KNOT`], as the slot of each and its site below the body.
fn knot_ports(core: &Core) -> Vec<(String, String)> {
    let below = |id: &PathId| {
        let below = id.path().strip_prefix("corrowan/dassery/knot/");
        below.unwrap_or_else(|| panic!("{id}")).to_owned()
    };
    let ports = core.ports(&id(KNOT)).unwrap();
    ports
        .iter()
        .map(|p| (below(&p.id), below(&p.site)))
        .collect()
}

/// The radius and grid that the core gives for a body with regions.
fn shape_of(core: &Core, body: &str) -> Body {
    let found = core.body(&id(body)).unwrap();
    Body {
        radius: found.radius.unwrap(),
        region_grid: found.region_grid.unwrap(),
    }
}

/// The ID and the site of each port of a body, worked out through the public API: for each slot
/// the first settlement of the first candidate region that has one, and no site twice.
fn expected_ports(core: &Core, seed: u64, body: &str) -> Vec<(PathId, PathId)> {
    let setting = core.setting();
    let shape = shape_of(core, body);
    let set = GeneratorSet::standard();
    let mut ports: Vec<(PathId, PathId)> = Vec::new();
    for slot in port_slots(seed, body, shape, setting.generator_params().port.ports) {
        let settlement = slot.regions.iter().find_map(|&region| {
            let sites = setting.sites(&set, seed, &id(body), region).unwrap();
            // `None` for a generated body, on which no pack of these tests has a site: the sites
            // are those of the generator `region`.
            let sites = sites.unwrap_or_else(|| {
                let params = Params::Region {
                    body: shape,
                    params: setting.generator_params().region.clone(),
                };
                let parent = id(body).child(&region.slot()).unwrap();
                let made = set.generate(seed, &parent, &params).unwrap();
                let Content::Region(sites) = made else {
                    panic!("not sites");
                };
                sites
            });
            let mut sites = sites.into_iter();
            sites.find(|site| site.kind == SiteKind::Settlement)
        });
        if let Some(site) = settlement
            && ports.iter().all(|(_, taken)| *taken != site.id)
        {
            ports.push((slot.id, site.id));
        }
    }
    ports
}

fn pairs(ports: Vec<Port>) -> Vec<(PathId, PathId)> {
    ports.into_iter().map(|p| (p.id, p.site)).collect()
}

/// A3 of #289.
#[test]
fn every_port_of_the_demo_planet_is_a_settlement_that_entity_gives() {
    let core = game("");
    let ports = core.ports(&id(PLANET)).unwrap();
    let slots: Vec<_> = ports.iter().map(|port| port.id.slot()).collect();
    assert_eq!(slots, ["port-1", "port-2", "port-3", "port-4"]);
    for port in &ports {
        assert_eq!(port.id, id(PLANET).child(port.id.slot()).unwrap());
        let site = entity(&core, &port.site).unwrap_or_else(|| panic!("no {}", port.site));
        assert_eq!(site.kind, EntityKind::Site(SiteKind::Settlement));
        assert_eq!(site.position.body, id(PLANET));
    }
}

#[test]
fn a_port_is_in_the_first_candidate_region_of_its_slot_that_has_a_settlement() {
    let setting = demo_with("");
    for seed in 0..8 {
        let core = Core::new_game(setting.clone(), seed).unwrap();
        for body in [PLANET, MOON] {
            let ports = pairs(core.ports(&id(body)).unwrap());
            assert_eq!(ports, expected_ports(&core, seed, body), "{seed} {body}");
            assert!(!ports.is_empty(), "{seed} {body}");
        }
    }
}

#[test]
fn of_two_slots_with_one_settlement_the_lower_keeps_it_and_the_higher_has_no_port() {
    // Six regions and two settlements, for 31 slots.
    let core = knot(1, 0.0, &["r0-0-0/camp", "r1-0-0/yard"], 31);
    let ports = knot_ports(&core);
    let mut sites: Vec<_> = ports.iter().map(|(_, site)| site.as_str()).collect();
    sites.sort_unstable();
    assert_eq!(sites, ["r0-0-0/camp", "r1-0-0/yard"]);
    // Slot 1 takes what it comes to first, and the other goes to the first slot that comes to it.
    let shape = core.setting().body(KNOT).unwrap();
    let first: Vec<_> = port_slots(SEED, KNOT, shape, 31)
        .iter()
        .map(|slot| {
            slot.regions
                .iter()
                .find(|r| r.i == 0 && r.j == 0 && r.face < 2)
        })
        .map(|region| region.map(|region| region.face))
        .collect();
    let other = first.iter().position(|face| *face != first[0]).unwrap();
    let slots: Vec<_> = ports.iter().map(|(slot, _)| slot.as_str()).collect();
    assert_eq!(slots, ["port-1", &format!("port-{}", other + 1)]);
}

/// And a later slot keeps its number.
#[test]
fn a_slot_whose_candidates_have_no_settlement_has_no_port() {
    // 54 regions and one settlement, which some slots draw and some do not.
    let core = knot(3, 0.0, &["r0-1-1/camp"], 4);
    let shape = core.setting().body(KNOT).unwrap();
    let there = Region {
        face: 0,
        i: 1,
        j: 1,
    };
    let drawn: Vec<_> = port_slots(SEED, KNOT, shape, 4)
        .iter()
        .map(|slot| slot.regions.contains(&there))
        .collect();
    // With this seed the first slot misses it.
    assert!(!drawn[0] && drawn.contains(&true), "{drawn:?}");
    let first = drawn.iter().position(|&drawn| drawn).unwrap();
    let expected = (format!("port-{}", first + 1), "r0-1-1/camp".to_owned());
    assert_eq!(knot_ports(&core), [expected]);

    // With no settlement on the body there is no port.
    assert_eq!(knot_ports(&knot(3, 0.0, &[], 4)), []);
}

#[test]
fn of_several_settlements_in_a_region_a_port_takes_the_first_by_slot() {
    // Every generated site is a settlement, and two regions have an authored one too: the slot of
    // one comes before `site-0`, that of the other after it.
    let core = knot(1, 1.0, &["r0-0-0/harbor", "r1-0-0/yard"], 31);
    let mut sites: Vec<_> = knot_ports(&core).into_iter().map(|(_, s)| s).collect();
    sites.sort();
    let expected = [
        "r0-0-0/harbor",
        "r1-0-0/site-0",
        "r2-0-0/site-0",
        "r3-0-0/site-0",
        "r4-0-0/site-0",
        "r5-0-0/site-0",
    ];
    assert_eq!(sites, expected);
}

#[test]
fn a_body_has_no_more_ports_than_the_slots_that_the_packs_set() {
    assert_eq!(knot_ports(&knot(1, 1.0, &[], 0)), []);
    let one = knot_ports(&knot(1, 1.0, &[], 1));
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].0, "port-1");
}

#[test]
fn a_generated_body_has_ports() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = root.join("tests/fixtures/saves/v1-generated/setting.toml");
    let setting = Setting::load(&path).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new_game(setting, SEED).unwrap();
    let count = core.setting().generator_params().port.ports;
    // One port has to be past the first candidate region of its slot, or a pick that looks at the
    // first candidate alone would pass.
    let mut later = false;
    let system = core.system(&id("gen:/rim/s0-1"));
    for body in system.iter().filter(|body| body.region_grid.is_some()) {
        let body = &body.id;
        let ports = core.ports(body).unwrap();
        assert!(!ports.is_empty(), "{body}");
        for port in &ports {
            let site = entity(&core, &port.site).unwrap_or_else(|| panic!("no {}", port.site));
            assert_eq!(site.kind, EntityKind::Site(SiteKind::Settlement));
            assert_eq!(site.position.body, *body);
        }
        let expected = expected_ports(&core, SEED, body.as_str());
        let slots = port_slots(SEED, body.as_str(), shape_of(&core, body.as_str()), count);
        later |= expected.iter().any(|(port, site)| {
            let slot = slots.iter().find(|slot| slot.id == *port).unwrap();
            let first = format!("/{}/", slot.regions[0].slot());
            !site.as_str().contains(&first)
        });
        assert_eq!(pairs(ports), expected, "{body}");
    }
    assert!(later, "each port is in its first candidate region");
}

#[test]
fn what_is_no_body_with_regions_has_no_ports() {
    let core = game("");
    for none in [
        SYSTEM,
        HOME,
        "auth:/corrowan",
        // The planet's ID is in the layer auth.
        "gen:/corrowan/dassery/tannerow",
        "auth:/corrowan/dassery/outer-planet",
        "auth:/corrowan/dassery/gone",
    ] {
        assert_eq!(core.ports(&id(none)).unwrap(), [], "{none}");
    }
}

/// A4 of #289.
#[test]
fn asking_for_the_ports_of_a_body_writes_no_fact_and_does_not_grow_the_save() {
    let core = game("");
    let save = core.save().unwrap();
    let facts = core.facts().len();
    for body in [PLANET, MOON] {
        assert!(!core.ports(&id(body)).unwrap().is_empty(), "{body}");
    }
    assert_eq!(core.facts().len(), facts);
    assert_eq!(core.save().unwrap(), save);
}
