//! Attacks, what they hit, and what a kill leaves behind (ADR 0022, "Attack and hunting"). The
//! setting is that of the sample save `golden/saves/v1-kill.jsonl`: a moon of 1500 m with
//! grazers that stand, and two weapons in the camp that kill with one hit.

use std::{f64::consts::FRAC_PI_2, num::NonZeroU32, path::Path, sync::LazyLock};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event, MOST_WAIT},
    fact::{Cause, Fact, FactKind, MacroFact, PlayerFact, Position},
    frame::Frame,
    generators::{Body, Content, GenerateError, Generator, GeneratorSet, Params, SiteKind},
    lookup::{Entity, EntityKind, LookupError},
    path_id::PathId,
    region::Region,
    setting::Setting,
};

const PEBBLE: &str = "auth:/rim/lode/pebble";
const CAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1";
const STUD: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/stud-driver";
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

/// `position`, `by` metres to one side of it along the horizon.
fn beside(position: &Position, by: f64) -> Position {
    let [x, y, _] = unit(position.coordinates);
    let level = unit([y, -x, 0.0]);
    Position {
        body: position.body.clone(),
        coordinates: [0, 1, 2].map(|k| position.coordinates[k] + by * level[k]),
    }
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

/// C3: the health of an animal is rounded up, here 61 for a size of 1.21, and a blow without a
/// weapon takes 10 of it.
#[test]
fn an_animal_has_its_health_rounded_up() {
    let mut core = Core::new_game(changed(&[("size = 1.2", "size = 1.21")]), 7).unwrap();
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &grazer.position);
    for _ in 0..6 {
        assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    }
    assert_eq!(
        attack(&mut core, None, &grazer.position),
        killed(&grazer.id)
    );
}

/// C3: the ball of an animal is as wide as its species' size. So a large one is hit from where
/// its position is farther from the player than the reach and the height of the eyes.
#[test]
fn a_large_animal_is_hit_from_beside_it_though_its_position_is_out_of_reach() {
    // 100 is the largest size that a pack can give. The pick does not kill that one at once.
    for (size, by, kills) in [("12.0", 6.0, true), ("100.0", 20.0, false)] {
        let size = format!("size = {size}");
        let few = ("density = 2_000.0", "density = 20.0");
        let mut core = Core::new_game(changed(&[("size = 1.2", &size), few]), 7).unwrap();
        let pick = fetch(&mut core, PICK);
        let animal = animals(&core).swap_remove(0);
        go(&mut core, &beside(&animal.position, by));
        assert_eq!(core.attack(Some(pick), 0.0, 0.0), Ok(()));
        let blow = if kills { killed } else { hit };
        assert_eq!(core.step(), Ok(blow(&animal.id)), "{size}");
    }
}

/// C3: each animal is a ball of the size of its own species, and has that one's health.
#[test]
fn an_animal_has_the_health_of_its_own_species() {
    let other = "[[species]]\nid = \"auth:/rim/lode/pebble/big\"\nbody_plan = \"quadruped\"\n\
                 size = 2.4\ndiet = \"plants\"\nbehaviour = \"herd\"\nspeed = 0.0\n\
                 density = 2_000.0\nbiomes = [\"equatorial-lowland\", \"equatorial-highland\", \
                 \"temperate-lowland\", \"temperate-highland\", \"polar-lowland\", \
                 \"polar-highland\"]\nproportions = [0.4, 0.5, 0.3]\ncolour = 0\n\n\
                 [[item_kind]]\nid = \"stud-driver\"";
    let setting = changed(&[("[[item_kind]]\nid = \"stud-driver\"", other)]);
    // 60 of health for the grazer of 1.2 m and 120 for the other, at 10 a blow.
    for (slot, blows) in [("herd-grazer", 6), ("herd-big", 12)] {
        let mut core = Core::new_game(setting.clone(), 7).unwrap();
        let mut found = animals(&core).into_iter();
        let animal = found.find(|one| one.parent.slot() == slot).expect(slot);
        go(&mut core, &animal.position);
        for _ in 1..blows {
            assert_eq!(attack(&mut core, None, &animal.position), hit(&animal.id));
        }
        assert_eq!(
            attack(&mut core, None, &animal.position),
            killed(&animal.id)
        );
    }
}

/// C3: the eye is where the player is before the step that resolves the attack, not where that
/// step takes them.
#[test]
fn a_blow_is_struck_from_where_the_player_is_before_the_step() {
    let mut core = game();
    let pick = fetch(&mut core, PICK);
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &beside(&grazer.position, 3.2));
    // The pick reaches 2.5 m from the eye to the surface of the ball.
    let centre = raised(&grazer.position, MIDDLE);
    let reaches = |at: &Position| apart(&raised(at, EYES), &centre) - MIDDLE <= 2.5;
    let heading = aim(&core, &grazer.position).0;
    core.set_move_input([0.0, 1.0], heading);
    let mut came_into_reach_in_a_step = false;
    for _ in 0..40 {
        let before = core.player().position.clone();
        assert_eq!(core.attack(Some(pick.clone()), 0.0, 0.0), Ok(()));
        let events = core.step().unwrap();
        assert_eq!(!events.is_empty(), reaches(&before), "{before:?}");
        if !events.is_empty() {
            break;
        }
        came_into_reach_in_a_step |= reaches(&core.player().position);
    }
    assert!(came_into_reach_in_a_step);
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
        assert_eq!(!events.is_empty(), reaches, "{gap}: {events:?}");
    }
    // Beside the grazer, whose position is farther from the player than the pick reaches, and
    // whose surface is not.
    let mut core = game();
    let pick = fetch(&mut core, PICK);
    let beside = beside(&grazer.position, 2.7);
    let beside = core.ground(&beside).unwrap().unwrap();
    go(&mut core, &beside);
    assert!(apart(&beside, &grazer.position) > 2.5);
    let events = attack(&mut core, Some(&pick), &grazer.position);
    assert_eq!(events, killed(&grazer.id));
    // A weapon without `reach` has 2 m.
    let setting = changed(&[("reach = 2.5\n", "")]);
    let mut core = Core::new_game(setting, 7).unwrap();
    let pick = fetch(&mut core, PICK);
    for (gap, reaches) in [(2.05, false), (1.95, true)] {
        go(
            &mut core,
            &raised(&grazer.position, gap + 2.0 * MIDDLE - EYES),
        );
        let events = attack(&mut core, Some(&pick), &grazer.position);
        assert_eq!(!events.is_empty(), reaches, "{gap}: {events:?}");
    }
}

