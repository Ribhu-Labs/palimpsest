//! The plan of a trip through the public API
//! (`docs/adr/0021-transport-network-and-fast-travel.md`).

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event, MOST_WAIT},
    fact::{Fact, FactKind, Player, Position},
    frame::Frame,
    generators::GeneratorSet,
    lookup::{EntityKind, within},
    narrator::FakeProvider,
    path_id::{Layer, PathId},
    region::Region,
    setting::Setting,
    transport::{Departure, STOP_REACH, Ticket},
    trip::{MOST_STOPS, MOST_WAYS, Trip, TripError},
};
use proptest::prelude::*;

const SEED: u64 = 7;
const SYSTEM: &str = "auth:/corrowan/dassery";
/// A body of the test: one region on each face, no `gm`, so a walk is at 4 m/s.
const BALL: &str = "auth:/corrowan/dassery/ball";
const RADIUS: f64 = 1_000_000.0;
/// Game time units of a game minute.
const MINUTE: u64 = 60 * GameTime::SECOND.0;
/// Game time units of a metre walked at 4 m/s: a second of motion is 60 live steps of 24 units.
const METRE: u64 = 60 * 24 / 4;
/// More seats than a draw fills in a test.
const ROOM: u32 = u32::MAX;

/// The site of the test with this name.
fn stop(name: &str) -> PathId {
    id(&format!("{BALL}/r0-0-0/{name}"))
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

/// A site this many metres from the middle of face 0 of the ball, along its first axis, and this
/// many across, as far as that is the same there.
fn site(name: &str, along: f64, across: f64) -> String {
    let part = |metres: f64| 0.5 + (metres / RADIUS) / std::f64::consts::FRAC_PI_2;
    format!(
        "[[site]]\nid = '{}'\nname = 'Stop'\nkind = 'wild'\nposition = [{}, {}]\n",
        stop(name),
        part(along),
        part(across)
    )
}

/// A line under the ball between these of its sites. `numbers` are its minutes of a leg, its
/// vehicles, its seats and its fare.
fn line(slot: &str, stops: &[&str], numbers: [u32; 4]) -> String {
    let [minutes, vehicles, capacity, fare] = numbers;
    let stops: Vec<_> = stops.iter().map(|s| format!("'{}'", stop(s))).collect();
    format!(
        "[[line]]\nid = '{BALL}/{slot}'\nname = 'Test line'\nkind = 'bus'\nstops = [{}]\n\
         minutes = {minutes}\nvehicles = {vehicles}\ncapacity = {capacity}\nfare = {fare}\n",
        stops.join(", ")
    )
}

/// The demo with the ball, and these records in place of its lines.
fn demo_with(records: &str) -> Setting {
    demo_with_ball("", records)
}

/// [`demo_with`], with these fields of the ball too.
fn demo_with_ball(fields: &str, records: &str) -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("settings/demo/setting.toml");
    let ball = format!(
        "[[body]]\nid = '{BALL}'\nname = 'Ball'\nkind = 'moon'\nradius = {RADIUS:?}\n\
         region_grid = 1\n{fields}"
    );
    let text = format!("{ball}{records}");
    let setting = Setting::load_with_text(&path, "demo", "records/transport.toml", &text);
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// A game with these records, with the player at the site of the ball with this name.
fn game_at(records: &str, at: &str) -> Core {
    let mut core = Core::new_game(demo_with(records), SEED).unwrap_or_else(|e| panic!("{e}"));
    let to = centre(&core, &stop(at));
    teleport(&mut core, to);
    core
}

fn centre(core: &Core, site: &PathId) -> Position {
    core.entity(site).unwrap().unwrap().position
}

fn teleport(core: &mut Core, to: Position) {
    core.command(Command::Teleport { to }).unwrap();
}

fn wait(core: &mut Core, units: u64) {
    let duration = GameTime(units);
    core.command(Command::Wait { duration }).unwrap();
}

fn trip(core: &Core, to: &str) -> Trip {
    core.trip(&stop(to))
        .unwrap_or_else(|e| panic!("to {to}: {e}"))
}

fn slot(id: &Option<PathId>) -> &str {
    id.as_ref().map_or("", PathId::slot)
}

/// Of each leg: the slots of its line and its ends, and when it starts and ends.
fn legs(trip: &Trip) -> Vec<(&str, &str, &str, u64, u64)> {
    let parts = trip.legs.iter().map(|leg| {
        let ends = (slot(&leg.from), leg.to.slot());
        let times = (leg.departure.0, leg.arrival.0);
        (slot(&leg.line), ends.0, ends.1, times.0, times.1)
    });
    parts.collect()
}

/// Whether `units` is the time of a walk of `metres`, but for one unit of rounding.
fn is_walk(units: u64, metres: u64) -> bool {
    units.abs_diff(metres * METRE) <= 1
}

// -- walking ------------------------------------------------------------------

/// A walk takes the distance along the great circle at the walking speed, and costs nothing.
#[test]
fn a_trip_with_no_line_is_a_walk() {
    let records = [site("a", 0.0, 0.0), site("b", 1_000.0, 0.0)].concat();
    let mut core = game_at(&records, "a");
    wait(&mut core, 500);
    let found = trip(&core, "b");
    let [leg] = &found.legs[..] else {
        panic!("{found:?}");
    };
    assert_eq!((&leg.line, &leg.from, &leg.to), (&None, &None, &stop("b")));
    assert_eq!(leg.departure, GameTime(500));
    assert!(is_walk(leg.arrival.0 - 500, 1_000), "{found:?}");
    assert_eq!((found.fare, found.fuel, found.risk), (0, 0, 0));
}

/// The walk of the plan is the walk of the live level: stepping towards a site of the demo for
/// the time of the plan arrives there.
#[test]
fn a_walk_takes_as_long_as_stepping_it_does() {
    let mut core = Core::new_game(demo_with(""), SEED).unwrap();
    let region = core.region(&core.player().position).unwrap();
    let near = core.nearby(5_000.0).unwrap().into_iter();
    let site = near
        .filter(|it| matches!(it.kind, EntityKind::Site(_)) && it.parent == region)
        .find(|it| far_from(&core, it.position.coordinates) > 100.0)
        .expect("a site of the region that is not where the player is");
    let planned = core.trip(&site.id).unwrap().legs[0].arrival.0;
    let apart = far_from(&core, site.position.coordinates);

    let mut steps = 0;
    while far_from(&core, site.position.coordinates) > apart * 0.01 {
        let heading = heading(&core, site.position.coordinates);
        core.set_move_input([0.0, 1.0], heading);
        core.step().unwrap();
        steps += 1;
        assert!(steps * 24 < 2 * planned, "never there");
    }
    let took = core.time().0;
    assert!(
        took.abs_diff(planned) < planned / 50,
        "{took} stepped, {planned} planned, {apart} m"
    );
}

fn far_from(core: &Core, to: [f64; 3]) -> f64 {
    let here = core.player().position.coordinates;
    (0..3)
        .map(|k| (to[k] - here[k]).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// The heading, from north to the east, that walks the player towards `to`.
fn heading(core: &Core, to: [f64; 3]) -> f64 {
    let here = core.player().position.coordinates;
    let body = core.setting().body(core.player().position.body.as_str());
    let body = body.unwrap();
    let frame = Frame::surface(Region::at(here, body.region_grid), body).unwrap();
    let [from, to] = [here, to].map(|p| frame.to_child(p));
    (to[0] - from[0]).atan2(to[1] - from[1])
}

#[test]
fn a_player_who_is_there_already_has_no_leg_to_go() {
    let records = [site("a", 0.0, 0.0), site("b", 0.01, 0.0)].concat();
    let core = game_at(&records, "a");
    let there = trip(&core, "a");
    assert_eq!((there.legs, there.fare), (vec![], 0));
    // A centimetre is not there: it is a walk of 3.6 time units, so of 4.
    let near = trip(&core, "b");
    assert_eq!(legs(&near), [("", "", "b", 0, 4)]);

    // Rounding can set a player who is put at a site a hair from it.
    for n in 1..20 {
        let at = f64::from(n) * 37.3;
        let records = [site("a", 0.0, 0.0), site("b", at, at * 1.7)].concat();
        let mut core = game_at(&records, "a");
        let to = centre(&core, &stop("b"));
        teleport(&mut core, to);
        assert_eq!(trip(&core, "b").legs, [], "{at}");
    }
}

/// How high the player is does not matter, as it does not for the region that they are in.
#[test]
fn a_player_in_the_air_sets_out_from_the_place_below() {
    let records = [site("a", 0.0, 0.0), site("b", 1_000.0, 500.0)].concat();
    let mut core = game_at(&records, "a");
    let on_ground = trip(&core, "b");
    let down = core.player().position.clone();
    for factor in [2.0, 0.5] {
        let coordinates = down.coordinates.map(|x| x * factor);
        let body = down.body.clone();
        teleport(&mut core, Position { body, coordinates });
        assert_eq!(trip(&core, "b"), on_ground, "{factor}");
        assert_eq!(trip(&core, "a").legs, []);
    }
}

#[test]
fn what_is_no_site_of_the_world_is_refused() {
    let core = Core::new_game(demo_with(""), SEED).unwrap();
    let near = core.nearby(5_000.0).unwrap();
    let thing = near
        .iter()
        .find(|it| !matches!(it.kind, EntityKind::Site(_)));
    for to in [
        thing.unwrap().id.clone(),
        stop("nowhere"),
        id(BALL),
        id(&format!(
            "gen:/{}/r0-0-0/site-999999",
            &BALL["auth:/".len()..]
        )),
        id(&format!("gen:/{}/r0-7-7/site-0", &BALL["auth:/".len()..])),
        id(&format!("gen:/{}/r0-0-0", &BALL["auth:/".len()..])),
        id(&format!(
            "gen:/{}/nowhere/r0-0-0/site-0",
            &BALL["auth:/".len()..]
        )),
        id("gen:/corrowan"),
        id("auth:/corrowan"),
    ] {
        let refused = TripError::NoSuchSite(to.clone());
        assert_eq!(refused.to_string(), format!("no site has the ID {to}"));
        assert_eq!(core.trip(&to), Err(refused), "{to}");
    }
}

/// A3: nothing but a walk leads to the site, and the walk is longer than the longest wait. The
/// walk of 30 standard days is 432 km.
#[test]
fn a_site_that_no_stop_in_walking_range_reaches_is_refused_and_why_is_said() {
    let far = MOST_WAIT.0 / METRE;
    assert_eq!(far, 432_000);
    let records = [
        site("a", 0.0, 0.0),
        site("within", far as f64 - 100.0, 0.0),
        site("beyond", far as f64 + 100.0, 0.0),
    ]
    .concat();
    let core = game_at(&records, "a");
    let walked = trip(&core, "within").legs[0].arrival.0;
    assert!(walked <= MOST_WAIT.0, "{walked}");
    for to in ["beyond", "a"] {
        let found = core.trip(&stop(to));
        assert_eq!(found.is_ok(), to == "a", "{found:?}");
    }
    let refused = core.trip(&stop("beyond")).unwrap_err();
    assert_eq!(refused, TripError::NoWay(stop("beyond")));
    assert_eq!(
        refused.to_string(),
        format!(
            "no trip of at most 30 standard days gets to {}: it is not in that walk, nor in one \
             from a stop that a line can take the player to",
            stop("beyond")
        )
    );
}

/// No walk leads from one body to another.
#[test]
fn a_site_on_another_body_is_not_walked_to() {
    let records = [site("a", 0.0, 0.0), site("b", 1_000.0, 0.0)].concat();
    let mut core = game_at(&records, "a");
    // The demo's planet: the same directions there are no nearer.
    let planet = id("auth:/corrowan/dassery/tannerow");
    let coordinates = [3_900_000.0, 0.0, 0.0];
    teleport(
        &mut core,
        Position {
            body: planet,
            coordinates,
        },
    );
    assert_eq!(core.trip(&stop("a")), Err(TripError::NoWay(stop("a"))));
}

#[test]
fn a_player_on_a_body_that_the_setting_no_longer_has_is_refused() {
    let records = [site("a", 0.0, 0.0), site("b", 1_000.0, 0.0)].concat();
    let save = game_at(&records, "a").save().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml")).unwrap();
    let (core, _) = Core::load(setting, &save).unwrap();
    let home = id("auth:/corrowan/dassery/tannerow/r2-1100-960/site-0");
    let refused = TripError::NoSuchBody(id(BALL));
    assert_eq!(
        refused.to_string(),
        format!("no body with regions has the ID {BALL}")
    );
    assert_eq!(core.trip(&home), Err(refused));
}

/// A4: a plan is no command.
#[test]
fn asking_for_a_trip_writes_no_fact_and_changes_no_state() {
    let mut core = Core::new_game(demo_with(""), SEED).unwrap();
    let home = id("auth:/corrowan/dassery/tannerow/r2-1100-960/site-0");
    let margin = id("auth:/corrowan/dassery/tannerow/r2-1088-951/anomaly");
    // With a live step that no commit has made a fact yet.
    core.set_move_input([0.0, 1.0], 0.0);
    core.step().unwrap();
    let before = (
        core.facts().to_vec(),
        core.state_hash(),
        core.save().unwrap(),
        core.time(),
        core.player().position.clone(),
    );
    assert!(!core.trip(&margin).unwrap().legs.is_empty());
    assert!(core.trip(&home).is_ok());
    assert!(core.trip(&stop("nowhere")).is_err());
    let after = (
        core.facts().to_vec(),
        core.state_hash(),
        core.save().unwrap(),
        core.time(),
        core.player().position.clone(),
    );
    assert_eq!(after, before);
    assert_eq!(core.schedule_evaluations(), 0);
}

/// On a body of lower gravity the walk is slower: at 1.5 m/s^2 it is half as fast.
#[test]
fn a_walk_is_at_the_speed_of_the_body() {
    let low = "auth:/corrowan/dassery/low";
    let [a, b] = ["a", "b"].map(|slot| format!("{low}/r0-0-0/{slot}"));
    let along = 0.5 + (1_000.0 / RADIUS) / std::f64::consts::FRAC_PI_2;
    let records = format!(
        "[[body]]\nid = '{low}'\nname = 'Low'\nkind = 'moon'\nradius = {RADIUS:?}\n\
         region_grid = 1\ngm = {:?}\n\
         [[site]]\nid = '{a}'\nname = 'A'\nkind = 'wild'\nposition = [0.5, 0.5]\n\
         [[site]]\nid = '{b}'\nname = 'B'\nkind = 'wild'\nposition = [{along}, 0.5]\n",
        1.5 * RADIUS * RADIUS
    );
    let mut core = game_at(&[site("a", 0.0, 0.0), records].concat(), "a");
    let to = centre(&core, &id(&a));
    teleport(&mut core, to);
    let walked = core.trip(&id(&b)).unwrap().legs[0].arrival.0;
    assert!(is_walk(walked, 2_000), "{walked}");
}

// -- riding -------------------------------------------------------------------

/// Stops 10 km apart. To walk from one to the next takes 3,600,000 units.
fn three_stops() -> String {
    let stops = [("a", 0.0), ("b", 10_000.0), ("c", 20_000.0)];
    stops.map(|(name, along)| site(name, along, 0.0)).concat()
}

/// A leg of 10 minutes, and one vehicle on three stops: it leaves `a` at 0 and every 144,000
/// units from then, and `b` on the way out 36,000 and on the way back 108,000 after that.
fn through(fare: u32) -> String {
    line("through", &["a", "b", "c"], [10, 1, ROOM, fare])
}

/// The trip walks to the stop, waits for the vehicle, rides past the stop between, and walks on:
/// one leg and one fare for the whole ride.
#[test]
fn a_ride_is_one_leg_from_where_it_is_boarded_to_where_it_is_left() {
    let ends = [site("home", -100.0, 0.0), site("work", 20_100.0, 0.0)].concat();
    let records = [three_stops(), ends, through(7)].concat();
    let core = game_at(&records, "home");
    let found = trip(&core, "work");
    let [walk, ride, on] = &found.legs[..] else {
        panic!("{found:?}");
    };
    assert_eq!(
        (&walk.line, &walk.from, &walk.to),
        (&None, &None, &stop("a"))
    );
    assert!(is_walk(walk.arrival.0, 100), "{found:?}");
    assert_eq!(
        legs(&found)[1],
        ("through", "a", "c", 144_000, 144_000 + 72_000)
    );
    assert_eq!(ride.line, Some(id(&format!("{BALL}/through"))));
    assert_eq!((&on.line, &on.from), (&None, &Some(stop("c"))));
    assert_eq!(on.departure, ride.arrival);
    assert!(is_walk(on.arrival.0 - on.departure.0, 100), "{found:?}");
    assert_eq!((found.fare, found.fuel, found.risk), (7, 0, 0));
}

/// A vehicle that leaves as the player gets there takes them, and one the other way does too.
#[test]
fn a_ride_takes_the_next_departure_to_its_side() {
    let records = [three_stops(), through(7)].concat();
    let mut core = game_at(&records, "a");
    let found = trip(&core, "b");
    assert_eq!(legs(&found), [("through", "a", "b", 0, 36_000)]);
    wait(&mut core, 1);
    let later = trip(&core, "b");
    assert_eq!(legs(&later), [("through", "a", "b", 144_000, 180_000)]);

    // From `b` to `a` the player boards the vehicle on its way back. They do not ride round on
    // the one that goes out first, which gets there no earlier.
    let to = centre(&core, &stop("b"));
    teleport(&mut core, to);
    let back = trip(&core, "a");
    assert_eq!(legs(&back), [("through", "b", "a", 108_000, 144_000)]);

    let to = centre(&core, &stop("c"));
    teleport(&mut core, to);
    let back = trip(&core, "a");
    assert_eq!(legs(&back), [("through", "c", "a", 72_000, 144_000)]);
}

/// From one line to another at a stop, and by a walk from one stop to another.
#[test]
fn a_trip_changes_lines_at_a_stop_and_walks_between_two() {
    let far = [site("d", 10_000.0, 200.0), site("e", 10_000.0, 20_000.0)].concat();
    let records = [
        three_stops(),
        far,
        line("first", &["a", "b"], [10, 1, ROOM, 2]),
        line("second", &["b", "c"], [5, 1, ROOM, 3]),
        line("third", &["d", "e"], [20, 1, ROOM, 4]),
    ]
    .concat();
    let core = game_at(&records, "a");
    let found = trip(&core, "c");
    // The second line leaves `b` every 36,000 units.
    let expected = [
        ("first", "a", "b", 0, 36_000),
        ("second", "b", "c", 36_000, 54_000),
    ];
    assert_eq!((legs(&found), found.fare), (expected.to_vec(), 5));

    let found = trip(&core, "e");
    assert_eq!(found.fare, 6);
    let found = legs(&found);
    assert_eq!(found[0], ("first", "a", "b", 0, 36_000));
    assert_eq!((found[1].0, found[1].1, found[1].2), ("", "b", "d"));
    // The 200 m are across, where metres of `site` are a little short of the middle's.
    let walked = found[1].4 - 36_000;
    assert!(walked.abs_diff(200 * METRE) < 10, "{found:?}");
    assert_eq!(found[2], ("third", "d", "e", 144_000, 216_000));
}

/// A departure with every seat taken is let go. The line has one seat, which is taken half the
/// time, and `Core::departures` says when.
#[test]
fn a_full_departure_is_let_go() {
    let records = [three_stops(), line("one", &["a", "b"], [1, 1, 1, 0])].concat();
    let mut core = game_at(&records, "a");
    let departures = core.departures(&stop("a"), 100);
    let full = departures.iter().position(|d| d.seats_taken == 1);
    let full = full.expect("a full departure among 100");
    let free = departures[full..].iter().find(|d| d.seats_taken == 0);
    let time = free.expect("a free one after it").time.0;
    wait(&mut core, departures[full].time.0);
    let found = trip(&core, "b");
    assert_eq!(legs(&found), [("one", "a", "b", time, time + 3_600)]);
}

/// A line without a seat takes nobody, however short it is and however many its vehicles.
#[test]
fn a_line_without_seats_is_not_ridden() {
    let records = [three_stops(), line("none", &["a", "b"], [1, 1_000, 0, 0])].concat();
    let core = game_at(&records, "a");
    let found = trip(&core, "b");
    let [only] = &found.legs[..] else {
        panic!("{found:?}");
    };
    assert_eq!(only.line, None);
}

/// A ride can take the player to another body, where a walk goes on.
#[test]
fn a_line_under_a_system_takes_the_player_to_another_body() {
    let pad = "auth:/corrowan/dassery/pellerby/r0-1-1/pad";
    let records = [
        site("a", 0.0, 0.0),
        site("b", 1_000.0, 0.0),
        format!("[[site]]\nid = '{pad}'\nname = 'Pad'\nkind = 'wild'\nposition = [0.5, 0.5]\n"),
        format!(
            "[[line]]\nid = '{SYSTEM}/hop'\nname = 'Hop'\nkind = 'shuttle'\nstops = ['{pad}', \
             '{}']\nminutes = 30\nvehicles = 1\ncapacity = {ROOM}\nfare = 9\n",
            stop("a")
        ),
    ]
    .concat();
    let mut core = game_at(&records, "a");
    let to = centre(&core, &id(pad));
    teleport(&mut core, to);
    let found = trip(&core, "b");
    let found = legs(&found);
    assert_eq!(found[0], ("hop", "pad", "a", 0, 108_000));
    assert_eq!((found[1].0, found[1].2), ("", "b"));
}

/// A trip is at most the longest wait from now until it arrives, the wait for a vehicle included.
#[test]
fn a_ride_that_arrives_after_the_longest_wait_is_refused() {
    // A leg of 30 standard days, and of one minute more: no walk goes so far.
    let days = (MOST_WAIT.0 / MINUTE) as u32;
    for (minutes, gets_there) in [(days, true), (days + 1, false)] {
        let records = [
            site("a", 0.0, 0.0),
            site("b", 500_000.0, 0.0),
            line("slow", &["a", "b"], [minutes, 1, ROOM, 0]),
        ]
        .concat();
        let mut core = game_at(&records, "a");
        let found = core.trip(&stop("b"));
        assert_eq!(found.is_ok(), gets_there, "{minutes} {found:?}");
        // One unit later, the next vehicle is a whole cycle away.
        wait(&mut core, 1);
        assert_eq!(core.trip(&stop("b")), Err(TripError::NoWay(stop("b"))));
    }
}

/// The last time there is: no number on the way is too large.
#[test]
fn the_longest_legs_and_the_most_minutes_give_an_answer() {
    let records = [
        site("a", 0.0, 0.0),
        site("b", 500_000.0, 0.0),
        line("slow", &["a", "b"], [u32::MAX, 1_000, 1, u32::MAX]),
    ]
    .concat();
    let core = game_at(&records, "a");
    assert_eq!(core.trip(&stop("b")), Err(TripError::NoWay(stop("b"))));
}

// -- which of two ways --------------------------------------------------------

/// Of each ride of a trip the slot of its line, when it arrives in all, and what it costs.
fn taken(records: &[String], to: &str) -> (Vec<String>, u64, u64) {
    let core = game_at(&records.concat(), "a");
    let found = trip(&core, to);
    let lines = legs(&found).iter().map(|leg| leg.0.to_owned()).collect();
    let arrival = found.legs.last().unwrap().arrival.0;
    (lines, arrival, found.fare)
}

fn rides(lines: &[&str], arrival_minutes: u64, fare: u64) -> (Vec<String>, u64, u64) {
    let lines = lines.iter().map(ToString::to_string).collect();
    (lines, arrival_minutes * MINUTE, fare)
}

/// Two lines from `a` to `b` of these slots, minutes of a leg and fares.
fn pair([one, two]: [(&str, u32, u32); 2]) -> [String; 2] {
    [one, two].map(|(slot, minutes, fare)| line(slot, &["a", "b"], [minutes, 1, ROOM, fare]))
}

#[test]
fn the_earlier_arrival_wins_whatever_it_costs() {
    let [one, two] = pair([("cheap", 20, 0), ("dear", 10, 9)]);
    let records = [three_stops(), one, two];
    assert_eq!(taken(&records, "b"), rides(&["dear"], 10, 9));
}

#[test]
fn of_two_that_arrive_as_early_the_cheaper_wins() {
    let [one, two] = pair([("first", 10, 3), ("second", 10, 2)]);
    let records = [three_stops(), one, two];
    assert_eq!(taken(&records, "b"), rides(&["second"], 10, 2));
}

#[test]
fn of_two_that_arrive_as_early_for_as_much_the_one_of_fewer_legs_wins() {
    let records = [
        three_stops(),
        line("in", &["a", "b"], [10, 1, ROOM, 1]),
        line("out", &["b", "c"], [10, 2, ROOM, 1]),
        line("whole", &["a", "c"], [20, 1, ROOM, 2]),
    ];
    assert_eq!(taken(&records, "c"), rides(&["whole"], 20, 2));
}

#[test]
fn of_two_alike_the_one_whose_ids_come_first_wins() {
    let [one, two] = pair([("second", 10, 2), ("first", 10, 2)]);
    let records = [three_stops(), one, two];
    assert_eq!(taken(&records, "b"), rides(&["first"], 10, 2));
}

/// Nothing to ride on has no ID, and comes first.
#[test]
fn a_walk_that_arrives_as_early_as_a_free_ride_is_taken() {
    // A little under the 100 m that take 10 minutes, so that rounding up gives 36,000 units.
    let records = [
        site("a", 0.0, 0.0),
        site("b", 99.999, 0.0),
        line("free", &["a", "b"], [10, 1, ROOM, 0]),
    ];
    assert_eq!(taken(&records, "b"), rides(&[""], 10, 0));
}

/// The IDs of a leg are its line and then its site.
#[test]
fn of_two_ways_alike_the_line_counts_before_the_site() {
    let records = [
        three_stops(),
        site("x", 5_000.0, 5_000.0),
        site("y", 5_000.0, -5_000.0),
        line("one", &["a", "y"], [10, 1, ROOM, 1]),
        line("two", &["a", "x"], [10, 1, ROOM, 1]),
        line("x-on", &["x", "b"], [10, 2, ROOM, 1]),
        line("y-on", &["y", "b"], [10, 2, ROOM, 1]),
    ];
    assert_eq!(taken(&records, "b"), rides(&["one", "y-on"], 20, 2));
}

/// The way on from `b` leaves at 0 and every 80 minutes, so whoever is at `b` after 0 and up to
/// 80 minutes takes the same vehicle of it, and is at `c` at 120.
fn onward() -> String {
    line("onward", &["b", "c"], [40, 1, ROOM, 2])
}

/// Each of these gets to `b` later than the other way there, and is still the way to `c`: by
/// its fare, by its legs or by its IDs.
#[test]
fn a_later_way_to_a_stop_that_is_cheaper_wins_on_the_same_vehicle() {
    let [one, two] = pair([("quick", 10, 5), ("slow", 20, 1)]);
    let records = [three_stops(), one, two, onward()];
    assert_eq!(taken(&records, "b"), rides(&["quick"], 10, 5));
    assert_eq!(taken(&records, "c"), rides(&["slow", "onward"], 120, 3));
}

#[test]
fn a_later_way_to_a_stop_with_fewer_legs_wins_on_the_same_vehicle() {
    let records = [
        three_stops(),
        site("x", 5_000.0, 5_000.0),
        line("half", &["a", "x"], [5, 1, ROOM, 0]),
        line("other-half", &["x", "b"], [5, 2, ROOM, 1]),
        line("slow", &["a", "b"], [20, 1, ROOM, 1]),
        onward(),
    ];
    assert_eq!(taken(&records, "b"), rides(&["half", "other-half"], 10, 1));
    assert_eq!(taken(&records, "c"), rides(&["slow", "onward"], 120, 3));
}

#[test]
fn a_later_way_to_a_stop_whose_ids_come_first_wins_on_the_same_vehicle() {
    let [one, two] = pair([("b-quick", 10, 1), ("a-slow", 20, 1)]);
    let records = [three_stops(), one, two, onward()];
    assert_eq!(taken(&records, "b"), rides(&["b-quick"], 10, 1));
    assert_eq!(taken(&records, "c"), rides(&["a-slow", "onward"], 120, 3));
}

// -- against a search that tries every route ----------------------------------

/// A line of a random network: its stops, by number, its minutes of a leg, vehicles, seats and
/// fare.
#[derive(Clone, Debug)]
struct Drawn {
    stops: Vec<usize>,
    numbers: [u32; 4],
}

#[derive(Clone, Debug)]
struct Network {
    /// Metres along and across of each stop, and last of where the trip goes.
    places: Vec<(f64, f64)>,
    lines: Vec<Drawn>,
    /// Where the player sets out, and after how long a wait.
    from: (f64, f64),
    wait: u64,
    /// The stop to go to, or none for the place that no line stops at.
    to: Option<usize>,
}

/// The stops are some kilometres apart, so that a ride is mostly quicker than a walk, and the
/// player is mostly at one of them. Few minutes and fares, so that ways tie often and more than
/// one gets to a stop before the same vehicle leaves it.
fn any_network() -> impl Strategy<Value = Network> {
    let place = || (-8_000.0..8_000.0_f64, -8_000.0..8_000.0_f64);
    (3..=4_usize).prop_flat_map(move |stops| {
        let numbers = (
            prop::sample::select(vec![20, 40, 60, 160]),
            1..=2_u32,
            prop::sample::select(vec![1, 3, ROOM]),
            prop::sample::select(vec![0, 1, 2, 5]),
        );
        let calls = prop::sample::subsequence(Vec::from_iter(0..stops), 2..=3).prop_shuffle();
        let drawn = (calls, numbers).prop_map(|(stops, (a, b, c, d))| Drawn {
            stops,
            numbers: [a, b, c, d],
        });
        (
            prop::collection::vec(place(), stops + 1),
            prop::collection::vec(drawn, 2..=5),
            (prop::option::weighted(0.9, 0..stops), place()),
            0..300 * MINUTE,
            prop::option::weighted(0.9, 0..stops),
        )
            .prop_map(|(places, lines, (at, anywhere), wait, to)| {
                let from = at.map_or(anywhere, |at| places[at]);
                Network {
                    places,
                    lines,
                    from,
                    wait,
                    to,
                }
            })
    })
}

/// The name of the node with this number: the stops, and after them where no line stops. Its ID
/// comes before theirs.
fn name(network: &Network, node: usize) -> String {
    if node + 1 == network.places.len() {
        "goal".to_owned()
    } else {
        format!("s{node}")
    }
}

/// The records of the network, with a site for where the player sets out, in no order that
/// matters.
fn records(network: &Network) -> Vec<String> {
    let places = network.places.iter().enumerate();
    let sites = places.map(|(node, &(a, b))| site(&name(network, node), a, b));
    let lines = network.lines.iter().enumerate().map(|(number, drawn)| {
        let stops: Vec<_> = drawn.stops.iter().map(|&s| name(network, s)).collect();
        let stops: Vec<_> = stops.iter().map(String::as_str).collect();
        line(&format!("l{number}"), &stops, drawn.numbers)
    });
    let from = site("from", network.from.0, network.from.1);
    sites.chain(lines).chain([from]).collect()
}

/// The game of the network with these records, at the time and place that the player sets out.
fn game_of(network: &Network, records: &[String]) -> Core {
    let mut core = game_at(&records.concat(), "from");
    wait(&mut core, network.wait);
    core
}

fn goal(network: &Network) -> String {
    name(network, network.to.unwrap_or(network.places.len() - 1))
}

/// A way of the search that tries every route: what ways are compared by, in the order that they
/// are compared in, and then when each of its legs starts and ends.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Tried {
    arrival: u64,
    fare: u64,
    count: usize,
    /// Of each leg the slot of its line, and where it goes.
    steps: Vec<(Option<String>, String)>,
    times: Vec<(u64, u64)>,
}

/// Every route from the player to the goal that comes to no node twice. It takes what leaves a
/// stop from `Core::departures`, and tries the first few departures, not only the first.
struct Every<'a> {
    network: &'a Network,
    nodes: Vec<[f64; 3]>,
    start: [f64; 3],
    departures: Vec<Vec<Departure>>,
    goal: usize,
    best: Option<Tried>,
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.map(|x| x / length)
}

/// Time units of the walk between two directions on the ball.
fn walked(a: [f64; 3], b: [f64; 3]) -> u64 {
    let cross = [1, 2, 0].map(|k| a[k] * b[(k + 1) % 3] - a[(k + 1) % 3] * b[k]);
    let sine = cross.iter().map(|x| x * x).sum::<f64>().sqrt();
    let metres = sine.atan2((0..3).map(|k| a[k] * b[k]).sum()) * RADIUS;
    if metres <= 1e-3 {
        0
    } else {
        (metres * METRE as f64).ceil() as u64
    }
}

impl<'a> Every<'a> {
    fn new(network: &'a Network, core: &Core) -> Self {
        let ids: Vec<_> = (0..network.places.len())
            .map(|node| stop(&name(network, node)))
            .collect();
        Self {
            network,
            nodes: ids
                .iter()
                .map(|id| unit(centre(core, id).coordinates))
                .collect(),
            start: unit(core.player().position.coordinates),
            departures: ids.iter().map(|id| core.departures(id, 1_000)).collect(),
            goal: network.to.unwrap_or(network.places.len() - 1),
            best: None,
        }
    }

    fn search(mut self, now: u64) -> Tried {
        let empty = Tried {
            arrival: now,
            fare: 0,
            count: 0,
            steps: Vec::new(),
            times: Vec::new(),
        };
        for node in 0..self.nodes.len() {
            let units = walked(self.start, self.nodes[node]);
            let mut seen = vec![false; self.nodes.len()];
            seen[node] = true;
            if units == 0 {
                self.go(node, &empty, &mut seen);
            } else {
                let way = self.on(&empty, None, node, (now, now + units), 0);
                self.go(node, &way, &mut seen);
            }
        }
        self.best.expect("a walk leads everywhere on the ball")
    }

    /// `way` with one leg more.
    fn on(
        &self,
        way: &Tried,
        line: Option<usize>,
        to: usize,
        times: (u64, u64),
        fare: u32,
    ) -> Tried {
        let mut next = way.clone();
        next.arrival = times.1;
        next.fare += u64::from(fare);
        next.count += 1;
        let line = line.map(|line| format!("l{line}"));
        next.steps.push((line, name(self.network, to)));
        next.times.push(times);
        next
    }

    fn go(&mut self, at: usize, way: &Tried, seen: &mut [bool]) {
        // Nothing that goes on gets there earlier than it is now.
        let best = self.best.as_ref();
        if best.is_some_and(|best| way.arrival > best.arrival) {
            return;
        }
        if at == self.goal {
            if best.is_none_or(|best| way < best) {
                self.best = Some(way.clone());
            }
            return;
        }
        let mut next = Vec::new();
        for to in 0..self.nodes.len() {
            let arrival = way.arrival + walked(self.nodes[at], self.nodes[to]);
            next.push((to, self.on(way, None, to, (way.arrival, arrival), 0)));
        }
        for (number, drawn) in self.network.lines.iter().enumerate() {
            let [minutes, _, capacity, fare] = drawn.numbers;
            let slot = format!("l{number}");
            let Some(k) = drawn.stops.iter().position(|&s| s == at) else {
                continue;
            };
            let sides = [
                drawn.stops[k..].to_vec(),
                drawn.stops[..=k].iter().rev().copied().collect(),
            ];
            for side in sides.iter().filter(|side| side.len() > 1) {
                let towards = stop(&name(self.network, side[1]));
                let departures = self.departures[at]
                    .iter()
                    .filter(|d| d.line.slot() == slot && d.to == towards)
                    .filter(|d| d.time.0 >= way.arrival && d.seats_taken < capacity)
                    .take(2);
                for departure in departures {
                    for (hops, &to) in side.iter().enumerate().skip(1) {
                        let ride = hops as u64 * u64::from(minutes) * MINUTE;
                        let times = (departure.time.0, departure.time.0 + ride);
                        next.push((to, self.on(way, Some(number), to, times, fare)));
                    }
                }
            }
        }
        for (to, way) in next {
            if !seen[to] {
                seen[to] = true;
                self.go(to, &way, seen);
                seen[to] = false;
            }
        }
    }
}

/// The legs of a plan as the search that tries every route has them.
fn as_tried(network: &Network, found: &Trip, now: u64) -> Tried {
    let mut from = None;
    for leg in &found.legs {
        // Each leg starts where the one before it ended, and not before.
        if from.is_some() {
            assert_eq!(leg.from, from, "{found:?}");
        }
        from = Some(leg.to.clone());
    }
    assert!(
        found
            .legs
            .windows(2)
            .all(|p| p[0].arrival <= p[1].departure)
    );
    if let Some(last) = &found.legs.last() {
        assert_eq!(last.to, stop(&goal(network)), "{found:?}");
    }
    let steps = found.legs.iter().map(|leg| {
        let line = leg.line.as_ref().map(|line| line.slot().to_owned());
        (line, leg.to.slot().to_owned())
    });
    let times = found.legs.iter().map(|l| (l.departure.0, l.arrival.0));
    Tried {
        arrival: found.legs.last().map_or(now, |leg| leg.arrival.0),
        fare: found.fare,
        count: found.legs.len(),
        steps: steps.collect(),
        times: times.collect(),
    }
}

proptest! {
    /// A1: on small random networks the plan is the best of all routes: it arrives as early, for
    /// as little, with as few legs and by the first IDs.
    #[test]
    fn the_plan_is_the_best_of_all_routes(network in any_network()) {
        let core = game_of(&network, &records(&network));
        let now = core.time().0;
        let found = trip(&core, &goal(&network));
        let best = Every::new(&network, &core).search(now);
        prop_assert_eq!(as_tried(&network, &found, now), best);
    }

    /// A2: of two lines alike the plan takes the one with the first ID, however the records of
    /// the pack are ordered.
    #[test]
    fn equally_good_routes_give_one_answer_whatever_the_order_of_the_records(
        (network, shuffled) in any_network().prop_flat_map(|mut network| {
            for line in &mut network.lines {
                line.numbers[2] = ROOM;
            }
            // Each line twice: `l0` and, alike, `l0-twin`.
            let mut all = records(&network);
            let twins: Vec<_> = (0..network.lines.len())
                .map(|number| {
                    let record = all[network.places.len() + number].clone();
                    let slot = format!("/l{number}'");
                    record.replace(&slot, &format!("/l{number}-twin'"))
                })
                .collect();
            all.extend(twins);
            (Just(network), Just(all).prop_shuffle())
        })
    ) {
        let found = trip(&game_of(&network, &shuffled), &goal(&network));
        let mut sorted = shuffled.clone();
        sorted.sort();
        prop_assert_eq!(&trip(&game_of(&network, &sorted), &goal(&network)), &found);
        let twins = found.legs.iter().filter_map(|leg| leg.line.as_ref());
        prop_assert_eq!(twins.filter(|line| line.slot().ends_with("-twin")).count(), 0);
    }
}

// -- how much one plan looks at -----------------------------------------------

/// This many lines from `a` to `b`, which name two stops each.
fn many_lines(count: usize) -> String {
    let lines = (0..count).map(|n| line(&format!("l{n:03}"), &["a", "b"], [10, 1, ROOM, 1]));
    lines.collect()
}

/// The lines of a system name at most `MOST_STOPS` stops, each as often as a line names it. A
/// line without a seat and a line of another system are not among them.
#[test]
fn a_network_of_more_stops_than_the_most_is_refused() {
    let ends = [site("a", 0.0, 0.0), site("b", 10_000.0, 0.0)].concat();
    assert_eq!(MOST_STOPS, 128);
    let most = [ends.clone(), many_lines(64)].concat();
    assert_eq!(trip(&game_at(&most, "a"), "b").fare, 1);

    let more = [ends.clone(), many_lines(65)].concat();
    let refused = game_at(&more, "a").trip(&stop("b"));
    assert_eq!(refused, Err(TripError::TooManyStops));
    assert_eq!(
        refused.unwrap_err().to_string(),
        "the lines of the system name more than 128 stops"
    );

    let shut = line("shut", &["a", "b"], [10, 1, 0, 1]);
    // In the other realm of the demo.
    let there = "auth:/ullendry/cawdry/stennick";
    let [x, y] = ["x", "y"].map(|slot| format!("{there}/r0-0-0/{slot}"));
    let far: String = [&x, &y]
        .map(|id| {
            format!("[[site]]\nid = '{id}'\nname = 'Stop'\nkind = 'wild'\nposition = [0.5, 0.5]\n")
        })
        .concat()
        + &format!(
            "[[line]]\nid = '{there}/there'\nname = 'There'\nkind = 'bus'\n\
             stops = ['{x}', '{y}']\nminutes = 1\nvehicles = 1\ncapacity = 1\nfare = 1\n"
        );
    let others = [ends, many_lines(64), shut, far].concat();
    assert_eq!(trip(&game_at(&others, "a"), "b").fare, 1);
}

/// A chain of stops, far apart, with two lines from each to the next: one quick and dear, one
/// slow and free. Each way to choose between them is one that no other way beats, so the ways
/// double at every stop. From the last stop one vehicle goes on to `end`, so late that even the
/// slowest way is there before it leaves: all must be compared.
fn doubling(stops: usize) -> String {
    let name = |n: usize| {
        if n == 0 {
            "a".to_owned()
        } else {
            format!("s{n:02}")
        }
    };
    let side = |part: usize| (part as f64 - 1.5) * 150_000.0;
    let mut records: String = (0..stops)
        .map(|n| site(&name(n), side(n % 4), side(n / 4)))
        .collect();
    // Farther from every stop than a walk of 30 days.
    records += &site("end", 700_000.0, 700_000.0);
    for n in 1..stops {
        let ends = [name(n - 1), name(n)];
        let ends = [ends[0].as_str(), ends[1].as_str()];
        // The largest difference first, so that no wait takes a difference away.
        let slower = 1 << (stops - 1 - n);
        let fare = slower;
        records += &line(&format!("q{n:02}"), &ends, [1, 1_000, ROOM, fare]);
        records += &line(&format!("s{n:02}"), &ends, [1 + slower, 1_000, ROOM, 0]);
    }
    records + &line("z", &[&name(stops - 1), "end"], [9_000, 1, ROOM, 0])
}

/// The search keeps at most `MOST_WAYS` ways: a network that has more that no other beats is
/// refused, however few its stops.
#[test]
fn a_search_that_would_keep_more_ways_than_the_most_is_refused() {
    assert_eq!(MOST_WAYS, 10_000);
    let found = trip(&game_at(&doubling(8), "a"), "end");
    let arrival = found.legs.last().unwrap().arrival.0;
    assert_eq!((found.fare, arrival), (0, 27_000 * MINUTE), "{found:?}");

    let core = game_at(&doubling(15), "a");
    let refused = core.trip(&stop("end"));
    assert_eq!(refused, Err(TripError::TooManyWays));
    assert_eq!(
        refused.unwrap_err().to_string(),
        "the trip has more than 10000 ways to compare"
    );
}

/// R2: the other sites of a body do not count against the bounds of a plan.
#[test]
fn a_body_with_many_sites_gives_the_same_plan() {
    let ends = [site("a", 0.0, 0.0), site("b", 10_000.0, 0.0)].concat();
    let records = [ends, line("l", &["a", "b"], [10, 1, ROOM, 1])].concat();
    let few = trip(&game_at(&records, "a"), "b");
    let others: String = (0..2_000)
        .map(|n| site(&format!("other-{n}"), f64::from(n), 100.0))
        .collect();
    let many = trip(&game_at(&[records, others].concat(), "a"), "b");
    assert_eq!(many, few);

    // A network that keeps over 7,000 ways has its plan beside 3,000 other sites too.
    let few = trip(&game_at(&doubling(12), "a"), "end");
    let others: String = (0..3_000)
        .map(|n| site(&format!("other-{n}"), f64::from(n), 100.0))
        .collect();
    let many = trip(&game_at(&[doubling(12), others].concat(), "a"), "end");
    assert_eq!(many, few);
}

/// A generated site on a body of a pack is one to go to, as long as no pack puts a site of its
/// own at its path.
#[test]
fn a_generated_site_is_one_to_go_to_until_a_pack_replaces_it() {
    let start = site("a", 0.0, 0.0);
    let core = game_at(&start, "a");
    // The demo's sites in a region of the ball, which has one region on each face.
    let body = BALL.parse().unwrap();
    let region = Region {
        face: 0,
        i: 0,
        j: 0,
    };
    let sites = core
        .setting()
        .sites(&GeneratorSet::standard(), SEED, &body, region)
        .unwrap()
        .unwrap();
    let generated = sites
        .iter()
        .find(|site| site.id.to_string().starts_with("gen:"));
    let generated = generated
        .expect("a generated site in the region")
        .id
        .clone();
    let there = centre(&core, &generated);
    let found = core.trip(&generated);
    // It may be farther than a walk goes.
    assert!(
        matches!(&found, Ok(t) if t.legs.last().unwrap().to == generated)
            || found == Err(TripError::NoWay(generated.clone())),
        "{found:?}"
    );
    let mut core = core;
    teleport(&mut core, there);
    assert_eq!(core.trip(&generated).unwrap().legs, []);

    let path = generated.to_string().replacen("gen:", "auth:", 1);
    let authored =
        format!("[[site]]\nid = '{path}'\nname = 'Own'\nkind = 'wild'\nposition = [0.5, 0.5]\n");
    let core = game_at(&[start, authored].concat(), "a");
    let refused = Err(TripError::NoSuchSite(generated.clone()));
    assert_eq!(core.trip(&generated), refused);
    assert!(core.trip(&id(&path)).is_ok());
}

// -- generated lines -----------------------------------------------------------

/// A second body like the ball.
const OTHER: &str = "auth:/corrowan/dassery/other";

fn body_like_the_ball(at: &str) -> String {
    format!(
        "[[body]]\nid = '{at}'\nname = 'Ball'\nkind = 'moon'\nradius = {RADIUS:?}\n\
         region_grid = 1\n"
    )
}

/// The stops that the generated lines of a body name: two for each port but the lowest.
fn generated_stops(core: &Core, body: &str) -> usize {
    let ports = core.ports(&id(body)).unwrap().len();
    assert!(ports > 1, "{body} has no line");
    2 * (ports - 1)
}

/// Two authored settlements on a body like the ball, so that it has two ports or more where its
/// slots draw both. Each has a house, so that the lines between them have seats.
fn camps(body: &str) -> String {
    let camp = |slot: &str| {
        format!(
            "[[site]]\nid = '{body}/{slot}'\nname = 'Camp'\nkind = 'settlement'\n\
             position = [0.5, 0.5]\n\
             [[building]]\nid = '{body}/{slot}/hut'\nkind = 'house'\nposition = [0.0, 30.0]\n\
             footprint = [1.0, 1.0]\n"
        )
    };
    ["r0-0-0/camp", "r1-0-0/yard"].map(camp).concat()
}

/// A line from a site of the ball to one of another body.
fn ferry(slot: &str, from: &PathId, to: &PathId) -> String {
    format!(
        "[[line]]\nid = '{SYSTEM}/{slot}'\nname = 'Ferry'\nkind = 'ferry'\n\
         stops = ['{from}', '{to}']\nminutes = 10\nvehicles = 1\ncapacity = 1\nfare = 1\n"
    )
}

fn wild_site(body: &str, slot: &str) -> (PathId, String) {
    let at = id(&format!("{body}/r0-0-0/{slot}"));
    let record =
        format!("[[site]]\nid = '{at}'\nname = 'Stop'\nkind = 'wild'\nposition = [0.5, 0.5]\n");
    (at, record)
}

/// Whether a trip from `a` to `b` on the ball is planned with these records, after checking that
/// a refusal is that of the most stops.
fn is_planned(records: &str) -> bool {
    match game_at(records, "a").trip(&stop("b")) {
        Ok(_) => true,
        Err(error) => {
            assert_eq!(error, TripError::TooManyStops);
            false
        }
    }
}

/// The generated lines of the body that the player is on count, and those of the bodies of the
/// demo do not, which no line takes the player to.
#[test]
fn generated_lines_count_toward_the_most_stops() {
    let ends = [site("a", 0.0, 0.0), site("b", 10_000.0, 0.0), camps(BALL)].concat();
    let generated = generated_stops(&game_at(&ends, "a"), BALL);
    // Two stops each, up to the most with the generated ones.
    let authored = (MOST_STOPS - generated) / 2;
    assert!(is_planned(&[ends.clone(), many_lines(authored)].concat()));
    assert!(!is_planned(
        &[ends.clone(), many_lines(authored + 1)].concat()
    ));
    // A generated line without seats takes nobody, and counts for nothing.
    let none = "[[generator_params]]\nid = 'line'\nparams.seats = 0\n".to_owned();
    assert!(is_planned(
        &[ends, none, many_lines(MOST_STOPS / 2)].concat()
    ));
}

/// A body counts where a line can take the player, which is over a line with seats from another
/// body, or where the trip goes. A line that stays on a body takes nobody there.
#[test]
fn generated_lines_count_on_each_body_that_a_line_can_take_the_player_to() {
    let [x, y] = ["x", "y"].map(|slot| wild_site(OTHER, slot));
    let ends = [
        site("a", 0.0, 0.0),
        site("b", 10_000.0, 0.0),
        camps(BALL),
        body_like_the_ball(OTHER),
        camps(OTHER),
        x.1,
        y.1,
    ]
    .concat();
    let core = game_at(&ends, "a");
    let [here, there] = [BALL, OTHER].map(|body| generated_stops(&core, body));
    let within = format!(
        "[[line]]\nid = '{OTHER}/within'\nname = 'Within'\nkind = 'bus'\n\
         stops = ['{}', '{}']\nminutes = 1\nvehicles = 1\ncapacity = 1\nfare = 1\n",
        x.0, y.0
    );
    // The two stops of `within` count wherever the player is, as those of any line of a pack.
    let most = |others: usize| (MOST_STOPS - others) / 2;
    let apart = [ends.clone(), within.clone()].concat();
    assert!(is_planned(
        &[apart.clone(), many_lines(most(here + 2))].concat()
    ));
    assert!(!is_planned(
        &[apart.clone(), many_lines(most(here + 2) + 1)].concat()
    ));

    // A line without seats takes nobody over.
    let shut = ferry("shut", &stop("a"), &x.0).replace("capacity = 1", "capacity = 0");
    assert!(is_planned(
        &[apart.clone(), shut, many_lines(most(here + 2))].concat()
    ));

    let joined = [apart, ferry("over", &stop("a"), &x.0)].concat();
    let others = here + there + 4;
    assert!(is_planned(
        &[joined.clone(), many_lines(most(others))].concat()
    ));
    assert!(!is_planned(
        &[joined, many_lines(most(others) + 1)].concat()
    ));

    // The body that the trip goes to counts too.
    let goal = [ends, many_lines(most(here + there))].concat();
    let refused = game_at(&goal, "a").trip(&x.0);
    assert_eq!(refused, Err(TripError::NoWay(x.0.clone())));
    let goal = [goal, many_lines(1).replace("/l000", "/one-more")].concat();
    assert_eq!(game_at(&goal, "a").trip(&x.0), Err(TripError::TooManyStops));
}

/// Where lines of packs join many settled bodies, the generated lines of all of them count, and
/// the plan is refused with the reason.
#[test]
fn a_system_of_many_settled_bodies_in_a_row_is_refused_with_the_reason() {
    let row = |count: usize| {
        let mut records = [site("a", 0.0, 0.0), site("b", 10_000.0, 0.0), camps(BALL)].concat();
        let mut from = stop("a");
        for n in 0..count {
            let body = format!("{SYSTEM}/b{n:02}");
            let (to, record) = wild_site(&body, "x");
            records += &body_like_the_ball(&body);
            records += &camps(&body);
            records += &record;
            records += &ferry(&format!("f{n:02}"), &from, &to);
            from = to;
        }
        records
    };
    assert!(is_planned(&row(1)));
    // Each body of the row names two stops of a ferry and two or more of its own lines.
    let refused = game_at(&row(32), "a").trip(&stop("b")).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the lines of the system name more than 128 stops"
    );
}

