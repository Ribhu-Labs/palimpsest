//! B19: hunting lowers a region's count, which grows back, and a killed resident stays dead
//! (Issue #310, R2 and A1; `docs/adr/0022-life-wildlife-and-combat.md`, "Attack and hunting").
//!
//! Through the public API, in the setting of the sample save `golden/saves/v1-kill.jsonl`: a moon
//! of 1500 m with one species of grazers, settlements with residents, and two weapons in a camp,
//! each of which kills anything there with one hit.

use std::{f64::consts::FRAC_PI_2, path::Path};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core, Event},
    fact::Position,
    generators::SiteKind,
    lookup::{Entity, EntityKind},
    path_id::PathId,
    setting::Setting,
};

const GRAZER: &str = "auth:/rim/lode/pebble/grazer";
const REGION: &str = "gen:/rim/lode/pebble/r0-3-3";
const GUN: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/stud-driver";
const PICK: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/pick";
/// A herd that was hunted grows back its mean count in this long.
const PERIOD: u64 = 360 * GameTime::DAY.0;

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn setting() -> Setting {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    let setting = Setting::load(&fixtures.join("v1-kill/setting.toml"));
    setting.unwrap_or_else(|error| panic!("{error}"))
}

fn game() -> Core {
    Core::new_game(setting(), 7).unwrap()
}

fn go(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

fn wait(core: &mut Core, mut units: u64) {
    // A single wait is at most 30 days.
    while units > 0 {
        let duration = GameTime(units.min(30 * GameTime::DAY.0));
        core.command(Command::Wait { duration }).unwrap();
        units -= duration.0;
    }
}

/// A new game with both weapons taken.
fn armed() -> Core {
    let mut core = game();
    for item in [GUN, PICK] {
        let place = core.entity(&id(item)).unwrap().expect(item).position;
        go(&mut core, &place);
        core.command(Command::Take { item: id(item) }).unwrap();
    }
    core
}

/// Goes to `target` and attacks straight down, which kills it.
fn kill(core: &mut Core, weapon: &str, target: &Entity) {
    go(core, &target.position);
    core.attack(Some(id(weapon)), 0.0, -FRAC_PI_2).unwrap();
    let killed = Event::Killed {
        target: target.id.clone(),
    };
    // A later rule can make more happen in the same step.
    let events = core.step().unwrap();
    assert!(events.contains(&killed), "{events:?}");
}

fn apart(a: &Position, b: &Position) -> f64 {
    let off = [0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]);
    off.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn herd() -> PathId {
    id(&format!("{REGION}/herd-grazer"))
}

/// Kills `count` grazers of the herd of the region, by turns with the two weapons, each time the
/// nearest one to where the player is. Gives their IDs.
fn hunt(core: &mut Core, count: usize) -> Vec<PathId> {
    let mut killed = Vec::new();
    for k in 0..count {
        let here = core.player().position.clone();
        let near = core.nearby(300.0).unwrap().into_iter();
        let grazer = near
            .filter(|one| one.kind == EntityKind::Animal && one.parent == herd())
            .min_by(|a, b| apart(&a.position, &here).total_cmp(&apart(&b.position, &here)))
            .expect("a grazer of the herd");
        kill(core, [PICK, GUN][k % 2], &grazer);
        killed.push(grazer.id);
    }
    killed
}

fn population(core: &Core) -> u64 {
    core.population(&id(REGION), &id(GRAZER)).unwrap()
}

/// What the region has at the time of `core` in a game without a kill.
fn unhunted(core: &Core) -> u64 {
    let mut whole = game();
    wait(&mut whole, core.time().0);
    population(&whole)
}

/// The mean count of the herd: over a season, whose wave goes as far above it as below it.
fn mean_count() -> u64 {
    let mut core = game();
    let mut sum = 0;
    for _ in 0..360 {
        sum += population(&core);
        wait(&mut core, GameTime::DAY.0);
    }
    (sum + 180) / 360
}

#[test]
fn killing_animals_lowers_the_count_of_the_region_by_that_number() {
    let mut core = armed();
    for count in [1, 2, 4] {
        let before = population(&core);
        let killed = hunt(&mut core, count);
        assert_eq!(population(&core), before - count as u64);
        for one in killed {
            assert_eq!(core.entity(&one), Ok(None), "{one}");
        }
    }
    assert_eq!(population(&core), unhunted(&core) - 7);
}

/// The first animal is back as soon as the mean count times the time since the last kill makes 360
/// days, and not a unit of time before: a period a day longer or shorter gives another time. From
/// there the reference steps an hour at a time, and gives back an animal each time the mean count
/// over 360 days has added up to one, up to the count of a herd that nobody hunted.
#[test]
fn a_hunted_count_grows_back_as_a_reference_that_steps_has_it() {
    let mean = mean_count();
    let mut core = armed();
    hunt(&mut core, 5);
    let mut whole = game();
    wait(&mut whole, core.time().0);
    let left = population(&core);
    assert_eq!(left, population(&whole) - 5);
    let due = PERIOD.div_ceil(mean);
    wait(&mut core, due - 1);
    assert_eq!(population(&core), left, "{mean}");
    wait(&mut core, 1);
    assert_eq!(population(&core), left + 1, "{mean}");
    wait(&mut whole, due);
    // In animals times units of time.
    let mut owed = u128::from(mean) * u128::from(due);
    let mut grown = left;
    for hour in 1..=240 {
        wait(&mut core, GameTime::HOUR.0);
        wait(&mut whole, GameTime::HOUR.0);
        owed += u128::from(mean) * u128::from(GameTime::HOUR.0);
        while owed >= u128::from(PERIOD) {
            owed -= u128::from(PERIOD);
            grown += 1;
        }
        let expected = grown.min(population(&whole));
        assert_eq!(population(&core), expected, "after {hour} hours");
    }
    // It grew, and reached the count of the herd that nobody hunted.
    assert!(grown > left + 5, "{mean}");
    assert_eq!(population(&core), population(&whole));
}

/// Goes to a resident of a generated settlement of the moon, and gives them.
fn to_a_resident(core: &mut Core) -> Entity {
    for face in 0..6 {
        for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))) {
            let region = id(&format!("gen:/rim/lode/pebble/r{face}-{i}-{j}"));
            for site in core.contents(&region).unwrap() {
                if site.kind != EntityKind::Site(SiteKind::Settlement) {
                    continue;
                }
                go(core, &site.position);
                let mut near = core.nearby(100.0).unwrap().into_iter();
                if let Some(resident) = near.find(|one| one.kind == EntityKind::Resident) {
                    go(core, &resident.position);
                    return resident;
                }
            }
        }
    }
    panic!("no resident");
}