#[test]
fn a_ranged_weapon_hits_what_it_is_aimed_at() {
    let mut core = game();
    let stud = fetch(&mut core, STUD);
    let here = core.player().position.clone();
    // Far enough that no blow reaches it, and near enough that every shot of the cone does.
    let grazer = animals(&core);
    let grazer = grazer
        .into_iter()
        .find(|one| apart(&one.position, &here) > 5.0);
    let grazer = grazer.unwrap();
    assert!(apart(&grazer.position, &here) < 25.0);
    assert_eq!(core.attack(Some(stud.clone()), 0.0, 1.5), Ok(()));
    assert_eq!(core.step(), Ok(vec![]), "a shot into the sky");
    assert_eq!(
        attack(&mut core, Some(&stud), &grazer.position),
        killed(&grazer.id)
    );
}

/// From any place on the moon, the poles included, an aimed shot at a near grazer hits it.
#[test]
fn a_shot_is_aimed_by_heading_and_pitch_from_anywhere() {
    let mut core = game();
    let stud = fetch(&mut core, STUD);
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
        let events = attack(&mut core, Some(&stud), &grazer.position);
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
    // Without a weapon a grazer lives through a blow, and the pick kills it.
    let pick = fetch(&mut core, PICK);
    go(&mut core, &grazer.position);
    assert_eq!(core.attack(None, heading, pitch), Ok(()));
    assert_eq!(core.attack(Some(pick), heading, pitch), Ok(()));
    assert_eq!(core.step(), Ok(killed(&grazer.id)));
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
    // A command that does neither leaves it: here a drop of another item.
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
fn a_save_a_drop_and_a_take_end_no_wound() {
    let mut core = game();
    let lamp = fetch(&mut core, LAMP);
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &grazer.position);
    for _ in 0..3 {
        assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    }
    core.save().unwrap();
    core.command(Command::Drop { item: lamp.clone() }).unwrap();
    assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    core.command(Command::Take { item: lamp }).unwrap();
    assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    assert_eq!(
        attack(&mut core, None, &grazer.position),
        killed(&grazer.id)
    );
}

/// C4 of ADR 0022: a refused command changes nothing, neither the wounds nor the attack that no
/// step has resolved.
#[test]
fn a_refused_command_ends_no_fight() {
    let (mut core, grazer) = by_a_grazer();
    for _ in 0..3 {
        assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    }
    let refused = Command::Wait {
        duration: GameTime(MOST_WAIT.0 + 1),
    };
    assert!(core.command(refused.clone()).is_err());
    for _ in 0..2 {
        assert_eq!(attack(&mut core, None, &grazer.position), hit(&grazer.id));
    }
    assert_eq!(core.attack(None, 0.0, 0.0), Ok(()));
    assert!(core.command(refused).is_err());
    assert_eq!(core.step(), Ok(killed(&grazer.id)));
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

/// C4 of ADR 0022: the 300 m count from where the player was who hit, not from where the target
/// is.
#[test]
fn a_wound_stays_while_the_player_is_within_300_m_of_where_they_hit_from() {
    let weak = (
        "damage = 1_000\nreach = 250.0",
        "damage = 40\nreach = 250.0",
    );
    let mut core = Core::new_game(changed(&[weak]), 7).unwrap();
    let stud = fetch(&mut core, STUD);
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &beside(&grazer.position, 25.0));
    // The first shot takes 40 of 60, and a second kills.
    assert_eq!(
        attack(&mut core, Some(&stud), &grazer.position),
        hit(&grazer.id)
    );
    let from = core.player().position.clone();
    let heading = aim(&core, &grazer.position).0;
    // 285 m straight on away from the grazer, at 3.4 m/s, and back.
    for forward in [-1.0, 1.0] {
        core.set_move_input([0.0, forward], heading);
        for _ in 0..5_029 {
            core.step().unwrap();
        }
        if forward < 0.0 {
            let here = core.player().position.clone();
            assert!(apart(&here, &from) < 300.0);
            assert!(apart(&here, &grazer.position) > 300.0);
        }
    }
    core.set_move_input([0.0, 0.0], 0.0);
    assert_eq!(
        attack(&mut core, Some(&stud), &grazer.position),
        killed(&grazer.id)
    );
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
    refused(&mut core, Some(STUD), CommandError::NotCarried(id(STUD)));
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

/// A `system` generator of another version, whose bodies have no radius that a frame can start
/// at.
struct NoRadius;

impl Generator for NoRadius {
    fn name(&self) -> &'static str {
        "system"
    }

    fn version(&self) -> u32 {
        2
    }

    fn generate(
        &self,
        world_seed: u64,
        parent: &PathId,
        params: &Params,
    ) -> Result<Content, GenerateError> {
        let made = GeneratorSet::standard().generate(world_seed, parent, params)?;
        let Content::System(mut bodies) = made else {
            panic!("{made:?}");
        };
        for body in &mut bodies {
            body.radius = 0.0;
        }
        Ok(Content::System(bodies))
    }
}