/// No body of another system counts, also not the one that the trip goes to.
#[test]
fn generated_lines_of_another_system_count_for_nothing() {
    // In the other realm of the demo.
    let there = "auth:/ullendry/cawdry/far";
    let x = wild_site(there, "x");
    let ends = [
        site("a", 0.0, 0.0),
        site("b", 10_000.0, 0.0),
        camps(BALL),
        body_like_the_ball(there),
        camps(there),
        x.1,
    ]
    .concat();
    let core = game_at(&ends, "a");
    let here = generated_stops(&core, BALL);
    generated_stops(&core, there);
    let full = [ends, many_lines((MOST_STOPS - here) / 2)].concat();
    let refused = game_at(&full, "a").trip(&x.0);
    assert_eq!(refused, Err(TripError::NoWay(x.0)));
}

/// D15 for generated lines: two ports as far from the lowest one and from where the trip goes
/// have lines that are as good, and the one whose ID comes first is ridden, also where the port
/// slots are numbered the other way round, as `line-12` comes before `line-3`.
#[test]
fn of_two_generated_lines_that_are_as_good_the_one_whose_id_comes_first_is_ridden() {
    // A settlement in the middle of the faces that look along x, y and z, no other one, and a
    // site on the face behind the first, as far from the second as from the third.
    let goal = id(&format!("{BALL}/r1-0-0/goal"));
    // Small enough to walk anywhere within the longest wait, and a ride a quarter round it is a
    // train.
    let mut records = body_like_the_ball(BALL).replace(&format!("{RADIUS:?}"), "100000.0")
        + "[[generator_params]]\nid = 'region'\nparams.settlement = 0.0\nparams.ruin = 0.0\n\
           params.cave = 0.0\nparams.wild = 0.0\n\
           [[generator_params]]\nid = 'port'\nparams.ports = 31\n"
        + &format!(
            "[[site]]\nid = '{goal}'\nname = 'Goal'\nkind = 'wild'\nposition = [0.999, 0.999]\n"
        );
    let camps = [0, 2, 4].map(|face| format!("{BALL}/r{face}-0-0/camp"));
    for camp in &camps {
        records += &format!(
            "[[site]]\nid = '{camp}'\nname = 'Camp'\nkind = 'settlement'\n\
             position = [0.5, 0.5]\n\
             [[building]]\nid = '{camp}/hut'\nkind = 'house'\nposition = [0.0, 30.0]\n\
             footprint = [1.0, 1.0]\n"
        );
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("settings/demo/setting.toml");
    let setting = Setting::load_with_text(&path, "demo", "records/generators.toml", &records);
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let [hub, y, z] = camps.map(|camp| id(&camp));
    let found = (0..3_000).find_map(|seed| {
        let core = Core::new_game(setting.clone(), seed).unwrap();
        let ports = core.ports(&id(BALL)).unwrap();
        let line = |site: &PathId| {
            let port = ports.iter().find(|port| port.site == *site)?;
            let number: u32 = port.id.slot().strip_prefix("port-")?.parse().ok()?;
            Some((number, id(BALL).child(&format!("line-{number}")).unwrap()))
        };
        let [mut a, mut b] = [line(&y)?, line(&z)?];
        if a.0 > b.0 {
            (a, b) = (b, a);
        }
        // The higher slot has the ID that comes first.
        (ports.first()?.site == hub && b.1 < a.1).then_some((core, a.1, b.1))
    });
    let (mut core, lower_slot, first_id) = found.expect("a seed with two such lines");
    let timetable = |line: &PathId| {
        let line = core.line(line).unwrap();
        (line.minutes, line.vehicles, line.fare)
    };
    assert_eq!(timetable(&lower_slot), timetable(&first_id));
    let to = centre(&core, &hub);
    teleport(&mut core, to);
    let trip = core.trip(&goal).unwrap();
    assert_eq!(trip.legs.len(), 2, "{trip:?}");
    assert_eq!(
        trip.legs[0].line,
        Some(first_id),
        "not {lower_slot}: {trip:?}"
    );
}

// -- sim-first: one command makes the trip ------------------------------------

fn travel(core: &mut Core, to: &PathId) -> Result<Vec<Event>, CommandError> {
    core.command(Command::Travel { to: to.clone() })
}

/// One command of a trip by hand. Says whether the player lives.
fn part(core: &mut Core, events: &mut Vec<Event>, command: Command) -> bool {
    let done = core.command(command);
    events.extend(done.unwrap_or_else(|e| panic!("{e}")));
    !core.condition().dead
}

/// What a player does for the legs of a plan, one command after another, for as long as they live:
/// for a walk they let its time pass and are then at its end, and for a ride they buy a ticket if
/// they hold none, wait to its departure, board, and wait until they are there. Before each walk
/// they step to `outdoors`, if any.
fn by_hand(core: &mut Core, plan: &Trip, outdoors: Option<&Position>) -> Vec<Event> {
    let mut events = Vec::new();
    let wait = |units| Command::Wait {
        duration: GameTime(units),
    };
    for leg in &plan.legs {
        let lives = match &leg.line {
            None => {
                if let Some(to) = outdoors {
                    part(core, &mut events, Command::Teleport { to: to.clone() });
                }
                let walk = leg.arrival.0 - leg.departure.0;
                (walk == 0 || part(core, &mut events, wait(walk))) && {
                    let to = centre(core, &leg.to);
                    part(core, &mut events, Command::Teleport { to })
                }
            }
            Some(line) => {
                if core.ticket().is_none() {
                    let (line, to) = (line.clone(), leg.to.clone());
                    part(core, &mut events, Command::BuyTicket { line, to });
                }
                let early = leg.departure.0 - core.time().0;
                (early == 0 || part(core, &mut events, wait(early)))
                    && part(core, &mut events, Command::Board)
                    && core.ride().is_none_or(|ride| {
                        let left = ride.arrival.0 - core.time().0;
                        part(core, &mut events, wait(left))
                    })
            }
        };
        if !lives {
            break;
        }
    }
    events
}

/// What a command can change of a game, as the core says it.
#[derive(Debug, PartialEq)]
struct Seen {
    facts: Vec<Fact>,
    hash: String,
    save: Vec<u8>,
    time: GameTime,
    player: Player,
    money: u64,
    ticket: Option<Ticket>,
    ticks: u64,
}

fn seen(core: &Core) -> Seen {
    Seen {
        facts: core.facts().to_vec(),
        hash: core.state_hash(),
        save: core.save().unwrap(),
        time: core.time(),
        player: core.player().clone(),
        money: core.money(),
        ticket: core.ticket(),
        ticks: core.macro_ticks(),
    }
}

/// Makes the trip to a site by `Travel` in one of two games that are alike, and by hand in the
/// other, and gives the one of `Travel`. Both say and leave the same.
fn travel_as_by_hand(game: impl Fn() -> Core, to: &PathId) -> Core {
    let (mut travelled, mut walked) = (game(), game());
    let plan = walked.trip(to).unwrap_or_else(|e| panic!("{e}"));
    let events = travel(&mut travelled, to).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(events, by_hand(&mut walked, &plan, None));
    assert_eq!(seen(&travelled), seen(&walked));
    assert_replayed_and_loaded(&travelled);
    travelled
}

/// The facts of a trip are those of its commands, so a replay and a load need nothing new.
fn assert_replayed_and_loaded(core: &Core) {
    let setting = core.setting().clone();
    let replayed = Core::replay(setting.clone(), SEED, core.facts());
    let replayed = replayed.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(replayed.state_hash(), core.state_hash());
    let loaded = Core::load(setting, &core.save().unwrap());
    let (loaded, _) = loaded.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.state_hash(), core.state_hash());
}

