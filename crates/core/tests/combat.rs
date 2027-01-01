//! Attacks, what they hit, and what a kill leaves behind (ADR 0022, "Attack and hunting"). The
//! setting is that of the sample save `golden/saves/v1-kill.jsonl`: a moon of 1500 m with
//! grazers that stand, and two weapons in the camp that kill with one hit.

use std::{num::NonZeroU32, path::Path, sync::LazyLock};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event},
    fact::Position,
    frame::Frame,
    generators::Body,
    lookup::{Entity, EntityKind},
    path_id::PathId,
    region::Region,
    setting::Setting,
};

const PEBBLE: &str = "auth:/rim/lode/pebble";
const CAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1";
const BOLT: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/bolt-gun";
const PICK: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/pick";
const LAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp";
const RADIUS: f64 = 1_500.0;
/// The height of the eyes and the middle of a grazer of 1.2 m above what they stand on.
const EYES: f64 = 1.7;
const MIDDLE: f64 = 0.6;

fn setting(name: &str) -> Setting {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    let setting = Setting::load(&fixtures.join(name).join("setting.toml"));
    setting.unwrap_or_else(|error| panic!("{error}"))
}

static KILL: LazyLock<Setting> = LazyLock::new(|| setting("v1-kill"));

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn game() -> Core {
    Core::new_game(KILL.clone(), 7).unwrap()
}

fn go(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

fn entity(core: &Core, id: &PathId) -> Entity {
    let found = core.entity(id).unwrap();
    found.unwrap_or_else(|| panic!("{id} is not there"))
}

fn fetch(core: &mut Core, item: &str) -> PathId {
    let item = id(item);
    let place = entity(core, &item).position;
    go(core, &place);
    core.command(Command::Take { item: item.clone() }).unwrap();
    item
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let length = dot(a, a).sqrt();
    a.map(|x| x / length)
}

/// `position`, `by` metres farther from the centre of its body.
fn raised(position: &Position, by: f64) -> Position {
    let up = unit(position.coordinates);
    Position {
        body: position.body.clone(),
        coordinates: [0, 1, 2].map(|k| position.coordinates[k] + up[k] * by),
    }
}

fn apart(a: &Position, b: &Position) -> f64 {
    let off = [0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]);
    dot(off, off).sqrt()
}

/// The animals near the player, the nearest first.
fn animals(core: &Core) -> Vec<Entity> {
    let here = core.player().position.clone();
    let mut found = core.nearby(300.0).unwrap();
    found.retain(|one| one.kind == EntityKind::Animal);
    found.sort_by(|a, b| apart(&a.position, &here).total_cmp(&apart(&b.position, &here)));
    found
}

/// The heading and the pitch from the eyes of the player to `to`.
fn aim(core: &Core, to: &Position) -> (f64, f64) {
    let eyes = raised(&core.player().position, EYES);
    let way = unit([0, 1, 2].map(|k| to.coordinates[k] - eyes.coordinates[k]));
    let up = unit(eyes.coordinates);
    let grid = NonZeroU32::new(5).unwrap();
    let body = Body {
        radius: RADIUS,
        region_grid: grid,
    };
    let frame = Frame::surface(Region::at(up, grid), body).unwrap();
    // East and north of the region, along the horizon here.
    let [east, north] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(|axis| {
        let [to, from] = [axis, [0.0; 3]].map(|at| frame.to_parent(at));
        let axis = [0, 1, 2].map(|k| to[k] - from[k]);
        let off = dot(axis, up);
        [0, 1, 2].map(|k| axis[k] - off * up[k])
    });
    let rise = dot(way, up);
    let level = [0, 1, 2].map(|k| way[k] - rise * up[k]);
    // `level = a * east + b * north`, and the two need not be at a right angle here.
    let [ee, nn, en] = [dot(east, east), dot(north, north), dot(east, north)];
    let [le, ln] = [dot(level, east), dot(level, north)];
    let (a, b) = (le * nn - ln * en, ln * ee - le * en);
    (a.atan2(b), rise.clamp(-1.0, 1.0).asin())
}