/// The player of a save stands on a generated body, which such a generator leaves no horizon to
/// aim along.
#[test]
fn an_attack_is_refused_where_there_is_no_horizon() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs");
    let setting = Setting::load(&fixtures.join("wildlife/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    let above = Position {
        body: id("gen:/rim/s1-3/planet-2"),
        coordinates: [1_000.0, 12.0, 9.0],
    };
    let to = core.ground(&above).unwrap().unwrap();
    go(&mut core, &to);
    assert_eq!(core.attack(None, 0.0, 0.0), Ok(()));

    let mut generators = GeneratorSet::standard();
    generators.insert(Box::new(NoRadius));
    let saved = core.save().unwrap();
    let (mut core, _) = Core::load_with(setting, generators, &saved).unwrap();
    refused(&mut core, None, CommandError::NoSuchPlace);
}

/// On the demo's planet a place this near the centre has more regions about it than a query
/// reads. The attack refuses that step, and is gone.
#[test]
fn an_attack_that_cannot_be_resolved_refuses_one_step_and_no_more() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let demo = Setting::load(&root.join("settings/demo/setting.toml"));
    let demo = demo.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(demo, 7).unwrap();
    let body = core.player().position.body.clone();
    let coordinates = [1.0, 0.0, 0.0];
    go(&mut core, &Position { body, coordinates });
    assert_eq!(core.attack(None, 0.0, 0.0), Ok(()));
    let refused = core.step();
    assert_eq!(refused, Err(CommandError::Lookup(LookupError::TooWide)));
    assert_eq!(core.step(), Ok(vec![]));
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

const GRAZER: &str = "auth:/rim/lode/pebble/grazer";

/// The records of the pack `kill`, changed, in place of it. Each pair is a text that they have
/// once and what takes its place.
fn changed(changes: &[(&str, &str)]) -> Setting {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1-kill");
    let records = include_str!("fixtures/saves/v1-kill/pack/records/world.toml");
    let mut text = records.to_owned();
    for (old, new) in changes {
        assert_eq!(text.matches(old).count(), 1, "{old}");
        text = text.replace(old, new);
    }
    let path = fixtures.join("setting.toml");
    let setting = Setting::load_with_text(&path, "kill", "records/world.toml", &text);
    setting.unwrap_or_else(|error| panic!("{error}"))
}

/// The region of an animal's herd.
fn region_of(herd: &PathId) -> PathId {
    let region = herd.as_str().rsplit_once('/').unwrap().0;
    id(region)
}

fn population(core: &Core, herd: &PathId) -> u64 {
    core.population(&region_of(herd), &id(GRAZER)).unwrap()
}

/// Animal `k` of a herd.
fn individual(herd: &PathId, k: u64) -> PathId {
    herd.child(&k.to_string()).unwrap()
}

fn wait(core: &mut Core, mut units: u64) {
    // A single wait is at most `MOST_WAIT`.
    while units > 0 {
        let duration = GameTime(units.min(MOST_WAIT.0));
        core.command(Command::Wait { duration }).unwrap();
        units -= duration.0;
    }
}

/// Goes to the animal and kills it with the pick, which the player carries.
fn hunt(core: &mut Core, animal: &Entity) {
    go(core, &animal.position);
    assert_eq!(
        attack(core, Some(&id(PICK)), &animal.position),
        killed(&animal.id)
    );
}

/// The last `count` facts, without their numbers.
fn last(core: &Core, count: usize) -> Vec<&FactKind> {
    let facts = core.facts();
    facts[facts.len() - count..]
        .iter()
        .map(Fact::kind)
        .collect()
}

fn the_kill(core: &Core) -> &Fact {
    let killed = |fact: &&Fact| matches!(fact.kind(), FactKind::Player(PlayerFact::Killed { .. }));
    core.facts().iter().rfind(killed).expect("a kill")
}

#[test]
fn a_kill_is_a_fact_of_the_player_with_the_place_and_the_count_left() {
    let mut core = game();
    let pick = fetch(&mut core, PICK);
    let stud = fetch(&mut core, STUD);
    for (weapon, ranged, blows) in [
        (None, false, 6),
        (Some(&pick), false, 1),
        (Some(&stud), true, 1),
    ] {
        let grazer = animals(&core).swap_remove(0);
        go(&mut core, &grazer.position);
        let before = population(&core, &grazer.parent);
        for _ in 1..blows {
            assert_eq!(attack(&mut core, weapon, &grazer.position), hit(&grazer.id));
        }
        assert_eq!(
            attack(&mut core, weapon, &grazer.position),
            killed(&grazer.id)
        );
        let fact = the_kill(&core);
        assert_eq!(fact.cause(), &Cause::Player);
        assert_eq!(fact.time(), core.time());
        let expected = PlayerFact::Killed {
            target: grazer.id.clone(),
            weapon: weapon.cloned(),
            ranged,
            position: grazer.position.clone(),
            left: Some(before - 1),
        };
        assert_eq!(fact.kind(), &FactKind::Player(expected));
        // Behind the wait and the move of the steps.
        let behind = last(&core, 3);
        assert!(
            matches!(
                &behind[..],
                [
                    FactKind::Player(PlayerFact::Waited { .. }),
                    FactKind::Player(PlayerFact::Moved { .. }),
                    FactKind::Player(PlayerFact::Killed { .. }),
                ]
            ),
            "{behind:?}"
        );
        assert_eq!(population(&core, &grazer.parent), before - 1);
    }
}