/// [`any_network`], where a line can also come to a stop that it has named before.
fn any_network_with_loops() -> impl Strategy<Value = Network> {
    let more = prop::collection::vec(prop::collection::vec(0..3_usize, 0..=2), 5);
    (any_network(), more).prop_map(|(mut network, more)| {
        for (line, more) in network.lines.iter_mut().zip(more) {
            line.stops.extend(more);
            line.stops.dedup();
        }
        network
    })
}

proptest! {
    /// A2 of issue 300: on small random networks, also where a line names a stop twice, `Travel`
    /// and the trip by hand say the same and leave the same game.
    #[test]
    fn travel_leaves_the_game_of_the_trip_by_hand(network in any_network_with_loops()) {
        let records = records(&network);
        let game = || game_of(&network, &records);
        let to = stop(&goal(&network));
        let (mut travelled, mut walked) = (game(), game());
        let plan = walked.trip(&to).unwrap_or_else(|e| panic!("{e}"));
        if plan.legs.is_empty() {
            prop_assert_eq!(travel(&mut travelled, &to), Err(CommandError::AtDestination(to)));
        } else {
            let events = travel(&mut travelled, &to).unwrap_or_else(|e| panic!("{e}"));
            prop_assert_eq!(events, by_hand(&mut walked, &plan, None));
        }
        prop_assert_eq!(seen(&travelled), seen(&walked));
    }
}

