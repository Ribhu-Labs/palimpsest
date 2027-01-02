//! The lines of the transport network through the public API: the timetable, where the vehicles
//! are, what leaves a stop, and the vehicles near the player. And the ports of a body and the
//! generated lines between them (`docs/adr/0021-transport-network-and-fast-travel.md`).

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event, ReplayError},
    determinism::{Rng, child_seed},
    fact::{Cause, Fact, FactKind, MacroFact, PlayerFact, Position},
    generators::{
        Body, Content, GenerateError, Generator, GeneratorSet, LineParams, LinePort, MOST_PORTS,
        Params, PortParams, PortSlot, RegionParams, SiteKind,
    },
    life::LEAST_SLEEP,
    lookup::{Entity, EntityKind},
    narrator::FakeProvider,
    narrator::{Answer, Provider, Request},
    path_id::PathId,
    region::Region,
    save::LoadError,
    setting::Setting,
    transport::{Departure, Line, LineKind, Port, STOP_REACH, VehiclePlace},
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

// -- the way that a vehicle faces ------------------------------------------------

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}

/// Where a turn puts one of the axes of the thing that it turns.
fn turned([x, y, z, w]: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let cross =
        |a: [f64; 3], b: [f64; 3]| [1, 2, 0].map(|k| a[k] * b[(k + 1) % 3] - a[(k + 1) % 3] * b[k]);
    let t = cross([x, y, z], v).map(|c| 2.0 * c);
    let u = cross([x, y, z], t);
    [0, 1, 2].map(|k| v[k] + w * t[k] + u[k])
}

/// The way along the ground from one place towards another, as a unit vector at a right angle to
/// the up of the first. From a place of a great circle to a later one of it, which is less than
/// half a turn on, this is where the circle goes.
fn heading(from: [f64; 3], to: [f64; 3]) -> [f64; 3] {
    let up = unit(from);
    let off = [0, 1, 2].map(|k| to[k] - from[k]);
    let along = dot(off, up);
    unit([0, 1, 2].map(|k| off[k] - up[k] * along))
}

/// Waits until the time, and gives the forward of vehicle 0 of a line there, which is level.
fn faces(core: &mut Core, line: &str, time: u64) -> [f64; 3] {
    wait(core, time - core.time().0);
    let found = entity(core, &id(&format!("gen:/{}/vehicle-0", id(line).path())));
    let found = found.unwrap_or_else(|| panic!("no vehicle of {line} at {time}"));
    let turn = found.direction.expect("a vehicle has a direction");
    let length: f64 = turn.iter().map(|x| x * x).sum();
    assert!((length - 1.0).abs() < 1e-9, "{turn:?}");
    let off = angle(
        turned(turn, [0.0, 0.0, 1.0]),
        unit(found.position.coordinates),
    );
    assert!(off < 1e-9, "{off} rad from level at {time}");
    turned(turn, [0.0, 1.0, 0.0])
}

/// A1 of Issue 318. A line of three stops, whose two legs go different ways, with a vehicle that
/// waits at the first stop between two rounds.
#[test]
fn a_vehicle_faces_the_way_that_it_goes_and_turns_round_at_the_end_of_its_line() {
    let line = format!("{PLANET}/test");
    // A round is 4 legs of 3,600 units, and 7 headways of 2,058 are 6 units more.
    let mut core = game(&line_text(PLANET, "test", &STOPS[..3], [1, 7, 30]));
    let (leg, cycle) = (MINUTE, 4 * MINUTE + 6);
    let at = |core: &Core, time| {
        let place = vehicle(core, &line, 0, time).position.unwrap();
        place.coordinates
    };
    // Towards where it is a little later on the same leg.
    for time in (0..4 * leg).step_by(450) {
        let forward = faces(&mut core, &line, time);
        let later = (time + 400).min((time / leg + 1) * leg);
        let off = angle(forward, heading(at(&core, time), at(&core, later)));
        assert!(off < 1e-6, "{off} rad off at {time}");
    }
    // While it waits it is turned as it will leave.
    let leaves = heading(at(&core, cycle), at(&core, cycle + 400));
    for time in [4 * leg, cycle - 1] {
        let off = angle(faces(&mut core, &line, time), leaves);
        assert!(off < 1e-6, "{off} rad off while it waits at {time}");
    }
    // At the end of the line it turns round, on the same spot.
    let there = faces(&mut core, &line, cycle + 2 * leg - 1);
    let back = faces(&mut core, &line, cycle + 2 * leg);
    let turn = angle(there, back);
    assert!(
        std::f64::consts::PI - turn < 1e-3,
        "{turn} rad at the end of the line"
    );
}

/// A line can have one site twice (the loader asks for two entries): a leg of no length.
#[test]
fn a_vehicle_on_a_leg_of_no_length_is_level() {
    let mut core = game(&line_text(PLANET, "test", &[HOME, HOME], [1, 1, 30]));
    let line = format!("{PLANET}/test");
    for time in [0, MINUTE / 2, MINUTE] {
        faces(&mut core, &line, time);
    }
}

/// On every leg a vehicle faces along the great circle that it goes, also where its stops are
/// opposite, and where they are one place it is level all the same.
fn faces_where_it_goes(places: [Place; 2]) -> Result<(), TestCaseError> {
    let body = "auth:/corrowan/dassery/ball";
    let [(a, at_a), (b, at_b)] = places;
    let ids = [format!("{body}/r{a}-0-0/a"), format!("{body}/r{b}-0-0/b")];
    let mut core = game(&ball_with(body, [(&ids[0], at_a), (&ids[1], at_b)]));
    let line = format!("{body}/over");
    let leg = 8 * MINUTE;
    let whole = angle(direction(&core, &ids[0]), direction(&core, &ids[1]));
    // Eighths of the way out and back, and the last time unit of each leg.
    let mut times: Vec<u64> = (0..16).map(|k| k * leg / 8).collect();
    times.extend([leg - 1, 2 * leg - 1]);
    times.sort_unstable();
    for time in times {
        let forward = faces(&mut core, &line, time);
        // On a leg that is shorter than 10 cm here, rounding is a part of the chord.
        if whole > 1e-7 {
            let at = |time| vehicle(&core, &line, 0, time).position.unwrap().coordinates;
            // Along the chord to a later place of the leg, or from an earlier one at its end.
            let (here, step) = (at(time), leg / 8);
            let expected = if time % leg <= leg - step {
                heading(here, at(time + step))
            } else {
                heading(here, at(time - step)).map(|x| -x)
            };
            let off = angle(forward, expected);
            prop_assert!(
                off < 1e-5,
                "{off} rad off at {time}, {whole} rad between the stops"
            );
        }
    }
    Ok(())
}

proptest! {
    #[test]
    fn between_any_two_stops_a_vehicle_faces_the_way_that_it_goes(places in any_two_places()) {
        faces_where_it_goes(places)?;
    }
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
    let setting = knot_setting(grid, chance, settlements, ports, "");
    Core::new_game(setting, SEED).unwrap_or_else(|e| panic!("{e}"))
}