/// C6 of ADR 0022: the one that was killed is gone, and not the one with the highest number.
#[test]
fn the_living_animals_of_a_herd_are_the_lowest_numbers_that_were_not_killed() {
    let mut core = game();
    fetch(&mut core, PICK);
    let grazer = animals(&core).swap_remove(0);
    let herd = grazer.parent.clone();
    let count = population(&core, &herd);
    let k: u64 = grazer.id.slot().parse().unwrap();
    assert!(k + 1 < count);
    assert_eq!(core.entity(&individual(&herd, count)), Ok(None));

    hunt(&mut core, &grazer);

    assert_eq!(core.entity(&grazer.id), Ok(None));
    assert!(animals(&core).iter().all(|one| one.id != grazer.id));
    assert_eq!(animals(&core).len(), 64);
    // Of `count - 1` animals, one has the number `count - 1`.
    assert!(
        core.entity(&individual(&herd, count - 1))
            .unwrap()
            .is_some()
    );
    assert_eq!(core.entity(&individual(&herd, count)), Ok(None));
    let herds = core.herds(&region_of(&herd)).unwrap();
    assert_eq!(herds[0].count, count - 1);
    // The one that stands in for it is near whoever goes to it, to be seen and hit.
    let stand_in = entity(&core, &individual(&herd, count - 1));
    go(&mut core, &stand_in.position);
    assert!(animals(&core).iter().any(|one| one.id == stand_in.id));
}

/// The mean count of a herd: over a season, whose wave goes as far above it as below it.
fn mean(herd: &PathId) -> u64 {
    let mut core = game();
    let mut sum = 0;
    for _ in 0..360 {
        sum += population(&core, herd);
        wait(&mut core, GameTime::DAY.0);
    }
    (sum + 180) / 360
}

/// C6 of ADR 0022.
#[test]
fn a_hunted_herd_grows_by_its_mean_count_in_360_days_up_to_the_count_of_the_season() {
    let mut core = game();
    fetch(&mut core, PICK);
    let herd = animals(&core).swap_remove(0).parent;
    let mean = mean(&herd);
    // More than one a day, so that a few days show it.
    assert!((361..1_000).contains(&mean), "{mean}");
    for _ in 0..4 {
        let mut near = animals(&core).into_iter();
        let grazer = near.find(|one| one.parent == herd).unwrap();
        hunt(&mut core, &grazer);
    }
    let (left, since) = (population(&core, &herd), core.time().0);
    let mut grown = false;
    for units in [
        1,
        GameTime::DAY.0,
        GameTime::DAY.0,
        GameTime::DAY.0 / 2,
        30 * GameTime::DAY.0,
    ] {
        wait(&mut core, units);
        // The same game without a kill.
        let mut whole = game();
        wait(&mut whole, core.time().0);
        let natural = population(&whole, &herd);
        let passed = core.time().0 - since;
        let formula = left + passed * mean / (360 * GameTime::DAY.0);
        assert_eq!(
            population(&core, &herd),
            natural.min(formula),
            "after {passed}"
        );
        grown |= formula > left;
    }
    assert!(grown);
    // The numbers of the killed ones stay free.
    let killed: Vec<PathId> = (core.facts().iter())
        .filter_map(|fact| match fact.kind() {
            FactKind::Player(PlayerFact::Killed { target, .. }) => Some(target.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(killed.len(), 4);
    for target in killed {
        assert_eq!(core.entity(&target), Ok(None), "{target}");
    }
}

/// C8: the count that a kill leaves is that of the time of its fact, which is the end of its
/// step, also when the herd grows within the step.
#[test]
fn a_kill_counts_what_the_herd_has_at_the_end_of_its_step() {
    let mut core = game();
    fetch(&mut core, PICK);
    let herd = animals(&core).swap_remove(0).parent;
    let of_the_herd = |core: &Core| animals(core).into_iter().find(|one| one.parent == herd);
    for _ in 0..3 {
        let grazer = of_the_herd(&core).unwrap();
        hunt(&mut core, &grazer);
    }
    let grazer = of_the_herd(&core).unwrap();
    go(&mut core, &grazer.position);
    let saved = core.save().unwrap();
    let count = population(&core, &herd);
    let after = |units| {
        let mut core = Core::load(KILL.clone(), &saved).unwrap().0;
        wait(&mut core, units);
        core
    };
    // The least wait after which the herd has grown.
    let (mut short, mut long) = (0, 2 * GameTime::DAY.0);
    assert!(population(&after(long), &herd) > count);
    while short + 1 < long {
        let middle = short.midpoint(long);
        if population(&after(middle), &herd) > count {
            long = middle;
        } else {
            short = middle;
        }
    }
    // The herd grows within the step that follows this wait, and that step kills one.
    let mut core = after(short);
    assert_eq!(population(&core, &herd), count);
    assert_eq!(
        attack(&mut core, Some(&id(PICK)), &grazer.position),
        killed(&grazer.id)
    );
    assert_eq!(population(&core, &herd), count);
}

#[test]
fn a_herd_that_was_hunted_to_zero_stays_there() {
    // About one animal to a region.
    let sparse = changed(&[("density = 2_000.0", "density = 6.0")]);
    let mut core = Core::new_game(sparse, 7).unwrap();
    fetch(&mut core, PICK);
    // A herd of one or two near the camp.
    let grazer = animals(&core).swap_remove(0);
    let herd = grazer.parent.clone();
    let count = population(&core, &herd);
    assert!((1..4).contains(&count), "{count}");
    hunt(&mut core, &grazer);
    for left in (0..count - 1).rev() {
        assert_eq!(population(&core, &herd), left + 1);
        let mut near = animals(&core).into_iter();
        let grazer = near.find(|one| one.parent == herd).unwrap();
        hunt(&mut core, &grazer);
    }
    assert_eq!(population(&core, &herd), 0);
    for _ in 0..24 {
        wait(&mut core, 30 * GameTime::DAY.0);
        assert_eq!(population(&core, &herd), 0);
        for k in 0..8 {
            assert_eq!(core.entity(&individual(&herd, k)), Ok(None), "{k}");
        }
    }
}

/// A game with a resident of a generated settlement next to the player, who carries the pick.
fn by_a_resident() -> (Core, Entity) {
    let mut core = game();
    fetch(&mut core, PICK);
    for face in 0..6 {
        for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))) {
            let region = id(&format!("gen:/rim/lode/pebble/r{face}-{i}-{j}"));
            for site in core.contents(&region).unwrap() {
                if site.kind != EntityKind::Site(SiteKind::Settlement) {
                    continue;
                }
                go(&mut core, &site.position);
                let mut found = core.nearby(100.0).unwrap().into_iter();
                if let Some(resident) = found.find(|one| one.kind == EntityKind::Resident) {
                    go(&mut core, &resident.position);
                    return (core, resident);
                }
            }
        }
    }
    panic!("no resident");
}