/// The lines and the sites that the generators make are travelled as those of a pack are.
#[test]
fn travel_rides_a_generated_line_to_a_generated_site_as_by_hand() {
    let planet = id("auth:/corrowan/dassery/tannerow");
    let setting = demo_with("");
    let core = Core::new_game(setting.clone(), SEED).unwrap();
    let ports = core.ports(&planet).unwrap();
    let mut generated = ports.iter().filter(|port| port.site.layer() == Layer::Gen);
    let (from, to) = (
        &generated.next().unwrap().site,
        &generated.next().unwrap().site,
    );
    let game = || {
        let mut core = Core::new_game(setting.clone(), SEED).unwrap();
        let at = centre(&core, from);
        teleport(&mut core, at);
        core
    };
    let plan = game().trip(to).unwrap();
    let mut lines = plan.legs.iter().filter_map(|leg| leg.line.as_ref());
    assert!(lines.any(|line| line.layer() == Layer::Gen), "{plan:?}");
    let core = travel_as_by_hand(game, to);
    assert!(within(
        &core.player().position,
        &centre(&core, to),
        STOP_REACH
    ));
}

/// A4 of issue 300: the macro ticks of the hours that the trip covers ran, each once and in order.
#[test]
fn the_macro_ticks_that_a_trip_covers_run_in_order() {
    const HOUR: u64 = GameTime::HOUR.0;
    let records = [three_stops(), line("slow", &["a", "b"], [150, 1, ROOM, 1])].concat();
    let core = travel_as_by_hand(|| game_at(&records, "a"), &stop("b"));
    assert_eq!(core.time(), GameTime(150 * MINUTE));
    let ticked = core.facts().iter();
    let ticked = ticked.filter(|fact| matches!(fact.kind(), FactKind::Macro(_)));
    let ticked = ticked.map(|fact| fact.time().0);
    assert_eq!(ticked.collect::<Vec<_>>(), [HOUR, 2 * HOUR]);
    assert_eq!(core.macro_ticks(), 2);
    assert!(
        core.facts().is_sorted_by_key(Fact::time),
        "{:?}",
        core.facts()
    );
}