/// Attacks at the middle of a grazer and takes the step.
fn attack(core: &mut Core, weapon: Option<&PathId>, at: &Position) -> Vec<Event> {
    let (heading, pitch) = aim(core, &raised(at, MIDDLE));
    assert_eq!(core.attack(weapon.cloned(), heading, pitch), Ok(()));
    core.step().unwrap()
}

fn hit(target: &PathId) -> Vec<Event> {
    let target = target.clone();
    vec![Event::Hit { target }]
}

fn killed(target: &PathId) -> Vec<Event> {
    let target = target.clone();
    vec![Event::Killed { target }]
}

/// A game with the player where the nearest grazer to the start stands, and that grazer.
fn by_a_grazer() -> (Core, Entity) {
    let mut core = game();
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &grazer.position);
    (core, grazer)
}

/// A grazer has 60 of health, and a blow without a weapon takes 10.
#[test]
fn a_grazer_takes_six_blows_without_a_weapon() {
    let (mut core, grazer) = by_a_grazer();
    for _ in 0..5 {
        assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    }
    assert_eq!(
        attack(&mut core, None, &grazer.position),
        killed(&grazer.id)
    );
}

#[test]
fn close_up_a_weapon_hits_the_nearest_target_wherever_the_aim_is() {
    let mut core = game();
    let pick = fetch(&mut core, PICK);
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &grazer.position);
    assert_eq!(core.attack(Some(pick), 0.0, 1.5), Ok(()));
    assert_eq!(core.step(), Ok(killed(&grazer.id)));
}

/// The pick reaches 2.5 m, and a blow without a weapon 2 m, from the eyes to the grazer.
#[test]
fn a_blow_does_not_reach_farther_than_its_weapon() {
    let mut core = game();
    let pick = fetch(&mut core, PICK);
    let grazer = animals(&core).swap_remove(0);
    for (weapon, gap, reaches) in [
        (None, 2.05, false),
        (None, 1.95, true),
        (Some(&pick), 2.55, false),
        (Some(&pick), 2.45, true),
    ] {
        // Over the grazer, with the eyes `gap` from it. The step drops the player by 1 mm.
        go(
            &mut core,
            &raised(&grazer.position, gap + 2.0 * MIDDLE - EYES),
        );
        let events = attack(&mut core, weapon, &grazer.position);
        assert_eq!(events != [], reaches, "{gap}: {events:?}");
    }
}

#[test]
fn a_ranged_weapon_hits_what_it_is_aimed_at() {
    let mut core = game();
    let bolt = fetch(&mut core, BOLT);
    let here = core.player().position.clone();
    // Far enough that no blow reaches it, and near enough that every shot of the cone does.
    let grazer = animals(&core);
    let grazer = grazer
        .into_iter()
        .find(|one| apart(&one.position, &here) > 5.0);
    let grazer = grazer.unwrap();
    assert!(apart(&grazer.position, &here) < 25.0);
    assert_eq!(core.attack(Some(bolt.clone()), 0.0, 1.5), Ok(()));
    assert_eq!(core.step(), Ok(vec![]), "a shot into the sky");
    assert_eq!(
        attack(&mut core, Some(&bolt), &grazer.position),
        killed(&grazer.id)
    );
}

/// From any place on the moon, the poles included, an aimed shot at a near grazer hits it.
#[test]
fn a_shot_is_aimed_by_heading_and_pitch_from_anywhere() {
    let mut core = game();
    let bolt = fetch(&mut core, BOLT);
    for direction in [
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 0.2, 0.3],
        [0.1, -1.0, -0.4],
    ] {
        let above = Position {
            body: id(PEBBLE),
            coordinates: direction.map(|x| x * RADIUS),
        };
        let ground = core.ground(&above).unwrap().unwrap();
        go(&mut core, &ground);
        let grazer = animals(&core).into_iter();
        let mut grazer = grazer.filter(|one| apart(&one.position, &ground) > 5.0);
        let grazer = grazer.next().unwrap();
        assert!(apart(&grazer.position, &ground) < 25.0, "{direction:?}");
        let events = attack(&mut core, Some(&bolt), &grazer.position);
        assert!(
            matches!(&events[..], [Event::Killed { .. }]),
            "{direction:?}: {events:?}"
        );
    }
}