/// C7 of ADR 0022.
#[test]
fn a_killed_resident_is_in_no_answer_and_has_no_schedule() {
    let (mut core, resident) = by_a_resident();
    let (pick, position) = (id(PICK), resident.position.clone());
    let (heading, pitch) = aim(&core, &raised(&position, 0.9));
    core.attack(Some(pick.clone()), heading, pitch).unwrap();
    assert_eq!(core.step(), Ok(killed(&resident.id)));
    let expected = PlayerFact::Killed {
        target: resident.id.clone(),
        weapon: Some(pick),
        ranged: false,
        position,
        left: None,
    };
    assert_eq!(the_kill(&core).kind(), &FactKind::Player(expected));
    for hours in [0, 12, 24 * 30] {
        wait(&mut core, hours * GameTime::HOUR.0);
        let evaluations = core.schedule_evaluations();
        assert_eq!(core.entity(&resident.id), Ok(None));
        assert_eq!(core.schedule_evaluations(), evaluations);
        let near = core.nearby(300.0).unwrap();
        assert!(near.iter().all(|one| one.id != resident.id));
        assert!(near.iter().any(|one| one.kind == EntityKind::Resident));
        let site = id(resident.id.as_str().rsplit_once('/').unwrap().0);
        let mut inside = core.contents(&site).unwrap();
        for building in inside.clone() {
            inside.extend(core.contents(&building.id).unwrap());
        }
        assert!(inside.iter().all(|one| one.id != resident.id));
    }
}

/// Steps in which more than the kill happens: an item lands, an hour ends and a market changes.
/// The kill comes last, and a replay and a load give the same game.
#[test]
fn a_kill_comes_behind_what_was_due_and_behind_what_landed() {
    // A market in the camp whose stock changes in each tick.
    let market = "[[market]]\nid = 'auth:/rim/lode/pebble/r0-3-3/site-1/market'\ngood = 'wire'\n\
                  stock = 2000\ntarget_stock = 9000\ncapacity = 60000\nproduction_per_tick = 47\n\
                  consumption_per_tick = 31\nbase_price = 250\nmin_price = 20\nmax_price = 5000\n";
    let comment = "# Each kills anything here with one hit.";
    let setting = changed(&[(comment, &format!("{market}{comment}"))]);
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    let pick = fetch(&mut core, PICK);
    let lamp = fetch(&mut core, LAMP);
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &grazer.position);
    let to_the_hour = GameTime::HOUR.0 - core.time().0 - 24;
    wait(&mut core, to_the_hour);
    // Straight down, so that it lands in the next step.
    core.throw(lamp.clone(), 0.0, -std::f64::consts::FRAC_PI_2)
        .unwrap();
    let events = attack(&mut core, Some(&pick), &grazer.position);
    let target = grazer.id.clone();
    let landed = Event::ItemLanded { item: lamp };
    assert_eq!(events, [landed, Event::Killed { target }]);
    assert_eq!(core.time().0, GameTime::HOUR.0);
    let behind = last(&core, 5);
    assert!(
        matches!(
            &behind[..],
            [
                FactKind::Player(PlayerFact::Waited { .. }),
                FactKind::Player(PlayerFact::Moved { .. }),
                FactKind::Macro(MacroFact::Markets(_)),
                FactKind::Player(PlayerFact::Threw { .. }),
                FactKind::Player(PlayerFact::Killed { .. }),
            ]
        ),
        "{behind:?}"
    );
    let again = Core::replay(setting.clone(), 7, core.facts()).unwrap();
    assert_eq!(again.state_hash(), core.state_hash());
    assert_eq!(again.entity(&grazer.id), Ok(None));
    let (loaded, _) = Core::load(setting, &core.save().unwrap()).unwrap();
    assert_eq!(loaded.state_hash(), core.state_hash());
}