// -- sim-first: what is refused -----------------------------------------------

/// A3 of issue 300: the command refuses with this, and changes nothing.
fn assert_refused(core: &mut Core, to: &PathId, error: CommandError) {
    let before = seen(core);
    assert_eq!(travel(core, to), Err(error));
    assert_eq!(seen(core), before);
}

/// Sites and two lines of one ride each, from `a` to `b` and from `b` to `c`, with these fares,
/// and where the player starts, 100 m before `a`.
fn two_rides(fares: [u32; 2]) -> String {
    [
        three_stops(),
        site("home", -100.0, 0.0),
        line("first", &["a", "b"], [10, 1, ROOM, fares[0]]),
        line("second", &["b", "c"], [10, 1, ROOM, fares[1]]),
    ]
    .concat()
}

/// Fields of a body on which the radiation takes this many points of health in an hour, and
/// nothing else harms.
fn radiation(points: u32) -> String {
    format!(
        "environment.pressure = 101_325.0\nenvironment.oxygen = 0.21\n\
         environment.temperature = 280.0\nenvironment.radiation = {:e}\n\
         environment.toxicity = 0.0\n",
        f64::from(points + 1) * 1.0e-5
    )
}

/// A game on a ball with this radiation, with the player at the site with this name.
fn harmed(points: u32, records: &str, at: &str) -> Core {
    let setting = demo_with_ball(&radiation(points), records);
    let mut core = Core::new_game(setting, SEED).unwrap_or_else(|e| panic!("{e}"));
    let to = centre(&core, &stop(at));
    teleport(&mut core, to);
    core
}