/// The setting of [`knot`], with these records too.
fn knot_setting(
    grid: u32,
    chance: f64,
    settlements: &[&str],
    ports: u32,
    records: &str,
) -> Setting {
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
    text += records;
    let setting = Setting::load_with_text(&path, "demo", "records/generators.toml", &text);
    setting.unwrap_or_else(|e| panic!("{e}"))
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

/// The chances of `region` on a generated body: ADR 0019, D21, and the harm of ADR 0022, E1,
/// written out again.
fn chances_of(core: &Core, body: &str) -> RegionParams {
    let e = core.environment(&id(body)).unwrap();
    let past = |x: f64| x.max(0.0).ceil();
    let harm = past((10_000.0 - e.pressure * e.oxygen) * 120.0 / 10_000.0)
        + past(230.0 - e.temperature)
        + past(e.temperature - 320.0)
        + past(e.radiation * 1.0e5 - 1.0)
        + past((e.toxicity - 0.5) * 200.0);
    let mut chances = core.setting().generator_params().region.clone();
    let settlement = chances.settlement * ((500.0 - harm).max(0.0) / 500.0);
    chances.ruin += chances.settlement - settlement;
    chances.settlement = settlement;
    chances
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
            // are those of the generator `region`, with the chances of the body.
            let sites = sites.unwrap_or_else(|| {
                let params = Params::Region {
                    body: shape,
                    params: chances_of(core, body),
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

// -- generated lines -------------------------------------------------------------

const BODY_ID: &str = "gen:/a/b/c";

/// What the generator `line` makes of these ports.
fn made_lines(radius: f64, ports: &[LinePort], params: LineParams) -> Vec<Line> {
    let params = Params::Line {
        radius,
        ports: ports.to_vec(),
        params,
    };
    let made = GeneratorSet::standard().generate(SEED, &id(BODY_ID), &params);
    let Content::Line(lines) = made.unwrap() else {
        panic!("not lines");
    };
    lines
}

fn line_port(slot: u32, direction: [f64; 3], buildings: u32) -> LinePort {
    LinePort {
        slot,
        site: id(&format!("{BODY_ID}/r0-0-{slot}/site-0")),
        direction,
        buildings,
    }
}

fn any_direction() -> impl Strategy<Value = [f64; 3]> {
    let part = prop_oneof![Just(0.0), Just(1.0), Just(-1.0), -1.0..1.0_f64];
    [part.clone(), part.clone(), part]
        .prop_filter("no direction", |v| {
            v.iter().map(|x| x * x).sum::<f64>() > 1e-6
        })
        .prop_map(unit)
}

/// The place and size of the port of a slot.
type Slots = BTreeMap<u32, ([f64; 3], u32)>;

fn any_slots() -> impl Strategy<Value = Slots> {
    let buildings = prop_oneof![0..30_u32, any::<u32>()];
    proptest::collection::btree_map(1..=MOST_PORTS, (any_direction(), buildings), 0..6)
}

fn ports_of(slots: &Slots) -> Vec<LinePort> {
    let port = |(&slot, &(direction, buildings))| line_port(slot, direction, buildings);
    slots.iter().map(port).collect()
}

proptest! {
    /// Whatever the order of the ports, the slot numbers and the sizes. A line has a slot name of
    /// its own, which is that of no port, no species and no region.
    #[test]
    fn each_port_is_joined_to_the_lowest_port_that_the_body_has(
        slots in any_slots(),
        turn in 0..6_usize,
        radius in 1.0..1e8_f64,
        seats: u32,
        fare: u32,
    ) {
        let mut ports = ports_of(&slots);
        let turn = turn % ports.len().max(1);
        ports.rotate_left(turn);
        let lines = made_lines(radius, &ports, LineParams { seats, fare });
        let mut numbers = slots.keys();
        let hub = numbers.next();
        prop_assert_eq!(lines.len(), slots.len().saturating_sub(1));
        for (line, number) in lines.iter().zip(numbers) {
            let slot = format!("line-{number}");
            prop_assert_eq!(&line.id, &id(BODY_ID).child(&slot).unwrap());
            prop_assert!(Region::from_slot(line.id.slot(), u32::MAX.try_into().unwrap()).is_none());
            let site = |n: u32| id(&format!("{BODY_ID}/r0-0-{n}/site-0"));
            prop_assert_eq!(&line.stops, &[site(*hub.unwrap()), site(*number)]);
            prop_assert!((1..=100).contains(&line.vehicles));
            prop_assert!(line.minutes >= 1);
        }
    }

    /// A3 of #295: a line depends on its own two ports, one of them the lowest, and on no other.
    #[test]
    fn a_line_does_not_depend_on_any_other_port_than_its_own_and_the_lowest(
        mut slots in any_slots(),
        others in any_slots(),
        which in 0..6_usize,
        radius in 1.0..1e8_f64,
    ) {
        prop_assume!(slots.len() >= 2);
        let hub = *slots.keys().next().unwrap();
        let own = *slots.keys().nth(1 + which % (slots.len() - 1)).unwrap();
        let line = |slots: &Slots| {
            let lines = made_lines(radius, &ports_of(slots), LineParams::default());
            let slot = format!("line-{own}");
            lines.into_iter().find(|line| line.id.slot() == slot).unwrap()
        };
        let before = line(&slots);
        // Other ports come, go and change, none below the lowest.
        slots.retain(|&slot, _| slot == hub || slot == own);
        for (slot, port) in others {
            if slot > hub && slot != own {
                slots.insert(slot, port);
            }
        }
        prop_assert_eq!(line(&slots), before);
    }
}

/// The kind, the minutes, the vehicles, the seats and the fare of the line between two ports this
/// many metres apart along the ground of a body of this radius, with these buildings.
fn numbers(radius: f64, metres: f64, buildings: [u32; 2], params: LineParams) -> Line {
    let angle = metres / radius;
    let ports = [
        line_port(1, [1.0, 0.0, 0.0], buildings[0]),
        line_port(2, [angle.cos(), angle.sin(), 0.0], buildings[1]),
    ];
    let mut lines = made_lines(radius, &ports, params);
    assert_eq!(lines.len(), 1);
    lines.remove(0)
}

#[test]
fn the_kind_times_vehicles_seats_and_fare_of_a_line_follow_from_the_sizes_and_the_distance() {
    use LineKind::{Bus, Train, Tram};
    const R: f64 = 1_000_000.0;
    let half_way = std::f64::consts::PI * R;
    let usual = LineParams::default();
    assert_eq!((usual.seats, usual.fare), (4, 10));
    let most = LineParams {
        seats: u32::MAX,
        fare: u32::MAX,
    };
    let other = LineParams { seats: 3, fare: 7 };
    // Radius, metres, buildings, parameters, then kind, minutes, vehicles, seats and fare.
    let cases = [
        // Short and 16 buildings: a tram, at 15 m/s. One vehicle, so 34 minutes between departures.
        (R, 15_000.0, [8, 8], &usual, (Tram, 17, 1, 64, 10)),
        // One building fewer: a bus, at 25 m/s.
        (R, 15_000.0, [8, 7], &usual, (Bus, 10, 1, 60, 10)),
        (R, 49_999.0, [1, 1], &usual, (Bus, 34, 1, 8, 10)),
        // From 50 km on a train, at 100 m/s, whatever the sizes.
        (R, 50_001.0, [1, 1], &usual, (Train, 9, 1, 8, 10)),
        (R, 50_001.0, [30, 30], &usual, (Train, 9, 1, 240, 10)),
        // A round trip of 334 minutes and an aim of 120: three vehicles.
        (R, 999_000.0, [6, 6], &usual, (Train, 167, 3, 48, 100)),
        (R, 999_000.0, [6, 6], &other, (Train, 167, 3, 36, 70)),
        // A day has 1,440 minutes, so the aim is 120: a round trip just over twice that, and one of
        // exactly twice.
        (R, 725_000.0, [6, 6], &usual, (Train, 121, 3, 48, 80)),
        (R, 719_000.0, [6, 6], &usual, (Train, 120, 2, 48, 80)),
        // No way at all still takes a minute and a fare.
        (R, 0.0, [8, 8], &usual, (Tram, 1, 1, 64, 10)),
        // Half a turn, with no building at all: an aim of a day, and one vehicle is enough for it.
        (R, half_way, [0, 0], &usual, (Train, 524, 1, 0, 320)),
        // The aim is never under 30 minutes: 35 vehicles, with departures 29.9 minutes apart.
        (R, half_way, [50, 50], &usual, (Train, 524, 35, 400, 320)),
        // At most 100 vehicles, and the seats and the fare stop at the largest number.
        (
            8e6,
            8e6 * std::f64::consts::PI,
            [u32::MAX, 1],
            &most,
            (Train, 4_189, 100, u32::MAX, u32::MAX),
        ),
    ];
    for (radius, metres, buildings, params, expected) in cases {
        let line = numbers(radius, metres, buildings, params.clone());
        let found = (
            line.kind,
            line.minutes,
            line.vehicles,
            line.capacity,
            line.fare,
        );
        assert_eq!(found, expected, "{metres} m, {buildings:?}, {params:?}");
    }
}

/// So a pack can give the vehicle of a generated line a piece (ADR 0018, D7).
#[test]
fn every_kind_of_a_generated_line_is_a_kind_of_the_setting() {
    let listed = knot_setting(1, 0.0, &[], 4, "").entity_kinds();
    let usual = LineParams::default();
    for (metres, buildings) in [(1_000.0, 20), (1_000.0, 1), (100_000.0, 1)] {
        let line = numbers(1e6, metres, [buildings; 2], usual.clone());
        let vehicle = EntityKind::Vehicle(line.kind);
        assert!(
            listed.contains(&vehicle),
            "{vehicle:?} is not in {listed:?}"
        );
    }
}

/// The records of authored settlements of [`KNOT`], each with this many buildings.
fn camps(settlements: &[(&str, u32)]) -> String {
    let mut records = String::new();
    for (site, buildings) in settlements {
        for n in 0..*buildings {
            records += &format!(
                "[[building]]\nid = '{KNOT}/{site}/hut-{n}'\nkind = 'house'\n\
                 position = [{n}.0, 30.0]\nfootprint = [1.0, 1.0]\n"
            );
        }
    }
    records
}

/// A game on a knot with one region on each face, these settlements, and 31 port slots.
fn camp_game(settlements: &[(&str, u32)], seed: u64) -> Core {
    let sites: Vec<_> = settlements.iter().map(|(site, _)| *site).collect();
    let setting = knot_setting(1, 0.0, &sites, 31, &camps(settlements));
    Core::new_game(setting, seed).unwrap_or_else(|e| panic!("{e}"))
}

const CAMPS: [(&str, u32); 3] = [("r0-0-0/camp", 3), ("r1-0-0/yard", 20), ("r2-0-0/dock", 5)];

/// The lines of [`KNOT`] in the order of their port slots, by the public query of one line.
fn knot_lines(core: &Core) -> Vec<Line> {
    let slot = |k| id(KNOT).child(&format!("line-{k}")).unwrap();
    (1..=MOST_PORTS)
        .filter_map(|k| core.line(&slot(k)))
        .collect()
}

/// The place of the centre of a site.
fn centre_of(core: &Core, site: &PathId) -> Position {
    entity(core, site)
        .unwrap_or_else(|| panic!("no {site}"))
        .position
}

/// The lines join the ports that the core gives, with the buildings that each settlement has.
#[test]
fn the_lines_of_a_body_join_its_ports_with_the_sizes_of_their_settlements() {
    let core = camp_game(&CAMPS, SEED);
    let ports = core.ports(&id(KNOT)).unwrap();
    assert_eq!(ports.len(), 3);
    let lines = knot_lines(&core);
    assert_eq!(lines.len(), 2);
    let buildings = |site: &PathId| {
        let (_, count) = CAMPS
            .iter()
            .find(|(c, _)| site.as_str().ends_with(c))
            .unwrap();
        *count
    };
    for (line, port) in lines.iter().zip(&ports[1..]) {
        let number = port.id.slot().strip_prefix("port-").unwrap();
        assert_eq!(line.id.slot(), format!("line-{number}"));
        assert_eq!(line.stops, [ports[0].site.clone(), port.site.clone()]);
        // Four seats a building.
        let size = buildings(&ports[0].site) + buildings(&port.site);
        assert_eq!(line.capacity, 4 * size, "{}", line.id);
    }
}

/// R2 of #295: every query of a line gives a generated one.
#[test]
fn every_query_of_a_line_gives_a_generated_one() {
    let mut core = camp_game(&CAMPS, SEED);
    let lines = knot_lines(&core);
    let hub = lines[0].stops[0].clone();

    let departures = core.departures(&hub, 1_000);
    let seen: BTreeSet<_> = departures.iter().map(|d| (&d.line, &d.to)).collect();
    let expected: BTreeSet<_> = lines.iter().map(|l| (&l.id, &l.stops[1])).collect();
    assert_eq!(seen, expected);
    for line in &lines {
        let back = core.departures(&line.stops[1], 1);
        assert_eq!((&back[0].line, &back[0].to), (&line.id, &hub));
    }

    // Vehicle 0 is at the first stop at the epoch.
    let line = &lines[0];
    let place = core.vehicle(&line.id, 0, GameTime(0)).unwrap().unwrap();
    assert_eq!(
        (&place.from, &place.to, place.part),
        (&hub, &line.stops[1], 0.0)
    );
    let there = centre_of(&core, &hub);
    let at = place.position.unwrap();
    assert!(distance(at.coordinates, there.coordinates) < 0.01);
    assert_eq!(
        core.vehicle(&line.id, line.vehicles, GameTime(0)).unwrap(),
        None
    );

    core.command(Command::Teleport { to: there }).unwrap();
    let vehicle = line.id.child("vehicle-0").unwrap();
    let near = core.nearby(100.0).unwrap();
    let found = near.iter().find(|it| it.id == vehicle);
    let found = found.unwrap_or_else(|| panic!("no vehicle in {near:?}"));
    assert_eq!(found.kind, EntityKind::Vehicle(line.kind));
    assert_eq!(found.parent, line.id);
    // It faces the other stop of its line, which is ahead of it.
    let forward = turned(
        found.direction.expect("a vehicle has a direction"),
        [0.0, 1.0, 0.0],
    );
    let ahead = centre_of(&core, &line.stops[1]).coordinates;
    let off = angle(forward, heading(found.position.coordinates, ahead));
    assert!(off < 1e-6, "{off} rad off");
    assert_eq!(entity(&core, &vehicle), Some(found.clone()));
    let held = core.contents(&line.id).unwrap();
    assert_eq!(held.len(), line.vehicles as usize);
    assert!(held.contains(found));

    let trip = core.trip(&line.stops[1]).unwrap();
    assert_eq!(trip.legs.len(), 1);
    assert_eq!(trip.legs[0].line.as_ref(), Some(&line.id));
}

// -- the lines of a stop (issue 318) --------------------------------------------

#[test]
fn the_lines_of_a_stop_are_all_that_stop_there_in_the_order_of_their_ids() {
    // The records are in another order than the IDs. One line has a stop on the moon, and one has
    // its first stop twice.
    let up = line_text(SYSTEM, "up", &[STOPS[0], PAD], [5, 1, 4]);
    let far = line_text(PLANET, "far", &STOPS[1..3], [5, 1, 4]);
    let round = [STOPS[0], STOPS[1], STOPS[0]];
    let round = line_text(PLANET, "loop", &round, [5, 1, 4]);
    let core = game(&format!("{up}{far}{round}"));
    let at = |stop: &str| -> Vec<PathId> {
        let lines = core.lines_at(&id(stop)).unwrap().into_iter();
        lines.map(|line| line.id).collect()
    };
    let up = id(&format!("{SYSTEM}/up"));
    let [far, round] = ["far", "loop"].map(|slot| id(&format!("{PLANET}/{slot}")));
    assert_eq!(at(STOPS[0]), [round.clone(), up.clone()]);
    assert_eq!(at(STOPS[1]), [far.clone(), round]);
    assert_eq!(at(STOPS[2]), [far]);
    assert_eq!(at(PAD), [up]);
    // A site without a line, no site, and no body.
    for none in [
        STOPS[3],
        "auth:/corrowan/dassery/tannerow/r2-1100-960/nowhere",
        "auth:/corrowan/dassery/nothing/r2-1100-960/stop-a",
    ] {
        assert_eq!(at(none), Vec::<PathId>::new(), "{none}");
    }
}

/// Generated lines stop there too, after those of the packs, although the pack's ID here comes
/// after theirs.
#[test]
fn the_lines_of_a_stop_are_those_of_packs_and_then_the_generated_ones_of_its_body() {
    let sites: Vec<_> = CAMPS.iter().map(|(site, _)| *site).collect();
    let [camp, yard] = ["r0-0-0/camp", "r1-0-0/yard"].map(|site| format!("{KNOT}/{site}"));
    let own = line_text(KNOT, "zz", &[&camp, &yard], [5, 1, 4]);
    let records = format!("{}{own}", camps(&CAMPS));
    let setting = knot_setting(1, 0.0, &sites, 31, &records);
    let core = Core::new_game(setting, SEED).unwrap_or_else(|e| panic!("{e}"));
    let generated = knot_lines(&core);
    assert_eq!(generated.len(), 2);
    let own = core.line(&id(&format!("{KNOT}/zz"))).unwrap();
    let [hub, port] = [0, 1].map(|stop| generated[0].stops[stop].clone());
    // The hub has every generated line, and the pack's line stops at two of the three camps.
    for stop in [&hub, &port, &generated[1].stops[1]] {
        let mut expected = vec![own.clone(), generated[0].clone(), generated[1].clone()];
        expected.retain(|line| line.stops.contains(stop));
        assert_eq!(core.lines_at(stop).unwrap(), expected, "{stop}");
    }
}

#[test]
fn a_body_with_one_port_or_none_has_no_line() {
    for settlements in [&[("r0-0-0/camp", 3)][..], &[]] {
        let core = camp_game(settlements, SEED);
        assert_eq!(core.ports(&id(KNOT)).unwrap().len(), settlements.len());
        assert_eq!(knot_lines(&core), []);
        if let Some((camp, _)) = settlements.first() {
            assert_eq!(core.departures(&id(&format!("{KNOT}/{camp}")), 10), []);
        }
    }
}

#[test]
fn a_body_without_port_1_joins_its_ports_to_the_lowest_one() {
    let has_no_port_1 = |core: &Core| {
        let ports = core.ports(&id(KNOT)).unwrap();
        ports.len() > 1 && ports[0].id.slot() != "port-1"
    };
    // Two regions of 54 have a settlement, so many slots miss both.
    let sites = ["r0-1-1/camp", "r1-1-1/yard"];
    let setting = knot_setting(3, 0.0, &sites, 31, "");
    let core = (0..1_000)
        .map(|seed| Core::new_game(setting.clone(), seed).unwrap())
        .find(has_no_port_1)
        .expect("a seed with no port-1");
    let ports = core.ports(&id(KNOT)).unwrap();
    let [line] = &knot_lines(&core)[..] else {
        panic!("not one line");
    };
    assert_eq!(line.stops, [ports[0].site.clone(), ports[1].site.clone()]);
}

#[test]
fn a_generated_body_has_lines_between_its_ports() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = root.join("tests/fixtures/saves/v1-generated/setting.toml");
    let setting = Setting::load(&path).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new_game(setting, SEED).unwrap();
    let mut lines = 0;
    for body in core.system(&id("gen:/rim/s0-1")) {
        for port in core.ports(&body.id).unwrap().iter().skip(1) {
            let number = port.id.slot().strip_prefix("port-").unwrap();
            let line = body.id.child(&format!("line-{number}")).unwrap();
            let line = core.line(&line).unwrap_or_else(|| panic!("no {line}"));
            assert_eq!(line.stops[1], port.site);
            let vehicle = line.id.child("vehicle-0").unwrap();
            let found = entity(&core, &vehicle).unwrap_or_else(|| panic!("no {vehicle}"));
            assert_eq!(found.position.body, body.id);
            lines += 1;
        }
    }
    assert!(lines > 0);
}

// -- the generated lines that a core keeps (issue 410) --------------------------

/// A port of the demo planet, and one of a generated body of the demo that has two or more, so
/// that both bodies have generated lines.
fn port_of_a_pack_body_and_of_a_generated_one(core: &Core) -> [PathId; 2] {
    let first_port = |body: &PathId| {
        let ports = core.ports(body).unwrap();
        (ports.len() > 1).then(|| ports[0].site.clone())
    };
    let near = core.systems_near(20.0).unwrap();
    let mut bodies = near.iter().flat_map(|system| core.system(&system.id));
    let generated = bodies.find_map(|body| {
        let generated = body.id.as_str().starts_with("gen:") && body.region_grid.is_some();
        generated.then(|| first_port(&body.id)).flatten()
    });
    [
        first_port(&id(PLANET)).expect("the demo planet has ports"),
        generated.expect("a generated body with ports"),
    ]
}

#[test]
fn the_lines_of_two_bodies_asked_for_in_turn_are_those_that_a_fresh_core_gives() {
    let setting = demo_with("");
    let new = || Core::new_game(setting.clone(), SEED).unwrap();
    // Queries that ask for the lines of the body of the stop or of that of the player.
    let answers = |core: &Core, stop: &PathId| {
        let lines = core.lines_at(stop).unwrap();
        let line = lines.last().expect("a line stops at a port").id.clone();
        assert!(line.as_str().starts_with("gen:"), "{line}");
        let vehicle = line.child("vehicle-0").unwrap();
        format!(
            "{:?}",
            (
                core.departures(stop, 20),
                core.line(&line),
                core.vehicle(&line, 0, GameTime(0)),
                core.entity(&vehicle),
                core.contents(&line),
                core.nearby(250.0),
                core.trip(stop),
                lines,
            )
        )
    };
    let core = new();
    let [planet, generated] = port_of_a_pack_body_and_of_a_generated_one(&core);
    for stop in [&planet, &generated, &planet, &generated] {
        assert_eq!(answers(&core, stop), answers(&new(), stop), "{stop}");
    }
}

/// The `line` generator, which counts how often it runs, and fails for a generated body where the
/// second field says so.
struct CountsLines(Rc<Cell<u32>>, bool);

impl Generator for CountsLines {
    fn name(&self) -> &'static str {
        "line"
    }

    fn version(&self) -> u32 {
        1
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        self.0.set(self.0.get() + 1);
        if self.1 && parent.as_str().starts_with("gen:/") {
            // `GenerateError` has no public constructor, but a bad path ID turns into one.
            return Err("".parse::<PathId>().unwrap_err().into());
        }
        GeneratorSet::standard().generate(world_seed, parent, params)
    }
}

/// A game of the demo with that generator, and its count.
fn counting_lines(fails_for_generated: bool) -> (Core, Rc<Cell<u32>>) {
    let setting = demo_with("");
    let runs = Rc::new(Cell::new(0));
    let mut set = GeneratorSet::standard();
    set.insert(Box::new(CountsLines(runs.clone(), fails_for_generated)));
    let save = Core::new_game(setting.clone(), SEED)
        .unwrap()
        .save()
        .unwrap();
    let (core, _) = Core::load_with(setting, set, &save).unwrap();
    (core, runs)
}

#[test]
fn the_lines_of_a_body_are_made_once_until_those_of_another_are_asked_for() {
    let (core, runs) = counting_lines(false);
    let [planet, generated] = port_of_a_pack_body_and_of_a_generated_one(&core);

    runs.set(0);
    let line = core.lines_at(&planet).unwrap().pop().unwrap().id;
    let vehicle = line.child("vehicle-0").unwrap();
    assert!(!core.departures(&planet, 4).is_empty());
    assert!(core.line(&line).is_some());
    assert!(core.vehicle(&line, 0, GameTime(0)).unwrap().is_some());
    assert!(entity(&core, &vehicle).is_some());
    assert!(!core.contents(&line).unwrap().is_empty());
    assert!(core.nearby(250.0).is_ok());
    // A site near the player. A plan has the lines of the body that the player is on.
    assert!(core.trip(&id(STOPS[0])).is_ok());
    assert_eq!(runs.get(), 1, "one body");

    assert!(!core.departures(&generated, 4).is_empty());
    assert!(!core.lines_at(&generated).unwrap().is_empty());
    assert_eq!(runs.get(), 2, "another body");
    // Only the lines that were made last are kept.
    assert!(core.line(&line).is_some());
    assert_eq!(runs.get(), 3, "the first body again");
}

#[test]
fn a_body_whose_lines_fail_is_not_kept() {
    let (core, runs) = counting_lines(true);
    let [planet, generated] = port_of_a_pack_body_and_of_a_generated_one(&core);

    let lines = core.lines_at(&planet).unwrap();
    assert!(
        lines
            .iter()
            .any(|line| line.id.as_str().starts_with("gen:"))
    );
    runs.set(0);
    assert!(core.lines_at(&generated).is_err());
    assert!(core.lines_at(&generated).is_err(), "asked again");
    assert_eq!(core.lines_at(&planet).unwrap(), lines);
    assert_eq!(runs.get(), 2, "the failing body twice, the kept one not");
}

/// A core keeps the generated lines of one body (D23). That a line of a pack on that body is
/// suspended is no part of them: with them kept, the line stops, stays stopped in a load and runs
/// again, and they run all along.
#[test]
fn a_line_stops_and_runs_again_beside_the_generated_lines_that_a_core_keeps() {
    let (loop_, market) = (format!("{PLANET}/loop"), format!("{}/market", STOPS[0]));
    // Dry after the first tick, and news of 20 percent less use brings a unit back.
    let lines = format!(
        "{}supplied_by = '{market}'\n[[market]]\nid = '{market}'\ngood = 'cell'\nstock = 1\n\
         target_stock = 1\ncapacity = 100\nproduction_per_tick = 9\nconsumption_per_tick = 10\n\
         base_price = 1\nmin_price = 1\nmax_price = 1\n",
        line_text(PLANET, "loop", &STOPS[..2], [30, 1, 40]),
    );
    let setting = demo_with(&lines);
    let mut core = Core::new_game(setting.clone(), SEED).unwrap();
    let news = format!(
        r#"[{{"reply": {{"answer": "{{\"market\": \"{market}\", \"percent\": -20, \"text\": \"News.\"}}"}}}}]"#
    );
    let fake = FakeProvider::from_transcript(&news).unwrap();
    core.set_provider(Some(Box::new(fake)));
    let port = core.ports(&id(PLANET)).unwrap()[0].site.clone();
    let to = entity(&core, &id(STOPS[0])).unwrap().position;
    core.command(Command::Teleport { to }).unwrap();
    // Whether the line of the pack leaves its stop, and whether a generated one leaves a port of
    // the same body, asked after, so that the core has the lines of the body kept from then on.
    let leave = |core: &Core| {
        let own = !core.departures(&id(STOPS[0]), 1).is_empty();
        let generated = core.departures(&port, 100);
        let generated = (generated.iter()).any(|it| it.line.as_str().starts_with("gen:"));
        (own, generated)
    };
    assert_eq!(leave(&core), (true, true));

    wait(&mut core, GameTime::HOUR.0);
    assert_eq!(leave(&core), (false, true));
    assert_eq!(core.lines_at(&id(STOPS[0])).unwrap()[0].id, id(&loop_));
    let (loaded, _) = Core::load(setting, &core.save().unwrap()).unwrap();
    assert_eq!(leave(&loaded), (false, true));

    let market = id(&market);
    core.command(Command::ConsultNarrator { market }).unwrap();
    core.pump();
    wait(&mut core, GameTime::HOUR.0);
    assert_eq!(leave(&core), (true, true));
}

// -- the purse and the ticket -----------------------------------------------------

/// The demo's `player` record, with this money.
fn player_record(money: Option<u32>) -> String {
    let money = money.map_or_else(String::new, |money| format!("money = {money}\n"));
    format!(
        "[[player]]\nid = 'auth:/corrowan/player'\nbody = '{PLANET}'\n\
         position = [-189_247.0, 3_888_720.0, 228_133.0]\n{money}"
    )
}

/// The demo with a player who has this money, the sites of the test and these records.
fn shop_setting(money: Option<u32>, records: &str) -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("settings/demo/setting.toml");
    let text = format!("{}{}{records}", player_record(money), sites());
    let setting = Setting::load_with_text(&path, "demo", "records/player.toml", &text);
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn shop(money: Option<u32>, records: &str) -> Core {
    Core::new_game(shop_setting(money, records), SEED).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn the_player_has_the_money_of_their_record() {
    for (money, has) in [
        (None, 0),
        (Some(0), 0),
        (Some(7), 7),
        (Some(u32::MAX), u32::MAX),
    ] {
        let core = shop(money, "");
        assert_eq!(core.money(), u64::from(has), "{money:?}");
        assert_eq!(core.facts(), []);
    }
}

/// A line of the planet between these stops, with this fare and these seats in its vehicle.
fn sold(slot: &str, stops: &[&str], fare: u32, seats: u32) -> String {
    let record = line_text(PLANET, slot, stops, [5, 1, seats]);
    record.replace("fare = 4", &format!("fare = {fare}"))
}

fn on_planet(slot: &str) -> String {
    format!("{PLANET}/{slot}")
}

fn buy(core: &mut Core, line: &str, to: &str) -> Result<Vec<Event>, CommandError> {
    let (line, to) = (id(line), id(to));
    core.command(Command::BuyTicket { line, to })
}

fn go_to(core: &mut Core, to: Position) {
    core.command(Command::Teleport { to }).unwrap();
}

/// Puts the player at the centre of a site.
fn stand_at(core: &mut Core, stop: &str) {
    let to = entity(core, &id(stop)).unwrap().position;
    go_to(core, to);
}

/// The line and the destination of the ticket that the player holds.
fn held(core: &Core) -> Option<(PathId, PathId)> {
    core.ticket().map(|ticket| (ticket.line, ticket.to))
}

/// Checks that this ticket is not sold, for this reason, and that nothing changed.
fn assert_not_sold(core: &mut Core, line: &str, to: &str, error: CommandError) {
    let stored = |core: &Core| {
        let save = String::from_utf8(core.save().unwrap()).unwrap();
        (save, core.money(), held(core))
    };
    let before = stored(core);
    assert_eq!(buy(core, line, to), Err(error), "{line} to {to}");
    assert_eq!(stored(core), before);
}

/// R2 and R3 of #285.
#[test]
fn a_ticket_takes_the_fare_and_is_held() {
    let mut core = shop(Some(20), &sold("tram", &STOPS[..2], 7, 4));
    let line = on_planet("tram");
    stand_at(&mut core, STOPS[0]);
    assert_eq!(held(&core), None);
    let events = buy(&mut core, &line, STOPS[1]).unwrap();
    let (line, to) = (id(&line), id(STOPS[1]));
    let bought = Event::TicketBought {
        line: line.clone(),
        to: to.clone(),
    };
    assert_eq!(events, [bought]);
    assert_eq!(core.money(), 13);
    assert_eq!(held(&core), Some((line.clone(), to.clone())));
    let fact = core.facts().last().unwrap();
    assert_eq!(fact.cause(), &Cause::Player);
    let kind = PlayerFact::Bought {
        line,
        to,
        price: 7,
        balance: 13,
    };
    assert_eq!(fact.kind(), &FactKind::Player(kind));
}

/// ADR 0021: at a stop is within 5 m of its centre.
#[test]
fn a_ticket_is_sold_within_5_m_of_the_centre_of_a_stop_and_not_farther() {
    assert_eq!(STOP_REACH, 5.0);
    let mut core = shop(Some(20), &sold("tram", &STOPS[..2], 7, 4));
    let line = on_planet("tram");
    let stop = entity(&core, &id(STOPS[0])).unwrap().position;
    let beside = |metres: f64| {
        let mut place = stop.clone();
        place.coordinates[0] += metres;
        place
    };
    go_to(&mut core, beside(5.001));
    assert_not_sold(
        &mut core,
        &line,
        STOPS[1],
        CommandError::NotAtStop(id(&line)),
    );
    let edge = beside(5.0);
    // The sum is exact at this size, so the player is 5 m away and not about that.
    assert_eq!(distance(edge.coordinates, stop.coordinates), 5.0);
    go_to(&mut core, edge);
    buy(&mut core, &line, STOPS[1]).unwrap();
    assert_eq!(core.money(), 13);
}

/// R2 of #285, and three refusals more: no such line, the player's own stop and no seats. Each
/// changes nothing.
#[test]
fn what_cannot_be_bought_is_refused_and_changes_nothing() {
    let records = sold("tram", &STOPS[..2], 7, 4)
        + &sold("dry", &STOPS[..2], 7, 0)
        + &sold("dear", &STOPS[..2], 21, 4)
        + &sold("far", &STOPS[2..], 7, 4);
    let mut core = shop(Some(20), &records);
    let [tram, dry, dear, far, none] = ["tram", "dry", "dear", "far", "none"].map(on_planet);
    let [a, b, c] = [STOPS[0], STOPS[1], STOPS[2]];
    let at_no_stop = CommandError::NotAtStop(id(&tram));

    // Where the game starts, and over a stop.
    assert_not_sold(&mut core, &tram, b, at_no_stop.clone());
    let mut above = entity(&core, &id(a)).unwrap().position;
    above.coordinates = above.coordinates.map(|x| x * 1.001);
    go_to(&mut core, above);
    assert_not_sold(&mut core, &tram, b, at_no_stop);

    stand_at(&mut core, a);
    assert_not_sold(&mut core, &none, b, CommandError::NoSuchLine(id(&none)));
    assert_not_sold(&mut core, &tram, c, CommandError::NoSuchStop(id(c)));
    assert_not_sold(&mut core, &tram, a, CommandError::AtDestination(id(a)));
    assert_not_sold(&mut core, &far, c, CommandError::NotAtStop(id(&far)));
    assert_not_sold(&mut core, &dry, b, CommandError::NoSeats(id(&dry)));
    assert_not_sold(&mut core, &dear, b, CommandError::NotEnoughMoney(id(&dear)));

    buy(&mut core, &tram, b).unwrap();
    for line in [&tram, &dear] {
        assert_not_sold(&mut core, line, b, CommandError::TicketHeld(id(&tram)));
    }
}

/// A balance equal to the fare, one less than it, no fare at all, and the largest amounts.
#[test]
fn a_ticket_is_sold_to_whoever_has_the_fare() {
    for (money, fare) in [
        (7, 7),
        (6, 7),
        (0, 0),
        (5, 0),
        (u32::MAX, u32::MAX),
        (u32::MAX - 1, u32::MAX),
        (0, u32::MAX),
    ] {
        let mut core = shop(Some(money), &sold("tram", &STOPS[..2], fare, 4));
        let line = on_planet("tram");
        stand_at(&mut core, STOPS[0]);
        if fare > money {
            let error = CommandError::NotEnoughMoney(id(&line));
            assert_not_sold(&mut core, &line, STOPS[1], error);
        } else {
            buy(&mut core, &line, STOPS[1]).unwrap();
            assert_eq!(core.money(), u64::from(money - fare), "{money} {fare}");
            assert_eq!(held(&core), Some((id(&line), id(STOPS[1]))));
        }
    }
}

/// ADR 0021: where two stops of a line are within reach, the player is at both, so neither is a
/// destination.
#[test]
fn of_two_stops_within_reach_neither_is_a_destination() {
    let near = "auth:/corrowan/dassery/tannerow/r2-1100-960/stop-e";
    let records = format!(
        "[[site]]\nid = '{near}'\nname = 'Near'\nkind = 'wild'\nposition = [0.501, 0.5]\n{}",
        sold("tram", &[STOPS[0], near, STOPS[1]], 7, 4)
    );
    let mut core = shop(Some(20), &records);
    let line = on_planet("tram");
    let [one, other] = [STOPS[0], near].map(|stop| entity(&core, &id(stop)).unwrap().position);
    let apart = distance(one.coordinates, other.coordinates);
    assert!(apart > 0.0 && apart < 2.0 * STOP_REACH, "{apart}");
    let mut between = one.clone();
    between.coordinates = [0, 1, 2].map(|k| (one.coordinates[k] + other.coordinates[k]) / 2.0);
    go_to(&mut core, between);
    for stop in [STOPS[0], near] {
        assert_not_sold(
            &mut core,
            &line,
            stop,
            CommandError::AtDestination(id(stop)),
        );
    }
    buy(&mut core, &line, STOPS[1]).unwrap();
}

/// Aboard, the ship is in the air, and ADR 0021 (D29) sells no ticket there.
#[test]
fn no_ticket_is_sold_aboard_the_ship() {
    let mut core = shop(Some(20), &sold("tram", &STOPS[..2], 7, 4));
    let ship = core.ship().unwrap().unwrap().position;
    go_to(&mut core, ship);
    core.command(Command::TakeOff).unwrap();
    // The ship goes with the player, to the very centre of the stop.
    stand_at(&mut core, STOPS[0]);
    let line = on_planet("tram");
    assert_not_sold(&mut core, &line, STOPS[1], CommandError::Aboard);
}

/// A ride is between two stops of one body. The ticket is sold all the same
/// (ADR 0021).
#[test]
fn a_ticket_to_a_stop_on_another_body_is_sold() {
    let mut core = shop(
        Some(20),
        &line_text(SYSTEM, "shuttle", &[STOPS[0], PAD], [30, 1, 4]),
    );
    let line = format!("{SYSTEM}/shuttle");
    stand_at(&mut core, STOPS[0]);
    buy(&mut core, &line, PAD).unwrap();
    assert_eq!(held(&core), Some((id(&line), id(PAD))));
}

/// Buys a ticket at the first stop of a generated line, to its second, for the fare of the line.
fn assert_sold_on(core: &mut Core, line: &PathId) {
    let found = core.line(line).unwrap_or_else(|| panic!("no {line}"));
    assert!(found.fare > 0);
    let money = core.money();
    stand_at(core, found.stops[0].as_str());
    buy(core, line.as_str(), found.stops[1].as_str()).unwrap();
    assert_eq!(core.money(), money - u64::from(found.fare));
    assert_eq!(held(core), Some((line.clone(), found.stops[1].clone())));
}

/// The first generated line of a body, if it has one.
fn generated_line(core: &Core, body: &PathId) -> Option<PathId> {
    let ports = core.ports(body).unwrap();
    let number = ports.get(1)?.id.slot().strip_prefix("port-")?.to_owned();
    Some(body.child(&format!("line-{number}")).unwrap())
}

/// D6 of ADR 0021. The body is of a pack, and the ports of its generated line are generated.
#[test]
fn a_vehicle_of_a_generated_line_of_an_authored_body_is_on_the_ground() {
    let core = shop(None, "");
    let line = generated_line(&core, &id(PLANET)).unwrap();
    let found = core.line(&line).unwrap();
    assert!(
        found
            .stops
            .iter()
            .all(|stop| stop.as_str().starts_with("gen:")),
        "{:?}",
        found.stops
    );
    let place = core.vehicle(&line, 0, GameTime(0)).unwrap().unwrap();
    assert!(place.position.is_some(), "{place:?}");
}

/// D8 of ADR 0021, on the same line.
#[test]
fn a_vehicle_of_a_generated_line_of_an_authored_body_is_near_a_player_at_its_stop() {
    let mut core = shop(None, "");
    let line = generated_line(&core, &id(PLANET)).unwrap();
    // Vehicle 0 leaves the first stop at the start.
    let first = core.line(&line).unwrap().stops[0].clone();
    stand_at(&mut core, first.as_str());
    let vehicle = line.child("vehicle-0").unwrap();
    let near = core.nearby(1.0).unwrap();
    let found = near.iter().find(|it| it.id == vehicle);
    let found = found.unwrap_or_else(|| panic!("no {vehicle} in {near:?}"));
    assert_eq!(entity(&core, &vehicle).as_ref(), Some(found));
    assert!(core.contents(&line).unwrap().contains(found));
}

#[test]
fn a_ticket_for_a_generated_line_of_an_authored_body_costs_its_fare() {
    let mut core = shop(Some(1_000_000), "");
    let line = generated_line(&core, &id(PLANET)).unwrap();
    assert_sold_on(&mut core, &line);
}

#[test]
fn a_ticket_for_a_generated_line_of_a_generated_body_costs_its_fare() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    let galaxy = include_str!("fixtures/saves/v1-generated/pack/records/galaxy.toml");
    let text = format!("{galaxy}\n[[player]]\nid = 'auth:/rim/player'\nmoney = 1_000_000\n");
    let path = fixtures.join("v1-generated/setting.toml");
    let setting = Setting::load_with_text(&path, "galaxy", "records/galaxy.toml", &text);
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let mut core = Core::new_game(setting, SEED).unwrap();
    let bodies = core.system(&id("gen:/rim/s0-1"));
    let line = bodies
        .iter()
        .find_map(|body| generated_line(&core, &body.id));
    assert_sold_on(&mut core, &line.expect("a generated body with a line"));
}

// -- a trade conserves money ------------------------------------------------------

/// Zero, the largest amount that a record can give, a small one or any.
fn any_amount() -> impl Strategy<Value = u32> {
    prop_oneof![Just(0), Just(u32::MAX), 0..100_u32, any::<u32>()]
}

/// The money at the start, and the fares of three lines: each fare is any amount, the money
/// itself or one more than it.
fn any_prices() -> impl Strategy<Value = (u32, [u32; 3])> {
    any_amount().prop_flat_map(|money| {
        let fare = move || prop_oneof![any_amount(), Just(money), Just(money.saturating_add(1))];
        (Just(money), [fare(), fare(), fare()])
    })
}

/// What a player does about tickets. Lines and stops are picked by number.
#[derive(Clone, Copy, Debug)]
enum Deed {
    /// To the centre of a stop, or far above it.
    Go(usize, bool),
    /// A ticket for a line, 3 of which there are and one that there is not, to a stop.
    Buy(usize, usize),
    Wait(u64),
}

fn any_deed() -> impl Strategy<Value = Deed> {
    prop_oneof![
        3 => (0..3_usize, proptest::bool::weighted(0.2)).prop_map(|(k, up)| Deed::Go(k, up)),
        4 => (0..4_usize, 0..3_usize).prop_map(|(line, to)| Deed::Buy(line, to)),
        1 => (0..1_000_000_u64).prop_map(Deed::Wait),
    ]
}

/// The stops of the three lines, as places in [`STOPS`].
const SHOP_LINES: [[usize; 2]; 3] = [[0, 1], [1, 2], [2, 0]];

proptest! {
    /// A1 of #285: the start balance is the balance plus what the facts say was spent. And each
    /// purchase is made or refused as this test's own reading of the rules says.
    #[test]
    fn a_trade_conserves_money(
        (money, fares) in any_prices(),
        seats: [bool; 3],
        deeds in proptest::collection::vec(any_deed(), 0..20),
    ) {
        let lines = ["one", "two", "three", "none"].map(on_planet);
        let records: String = (0..3)
            .map(|k| {
                let stops = SHOP_LINES[k].map(|stop| STOPS[stop]);
                sold(["one", "two", "three"][k], &stops, fares[k], u32::from(seats[k]) * 4)
            })
            .collect();
        let mut core = shop(Some(money), &records);
        // The stop that the player is at, the money and the ticket, as they should be.
        let mut at = None;
        let mut has = money;
        let mut ticket: Option<(usize, usize)> = None;
        for deed in deeds {
            match deed {
                Deed::Go(stop, up) => {
                    let mut place = entity(&core, &id(STOPS[stop])).unwrap().position;
                    if up {
                        place.coordinates = place.coordinates.map(|x| x * 1.001);
                    }
                    go_to(&mut core, place);
                    at = (!up).then_some(stop);
                }
                Deed::Wait(units) => wait(&mut core, units),
                Deed::Buy(line, to) => {
                    let name = &lines[line];
                    let expected = if let Some((held, _)) = ticket {
                        Err(CommandError::TicketHeld(id(&lines[held])))
                    } else if line == 3 {
                        Err(CommandError::NoSuchLine(id(name)))
                    } else if !SHOP_LINES[line].contains(&to) {
                        Err(CommandError::NoSuchStop(id(STOPS[to])))
                    } else if !at.is_some_and(|at| SHOP_LINES[line].contains(&at)) {
                        Err(CommandError::NotAtStop(id(name)))
                    } else if at == Some(to) {
                        Err(CommandError::AtDestination(id(STOPS[to])))
                    } else if !seats[line] {
                        Err(CommandError::NoSeats(id(name)))
                    } else if fares[line] > has {
                        Err(CommandError::NotEnoughMoney(id(name)))
                    } else {
                        Ok(())
                    };
                    let before = core.save().unwrap();
                    let done = buy(&mut core, name, STOPS[to]).map(drop);
                    prop_assert_eq!(&done, &expected);
                    match done {
                        Ok(()) => {
                            has -= fares[line];
                            ticket = Some((line, to));
                        }
                        Err(_) => prop_assert_eq!(core.save().unwrap(), before),
                    }
                }
            }
            let expected = ticket.map(|(line, to)| (id(&lines[line]), id(STOPS[to])));
            prop_assert_eq!(held(&core), expected);
            prop_assert_eq!(core.money(), u64::from(has));
            let spent = core.facts().iter().filter_map(|fact| match fact.kind() {
                FactKind::Player(PlayerFact::Bought { price, .. }) => Some(u64::from(*price)),
                _ => None,
            });
            prop_assert_eq!(core.money() + spent.sum::<u64>(), u64::from(money));
        }
    }
}

/// R6 of #285: the demo's player has the fare of the line at whose stop they start.
#[test]
fn the_demo_player_can_buy_a_ticket_where_they_start() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml"));
    let mut core = Core::new_game(setting.unwrap_or_else(|e| panic!("{e}")), SEED).unwrap();
    let line = core
        .line(&id("auth:/corrowan/dassery/tannerow/margin-line"))
        .unwrap();
    let money = core.money();
    buy(&mut core, line.id.as_str(), line.stops[1].as_str()).unwrap();
    assert_eq!(core.money(), money - u64::from(line.fare));
}

// -- the ride ---------------------------------------------------------------------

const HOUR: u64 = GameTime::HOUR.0;
const DAY: u64 = GameTime::DAY.0;
const MOST_WAIT_UNITS: u64 = 30 * DAY;
/// The time units of a live step.
const STEP: u64 = 24;
const MARGIN_LINE: &str = "auth:/corrowan/dassery/tannerow/margin-line";
const BUNKHOUSE: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0/bunkhouse";
const FLASK: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0/bunkhouse/flask";

/// A player who holds a ticket and stands at a stop of its line, and where the ride goes.
struct At {
    core: Core,
    line: PathId,
    from: PathId,
    /// The stop that a vehicle goes to from `from`, towards `to`.
    next: PathId,
    to: PathId,
    /// The legs from `from` to `to`.
    legs: u64,
}

/// On a line of a pack with a stop between, and on a generated one, both on the demo's planet.
fn rides() -> [At; 2] {
    [authored(), generated()]
}

/// Three stops, half an hour a leg, a vehicle from the first one each hour, and one seat.
fn tram() -> String {
    line_text(PLANET, "tram", &STOPS[..3], [30, 2, 1])
}

fn authored() -> At {
    ticket_at(
        shop(Some(1_000), &tram()),
        &on_planet("tram"),
        STOPS[0],
        STOPS[1],
        STOPS[2],
        2,
    )
}

fn generated() -> At {
    let core = shop(Some(1_000_000), "");
    let line = generated_line(&core, &id(PLANET)).unwrap();
    let stops = core.line(&line).unwrap().stops;
    let [from, to] = [stops[0].as_str(), stops[1].as_str()];
    ticket_at(core, line.as_str(), from, to, to, 1)
}

fn ticket_at(mut core: Core, line: &str, from: &str, next: &str, to: &str, legs: u64) -> At {
    stand_at(&mut core, from);
    buy(&mut core, line, to).unwrap();
    At {
        core,
        line: id(line),
        from: id(from),
        next: id(next),
        to: id(to),
        legs,
    }
}

impl At {
    /// The first departure from now towards `next` with a free seat.
    fn free(&self) -> Departure {
        let capacity = self.core.line(&self.line).unwrap().capacity;
        let departures = self.core.departures(&self.from, 1000).into_iter();
        let mut free = departures.filter(|it| it.line == self.line && it.to == self.next);
        free.find(|it| it.seats_taken < capacity)
            .expect("a free seat")
    }

    /// How long the ride takes.
    fn takes(&self) -> u64 {
        u64::from(self.core.line(&self.line).unwrap().minutes) * MINUTE * self.legs
    }

    fn board(&mut self) -> Vec<Event> {
        self.core.command(Command::Board).unwrap()
    }

    /// The time from now to the arrival of the ride.
    fn left(&self) -> u64 {
        self.core.ride().expect("a ride").arrival.0 - self.core.time().0
    }

    /// Waits to a free departure whose ride `is` accepts, from its time, without boarding.
    fn wait_for(&mut self, is: impl Fn(u64, u64) -> bool) {
        let takes = self.takes();
        for _ in 0..2_000 {
            let time = self.free().time.0;
            if is(time, time + takes) {
                let now = self.core.time().0;
                if time > now {
                    wait(&mut self.core, time - now);
                }
                return;
            }
            let now = self.core.time().0;
            wait(&mut self.core, time - now + 1);
        }
        panic!("no such departure");
    }

    /// The place of the centre of the destination.
    fn goal(&self) -> Position {
        entity(&self.core, &self.to).unwrap().position
    }

    /// Checks that the ride is over, and the player at the destination.
    fn assert_arrived(&self) {
        assert_eq!(self.core.ride(), None, "{}", self.line);
        assert_same_place(&self.core.player().position, &self.goal());
    }

    /// Checks that the player is where the vehicle is now.
    fn assert_rides_along(&self) {
        let ride = self.core.ride().expect("a ride");
        let now = self.core.time();
        let place = vehicle(&self.core, self.line.as_str(), ride.vehicle, now.0);
        assert_eq!(Some(&self.core.player().position), place.position.as_ref());
        assert_eq!(ride.position, self.core.player().position);
    }

    /// Checks that a load of the save and a replay of its log give this game.
    fn assert_saved(&self) {
        assert_saved(&self.core);
    }
}

/// The same place but for rounding.
fn assert_same_place(a: &Position, b: &Position) {
    assert_eq!(a.body, b.body);
    let off = distance(a.coordinates, b.coordinates);
    assert!(off < 1.0e-6, "{off}");
}

fn assert_saved(core: &Core) {
    let save = core.save().unwrap();
    let setting = core.setting().clone();
    let (loaded, report) = Core::load(setting.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.differences, []);
    assert_eq!(loaded.save().unwrap(), save);
    assert_eq!(loaded.state_hash(), core.state_hash());
    assert_eq!(loaded.player(), core.player());
    assert_eq!(loaded.ride(), core.ride());
    let replayed = Core::replay(setting, SEED, loaded.facts()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(replayed.state_hash(), core.state_hash());
    assert_eq!(replayed.player(), core.player());
    assert_eq!(replayed.ride(), core.ride());
    assert_eq!(replayed.facts(), loaded.facts());
}

/// The facts of the player from `first` on, with their times.
fn facts_from(core: &Core, first: usize) -> Vec<(u64, PlayerFact)> {
    let facts = core.facts()[first..].iter();
    facts
        .filter_map(|fact| match fact.kind() {
            FactKind::Player(kind) => Some((fact.time().0, kind.clone())),
            _ => None,
        })
        .collect()
}

fn waited(units: u64) -> PlayerFact {
    PlayerFact::Waited {
        duration: GameTime(units),
    }
}

/// Checks that the command is refused with this, and changes nothing.
fn assert_refused(core: &mut Core, command: Command, error: CommandError) {
    let before = (core.save().unwrap(), core.money(), held(core), core.ride());
    assert_eq!(core.command(command.clone()), Err(error), "{command:?}");
    let after = (core.save().unwrap(), core.money(), held(core), core.ride());
    assert_eq!(after, before, "{command:?}");
}

/// Checks that `Board` and its query refuse with this, and that nothing changes.
fn assert_no_boarding(core: &mut Core, error: CommandError) {
    assert_eq!(core.boarding(), Err(error.clone()));
    assert_refused(core, Command::Board, error);
}

#[test]
fn boarding_gives_the_first_departure_with_a_free_seat_and_when_it_arrives() {
    for mut at in rides() {
        // At the start, and at times that pass departures by.
        for units in [1, 20 * MINUTE, HOUR, 7 * HOUR + 13, DAY] {
            wait(&mut at.core, units);
            let save = at.core.save().unwrap();
            let found = at.core.boarding().unwrap();
            assert_eq!(found.departure, at.free(), "{} {units}", at.line);
            assert_eq!(found.arrival.0, found.departure.time.0 + at.takes());
            assert_same_place(&found.place, &at.goal());
            assert_eq!(at.core.save().unwrap(), save);
        }
    }
}

/// A7 of #293.
#[test]
fn a_full_departure_is_let_go_and_the_next_one_with_a_free_seat_taken() {
    for mut at in rides() {
        let capacity = at.core.line(&at.line).unwrap().capacity;
        let full = loop {
            let departures = at.core.departures(&at.from, 1000).into_iter();
            let mut towards = departures.filter(|it| it.line == at.line && it.to == at.next);
            let first = towards.next().unwrap();
            if first.seats_taken == capacity {
                break first.time.0;
            }
            let now = at.core.time().0;
            wait(&mut at.core, first.time.0 - now + 1);
        };
        let now = at.core.time().0;
        if full > now {
            wait(&mut at.core, full - now);
        }
        // The full one leaves now.
        assert!(at.free().time.0 > full);
        let next = at.free().time.0;
        assert_eq!(at.core.boarding().unwrap().departure.time.0, next);
        at.board();
        let boarded = facts_from(&at.core, 0).pop().unwrap();
        assert_eq!(boarded.0, next, "{:?}", boarded.1);
    }
}

#[test]
fn board_lets_time_pass_to_the_departure_and_boards_there() {
    for mut at in rides() {
        wait(&mut at.core, 1);
        let found = at.core.boarding().unwrap();
        let departure = found.departure.time.0;
        assert!(departure > at.core.time().0);
        let (money, seq) = (at.core.money(), at.core.facts().len());
        let events = at.board();

        let now = GameTime(departure);
        let passed = Event::TimePassed { now };
        let boarded = Event::Boarded {
            line: at.line.clone(),
            to: at.to.clone(),
        };
        assert_eq!(events, [passed, boarded]);
        assert_eq!(at.core.time(), now);
        assert_eq!((at.core.money(), at.core.ticket()), (money, None));
        let fact = PlayerFact::Boarded {
            line: at.line.clone(),
            vehicle: found.departure.vehicle,
            to: at.to.clone(),
            arrival: found.arrival,
            place: found.place.clone(),
        };
        // The wait joins the one before the command.
        let facts = facts_from(&at.core, seq - 1);
        assert_eq!(facts, [(0, waited(departure)), (departure, fact)]);
        let last = at.core.facts().last().unwrap();
        assert_eq!(last.cause(), &Cause::Player);

        let ride = at.core.ride().unwrap();
        assert_eq!(ride.line, at.line);
        assert_eq!(ride.vehicle, found.departure.vehicle);
        assert_eq!(ride.to, at.to);
        assert_eq!(ride.arrival, found.arrival);
        at.assert_rides_along();
        at.assert_saved();
    }
}

#[test]
fn board_makes_no_wait_where_the_departure_is_now() {
    for mut at in rides() {
        wait(&mut at.core, 1);
        at.wait_for(|_, _| true);
        let seq = at.core.facts().len();
        let events = at.board();
        assert!(matches!(events[..], [Event::Boarded { .. }]), "{events:?}");
        let facts = facts_from(&at.core, seq);
        assert!(
            matches!(facts[..], [(_, PlayerFact::Boarded { .. })]),
            "{facts:?}"
        );
        at.assert_saved();
    }
}

/// The legs of a ride from each stop of a line to each other one, both ways and through the
/// stop between.
#[test]
fn a_ride_takes_the_vehicle_that_goes_towards_its_destination() {
    for (from, next, to) in [
        (0, 1, 1),
        (0, 1, 2),
        (1, 2, 2),
        (1, 0, 0),
        (2, 1, 1),
        (2, 1, 0),
    ] {
        let core = shop(Some(1_000), &tram());
        let legs = u64::from(u32::try_from(usize::abs_diff(from, to)).unwrap());
        let line = on_planet("tram");
        let mut at = ticket_at(core, &line, STOPS[from], STOPS[next], STOPS[to], legs);
        wait(&mut at.core, 1);
        let found = at.core.boarding().unwrap();
        assert_eq!(found.departure, at.free(), "{from} to {to}");
        assert_eq!(found.arrival.0 - found.departure.time.0, legs * 30 * MINUTE);
        at.board();
        // The vehicle is at the stop it was boarded at, and comes to the destination.
        let here = at.core.player().position.coordinates;
        let stop = entity(&at.core, &at.from).unwrap().position.coordinates;
        assert!(distance(here, stop) < 1.0e-6, "{from} to {to}");
        let left = at.left();
        wait(&mut at.core, left - 1);
        at.assert_rides_along();
        let off = distance(at.core.player().position.coordinates, at.goal().coordinates);
        assert!(off < 1.0, "{off}");
        wait(&mut at.core, 1);
        at.assert_arrived();
    }
}

/// A line that names a stop twice has two legs from the first stop to the second, one for each
/// way of the vehicle.
#[test]
fn of_two_departures_to_the_destination_the_earlier_one_is_taken() {
    let stops = [STOPS[0], STOPS[1], STOPS[0]];
    let line = on_planet("ring");
    let core = shop(
        Some(1_000),
        &line_text(PLANET, "ring", &stops, [30, 1, 1_000]),
    );
    let mut at = ticket_at(core, &line, STOPS[0], STOPS[1], STOPS[1], 1);
    // The second leg from the first stop starts an hour after the first one.
    wait(&mut at.core, 1);
    let found = at.core.boarding().unwrap();
    assert_eq!(found.departure, at.free());
    assert_eq!(found.departure.time.0, HOUR);
}

#[test]
fn what_cannot_be_boarded_is_refused_and_changes_nothing() {
    for mut at in rides() {
        let goal = at.goal();
        let mut away = entity(&at.core, &at.from).unwrap().position;
        away.coordinates[0] += STOP_REACH + 0.001;
        go_to(&mut at.core, away);
        assert_no_boarding(&mut at.core, CommandError::NotAtStop(at.line.clone()));
        go_to(&mut at.core, goal);
        assert_no_boarding(&mut at.core, CommandError::AtDestination(at.to.clone()));

        let ship = at.core.ship().unwrap().unwrap().position;
        go_to(&mut at.core, ship);
        at.core.command(Command::TakeOff).unwrap();
        stand_at(&mut at.core, at.from.as_str());
        assert_no_boarding(&mut at.core, CommandError::Aboard);
    }
    let mut core = shop(Some(1_000), &tram());
    stand_at(&mut core, STOPS[0]);
    assert_no_boarding(&mut core, CommandError::NoTicket);
    let mut at = authored();
    at.board();
    assert_no_boarding(&mut at.core, CommandError::Riding);
    let left = at.left();
    wait(&mut at.core, left);
    // The ride used up the ticket.
    assert_no_boarding(&mut at.core, CommandError::NoTicket);
}

/// Where the next departure is exactly the longest wait away, it is taken.
#[test]
fn a_departure_is_taken_within_the_longest_wait_and_not_later() {
    // One vehicle, so a departure from the first stop every 43,202 minutes.
    let line = line_text(PLANET, "slow", &STOPS[..2], [21_601, 1, 1_000]);
    let (name, to) = (on_planet("slow"), STOPS[1]);
    let mut at = ticket_at(shop(Some(10), &line), &name, STOPS[0], to, to, 1);
    let headway = 2 * 21_601 * MINUTE;
    assert_eq!(headway, MOST_WAIT_UNITS + 2 * MINUTE);
    wait(&mut at.core, 2 * MINUTE - 1);
    assert_no_boarding(&mut at.core, CommandError::NoDeparture(at.line.clone()));
    wait(&mut at.core, 1);
    assert_eq!(at.core.boarding().unwrap().departure.time.0, headway);
    at.board();
    assert_eq!(at.core.time().0, headway);
    at.assert_saved();
}

/// A ride is between stops of one body, also where it only goes through another one.
#[test]
fn a_leg_between_two_bodies_is_not_ridden() {
    let [a, b] = [STOPS[0], STOPS[1]];
    for (stops, to, between) in [
        (vec![a, PAD], PAD, true),
        (vec![a, PAD, b], b, true),
        (vec![a, b, PAD], b, false),
    ] {
        let mut core = shop(
            Some(20),
            &line_text(SYSTEM, "shuttle", &stops, [30, 1, 1_000]),
        );
        let line = format!("{SYSTEM}/shuttle");
        stand_at(&mut core, a);
        buy(&mut core, &line, to).unwrap();
        if between {
            assert_no_boarding(&mut core, CommandError::BetweenBodies(id(&line)));
        } else {
            core.command(Command::Board).unwrap();
        }
    }
}

/// What the player cannot do on a ride. What they can is in the tests below.
#[test]
fn what_a_rider_cannot_do_is_refused_and_changes_nothing() {
    for mut at in rides() {
        at.board();
        wait(&mut at.core, 1);
        let flask = id(FLASK);
        let here = at.core.player().position.clone();
        let market = id(&format!("{HOME}/market"));
        for command in [
            Command::Teleport { to: here.clone() },
            Command::Take {
                item: flask.clone(),
            },
            Command::Drop {
                item: flask.clone(),
            },
            Command::ConsultNarrator { market },
            Command::UseAnomaly,
            Command::BuyTicket {
                line: at.line.clone(),
                to: at.to.clone(),
            },
            Command::Board,
            Command::TakeOff,
            // These rides are shorter than a sleep.
            Command::Sleep {
                duration: LEAST_SLEEP,
            },
        ] {
            assert_refused(&mut at.core, command, CommandError::Riding);
        }
        let duration = GameTime(1);
        let short = Command::Sleep { duration };
        assert_refused(&mut at.core, short, CommandError::SleepTooShort);
        assert_eq!(at.core.throw(flask, 0.0, 0.0), Err(CommandError::Riding));
        // A ride is on foot.
        let body = id(MOON);
        assert_refused(
            &mut at.core,
            Command::JumpTo { body },
            CommandError::NotAboard,
        );
        let site = id(STOPS[0]);
        assert_refused(
            &mut at.core,
            Command::Land { site },
            CommandError::NotAboard,
        );
    }
}

#[test]
fn a_trip_asked_on_a_ride_is_planned_from_the_vehicle() {
    for (mut rides_, mut walks) in rides().into_iter().zip(rides()) {
        rides_.board();
        let left = rides_.left();
        wait(&mut rides_.core, left / 2);
        let now = rides_.core.time().0;
        wait(&mut walks.core, now);
        let here = rides_.core.player().position.clone();
        go_to(&mut walks.core, here);
        let to = rides_.to.clone();
        assert_eq!(rides_.core.trip(&to), walks.core.trip(&to), "{to}");
    }
}

/// The ride and the ticket of the demo, with a flask of water taken at the start.
fn with_flask(mut at: At) -> At {
    let flask = entity(&at.core, &id(FLASK)).unwrap().position;
    go_to(&mut at.core, flask);
    at.core.command(Command::Take { item: id(FLASK) }).unwrap();
    stand_at(&mut at.core, at.from.as_str());
    at
}

#[test]
fn a_rider_uses_what_they_carry_and_what_they_threw_before_comes_down() {
    for at in rides() {
        let mut at = with_flask(at);
        at.board();
        let item = id(FLASK);
        at.core.command(Command::Use { item }).unwrap();
        at.assert_saved();
    }
    for at in rides() {
        let mut at = with_flask(at);
        at.wait_for(|_, _| true);
        at.core.throw(id(FLASK), 0.0, 0.5).unwrap();
        at.board();
        let landed = Event::ItemLanded { item: id(FLASK) };
        let events: Vec<_> = (0..1_000).flat_map(|_| at.core.step().unwrap()).collect();
        assert_eq!(events, [landed]);
        at.assert_rides_along();
        at.assert_saved();
    }
}

#[test]
fn a_wait_over_the_arrival_is_split_there() {
    for past in [0, 1, HOUR] {
        for mut at in rides() {
            wait(&mut at.core, 1);
            at.board();
            let (boarded, left) = (at.core.time().0, at.left());
            let seq = at.core.facts().len();
            let duration = GameTime(left + past);
            let events = at.core.command(Command::Wait { duration }).unwrap();

            let arrival = boarded + left;
            let mut expected = vec![(boarded, waited(left)), (arrival, PlayerFact::Arrived)];
            if past > 0 {
                expected.push((arrival, waited(past)));
            }
            assert_eq!(facts_from(&at.core, seq), expected, "{} {past}", at.line);
            let to = Event::Arrived { to: at.to.clone() };
            let now = GameTime(arrival + past);
            let found: Vec<_> = events
                .into_iter()
                .filter(|e| !matches!(e, Event::DemandShifted { .. }))
                .collect();
            assert_eq!(found, [to, Event::TimePassed { now }]);
            at.assert_arrived();
            assert_eq!(at.core.time(), now);
            at.assert_saved();
        }
    }
    // One unit before the arrival the ride goes on.
    for mut at in rides() {
        at.board();
        let left = at.left();
        wait(&mut at.core, left - 1);
        at.assert_rides_along();
        at.assert_saved();
        wait(&mut at.core, 1);
        at.assert_arrived();
        at.assert_saved();
    }
}

/// The ride from the first stop to the third takes an hour, from a whole hour to the next.
#[test]
fn the_ticks_of_an_hour_come_before_the_arrival_at_it() {
    let mut at = authored();
    wait(&mut at.core, 1);
    at.board();
    let arrival = at.core.ride().unwrap().arrival;
    assert_eq!(arrival.0 % HOUR, 0);
    let left = at.left();
    wait(&mut at.core, left + 1);
    let facts = at.core.facts().iter();
    let at_arrival: Vec<_> = facts
        .filter(|fact| fact.time() == arrival)
        .map(|fact| fact.kind().clone())
        .collect();
    assert!(
        matches!(
            at_arrival[..],
            [
                FactKind::Macro(_),
                FactKind::Player(PlayerFact::Arrived),
                FactKind::Player(PlayerFact::Waited { .. })
            ]
        ),
        "{at_arrival:?}"
    );
    at.assert_saved();
}

/// Steps until a command commits them, and gives their events.
fn steps(core: &mut Core, count: u64) -> Vec<Event> {
    (0..count).flat_map(|_| core.step().unwrap()).collect()
}

#[test]
fn a_live_step_on_a_ride_only_passes_time_and_moves_the_player_with_the_vehicle() {
    for mut at in rides() {
        at.board();
        let (start, seq) = (at.core.time().0, at.core.facts().len());
        at.core.set_move_input([0.0, 1.0], 0.0);
        at.core.jump();
        for count in 1..=200 {
            assert_eq!(at.core.step(), Ok(vec![]));
            assert_eq!(at.core.time().0, start + count * STEP);
            at.assert_rides_along();
        }
        at.assert_saved();
        // A command commits the steps: a wait and no move.
        wait(&mut at.core, 1);
        assert_eq!(facts_from(&at.core, seq), [(start, waited(200 * STEP + 1))]);
        at.assert_saved();
    }
}

#[test]
fn a_live_step_on_a_ride_passes_a_whole_hour() {
    // A ride of an hour from a whole hour has none on its way, so the legs here are longer.
    let slow = line_text(PLANET, "slow", &STOPS[..3], [45, 1, 2]);
    let slow = shop(Some(1_000), &slow);
    let [from, next, to] = [STOPS[0], STOPS[1], STOPS[2]];
    let slow = ticket_at(slow, &on_planet("slow"), from, next, to, 2);
    for mut at in [slow, generated()] {
        // A ride that is under way at a whole hour.
        at.wait_for(|from, to| from / HOUR < (to - 1) / HOUR);
        at.board();
        let start = at.core.time().0;
        let hour = (start / HOUR + 1) * HOUR;
        wait(&mut at.core, hour - start - 10);
        let macros = |core: &Core| {
            let facts = core.facts().iter();
            facts
                .filter(|fact| matches!(fact.kind(), FactKind::Macro(_)) && fact.time().0 == hour)
                .count()
        };
        assert_eq!(macros(&at.core), 0);
        let seq = at.core.facts().len();
        steps(&mut at.core, 1);
        assert_eq!(macros(&at.core), 1, "{}", at.line);
        // The wait of the step is one with the wait before it, and no move is behind it.
        let joined = (start, waited(hour - start - 10 + STEP));
        assert_eq!(facts_from(&at.core, seq - 1), [joined], "{}", at.line);
        at.assert_rides_along();
        at.assert_saved();
    }
}

/// The log is that of a wait, with the arrival at the time of the timetable.
#[test]
fn a_live_step_that_passes_the_arrival_makes_it() {
    // By how much the steps reach past the arrival.
    for past in [0, 14, STEP - 1] {
        for (mut at, mut waits) in rides().into_iter().zip(rides()) {
            at.board();
            waits.board();
            let left = at.left();
            let arrival = at.core.time().0 + left;
            // Not on a whole hour, which would make a step commit by itself.
            wait(&mut at.core, left - (STEP - past) - STEP);
            steps(&mut at.core, 1);
            at.assert_rides_along();
            let seq = at.core.facts().len();
            let events = steps(&mut at.core, 1);
            assert!(
                events.contains(&Event::Arrived { to: at.to.clone() }),
                "{} {past}: {events:?}",
                at.line
            );
            assert_eq!(at.core.time().0, arrival + past);
            let mut expected = vec![(arrival, PlayerFact::Arrived)];
            if past > 0 {
                expected.push((arrival, waited(past)));
            }
            let facts = facts_from(&at.core, seq);
            assert!(facts.ends_with(&expected), "{}: {facts:?}", at.line);
            at.assert_arrived();
            at.assert_saved();
            // The same two waits as the commits of the steps make.
            wait(&mut waits.core, left - (STEP - past) - STEP);
            wait(&mut waits.core, 2 * STEP);
            assert_eq!(at.core.facts(), waits.core.facts());
            assert_eq!(at.core.state_hash(), waits.core.state_hash());
        }
    }
}

/// One step reaches the arrival and a whole hour. The authored ride arrives on the hour.
#[test]
fn a_live_step_passes_an_hour_and_the_arrival_at_once() {
    for mut at in rides() {
        // The step goes from 10 units before the arrival to 14 after, over an hour.
        at.wait_for(|_, to| (to + 14) / HOUR > (to - 10) / HOUR);
        at.board();
        let left = at.left();
        let arrival = at.core.time().0 + left;
        wait(&mut at.core, left - 10);
        let seq = at.core.facts().len();
        let events = steps(&mut at.core, 1);
        assert!(events.contains(&Event::Arrived { to: at.to.clone() }));
        let hour = (arrival + 14) / HOUR * HOUR;
        // Without the wait up to the step, which a tick may have left apart.
        let found: Vec<_> = at.core.facts()[seq..]
            .iter()
            .filter(|fact| fact.time().0 >= hour.min(arrival))
            .map(|fact| match fact.kind() {
                FactKind::Player(kind) => (fact.time().0, Some(kind.clone())),
                _ => (fact.time().0, None),
            })
            .collect();
        let tick = (hour, None);
        let arrived = [
            (arrival, Some(PlayerFact::Arrived)),
            (arrival, Some(waited(14))),
        ];
        let expected = if hour <= arrival {
            [[tick].as_slice(), &arrived].concat()
        } else {
            [arrived.as_slice(), &[tick]].concat()
        };
        assert_eq!(found, expected, "{}", at.line);
        at.assert_arrived();
        at.assert_saved();
    }
}

/// A sleep right after the arrival, with the wait up to it cut there, or ending there.
#[test]
fn a_player_sleeps_after_a_ride() {
    for past in [0, 1] {
        for mut at in rides() {
            at.board();
            let left = at.left();
            wait(&mut at.core, left + past);
            let duration = LEAST_SLEEP;
            at.core.command(Command::Sleep { duration }).unwrap();
            assert_eq!(facts_from(&at.core, 0).pop().unwrap().1, PlayerFact::Slept);
            at.assert_saved();
        }
    }
}

/// Ten hours a leg, and one vehicle.
fn night() -> String {
    line_text(PLANET, "night", &STOPS[..2], [600, 1, 1_000])
}

/// A generated line of the demo's planet whose ride is longer than a sleep.
const LONG_LINE: &str = "gen:/corrowan/dassery/tannerow/line-4";

/// Rides that are long enough for a sleep: on a line of a pack, and on a generated one.
fn long_rides() -> [At; 2] {
    let core = shop(Some(10), &night());
    let to = STOPS[1];
    let authored = ticket_at(core, &on_planet("night"), STOPS[0], to, to, 1);
    let core = shop(Some(1_000_000), "");
    let stops = core.line(&id(LONG_LINE)).unwrap().stops;
    let [from, to] = [stops[0].as_str(), stops[1].as_str()];
    let generated = ticket_at(core, LONG_LINE, from, to, to, 1);
    [authored, generated]
}

/// Sleeps on the ride, asking for `asked`, and checks that the player slept for `slept` in their
/// seat, and that a load and a replay give this.
fn sleep_on(at: &mut At, asked: u64, slept: u64) {
    let woken = at.core.time().0 + slept;
    let duration = GameTime(asked);
    let events = at.core.command(Command::Sleep { duration }).unwrap();
    let now = GameTime(woken);
    assert_eq!(events, [Event::TimePassed { now }], "{asked} {}", at.line);
    assert_eq!(at.core.time(), now);
    let last = facts_from(&at.core, 0).pop();
    assert_eq!(last, Some((woken, PlayerFact::Slept)));
    assert_eq!(at.core.condition().fatigue, 0);
    at.assert_rides_along();
    at.assert_saved();
}

#[test]
fn a_sleep_on_a_ride_that_ends_before_the_arrival_is_as_long_as_asked() {
    for mut at in long_rides() {
        at.board();
        let boarded = at.core.time().0;
        wait(&mut at.core, 1);
        sleep_on(&mut at, LEAST_SLEEP.0, LEAST_SLEEP.0);
        // The wait before the sleep is one fact with its wait, behind the boarding.
        let facts = facts_from(&at.core, 0);
        let [.., (_, boarding), wait_and_sleep, _] = &facts[..] else {
            panic!("{facts:?}");
        };
        assert!(
            matches!(boarding, PlayerFact::Boarded { .. }),
            "{boarding:?}"
        );
        assert_eq!(*wait_and_sleep, (boarded, waited(1 + LEAST_SLEEP.0)));
        let left = at.left();
        wait(&mut at.core, left);
        at.assert_arrived();
        at.assert_saved();
    }
}

/// The player wakes in their seat, and the next wait or live step makes the arrival.
#[test]
fn a_sleep_on_a_ride_ends_just_before_the_arrival() {
    for ask in 0..6 {
        for steps_there in [false, true] {
            for mut at in long_rides() {
                at.board();
                let left = at.left();
                let asked = [
                    left - 2,
                    left - 1,
                    left,
                    MOST_WAIT_UNITS,
                    MOST_WAIT_UNITS + 1,
                    u64::MAX,
                ][ask];
                sleep_on(&mut at, asked, asked.min(left - 1));
                let events = if steps_there {
                    steps(&mut at.core, 1)
                } else {
                    let duration = GameTime(2);
                    at.core.command(Command::Wait { duration }).unwrap()
                };
                let to = at.to.clone();
                assert!(events.contains(&Event::Arrived { to }), "{events:?}");
                at.assert_arrived();
                at.assert_saved();
            }
        }
    }
}

#[test]
fn a_sleep_on_a_ride_needs_the_shortest_sleep_before_the_arrival() {
    let too_short = [0, 1, LEAST_SLEEP.0 - 1];
    let refused = |at: &mut At, asked: u64, error: CommandError| {
        let duration = GameTime(asked);
        assert_refused(&mut at.core, Command::Sleep { duration }, error);
    };
    // The shortest sleep and one time unit are left, and one unit less.
    for mut at in long_rides() {
        at.board();
        let left = at.left();
        wait(&mut at.core, left - LEAST_SLEEP.0 - 1);
        for asked in too_short {
            refused(&mut at, asked, CommandError::SleepTooShort);
        }
        sleep_on(&mut at, LEAST_SLEEP.0, LEAST_SLEEP.0);
    }
    for mut at in long_rides() {
        at.board();
        let left = at.left();
        wait(&mut at.core, left - LEAST_SLEEP.0);
        for asked in [
            LEAST_SLEEP.0,
            LEAST_SLEEP.0 + 1,
            MOST_WAIT_UNITS + 1,
            u64::MAX,
        ] {
            refused(&mut at, asked, CommandError::Riding);
        }
        for asked in too_short {
            refused(&mut at, asked, CommandError::SleepTooShort);
        }
        at.assert_saved();
    }
}

/// The demo's planet and its sites, with these values of its environment, and a building over
/// each of the first and third stop.
fn harmful(environment: &str) -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let places = std::fs::read_to_string(root.join("packs/demo/records/places.toml")).unwrap();
    let gm = "gm = 9.7e13\n";
    assert!(places.contains(gm));
    let places = places.replace(gm, &format!("{gm}{environment}\n"));
    let huts: String = [STOPS[0], STOPS[2]]
        .map(|stop| {
            format!(
                "[[building]]\nid = '{stop}/hut'\nkind = 'workshop'\nposition = [0.0, 0.0]\n\
                 footprint = [30.0, 30.0]\n"
            )
        })
        .concat();
    // And a leg of an hour, whose arrival is on a whole hour.
    let slow = line_text(PLANET, "slow", &STOPS[..2], [60, 2, 1]);
    let text = format!("{places}{}{huts}{}{slow}{}", sites(), tram(), night());
    let path = root.join("settings/demo/setting.toml");
    let setting = Setting::load_with_text(&path, "demo", "records/places.toml", &text);
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// An environment in which the radiation takes this many points of health in an hour, and nothing
/// else harms.
fn radiation(points: u32) -> Setting {
    let sieverts = f64::from(points + 1) * 1.0e-5;
    harmful(&format!(
        "environment.pressure = 101_325.0\nenvironment.oxygen = 0.21\n\
         environment.temperature = 280.0\nenvironment.radiation = {sieverts:e}\n\
         environment.toxicity = 0.0"
    ))
}

/// The two rides in a game of this setting, each with a player who has taken no harm yet: in
/// the building at the first stop, or for the generated line in the bunkhouse until a vehicle
/// leaves.
fn harmed_rides(setting: &Setting) -> [At; 2] {
    let game = || Core::new_game(setting.clone(), SEED).unwrap();
    let mut core = game();
    stand_at(&mut core, STOPS[0]);
    let line = on_planet("tram");
    let authored = ticket_at(core, &line, STOPS[0], STOPS[1], STOPS[2], 2);
    assert_eq!(authored.core.condition().radiation, 0);

    let mut core = game();
    stand_at(&mut core, BUNKHOUSE);
    let line = generated_line(&core, &id(PLANET)).unwrap();
    let stops = core.line(&line).unwrap().stops;
    let capacity = core.line(&line).unwrap().capacity;
    let departures = core.departures(&stops[0], 1000).into_iter();
    let mut towards = departures.filter(|it| it.line == line && it.to == stops[1]);
    let time = towards.find(|it| it.seats_taken < capacity).unwrap().time.0;
    if time > 0 {
        wait(&mut core, time);
    }
    let [from, to] = [stops[0].as_str(), stops[1].as_str()];
    let generated = ticket_at(core, line.as_str(), from, to, to, 1);
    [authored, generated]
}

#[test]
fn a_rider_takes_the_harm_of_the_body_also_in_a_building() {
    let setting = radiation(3);
    for mut at in harmed_rides(&setting) {
        at.board();
        assert_eq!(at.core.condition().radiation, 3, "{}", at.line);
        let left = at.left();
        wait(&mut at.core, left);
        at.assert_arrived();
        at.assert_saved();
    }
    // The vehicle stands in the building at both ends of the authored line.
    let [mut at, _] = harmed_rides(&setting);
    at.board();
    at.assert_rides_along();
    assert_eq!(at.core.condition().radiation, 3);
    let left = at.left();
    wait(&mut at.core, left);
    assert_eq!(at.core.condition().radiation, 0);
}

/// Stepping and waiting over the arrival harm the same.
#[test]
fn a_ride_harms_the_same_whether_the_player_waits_or_steps() {
    let setting = radiation(3);
    for past in [0, 14] {
        for (mut waits, mut steps_) in harmed_rides(&setting)
            .into_iter()
            .zip(harmed_rides(&setting))
        {
            waits.board();
            steps_.board();
            let left = waits.left();
            wait(&mut waits.core, left + past - 10 * STEP);
            wait(&mut waits.core, 10 * STEP);
            wait(&mut steps_.core, left + past - 10 * STEP);
            steps(&mut steps_.core, 10);
            steps_.assert_arrived();
            assert_eq!(steps_.core.time(), waits.core.time());
            assert_eq!(steps_.core.condition(), waits.core.condition());
            assert_eq!(steps_.core.facts(), waits.core.facts());
            steps_.assert_saved();
        }
    }
}

#[test]
fn a_death_on_the_way_makes_no_arrival() {
    // Health lasts 36 game seconds.
    for mut at in harmed_rides(&radiation(10_000)) {
        let seq = at.core.facts().len();
        at.board();
        let left = at.left();
        wait(&mut at.core, left + HOUR);
        assert!(at.core.condition().dead, "{}", at.line);
        assert!(at.core.ride().is_some());
        at.assert_rides_along();
        let facts = facts_from(&at.core, seq);
        assert!(
            facts.iter().all(|(_, kind)| *kind != PlayerFact::Arrived),
            "{facts:?}"
        );
        at.assert_saved();
        assert_no_boarding(&mut at.core, CommandError::Dead);
    }
    // At 99 points an hour health lasts as long as the ride, to the unit, and at 98 longer. The
    // vehicle arrives in a building.
    for (points, arrives) in [(99, false), (98, true)] {
        let [mut at, _] = harmed_rides(&radiation(points));
        at.board();
        assert_eq!(at.takes(), HOUR);
        wait(&mut at.core, HOUR + HOUR);
        assert_eq!(at.core.condition().dead, !arrives, "{points}");
        assert_eq!(at.core.ride().is_none(), arrives);
        let arrived = facts_from(&at.core, 0)
            .into_iter()
            .any(|(_, kind)| kind == PlayerFact::Arrived);
        assert_eq!(arrived, arrives);
        at.assert_saved();
    }
}

/// The harm of the ride would kill them 13 units after the arrival, and the building there
/// protects them from the time of the arrival on, whether they wait or step.
#[test]
fn a_rider_who_arrives_just_in_time_lives_and_the_wait_goes_on() {
    let setting = radiation(98);
    let ride = || {
        let [mut at, _] = harmed_rides(&setting);
        let mut outside = entity(&at.core, &at.from).unwrap().position;
        outside.coordinates[0] += 100.0;
        let inside = at.core.player().position.clone();
        go_to(&mut at.core, outside);
        assert_eq!(at.core.condition().radiation, 98);
        // 98 points an hour for 4,396 units.
        wait(&mut at.core, 4_396);
        go_to(&mut at.core, inside);
        at.board();
        at
    };
    let mut waits = ride();
    let arrival = waits.core.time().0 + waits.left();
    let left = waits.left();
    wait(&mut waits.core, left);
    assert_eq!(waits.core.condition().health, 1);
    wait(&mut waits.core, 2 * HOUR - left);
    assert!(!waits.core.condition().dead);
    assert_eq!(waits.core.time().0, arrival - HOUR + 2 * HOUR);
    waits.assert_arrived();
    waits.assert_saved();
    let mut steps_ = ride();
    wait(&mut steps_.core, HOUR - 10);
    steps(&mut steps_.core, 1);
    assert!(!steps_.core.condition().dead);
    steps_.assert_arrived();
    steps_.assert_saved();
}

/// ADR 0022, E2 and E3: only what is carried protects, and `endured` is written when the harm
/// changes. A suit that was thrown before the boarding is not carried, also in the live step in
/// which it lands and the ride arrives.
#[test]
fn an_item_that_lands_in_the_step_of_the_arrival_protects_nobody() {
    let suit = id("auth:/corrowan/dassery/tannerow/r2-1100-960/site-0/crane-shed/suit");
    let setting = radiation(3);
    // Where the step ends past the arrival, and the line: a ride of the slow one ends on a
    // whole hour, so that the step passes its tick too.
    for (past, slot, hour) in [(0, "tram", false), (14, "tram", false), (0, "slow", true)] {
        // On the ride, with the suit in the air. No building is at the destination.
        let riding = || {
            let mut core = Core::new_game(setting.clone(), SEED).unwrap();
            let place = entity(&core, &suit).unwrap().position;
            go_to(&mut core, place);
            core.command(Command::Take { item: suit.clone() }).unwrap();
            let line = on_planet(slot);
            let mut at = ticket_at(core, &line, STOPS[0], STOPS[1], STOPS[1], 1);
            at.wait_for(|_, _| true);
            at.core.throw(suit.clone(), 0.0, 0.5).unwrap();
            at.board();
            assert_eq!(at.core.condition().radiation, 3);
            at
        };
        let landed = Event::ItemLanded { item: suit.clone() };
        let mut probe = riding();
        let mut flies = 1;
        while !probe.core.step().unwrap().contains(&landed) {
            flies += 1;
        }

        let mut waits = riding();
        let boarded = waits.core.facts().len();
        let left = waits.left();
        wait(&mut waits.core, left + past);
        waits.assert_arrived();

        let mut steps_ = riding();
        let left = steps_.left();
        wait(&mut steps_.core, left + past - flies * STEP);
        steps(&mut steps_.core, flies - 1);
        let before = steps_.core.time().0;
        let events = steps_.core.step().unwrap();
        let to = steps_.to.clone();
        assert_eq!(events, [Event::Arrived { to }, landed.clone()]);
        assert_eq!(before / HOUR < steps_.core.time().0 / HOUR, hour);
        assert_eq!(steps_.core.time(), waits.core.time());

        // The arrival, what is left of the step, and then the landing: no `endured`.
        let facts = facts_from(&steps_.core, boarded);
        let arrived = facts.iter().position(|(_, f)| *f == PlayerFact::Arrived);
        let behind: Vec<_> = facts[arrived.unwrap() + 1..]
            .iter()
            .map(|(_, f)| f)
            .collect();
        let rest = PlayerFact::Waited {
            duration: GameTime(past),
        };
        match behind[..] {
            [PlayerFact::Threw { .. }] => assert_eq!(past, 0),
            [waited, PlayerFact::Threw { .. }] => assert_eq!(*waited, rest),
            _ => panic!("{past} {hour}: {facts:?}"),
        }
        let harm = |core: &Core| {
            let mut facts = facts_from(core, 0);
            facts.retain(|(_, fact)| matches!(fact, PlayerFact::Endured { .. }));
            facts
        };
        assert_eq!(harm(&steps_.core), harm(&waits.core), "{past} {hour}");
        assert_eq!(steps_.core.condition(), waits.core.condition());
        assert!(steps_.core.player().carried.is_empty());
        steps_.assert_saved();
        // A save has an item in the air as carried, so this one comes down first.
        assert_eq!(steps(&mut waits.core, flies), std::slice::from_ref(&landed));
        waits.assert_saved();
    }
}

/// The long rides in a game of this setting, each with a player who has taken no harm yet.
fn harmed_long_rides(setting: &Setting) -> [At; 2] {
    let game = || Core::new_game(setting.clone(), SEED).unwrap();
    let mut core = game();
    stand_at(&mut core, STOPS[0]);
    let to = STOPS[1];
    let authored = ticket_at(core, &on_planet("night"), STOPS[0], to, to, 1);

    let mut core = game();
    stand_at(&mut core, BUNKHOUSE);
    let line = id(LONG_LINE);
    let stops = core.line(&line).unwrap().stops;
    let capacity = core.line(&line).unwrap().capacity;
    let departures = core.departures(&stops[0], 1000).into_iter();
    let mut towards = departures.filter(|it| it.line == line && it.to == stops[1]);
    let time = towards.find(|it| it.seats_taken < capacity).unwrap().time.0;
    if time > 0 {
        wait(&mut core, time);
    }
    let [from, to] = [stops[0].as_str(), stops[1].as_str()];
    let generated = ticket_at(core, LONG_LINE, from, to, to, 1);
    [authored, generated]
}

/// A sleep on a ride takes the harm of the ride, and one that death cuts is no sleep, also where
/// the wait was long enough for one.
#[test]
fn a_death_in_a_sleep_on_a_ride_writes_no_sleep() {
    for (points, dies) in [(3, false), (15, true)] {
        for mut at in harmed_long_rides(&radiation(points)) {
            at.board();
            assert_eq!(at.core.condition().radiation, points, "{}", at.line);
            let (boarded, left) = (at.core.time().0, at.left());
            let seq = at.core.facts().len();
            let duration = GameTime(MOST_WAIT_UNITS);
            let events = at.core.command(Command::Sleep { duration }).unwrap();
            let now = at.core.time();
            assert_eq!(events, [Event::TimePassed { now }]);
            assert_eq!(at.core.condition().dead, dies);
            let slept = now.0 - boarded;
            assert!(slept > LEAST_SLEEP.0, "{slept}");
            let mut expected = vec![(boarded, waited(slept))];
            if dies {
                assert!(slept < left - 1, "{slept} {left}");
            } else {
                assert_eq!(slept, left - 1);
                expected.push((now.0, PlayerFact::Slept));
            }
            assert_eq!(facts_from(&at.core, seq), expected);
            at.assert_rides_along();
            at.assert_saved();
        }
    }
}

/// As before any wait: here the packs have changed during the ride.
#[test]
fn a_sleep_on_a_ride_writes_a_changed_harm_first() {
    let [mut at, _] = harmed_long_rides(&radiation(3));
    at.board();
    let save = at.core.save().unwrap();
    at.core = Core::load(radiation(7), &save).unwrap().0;
    let duration = LEAST_SLEEP;
    at.core.command(Command::Sleep { duration }).unwrap();
    // It takes the place of the one that boarding wrote, as at the tail of any log.
    let facts = facts_from(&at.core, 0);
    assert!(
        matches!(
            facts[..],
            [
                ..,
                (_, PlayerFact::Boarded { .. }),
                (_, PlayerFact::Endured { radiation: 7, .. }),
                (_, PlayerFact::Waited { .. }),
                (_, PlayerFact::Slept)
            ]
        ),
        "{facts:?}"
    );
    at.assert_saved();
}

/// A8 of #293.
#[test]
fn a_death_in_the_wait_boards_nothing() {
    // Health lasts 2,160 time units, so that the departure has to come sooner.
    let setting = radiation(10_000);
    let mut core = Core::new_game(setting, SEED).unwrap();
    // No building is at the second stop.
    stand_at(&mut core, STOPS[1]);
    buy(&mut core, &on_planet("tram"), STOPS[2]).unwrap();
    let found = core.boarding();
    assert_eq!(found.map(|b| b.departure.time.0 > 2_160), Ok(true));
    let events = core.command(Command::Board).unwrap();
    assert!(
        matches!(events[..], [Event::TimePassed { .. }]),
        "{events:?}"
    );
    assert!(core.condition().dead);
    assert_eq!(core.ride(), None);
    assert!(core.ticket().is_some());
    assert_eq!(core.time().0, 2_160);
    assert_saved(&core);
}

/// A provider that takes every request and never answers.
struct Silent;

impl Provider for Silent {
    fn submit(&mut self, _: Request) -> Result<(), String> {
        Ok(())
    }

    fn poll(&mut self) -> Option<Answer> {
        None
    }
}

/// Answers each request with an error.
struct Broken(Option<u64>);

impl Provider for Broken {
    fn submit(&mut self, request: Request) -> Result<(), String> {
        self.0 = Some(request.consult);
        Ok(())
    }

    fn poll(&mut self) -> Option<Answer> {
        let result = Err("no".to_owned());
        self.0.take().map(|consult| Answer { consult, result })
    }
}

#[test]
fn a_consult_gets_its_answer_on_a_ride() {
    let line = line_text(PLANET, "short", &[HOME, STOPS[0]], [40, 1, 1_000]);
    let mut core = shop(Some(1_000), &line);
    core.set_provider(Some(Box::new(Broken(None))));
    stand_at(&mut core, HOME);
    let market = id(&format!("{HOME}/market"));
    core.command(Command::ConsultNarrator { market }).unwrap();
    buy(&mut core, &on_planet("short"), STOPS[0]).unwrap();
    core.command(Command::Board).unwrap();
    steps(&mut core, 10);
    let events = core.pump();
    assert!(
        matches!(events[..], [Event::DemandShifted { .. }]),
        "{events:?}"
    );
    assert!(core.ride().is_some());
    assert_saved(&core);
}

/// Answers each request with a shift of the market at this stop.
struct Says(&'static str, Option<u64>);

impl Provider for Says {
    fn submit(&mut self, request: Request) -> Result<(), String> {
        self.1 = Some(request.consult);
        Ok(())
    }

    fn poll(&mut self) -> Option<Answer> {
        let market = format!("{}/market", self.0);
        let result = format!(r#"{{"market":"{market}","percent":5,"text":"News."}}"#);
        let result = Ok(result);
        self.1.take().map(|consult| Answer { consult, result })
    }
}

/// An answer comes in a `pump`, and no `pump` is between a wait that reaches the arrival and the
/// `arrived` of that. So a log with a shift there is of no game.
#[test]
fn a_shift_between_the_wait_and_the_arrival_is_refused_by_a_load_and_a_replay() {
    let line = line_text(PLANET, "short", &[HOME, STOPS[0]], [5, 1, 1_000]);
    let mut core = shop(Some(1_000), &line);
    core.set_provider(Some(Box::new(Says(HOME, None))));
    stand_at(&mut core, HOME);
    let market = id(&format!("{HOME}/market"));
    core.command(Command::ConsultNarrator { market }).unwrap();
    buy(&mut core, &on_planet("short"), STOPS[0]).unwrap();
    core.command(Command::Board).unwrap();
    let left = core.ride().unwrap().arrival.0 - core.time().0;
    wait(&mut core, left);
    let events = core.pump();
    assert!(
        matches!(events[..], [Event::DemandShifted { .. }]),
        "{events:?}"
    );
    assert_saved(&core);

    // The shift before the arrival, at the same time, with the numbers of their places.
    let mut facts = core.facts().to_vec();
    let last = facts.len() - 1;
    let FactKind::Macro(MacroFact::NarratorShift(shift)) = facts[last].kind().clone() else {
        panic!("{facts:?}");
    };
    let (seq, time) = (facts[last - 1].seq(), facts[last].time());
    facts[last - 1] = Fact::by_narrator(seq, time, shift);
    facts[last] = Fact::by_player(seq + 1, time, PlayerFact::Arrived);
    let replayed = Core::replay(core.setting().clone(), SEED, &facts).map(drop);
    assert_eq!(replayed, Err(ReplayError::Fact { seq }));

    let save = String::from_utf8(core.save().unwrap()).unwrap();
    let mut lines: Vec<_> = save.lines().map(str::to_owned).collect();
    let end = lines.len() - 1;
    let numbered = |line: &str, was: u64, now: u64| {
        line.replacen(&format!("\"seq\":{was},"), &format!("\"seq\":{now},"), 1)
    };
    let (arrived, shifted) = (
        numbered(&lines[end - 1], seq, seq + 1),
        numbered(&lines[end], seq + 1, seq),
    );
    (lines[end - 1], lines[end]) = (shifted, arrived);
    let loaded = Core::load(core.setting().clone(), (lines.join("\n") + "\n").as_bytes());
    match loaded.map(drop) {
        Err(LoadError::Line { line, .. }) => assert_eq!(line, end),
        other => panic!("{other:?}: {lines:#?}"),
    }
}

/// A consult is open when the player boards, and its deadline falls in the wait that arrives:
/// after the arrival of a ride of 5 minutes, at that of 10, and before that of 40.
#[test]
fn an_open_consult_ends_at_its_deadline_on_a_ride() {
    for minutes in [5, 10, 40] {
        let short = |slot: &str| line_text(PLANET, slot, &[HOME, STOPS[0]], [minutes, 1, 1_000]);
        let games = [(on_planet("short"), STOPS[0].to_owned()), {
            let core = shop(Some(1_000), "");
            let line = generated_line(&core, &id(PLANET)).unwrap();
            let stops = core.line(&line).unwrap().stops;
            (line.to_string(), stops[1].to_string())
        }];
        for (line, to) in games {
            let mut core = shop(Some(1_000_000), &short("short"));
            core.set_provider(Some(Box::new(Silent)));
            stand_at(&mut core, HOME);
            let market = id(&format!("{HOME}/market"));
            core.command(Command::ConsultNarrator { market }).unwrap();
            let from = core.line(&id(&line)).unwrap().stops[0].to_string();
            if from != HOME {
                stand_at(&mut core, &from);
            }
            buy(&mut core, &line, &to).unwrap();
            core.command(Command::Board).unwrap();
            assert_eq!(core.time().0, 0, "{line}");
            let deadline = 10 * MINUTE;
            let left = core.ride().unwrap().arrival.0;
            wait(&mut core, left.max(deadline) + 1);
            assert_eq!(core.ride(), None);
            let facts = core.facts().iter();
            let order: Vec<_> = facts
                .filter_map(|fact| match fact.kind() {
                    FactKind::Player(PlayerFact::Arrived) => Some(("arrived", fact.time().0)),
                    FactKind::Macro(MacroFact::FallbackShift(_)) => {
                        Some(("fallback", fact.time().0))
                    }
                    _ => None,
                })
                .collect();
            let mut expected = [("arrived", left), ("fallback", deadline)];
            expected.sort_by_key(|(name, time)| (*time, *name == "arrived"));
            assert_eq!(order, expected, "{line} {minutes}");
            assert_saved(&core);
        }
    }
}

/// From the first stop to the second of the margin line and of a generated line, the planner takes
/// the departure that `Board` would.
#[test]
fn a_trip_takes_the_departure_that_board_would() {
    for at in rides() {
        // Far enough that no walk is faster.
        let margin = (MARGIN_LINE.to_owned(), HOME.to_owned());
        let line = at.line.clone();
        let generated = (line.to_string(), at.from.to_string());
        let (line, from) = if line.as_str().starts_with("gen:") {
            generated
        } else {
            margin
        };
        let mut core = shop(Some(1_000_000), "");
        let stops = core.line(&id(&line)).unwrap().stops;
        let to = stops[1].to_string();
        assert_eq!(stops[0].to_string(), from);
        stand_at(&mut core, &from);
        buy(&mut core, &line, &to).unwrap();
        for units in (0..40).map(|k| 1 + k * 7 * MINUTE) {
            wait(&mut core, units);
            let departure = core.boarding().unwrap().departure.time;
            let trip = core.trip(&id(&to)).unwrap();
            let [leg] = &trip.legs[..] else {
                panic!("{trip:?}");
            };
            assert_eq!(leg.line, Some(id(&line)));
            assert_eq!(leg.departure, departure);
        }
    }
}

/// What a player does on the way.
#[derive(Clone, Copy, Debug)]
enum Way {
    Board,
    Wait(u64),
    Step(u64),
}

fn any_way() -> impl Strategy<Value = Way> {
    prop_oneof![
        Just(Way::Board),
        (0..3 * HOUR).prop_map(Way::Wait),
        (1..300_u64).prop_map(Way::Step),
    ]
}

fn go_the_way(core: &mut Core, way: &[Way]) {
    for way in way {
        match *way {
            Way::Board => {
                let _ = core.command(Command::Board);
            }
            Way::Wait(units) => wait(core, units),
            Way::Step(count) => {
                steps(core, count);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A2 of #293. `a` and `b` are zero, within the ride and past it.
    #[test]
    fn two_waits_on_a_ride_end_where_one_of_both_ends(
        start in 0..3 * DAY,
        a in 0..2 * HOUR,
        b in 0..2 * HOUR,
    ) {
        for (mut two, mut one) in rides().into_iter().zip(rides()) {
            for at in [&mut two, &mut one] {
                wait(&mut at.core, start);
                at.board();
            }
            wait(&mut two.core, a);
            wait(&mut two.core, b);
            wait(&mut one.core, a + b);
            prop_assert_eq!(two.core.state_hash(), one.core.state_hash());
            prop_assert_eq!(two.core.player(), one.core.player());
            prop_assert_eq!(two.core.ride(), one.core.ride());
            prop_assert_eq!(two.core.time(), one.core.time());
            prop_assert_eq!(two.core.condition(), one.core.condition());
        }
    }

    /// A3 of #293.
    #[test]
    fn a_replay_of_a_log_with_a_ride_gives_the_same_state(
        way in proptest::collection::vec(any_way(), 0..8),
        throws in any::<bool>(),
    ) {
        for mut at in rides() {
            if throws {
                at = with_flask(at);
                at.core.throw(id(FLASK), 0.0, 0.5).unwrap();
            }
            at.board();
            go_the_way(&mut at.core, &way);
            if throws {
                // A save has an item in the air as carried, so it comes down first.
                steps(&mut at.core, 1_000);
            }
            at.assert_saved();
        }
    }

    /// A6 of #293.
    #[test]
    fn waiting_to_the_departure_and_boarding_is_as_boarding_alone(start in 0..3 * DAY) {
        for (mut alone, mut waits) in rides().into_iter().zip(rides()) {
            wait(&mut alone.core, start);
            wait(&mut waits.core, start);
            alone.board();
            let departure = waits.core.boarding().unwrap().departure.time.0;
            let now = waits.core.time().0;
            if departure > now {
                wait(&mut waits.core, departure - now);
            }
            waits.board();
            prop_assert_eq!(alone.core.facts(), waits.core.facts());
            prop_assert_eq!(alone.core.state_hash(), waits.core.state_hash());
        }
    }
}

// -- suspended lines ------------------------------------------------------------

/// The line `slot` on the planet, and with it a market that supplies it and is dry from the tick
/// of the hour `hour` on, or of the first hour for 0.
fn running_out(line: &str, hour: u32) -> String {
    let market = format!("{}/market", STOPS[0]);
    format!(
        "{line}supplied_by = '{market}'\n[[market]]\nid = '{market}'\ngood = 'cell'\n\
         stock = {hour}\ntarget_stock = 1\ncapacity = 100\nproduction_per_tick = 0\n\
         consumption_per_tick = 1\nbase_price = 1\nmin_price = 1\nmax_price = 1\n"
    )
}

/// A market that no tick changes has the stock that it starts with.
#[test]
fn a_line_whose_market_no_tick_changes_runs_by_the_stock_that_it_starts_with() {
    let line = line_text(PLANET, "loop", &STOPS[..2], [30, 1, 40]);
    // It makes what it uses, at one price.
    let made = "production_per_tick = 1\n";
    let mut core = game(&running_out(&line, 1).replace("production_per_tick = 0\n", made));
    wait(&mut core, 3 * GameTime::HOUR.0);
    assert_eq!(core.departures(&id(STOPS[0]), 1).len(), 1);
    let lines = |fact: &Fact| matches!(fact.kind(), FactKind::Macro(MacroFact::Lines(_)));
    assert!(!core.facts().iter().any(lines), "{:?}", core.facts());
}

proptest! {
    // Each case makes two games of the demo.
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// What a suspended line does to its vehicles, held against a twin game where no market
    /// supplies the line: a vehicle goes on as there up to the first departure of it from an end
    /// of the line from the suspension on, and stays where it is then.
    #[test]
    fn a_vehicle_of_a_suspended_line_finishes_its_run_and_stays_at_that_end(
        minutes in prop_oneof![Just(30u32), Just(60), Just(120), 1..=200u32],
        vehicles in 1..=6u32,
        count in 2..=4usize,
        hour in 0..40u32,
        later in 0..100_000_000u64,
    ) {
        let stops = &STOPS[..count];
        let line = line_text(PLANET, "loop", stops, [minutes, vehicles, 40]);
        let since = u64::from(hour.max(1)) * GameTime::HOUR.0;
        let mut running = game(&line);
        let mut stopped = game(&running_out(&line, hour));
        wait(&mut running, since);
        wait(&mut stopped, since);
        let name = format!("{PLANET}/loop");
        let ends = [stops[0], stops[count - 1]];
        for stop in stops {
            prop_assert_eq!(stopped.departures(&id(stop), 10), []);
            prop_assert_eq!(stopped.lines_at(&id(stop)).unwrap().len(), 1);
        }
        let departures: Vec<_> = ends
            .iter()
            .flat_map(|stop| running.departures(&id(stop), 1000))
            .collect();
        for number in 0..vehicles {
            let own = departures.iter().filter(|departure| departure.vehicle == number);
            let stands = own.map(|departure| departure.time.0).min().unwrap();
            let times = [0, since / 2, since, stands.saturating_sub(1), stands, stands + 1];
            for time in times.into_iter().chain([stands + later]) {
                let expected = vehicle(&running, &name, number, time.min(stands));
                prop_assert_eq!(vehicle(&stopped, &name, number, time), expected);
            }
            let standing = vehicle(&stopped, &name, number, stands);
            prop_assert_eq!(standing.part, 0.0);
            prop_assert!(ends.contains(&standing.from.as_str()), "{:?}", standing);
        }
        // Long after, the game still has the line, and each vehicle is an entity at its end of it.
        wait(&mut stopped, later + 100 * GameTime::HOUR.0);
        prop_assert!(stopped.line(&id(&name)).is_some());
        let slot = "gen:/corrowan/dassery/tannerow/loop";
        let listed = stopped.contents(&id(&name)).unwrap();
        prop_assert_eq!(listed.len(), vehicles as usize);
        for number in 0..vehicles {
            let place = vehicle(&stopped, &name, number, stopped.time().0);
            prop_assert_eq!(place.part, 0.0);
            let position = place.position.unwrap();
            let one = id(&format!("{slot}/vehicle-{number}"));
            prop_assert_eq!(&entity(&stopped, &one).unwrap().position, &position);
            stopped.command(Command::Teleport { to: position.clone() }).unwrap();
            let near = stopped.nearby(1.0).unwrap();
            let found = near.iter().find(|found| found.id == one);
            prop_assert_eq!(found.map(|found| &found.position), Some(&position));
        }
    }
}