/// C5 of ADR 0022.
#[test]
fn the_step_in_which_the_player_dies_kills_nothing() {
    let vacuum = changed(&[
        (
            "environment.pressure = 60_000.0",
            "environment.pressure = 0.0",
        ),
        ("environment.oxygen = 0.21", "environment.oxygen = 0.0"),
    ]);
    let mut core = Core::new_game(vacuum.clone(), 7).unwrap();
    let pick = fetch(&mut core, PICK);
    let grazer = animals(&core).swap_remove(0);
    go(&mut core, &grazer.position);
    // When the player dies there, in a copy of the game.
    let mut copy = Core::replay(vacuum.clone(), 7, core.facts()).unwrap();
    wait(&mut copy, GameTime::DAY.0);
    assert!(copy.condition().dead);
    let to = copy.time().0 - core.time().0 - 24;
    wait(&mut core, to);
    assert!(!core.condition().dead);
    assert_eq!(attack(&mut core, Some(&pick), &grazer.position), []);
    assert!(core.condition().dead);
    assert!(core.entity(&grazer.id).unwrap().is_some());
    let kill = |fact: &Fact| matches!(fact.kind(), FactKind::Player(PlayerFact::Killed { .. }));
    assert!(!core.facts().iter().any(kill));
}

/// Attacks until a step kills. Gives the target and the steps that it took.
fn until_killed(core: &mut Core, weapon: Option<&PathId>) -> (PathId, usize) {
    for step in 1..=500 {
        core.attack(weapon.cloned(), 0.0, 0.0).unwrap();
        for event in core.step().unwrap() {
            if let Event::Killed { target } = event {
                return (target, step);
            }
        }
    }
    panic!("nothing was killed");
}

/// On the demo's planet, which the packs of the demo make: a resident, with the demo's weapons.
#[test]
fn a_resident_of_the_demo_is_killed_with_each_of_its_weapons() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let demo = Setting::load(&root.join("settings/demo/setting.toml"));
    let demo = demo.unwrap_or_else(|error| panic!("{error}"));
    let site = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
    let mut core = Core::new_game(demo.clone(), 7).unwrap();
    let bar = fetch(&mut core, &format!("{site}/bunkhouse/breaker-bar"));
    let driver = fetch(&mut core, &format!("{site}/crane-shed/rivet-driver"));
    // 100 of health, and 35 and 30 of damage.
    for (weapon, blows) in [(bar, 3), (driver, 4)] {
        let near = core.nearby(10_000.0).unwrap().into_iter();
        let resident = near.filter(|one| one.kind == EntityKind::Resident);
        let resident = resident.min_by(|a, b| a.id.cmp(&b.id)).expect("a resident");
        go(&mut core, &resident.position);
        let (target, steps) = until_killed(&mut core, Some(&weapon));
        assert_eq!(steps, blows);
        assert_eq!(core.entity(&target), Ok(None));
    }
    let saved = core.save().unwrap();
    let (loaded, report) = Core::load(demo, &saved).unwrap();
    assert_eq!(report.differences, []);
    assert_eq!(loaded.state_hash(), core.state_hash());
}

/// A generated species on a generated planet, and no weapon.
#[test]
fn an_animal_of_a_generated_species_on_a_generated_body_is_killed() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs");
    let setting = Setting::load(&fixtures.join("wildlife/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    let above = Position {
        body: id("gen:/rim/s1-3/planet-2"),
        coordinates: [1_000.0, 12.0, 9.0],
    };
    let to = core.ground(&above).unwrap().unwrap();
    go(&mut core, &to);
    let animal = animals(&core).swap_remove(0);
    go(&mut core, &animal.position);
    let region = core.region(&core.player().position).unwrap();
    let before = core.herds(&region).unwrap();
    let (target, _) = until_killed(&mut core, None);
    let herd = id(target.as_str().rsplit_once('/').unwrap().0);
    assert!(herd.slot().starts_with("herd-species-"), "{herd}");
    assert_eq!(core.entity(&target), Ok(None));
    let count = |herds: &[palimpsest_core::wildlife::Herd]| {
        let found = herds.iter().find(|one| one.id == herd);
        found.map_or(0, |one| one.count)
    };
    assert_eq!(count(&core.herds(&region).unwrap()), count(&before) - 1);
    let saved = core.save().unwrap();
    let (loaded, report) = Core::load(setting.clone(), &saved).unwrap();
    assert_eq!(report.differences, []);
    assert_eq!(loaded.state_hash(), core.state_hash());
    // The animal walks: a replay asks where it was at the time of the kill.
    let again = Core::replay(setting, 7, loaded.facts()).unwrap();
    assert_eq!(again.state_hash(), core.state_hash());
}