#[test]
fn a_trip_that_the_plan_refuses_is_refused_with_its_reason() {
    let records = two_rides([1, 1]);
    let mut core = game_at(&records, "a");
    let nowhere = stop("nowhere");
    let refused = CommandError::Trip(TripError::NoSuchSite(nowhere.clone()));
    assert_eq!(refused.to_string(), format!("no site has the ID {nowhere}"));
    assert_refused(&mut core, &nowhere, refused);
    // On the demo's planet no walk and no line leads to the ball.
    let home = Core::new_game(demo_with(&records), SEED).unwrap();
    let mut core = home;
    let refused = CommandError::Trip(TripError::NoWay(stop("b")));
    assert_refused(&mut core, &stop("b"), refused);
}

#[test]
fn a_trip_to_where_the_player_is_is_refused() {
    let mut core = game_at(&two_rides([1, 1]), "a");
    let error = CommandError::AtDestination(stop("a"));
    assert_refused(&mut core, &stop("a"), error);
}

#[test]
fn a_trip_is_refused_aboard_on_a_ride_and_to_the_dead() {
    let records = two_rides([1, 1]);
    let mut core = Core::new_game(demo_with(&records), SEED).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    teleport(&mut core, to);
    core.command(Command::TakeOff).unwrap();
    assert_refused(&mut core, &stop("b"), CommandError::Aboard);

    let mut core = game_at(&records, "a");
    let (line, to) = (id(&format!("{BALL}/first")), stop("b"));
    core.command(Command::BuyTicket { line, to }).unwrap();
    core.command(Command::Board).unwrap();
    assert_refused(&mut core, &stop("c"), CommandError::Riding);

    let mut core = harmed(1_000, &records, "a");
    wait(&mut core, GameTime::HOUR.0);
    assert!(core.condition().dead);
    assert_refused(&mut core, &stop("c"), CommandError::Dead);
    // Before what else would refuse it: the player is at `a`.
    assert_refused(&mut core, &stop("a"), CommandError::Dead);
}

/// The fares of all rides together are asked for before anything changes, also where the player
/// would die before the ride that they cannot pay.
#[test]
fn a_trip_that_costs_more_than_the_player_has_is_refused_before_it_starts() {
    let records = two_rides([60_000, 60_000]);
    let second = CommandError::NotEnoughMoney(id(&format!("{BALL}/second")));
    let mut core = game_at(&records, "home");
    assert_eq!(core.money(), 100_000);
    assert_refused(&mut core, &stop("c"), second.clone());
    let mut core = harmed(1_000, &records, "home");
    assert_refused(&mut core, &stop("c"), second);
    // Just enough for both.
    let records = two_rides([60_000, 40_000]);
    let core = travel_as_by_hand(|| game_at(&records, "home"), &stop("c"));
    assert_eq!(core.money(), 0);
}

/// A game in which the player holds a ticket of the first line, and stands at home again.
fn with_ticket(records: &str) -> Core {
    let mut core = game_at(records, "a");
    let (line, to) = (id(&format!("{BALL}/first")), stop("b"));
    core.command(Command::BuyTicket { line, to }).unwrap();
    let to = centre(&core, &stop("home"));
    teleport(&mut core, to);
    core
}