/// Everything in the site with this ID and in its buildings, and everything within 300 m of the
/// player.
fn shown(core: &Core, site: &PathId) -> Vec<PathId> {
    let mut found = core.contents(site).unwrap();
    for made in found.clone() {
        found.extend(core.contents(&made.id).unwrap());
    }
    found.extend(core.nearby(300.0).unwrap());
    found.into_iter().map(|one| one.id).collect()
}

#[test]
fn a_killed_resident_is_dead_after_a_save_a_load_and_30_days_and_in_nobodys_schedule() {
    let mut core = armed();
    let resident = to_a_resident(&mut core);
    let site = id(resident.id.as_str().rsplit_once('/').unwrap().0);
    assert!(shown(&core, &site).contains(&resident.id));
    kill(&mut core, PICK, &resident);
    let saved = core.save().unwrap();
    let (mut core, report) = Core::load(setting(), &saved).unwrap();
    assert_eq!(report.differences, []);
    // Through the day, and on each of 30 days.
    for day in 0..=30 {
        for hours in [0, 6, 6, 6] {
            wait(&mut core, hours * GameTime::HOUR.0);
            // Nobody works out where they are.
            let evaluations = core.schedule_evaluations();
            assert_eq!(core.entity(&resident.id), Ok(None), "day {day}");
            assert_eq!(core.schedule_evaluations(), evaluations, "day {day}");
            let shown = shown(&core, &site);
            assert!(!shown.contains(&resident.id), "day {day}");
            // The others of the settlement are still there.
            assert!(shown.iter().any(|one| one.slot().starts_with("resident-")));
        }
        wait(&mut core, 6 * GameTime::HOUR.0);
    }
}