/// C9 of ADR 0022. Each pair of games differs in one thing that only what was killed holds: which
/// animal died, when it died, and which resident.
#[test]
fn the_state_hash_covers_what_was_killed() {
    let start = game().player().position.clone();
    // The number of the animal, and whether the hour passes before the kill.
    let after_a_kill = |nearest: usize, late: bool| {
        let mut core = game();
        let pick = fetch(&mut core, PICK);
        let target = animals(&core).swap_remove(nearest);
        let hour = GameTime(GameTime::HOUR.0);
        if late {
            core.command(Command::Wait { duration: hour }).unwrap();
        }
        go(&mut core, &target.position);
        assert_eq!(until_killed(&mut core, Some(&pick)).1, 1);
        if !late {
            core.command(Command::Wait { duration: hour }).unwrap();
        }
        go(&mut core, &start);
        core.state_hash()
    };
    assert_eq!(after_a_kill(0, false), after_a_kill(0, false));
    assert_ne!(after_a_kill(0, false), after_a_kill(1, false));
    assert_ne!(after_a_kill(0, false), after_a_kill(0, true));

    let (core, resident) = by_a_resident();
    let others = core.nearby(100.0).unwrap();
    let mut others = others.into_iter().filter(|one| {
        one.kind == EntityKind::Resident && apart(&one.position, &resident.position) > 3.0
    });
    let other = others.next().expect("a resident elsewhere");
    let pick = id(PICK);
    let after = |target: &Entity| {
        let mut core = Core::load(KILL.clone(), &core.save().unwrap()).unwrap().0;
        go(&mut core, &target.position);
        let (killed, _) = until_killed(&mut core, Some(&pick));
        go(&mut core, &start);
        (killed, core.state_hash())
    };
    let (first, second) = (after(&resident), after(&other));
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
}

/// The wildlife setting, with a bow, a knife and a pole in a camp where its player starts: the
/// pole hits the nearest target as far as 100 m off, and does not kill with one blow. Animals walk
/// on the planet of the pack and on a generated one, and both have settlements.
fn armed_wildlife() -> Setting {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs/wildlife");
    let mut text = include_str!("fixtures/packs/wildlife/world/records/world.toml").to_owned();
    for (kind, damage, reach, ranged) in [
        ("bow", 1_000, "100.0", true),
        ("knife", 1_000, "2.5", false),
        ("pole", 10, "100.0", false),
    ] {
        text += &format!(
            "\n[[item_kind]]\nid = \"{kind}\"\nname = \"{kind}\"\ndamage = {damage}\n\
             reach = {reach}\nranged = {ranged}\n\
             \n[[item]]\nid = \"{ARMOURY}/{kind}\"\nkind = \"{kind}\"\nposition = [1.0, 1.0]\n"
        );
    }
    // The ground of the generated planet harms whoever has no suit.
    text += &format!(
        "\n[[item_kind]]\nid = \"suit\"\nname = \"Suit\"\n\
         protects = [\"oxygen\", \"temperature\", \"radiation\", \"toxins\"]\n\
         \n[[item]]\nid = \"{ARMOURY}/suit\"\nkind = \"suit\"\nposition = [1.0, 1.0]\n"
    );
    text += &format!(
        "\n[[site]]\nid = \"{ARMOURY}\"\nname = \"Armoury\"\nkind = \"wild\"\n\
         position = [0.5, 0.5]\n"
    );
    let path = fixtures.join("setting.toml");
    let setting = Setting::load_with_text(&path, "world", "records/world.toml", &text);
    setting.unwrap_or_else(|error| panic!("{error}"))
}

const ARMOURY: &str = "auth:/rim/lode/anvil/r0-50-50/armoury";

/// Whether the target at `position` is the only one `within` metres of there. Takes the player
/// there.
fn alone(core: &mut Core, position: &Position, within: f64) -> bool {
    go(core, position);
    let near = core.nearby(within).unwrap().into_iter();
    let target = |kind| matches!(kind, EntityKind::Animal | EntityKind::Resident);
    near.filter(|one| target(one.kind.clone())).count() == 1
}

/// An animal near the player that has moved in a minute, and is alone.
fn a_mover(core: &mut Core) -> Entity {
    let from = core.player().position.clone();
    for _ in 0..60 {
        go(core, &from);
        let before = animals(core);
        wait(core, 60 * GameTime::SECOND.0);
        for one in animals(core) {
            let moved = before
                .iter()
                .any(|old| old.id == one.id && old.position != one.position);
            if moved && alone(core, &one.position, 15.0) {
                return one;
            }
        }
    }
    panic!("no animal walks alone");
}

/// A resident on the way between their home and their work, who is alone, of a settlement near
/// the region of the player.
fn a_walker(core: &mut Core) -> Entity {
    let region = core.region(&core.player().position).unwrap();
    let (body, slot) = region.as_str().rsplit_once('/').unwrap();
    let mut parts = slot.split('-').map(str::to_owned);
    let face = parts.next().unwrap();
    let [i, j] = [(); 2].map(|()| parts.next().unwrap().parse::<i64>().unwrap());
    let off = (-8..=8).flat_map(|di| (-8..=8).map(move |dj| (di, dj)));
    for (di, dj) in off {
        let region = id(&format!("{body}/{face}-{}-{}", i + di, j + dj));
        let sites = core.contents(&region).unwrap().into_iter();
        for site in sites.filter(|site| site.kind == EntityKind::Site(SiteKind::Settlement)) {
            // Every five minutes of game time, through a day and a night.
            for _ in 0..288 {
                for one in core.contents(&site.id).unwrap() {
                    if one.kind == EntityKind::Resident && alone(core, &one.position, 5.0) {
                        return one;
                    }
                }
                wait(core, GameTime::HOUR.0 / 12);
            }
        }
    }
    panic!("nobody walks near {region}");
}