#[test]
fn a_held_ticket_for_the_first_ride_is_used_and_not_paid_again() {
    let records = two_rides([60_000, 40_000]);
    let core = travel_as_by_hand(|| with_ticket(&records), &stop("c"));
    assert_eq!((core.money(), core.ticket()), (0, None));
    // One more than the player has left.
    let mut core = with_ticket(&two_rides([60_000, 40_001]));
    let error = CommandError::NotEnoughMoney(id(&format!("{BALL}/second")));
    assert_refused(&mut core, &stop("c"), error);
}

#[test]
fn a_held_ticket_for_another_ride_refuses_a_trip_that_rides() {
    // A ticket of the first line, and the first ride of the trip is the second.
    let mut core = with_ticket(&two_rides([1, 1]));
    let to = centre(&core, &stop("b"));
    teleport(&mut core, to);
    let held = CommandError::TicketHeld(id(&format!("{BALL}/first")));
    assert_refused(&mut core, &stop("c"), held);

    // The line of the ticket, to another stop. The walk to the stop is not made.
    let records = [three_stops(), site("home", -100.0, 0.0), through(1)].concat();
    let mut core = game_at(&records, "a");
    let line = id(&format!("{BALL}/through"));
    let to = stop("c");
    let ticket = Command::BuyTicket {
        line: line.clone(),
        to,
    };
    core.command(ticket).unwrap();
    let to = centre(&core, &stop("home"));
    teleport(&mut core, to);
    assert_refused(&mut core, &stop("b"), CommandError::TicketHeld(line));

    // The stop of the ticket, on another line.
    let [slow, quick] = pair([("slow", 20, 1), ("quick", 10, 1)]);
    let mut core = game_at(&[three_stops(), slow, quick].concat(), "a");
    let line = id(&format!("{BALL}/slow"));
    let ticket = Command::BuyTicket {
        line: line.clone(),
        to: stop("b"),
    };
    core.command(ticket).unwrap();
    assert_refused(&mut core, &stop("b"), CommandError::TicketHeld(line));
}

#[test]
fn a_trip_that_only_walks_keeps_the_ticket() {
    let records = [two_rides([1, 1]), site("shed", -200.0, 0.0)].concat();
    let core = travel_as_by_hand(|| with_ticket(&records), &stop("shed"));
    assert!(core.ticket().is_some());
}

/// `Board` takes no ride between two bodies, so no trip with one starts.
#[test]
fn a_trip_whose_ride_board_refuses_is_refused_before_it_starts() {
    let pad = "auth:/corrowan/dassery/pellerby/r0-1-1/pad";
    let door = "auth:/corrowan/dassery/pellerby/r0-1-1/door";
    let site_of = |id: &str, along: f64| {
        format!("[[site]]\nid = '{id}'\nname = 'x'\nkind = 'wild'\nposition = [{along}, 0.5]\n")
    };
    let records = [
        site("a", 0.0, 0.0),
        site_of(pad, 0.5),
        site_of(door, 0.5001),
        format!(
            "[[line]]\nid = '{SYSTEM}/hop'\nname = 'Hop'\nkind = 'shuttle'\nstops = ['{pad}', \
             '{}']\nminutes = 30\nvehicles = 1\ncapacity = {ROOM}\nfare = 9\n",
            stop("a")
        ),
    ]
    .concat();
    let mut core = game_at(&records, "a");
    let to = centre(&core, &id(door));
    teleport(&mut core, to);
    assert!(core.trip(&stop("a")).unwrap().legs.len() == 2);
    let error = CommandError::BetweenBodies(id(&format!("{SYSTEM}/hop")));
    assert_refused(&mut core, &stop("a"), error);
}

/// The plan takes a departure that rides by a stop on another body, and `Board` takes none such:
/// the one that it does take goes straight and is an hour later. Also for a ride after a walk,
/// where `Board` would take a straight one as early as planned if the player were at the stop
/// now.
#[test]
fn a_trip_whose_ride_board_would_make_later_than_planned_is_refused() {
    let pad = "auth:/corrowan/dassery/pellerby/r0-1-1/pad";
    let stops: Vec<_> = [stop("a"), id(pad), stop("c"), stop("a"), stop("c")]
        .iter()
        .map(|id| format!("'{id}'"))
        .collect();
    let records = [
        three_stops(),
        format!("[[site]]\nid = '{pad}'\nname = 'Pad'\nkind = 'wild'\nposition = [0.5, 0.5]\n"),
        format!(
            "[[line]]\nid = '{SYSTEM}/round'\nname = 'Round'\nkind = 'shuttle'\nstops = [{}]\n\
             minutes = 30\nvehicles = 1\ncapacity = {ROOM}\nfare = 9\n",
            stops.join(", ")
        ),
    ]
    .concat();
    let mut core = game_at(&records, "a");
    let planned = core.trip(&stop("c")).unwrap();
    assert_eq!(legs(&planned), [("round", "a", "c", 0, 60 * MINUTE)]);
    let error = CommandError::BetweenBodies(id(&format!("{SYSTEM}/round")));
    assert_refused(&mut core, &stop("c"), error.clone());

    // 50 m from `a`, 5 minutes of walk: a straight ride leaves at 150 minutes, before the walk
    // ends, and the next one by the pad at 240.
    let mut core = game_at(&[records, site("home", -50.0, 0.0)].concat(), "home");
    let duration = GameTime(148 * MINUTE);
    core.command(Command::Wait { duration }).unwrap();
    let planned = core.trip(&stop("c")).unwrap();
    let ride = planned.legs.last().unwrap();
    assert_eq!(
        (planned.legs.len(), ride.departure.0, ride.arrival.0),
        (2, 240 * MINUTE, 300 * MINUTE)
    );
    assert_refused(&mut core, &stop("c"), error);
}

/// A plan sets out from the place below a player in the air, and a ticket is not sold up there.
#[test]
fn a_trip_that_starts_with_a_ride_is_refused_above_the_stop_as_the_ticket_is() {
    let mut core = game_at(&two_rides([1, 1]), "a");
    let mut up = core.player().position.clone();
    up.coordinates = up.coordinates.map(|x| x * (1.0 + 20.0 / RADIUS));
    teleport(&mut core, up);
    let error = CommandError::NotAtStop(id(&format!("{BALL}/first")));
    assert_refused(&mut core, &stop("b"), error);
}

// -- sim-first: on the way ----------------------------------------------------

/// Health lasts 100 hours over the points, and the trip takes 40 minutes: a walk of 10, a wait
/// of 10 for the vehicle, a ride of 10 and a walk of 10.
#[test]
fn a_trip_ends_where_the_player_dies() {
    let records = [
        three_stops(),
        site("home", -100.0, 0.0),
        site("work", 10_100.0, 0.0),
        line("bus", &["a", "b"], [10, 1, ROOM, 1]),
    ]
    .concat();
    // Where the player is then: at a site, on the ride, or with the ticket in hand.
    for (points, site, riding, ticket) in [
        (1_000, Some("home"), false, false),
        (400, Some("a"), false, true),
        (220, None, true, false),
        (170, Some("b"), false, false),
    ] {
        let core = travel_as_by_hand(|| harmed(points, &records, "home"), &stop("work"));
        assert!(core.condition().dead, "{points}");
        assert_eq!(core.ride().is_some(), riding, "{points}");
        assert_eq!(core.ticket().is_some(), ticket, "{points}");
        if let Some(site) = site {
            assert_eq!(
                core.player().position,
                centre(&core, &stop(site)),
                "{points}"
            );
        }
    }
    let core = travel_as_by_hand(|| harmed(100, &records, "home"), &stop("work"));
    assert!(!core.condition().dead);
}

/// A walk of a trip takes the harm of the body, also where it starts in a building. By hand, the
/// player who steps out of the building and walks from there is harmed as much.
#[test]
fn a_building_does_not_protect_the_walk_of_a_trip() {
    let hut = |at: &str| {
        format!(
            "[[building]]\nid = '{}/hut'\nkind = 'workshop'\nposition = [0.0, 0.0]\n\
             footprint = [30.0, 30.0]\n",
            stop(at)
        )
    };
    let records = [
        three_stops(),
        site("home", -100.0, 0.0),
        site("work", 10_100.0, 0.0),
        site("yard", -100.0, 100.0),
        hut("home"),
        hut("a"),
        line("bus", &["a", "b"], [10, 1, ROOM, 1]),
    ]
    .concat();
    let game = || harmed(60, &records, "home");
    let (mut travelled, mut walked) = (game(), game());
    assert_eq!(travelled.condition().radiation, 0);
    let plan = walked.trip(&stop("work")).unwrap();
    travel(&mut travelled, &stop("work")).unwrap();
    let outdoors = centre(&walked, &stop("yard"));
    by_hand(&mut walked, &plan, Some(&outdoors));
    assert_eq!(seen(&travelled), seen(&walked));
    assert_eq!(travelled.condition(), walked.condition());
    // 10 minutes of walk, ride and walk each, and the wait in the hut at `a` takes nothing.
    assert_eq!(travelled.condition().health, 100 - 30);
    assert_replayed_and_loaded(&travelled);
}

/// A walk of no time, to a site at the same place, is no wait.
#[test]
fn a_walk_of_no_time_is_no_wait() {
    let records = [
        three_stops(),
        site("twin", 10_000.0, 0.0),
        line("bus", &["a", "b"], [10, 1, ROOM, 1]),
    ]
    .concat();
    let game = || game_at(&records, "a");
    let plan = game().trip(&stop("twin")).unwrap();
    assert_eq!(legs(&plan)[1], ("", "b", "twin", 36_000, 36_000));
    travel_as_by_hand(game, &stop("twin"));
}

/// A line names `a` twice, or has a second stop within reach of `a`. `Board` takes the first
/// departure that gets there, the plan the one that it can walk to and that gets there first, so
/// `Travel` waits to that one.
#[test]
fn travel_waits_to_the_departure_of_the_plan_where_board_would_take_an_earlier_one() {
    // A leg is 10 minutes. The vehicles are 15 minutes apart, and at 14 the next one from `a`
    // goes by `b` to `c`, and the one after it goes there straight.
    const LEG: u64 = 10 * MINUTE;
    let records = [
        three_stops(),
        line("loop", &["a", "b", "a", "c"], [10, 4, ROOM, 1]),
    ]
    .concat();
    let game = || {
        let mut core = game_at(&records, "a");
        wait(&mut core, LEG * 14 / 10);
        core
    };
    let mut core = game();
    let (ridden, to) = (id(&format!("{BALL}/loop")), stop("c"));
    core.command(Command::BuyTicket { line: ridden, to })
        .unwrap();
    let first = core.boarding().unwrap();
    assert_eq!(first.departure.time.0, LEG * 15 / 10);
    assert_eq!(first.arrival.0, LEG * 45 / 10);

    let core = travel_as_by_hand(game, &stop("c"));
    assert_eq!(core.time().0, LEG * 3);

    // `d` is 4 m from `a`, and the vehicle that leaves it at once is gone before a walk gets
    // there. `Board` takes it from `a`, and it is at `c` as early as the next from `a`.
    let records = [
        three_stops(),
        site("d", 4.0, 0.0),
        line("near", &["d", "a", "c"], [10, 1, ROOM, 1]),
    ]
    .concat();
    let game = || game_at(&records, "a");
    let mut core = game();
    let (ridden, to) = (id(&format!("{BALL}/near")), stop("c"));
    core.command(Command::BuyTicket { line: ridden, to })
        .unwrap();
    assert_eq!(core.boarding().unwrap().departure.time.0, 0);

    let core = travel_as_by_hand(game, &stop("c"));
    assert_eq!(core.time().0, LEG * 2);

    // Health lasts 6 minutes, and that wait is 10: the player dies in it, with the ticket.
    let core = travel_as_by_hand(|| harmed(1_000, &records, "a"), &stop("c"));
    assert!(core.condition().dead);
    assert_eq!((core.ride(), core.ticket().is_some()), (None, true));
}