#[test]
fn a_step_resolves_one_attack_and_a_later_call_takes_the_place_of_one() {
    let (mut core, grazer) = by_a_grazer();
    let (heading, pitch) = aim(&core, &raised(&grazer.position, MIDDLE));
    for _ in 0..3 {
        assert_eq!(core.attack(None, heading, pitch), Ok(()));
    }
    assert_eq!(core.step(), Ok(hit(&grazer.id)));
    assert_eq!(core.step(), Ok(vec![]));
}

#[test]
fn an_attack_without_a_step_ends_with_a_command_that_moves_or_passes_time() {
    let (mut core, grazer) = by_a_grazer();
    let to = grazer.position.clone();
    let duration = GameTime(1);
    for command in [Command::Teleport { to }, Command::Wait { duration }] {
        assert_eq!(core.attack(None, 0.0, 0.0), Ok(()));
        core.command(command.clone()).unwrap();
        assert_eq!(core.step(), Ok(vec![]), "{command:?}");
    }
    // Any other command leaves it: here a take of what is far away is refused, and one of what
    // is near is not.
    let mut core = game();
    let pick = fetch(&mut core, PICK);
    let lamp = fetch(&mut core, LAMP);
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &grazer.position);
    assert_eq!(core.attack(Some(pick), 0.0, 0.0), Ok(()));
    core.command(Command::Drop { item: lamp }).unwrap();
    assert_eq!(core.step(), Ok(killed(&grazer.id)));
}

#[test]
fn a_weapon_that_is_not_carried_at_the_step_hits_nothing() {
    for thrown in [false, true] {
        let mut core = game();
        let pick = fetch(&mut core, PICK);
        let grazer = animals(&core).swap_remove(0);
        go(&mut core, &grazer.position);
        assert_eq!(core.attack(Some(pick.clone()), 0.0, 0.0), Ok(()));
        if thrown {
            core.throw(pick, 0.0, 1.0).unwrap();
        } else {
            core.command(Command::Drop { item: pick }).unwrap();
        }
        assert_eq!(core.step(), Ok(vec![]));
    }
}

/// C4 of ADR 0022: a save, which commits the steps, and a command that neither moves the player
/// nor passes time end no wound.
#[test]
fn a_save_and_a_drop_end_no_wound() {
    let mut core = game();
    let lamp = fetch(&mut core, LAMP);
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &grazer.position);
    for _ in 0..3 {
        assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    }
    core.save().unwrap();
    core.command(Command::Drop { item: lamp }).unwrap();
    for _ in 0..2 {
        assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    }
    assert_eq!(
        attack(&mut core, None, &grazer.position),
        killed(&grazer.id)
    );
}

#[test]
fn a_command_that_moves_the_player_or_passes_time_ends_the_wounds() {
    let duration = GameTime(GameTime::HOUR.0);
    for command in [
        None,
        Some(Command::Wait { duration }),
        Some(Command::Sleep {
            duration: GameTime(8 * GameTime::HOUR.0),
        }),
    ] {
        let (mut core, grazer) = by_a_grazer();
        for _ in 0..3 {
            assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
        }
        match command.clone() {
            Some(command) => drop(core.command(command).unwrap()),
            None => go(&mut core, &grazer.position),
        }
        for _ in 0..5 {
            assert_eq!(
                attack(&mut core, None, &grazer.position),
                hit(&grazer.id),
                "{command:?}"
            );
        }
        assert_eq!(
            attack(&mut core, None, &grazer.position),
            killed(&grazer.id)
        );
    }
}

/// C4 of ADR 0022: a wound ends 300 m from where the player made it.
#[test]
fn a_target_is_whole_again_once_the_player_has_walked_away() {
    // Walking is at 3.4 m/s here, and a step moves a sixtieth of a second of that.
    for (steps, ends) in [(4_400, false), (5_600, true)] {
        let (mut core, grazer) = by_a_grazer();
        for _ in 0..3 {
            assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
        }
        for forward in [1.0, -1.0] {
            core.set_move_input([0.0, forward], 0.0);
            for _ in 0..steps {
                core.step().unwrap();
            }
        }
        core.set_move_input([0.0, 0.0], 0.0);
        assert!(apart(&core.player().position, &grazer.position) < 1.0);
        for _ in 0..2 {
            assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
        }
        let third = attack(&mut core, None, &grazer.position);
        let expected = if ends {
            hit(&grazer.id)
        } else {
            killed(&grazer.id)
        };
        assert_eq!(third, expected, "{steps} steps each way");
    }
}