/// Attacks straight down and takes the step.
fn down(core: &mut Core, weapon: Option<&PathId>) -> Vec<Event> {
    core.attack(weapon.cloned(), 0.0, -FRAC_PI_2).unwrap();
    core.step().unwrap()
}

fn kills(core: &Core) -> usize {
    let kill = |fact: &&Fact| matches!(fact.kind(), FactKind::Player(PlayerFact::Killed { .. }));
    core.facts().iter().filter(kill).count()
}

/// The kills of the log, and the lines of the save of herds and of the dead.
fn written(core: &mut Core) -> (usize, Vec<String>) {
    let saved = String::from_utf8(core.save().unwrap()).unwrap();
    let kinds = ["\"kind\":\"herd\"", "\"kind\":\"dead\""];
    let lines = saved
        .lines()
        .filter(|line| kinds.iter().any(|kind| line.contains(kind)));
    (kills(core), lines.map(str::to_owned).collect())
}

/// How many animals the herd of `target` has, if it is an animal.
fn of_herd(core: &Core, target: &Entity) -> Option<u64> {
    let animal = target.kind == EntityKind::Animal;
    animal.then(|| {
        let herds = core.herds(&region_of(&target.parent)).unwrap();
        herds
            .iter()
            .find(|herd| herd.id == target.parent)
            .unwrap()
            .count
    })
}

/// The game of `core`, saved and loaded.
fn copy(setting: &Setting, core: &mut Core) -> Core {
    let saved = core.save().unwrap();
    Core::load(setting.clone(), &saved).unwrap().0
}

/// A4 of Issue 310: a save in the middle of a fight loads with the target whole, and no fact of
/// the fight. The fight is that of a copy of the game.
fn a_load_makes_whole(setting: &Setting, core: &mut Core, pole: &PathId, target: &Entity) {
    let mut fight = copy(setting, core);
    go(&mut fight, &target.position);
    for _ in 0..3 {
        assert_eq!(down(&mut fight, Some(pole)), hit(&target.id));
    }
    let mut again = copy(setting, &mut fight);
    assert_eq!(kills(&again), kills(core));
    let (first, left) = until_killed(&mut fight, Some(pole));
    let (second, whole) = until_killed(&mut again, Some(pole));
    assert_eq!((&first, &second, whole), (&target.id, &target.id, left + 3));
}

/// R1, R2, A1, A3, A4 and A5 of Issue 310 for targets that walk: an animal, and a resident on
/// their way, on a planet of a pack and on a generated one, each shot and each stabbed.
#[test]
fn targets_that_walk_are_shot_and_stabbed_on_a_body_of_a_pack_and_on_a_generated_one() {
    let setting = armed_wildlife();
    let mut core = Core::new_game(setting.clone(), 7).unwrap();
    fetch(&mut core, &format!("{ARMOURY}/suit"));
    let [bow, knife, pole] =
        ["bow", "knife", "pole"].map(|kind| fetch(&mut core, &format!("{ARMOURY}/{kind}")));
    let planet = Position {
        body: id("gen:/rim/s1-3/planet-2"),
        coordinates: [1_000.0, 12.0, 9.0],
    };
    let planet = core.ground(&planet).unwrap().unwrap();
    let mut dead = Vec::new();
    for generated in [false, true] {
        if generated {
            go(&mut core, &planet);
        }
        for (weapon, is_shot) in [(&bow, true), (&knife, false)] {
            for walks in [a_mover, a_walker] {
                // A5: looking writes nothing of an animal or a resident.
                let before = written(&mut core);
                let target = walks(&mut core);
                assert_eq!(written(&mut core), before);
                a_load_makes_whole(&setting, &mut core, &pole, &target);
                // Out of reach of any blow, the shot goes down to where they are at the end of
                // its step, which a copy of the game tells.
                let from = if is_shot {
                    let mut probe = copy(&setting, &mut core);
                    probe.step().unwrap();
                    raised(&entity(&probe, &target.id).position, 10.0)
                } else {
                    target.position.clone()
                };
                go(&mut core, &from);
                let before = of_herd(&core, &target);
                assert_eq!(down(&mut core, Some(weapon)), killed(&target.id));
                assert_eq!(core.entity(&target.id), Ok(None));
                assert_eq!(of_herd(&core, &target), before.map(|count| count - 1));
                dead.push(target);
            }
        }
    }
    let saved = core.save().unwrap();
    let (mut loaded, report) = Core::load(setting.clone(), &saved).unwrap();
    assert_eq!(report.differences, []);
    assert_eq!(loaded.save().unwrap(), saved);
    assert_eq!(loaded.state_hash(), core.state_hash());
    let again = Core::replay(setting.clone(), 7, loaded.facts()).unwrap();
    assert_eq!(again.state_hash(), core.state_hash());
    let lines = String::from_utf8(saved).unwrap();
    assert_eq!(lines.matches("\"kind\":\"dead\"").count(), 4);
    // A1: the dead stay dead for 30 days, and a herd has its count again after 360.
    wait(&mut loaded, 30 * GameTime::DAY.0);
    for one in &dead {
        assert_eq!(loaded.entity(&one.id), Ok(None), "{}", one.id);
    }
    wait(&mut loaded, 330 * GameTime::DAY.0);
    let mut whole = Core::new_game(setting, 7).unwrap();
    wait(&mut whole, loaded.time().0);
    for animal in dead.iter().filter(|one| one.kind == EntityKind::Animal) {
        let region = region_of(&animal.parent);
        assert_eq!(loaded.herds(&region), whole.herds(&region), "{region}");
    }
}