/// A body of low gravity, on which a walk of 4.5 m takes longer than a ride of a minute. No
/// ticket is sold to a stop within 5 m, so the plan has no such ride.
#[test]
fn a_trip_plans_no_ride_to_a_stop_within_reach_of_where_it_is_boarded() {
    let low = "auth:/corrowan/dassery/low";
    let at = |name: &str| format!("{low}/r0-0-0/{name}");
    let site_of = |name: &str, metres: f64| {
        let along = 0.5 + (metres / RADIUS) / std::f64::consts::FRAC_PI_2;
        format!(
            "[[site]]\nid = '{}'\nname = 'x'\nkind = 'wild'\nposition = [{along}, 0.5]\n",
            at(name)
        )
    };
    let line_to = |slot: &str, to: &str| {
        format!(
            "[[line]]\nid = '{low}/{slot}'\nname = 'x'\nkind = 'tram'\nstops = ['{}', '{}']\n\
             minutes = 1\nvehicles = 1\ncapacity = {ROOM}\nfare = 1\n",
            at("x"),
            at(to)
        )
    };
    let records = [
        format!(
            "[[body]]\nid = '{low}'\nname = 'Low'\nkind = 'moon'\nradius = {RADIUS:?}\n\
             region_grid = 1\ngm = {:?}\n",
            0.5 * RADIUS * RADIUS
        ),
        site("a", 0.0, 0.0),
        site_of("x", 0.0),
        site_of("y", 4.5),
        site_of("z", 6.0),
        line_to("short", "y"),
        line_to("long", "z"),
    ]
    .concat();
    let game = || {
        let mut core = game_at(&records, "a");
        let to = centre(&core, &id(&at("x")));
        teleport(&mut core, to);
        core
    };
    let core = game();
    let ridden = |to: &str| {
        let plan = core.trip(&id(&at(to))).unwrap();
        plan.legs
            .iter()
            .map(|leg| leg.line.is_some())
            .collect::<Vec<_>>()
    };
    assert_eq!(ridden("y"), [false]);
    assert_eq!(ridden("z"), [true]);
    for to in ["y", "z"] {
        let (mut travelled, mut walked) = (game(), game());
        let plan = walked.trip(&id(&at(to))).unwrap();
        travel(&mut travelled, &id(&at(to))).unwrap_or_else(|e| panic!("{to}: {e}"));
        by_hand(&mut walked, &plan, None);
        assert_eq!(seen(&travelled), seen(&walked), "{to}");
    }
}

// -- suspended lines ----------------------------------------------------------

const HOUR: u64 = GameTime::HOUR.0;

/// `line`, which the market at the site `a` supplies.
fn supplied(line: String) -> String {
    format!("{line}supplied_by = '{}/market'\n", stop("a"))
}

/// The market at the site `a`, which the tick of the first hour takes the last unit of. News of
/// 20 percent less use brings one unit a tick back.
fn dry_market() -> String {
    format!(
        "[[market]]\nid = '{}/market'\ngood = 'cell'\nstock = 1\ntarget_stock = 1\n\
         capacity = 5\nproduction_per_tick = 9\nconsumption_per_tick = 10\nbase_price = 1\n\
         min_price = 1\nmax_price = 1\n",
        stop("a")
    )
}

/// `a`, `b` 2 km from it and `c` 20 km from it.
fn far_stops() -> String {
    [
        site("a", 0.0, 0.0),
        site("b", 2_000.0, 0.0),
        site("c", 20_000.0, 0.0),
    ]
    .concat()
}

fn ticket(line: &str, to: &str) -> Command {
    Command::BuyTicket {
        line: id(&format!("{BALL}/{line}")),
        to: stop(to),
    }
}

fn suspended(line: &str) -> CommandError {
    CommandError::LineSuspended(id(&format!("{BALL}/{line}")))
}

fn at_site(core: &Core, name: &str) -> bool {
    within(
        &core.player().position,
        &centre(core, &stop(name)),
        STOP_REACH,
    )
}

/// A line whose next departure from `a` is at this many minutes, with legs of that length too.
fn one_departure(minutes: u32) -> Core {
    let line = supplied(line("fast", &["a", "b"], [minutes / 2, 1, ROOM, 3]));
    let mut core = game_at(&[far_stops(), dry_market(), line].concat(), "a");
    wait(&mut core, MINUTE);
    core
}

#[test]
fn board_leaves_the_player_on_foot_where_a_tick_of_its_wait_suspends_the_line() {
    // The departure after the tick, and the one at the time of the tick.
    for minutes in [80, 60] {
        let mut core = one_departure(minutes);
        core.command(ticket("fast", "b")).unwrap();
        let departure = core.boarding().unwrap().departure.time.0;
        assert_eq!(departure, u64::from(minutes) * MINUTE);
        let events = core.command(Command::Board).unwrap();
        let passed = Event::TimePassed { now: core.time() };
        assert_eq!(events.last(), Some(&passed));
        assert_eq!(core.time().0, departure);
        assert_eq!((core.ride(), at_site(&core, "a")), (None, true));
        assert!(core.ticket().is_some());
        assert_eq!(core.boarding(), Err(suspended("fast")));
        assert_eq!(core.command(Command::Board), Err(suspended("fast")));
    }
}

#[test]
fn a_rider_arrives_where_their_line_is_suspended_on_the_way() {
    let line = supplied(line("fast", &["a", "b"], [80, 1, ROOM, 3]));
    let mut core = game_at(&[far_stops(), dry_market(), line].concat(), "a");
    core.command(ticket("fast", "b")).unwrap();
    core.command(Command::Board).unwrap();
    wait(&mut core, 80 * MINUTE);
    assert_eq!((core.ride(), at_site(&core, "b")), (None, true));
    assert_eq!(core.departures(&stop("b"), 10), []);
}

#[test]
fn a_ticket_of_a_suspended_line_stops_no_other_and_is_not_paid_back() {
    let records = [
        far_stops(),
        dry_market(),
        supplied(line("fast", &["a", "b"], [10, 1, ROOM, 3])),
        line("slow", &["a", "b"], [30, 1, ROOM, 5]),
    ]
    .concat();
    let game = || {
        let mut core = game_at(&records, "a");
        core.command(ticket("fast", "b")).unwrap();
        wait(&mut core, HOUR);
        core
    };
    let mut core = game();
    let money = core.money();
    assert_eq!(core.command(ticket("fast", "b")), Err(suspended("fast")));
    core.command(ticket("slow", "b")).unwrap();
    assert_eq!(core.money(), money - 5);
    assert_eq!(core.ticket().unwrap().line, id(&format!("{BALL}/slow")));
    assert_replayed_and_loaded(&core);

    // And `Travel` treats the ticket in the same way.
    let mut core = game();
    travel(&mut core, &stop("b")).unwrap();
    assert_eq!((core.money(), core.ticket()), (money - 5, None));
    assert!(at_site(&core, "b"));
    assert_replayed_and_loaded(&core);
}

/// The plan walks to `b` and rides from there. The line is suspended while the player walks.
#[test]
fn travel_ends_where_it_would_board_a_line_that_was_suspended_on_the_way() {
    let line = supplied(line("far", &["b", "c"], [10, 1, ROOM, 3]));
    let mut core = game_at(&[far_stops(), dry_market(), line].concat(), "a");
    let plan = trip(&core, "c");
    assert_eq!(plan.legs.len(), 2);
    assert!(plan.legs[0].line.is_none() && plan.legs[0].arrival.0 > HOUR);
    let money = core.money();
    let events = travel(&mut core, &stop("c")).unwrap();
    assert!(at_site(&core, "b"));
    assert_eq!((core.money(), core.ticket()), (money, None));
    let bought = |e: &Event| matches!(e, Event::TicketBought { .. });
    assert!(!events.iter().any(bought), "{events:?}");
    assert_replayed_and_loaded(&core);
}

/// The wait for the departure is that of `Board`: the trip ends with the ticket.
#[test]
fn travel_ends_where_a_tick_of_the_wait_of_board_suspends_the_line() {
    let mut core = one_departure(80);
    assert_eq!(trip(&core, "b").legs[0].departure.0, 80 * MINUTE);
    let events = travel(&mut core, &stop("b")).unwrap();
    let boarded = |e: &Event| matches!(e, Event::Boarded { .. });
    assert!(!events.iter().any(boarded), "{events:?}");
    assert_eq!((core.time().0, at_site(&core, "a")), (80 * MINUTE, true));
    assert!(core.ticket().is_some());
    assert_replayed_and_loaded(&core);
}

/// The plan takes a later departure than `Board` would (D39), so `Travel` waits to it itself.
#[test]
fn travel_ends_where_a_tick_of_its_wait_to_a_departure_suspends_the_line() {
    let records = [
        three_stops(),
        dry_market(),
        supplied(line("loop", &["a", "b", "a", "c"], [10, 4, ROOM, 1])),
    ]
    .concat();
    let mut core = game_at(&records, "a");
    wait(&mut core, 59 * MINUTE);
    let departure = trip(&core, "c").legs[0].departure.0;
    assert_eq!(departure, 65 * MINUTE);
    let events = travel(&mut core, &stop("c")).unwrap();
    let boarded = |e: &Event| matches!(e, Event::Boarded { .. });
    assert!(!events.iter().any(boarded), "{events:?}");
    assert_eq!((core.time().0, at_site(&core, "a")), (departure, true));
    assert!(core.ticket().is_some());
    assert_replayed_and_loaded(&core);
}

/// The player holds a ticket of a suspended line, which runs again while they walk to the stop of
/// another: the ticket is then in the way of that ride.
#[test]
fn travel_ends_where_the_line_of_a_held_ticket_runs_again_on_the_way() {
    let records = [
        far_stops(),
        dry_market(),
        supplied(line("fast", &["a", "b"], [10, 1, ROOM, 3])),
        line("far", &["b", "c"], [10, 1, ROOM, 3]),
    ]
    .concat();
    let mut core = game_at(&records, "a");
    core.command(ticket("fast", "b")).unwrap();
    wait(&mut core, HOUR);
    let news = format!(
        r#"[{{"reply": {{"answer": "{{\"market\": \"{0}/market\", \"percent\": -20, \"text\": \"News.\"}}"}}}}]"#,
        stop("a")
    );
    let fake = FakeProvider::from_transcript(&news).unwrap();
    core.set_provider(Some(Box::new(fake)));
    let market = id(&format!("{}/market", stop("a")));
    core.command(Command::ConsultNarrator { market }).unwrap();
    core.pump();
    let plan = trip(&core, "c");
    assert!(plan.legs[0].line.is_none() && plan.legs[1].line.is_some());
    let money = core.money();
    travel(&mut core, &stop("c")).unwrap();
    assert!(at_site(&core, "b"));
    assert_eq!(core.money(), money);
    assert_eq!(core.ticket().unwrap().line, id(&format!("{BALL}/fast")));
}