fn refused(core: &mut Core, item: Option<&str>, error: CommandError) {
    let before = core.save().unwrap();
    assert_eq!(core.attack(item.map(id), 0.0, 0.0), Err(error));
    assert_eq!(core.save().unwrap(), before);
}

#[test]
fn an_attack_needs_a_carried_weapon_and_a_finite_aim() {
    let mut core = game();
    let (pick, lamp) = (fetch(&mut core, PICK), fetch(&mut core, LAMP));
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for weapon in [None, Some(pick.clone())] {
            assert_eq!(
                core.attack(weapon.clone(), bad, 0.0),
                Err(CommandError::NoAim)
            );
            assert_eq!(core.attack(weapon, 0.0, bad), Err(CommandError::NoAim));
        }
    }
    let other = id("auth:/rim/gone");
    refused(
        &mut core,
        Some("auth:/rim/gone"),
        CommandError::NotCarried(other),
    );
    refused(&mut core, Some(BOLT), CommandError::NotCarried(id(BOLT)));
    let error = CommandError::NoWeapon(lamp.clone());
    assert_eq!(error.to_string(), format!("{lamp} is no weapon"));
    refused(&mut core, Some(LAMP), error);
    core.throw(pick.clone(), 0.0, 1.0).unwrap();
    refused(&mut core, Some(PICK), CommandError::InTheAir(pick));
    assert_eq!(core.step(), Ok(vec![]));
}

#[test]
fn an_attack_is_refused_to_the_dead_the_riding_and_whoever_is_aboard() {
    let harsh = setting("v1-endured");
    let mut core = Core::new_game(harsh, 7).unwrap();
    let duration = GameTime(30 * GameTime::DAY.0);
    core.command(Command::Wait { duration }).unwrap();
    assert!(core.condition().dead);
    refused(&mut core, None, CommandError::Dead);

    let mut core = Core::new_game(setting("v1-ride"), 7).unwrap();
    let camp = entity(&core, &id(CAMP)).position;
    go(&mut core, &camp);
    let line = id("auth:/rim/lode/pebble/loop");
    let to = id("auth:/rim/lode/pebble/r0-1-1/yard");
    core.command(Command::BuyTicket { line, to }).unwrap();
    core.command(Command::Board).unwrap();
    refused(&mut core, None, CommandError::Riding);

    let mut core = Core::new_game(setting("v1-ship"), 7).unwrap();
    let ship = core.ship().unwrap().unwrap().position;
    go(&mut core, &ship);
    core.command(Command::TakeOff).unwrap();
    refused(&mut core, None, CommandError::Aboard);
}

/// As a throw: no step on foot is taken there.
#[test]
fn an_attack_is_refused_where_no_step_on_foot_is_taken() {
    // The sample setting has no `gm`.
    let mut core = Core::new_game(setting("v1"), 7).unwrap();
    let error = CommandError::Lacks {
        body: id(PEBBLE),
        field: "gm",
    };
    refused(&mut core, None, error);
}

/// A teleport takes any finite place. An attack there can refuse its step, and no later one.
#[test]
fn an_attack_from_a_far_place_stops_no_later_step() {
    let mut core = game();
    let start = core.player().position.clone();
    for coordinates in [[f64::MAX; 3], [1.0e-320, 0.0, 0.0]] {
        let body = id(PEBBLE);
        go(&mut core, &Position { body, coordinates });
        if core.attack(None, 0.0, 0.0).is_ok() {
            let step = core.step();
            assert!(step.is_err() || step == Ok(vec![]), "{step:?}");
        }
        go(&mut core, &start);
        assert!(core.step().is_ok(), "{coordinates:?}");
    }
}
