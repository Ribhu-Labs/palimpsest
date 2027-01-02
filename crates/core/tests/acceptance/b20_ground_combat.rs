//! B20: animals act as their species says and can kill the player, and ranged and melee attacks
//! both work (Issue #314, A1; `docs/adr/0022-life-wildlife-and-combat.md`, "Animals near the
//! player").
//!
//! Through the public API, in the setting `tests/fixtures/fight/`: a smooth planet with a pack
//! hunter, a grazer, a herd and a flier, and a bow and a spear in a camp. It relies on nothing
//! but that setting and its seed.

use std::{f64::consts::FRAC_PI_2, num::NonZeroU32, path::Path};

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

const STALKER: &str = "herd-stalker";
const BROWSER: &str = "herd-browser";
const DROVER: &str = "herd-drover";
const GLIDER: &str = "herd-glider";
const BOW: &str = "auth:/run/home/flat/r0-50-50/site-1/bow";
const SPEAR: &str = "auth:/run/home/flat/r0-50-50/site-1/spear";
/// Of the planet of the setting, whose ground is this far from its centre everywhere.
const RADIUS: f64 = 100_000.0;
/// Live steps in a game minute.
const MINUTE: u32 = 150;

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn setting() -> Setting {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fight");
    let setting = Setting::load(&fixtures.join("setting.toml"));
    setting.unwrap_or_else(|error| panic!("{error}"))
}

fn game() -> Core {
    Core::new_game(setting(), 7).unwrap()
}

fn go(core: &mut Core, to: &Position) {
    core.command(Command::Teleport { to: to.clone() }).unwrap();
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let length = length(a);
    a.map(|x| x / length)
}

fn off(a: &Position, b: &Position) -> [f64; 3] {
    [0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k])
}

fn apart(a: &Position, b: &Position) -> f64 {
    length(off(a, b))
}

/// The place on the ground `by` metres to one side of `position`.
fn beside(core: &Core, position: &Position, by: f64) -> Position {
    let [x, y, _] = unit(position.coordinates);
    let level = unit([y, -x, 0.0]);
    let moved = Position {
        body: position.body.clone(),
        coordinates: [0, 1, 2].map(|k| position.coordinates[k] + by * level[k]),
    };
    core.ground(&moved).unwrap().unwrap()
}

/// The animals of one species near the player, the nearest first.
fn animals(core: &Core, herd: &str) -> Vec<Entity> {
    let here = core.player().position.clone();
    let mut found = core.nearby(300.0).unwrap();
    found.retain(|one| one.kind == EntityKind::Animal && one.parent.slot() == herd);
    found.sort_by(|a, b| apart(&a.position, &here).total_cmp(&apart(&b.position, &here)));
    found
}

fn entity(core: &Core, id: &PathId) -> Entity {
    let found = core.entity(id).unwrap();
    found.unwrap_or_else(|| panic!("{id} is not there"))
}

/// Puts the player `by` metres from an animal of this species, and gives that animal.
fn near(core: &mut Core, herd: &str, by: f64) -> Entity {
    for _ in 0..20 {
        if let Some(animal) = animals(core, herd).first() {
            let to = beside(core, &animal.position, by);
            go(core, &to);
            return entity(core, &animal.id);
        }
        let on = beside(core, &core.player().position, 400.0);
        go(core, &on);
    }
    panic!("no {herd}");
}

/// A new game in which the player has taken this weapon.
fn armed(weapon: &str) -> Core {
    let mut core = game();
    let place = entity(&core, &id(weapon)).position;
    go(&mut core, &place);
    core.command(Command::Take { item: id(weapon) }).unwrap();
    core
}

/// The heading and the pitch from the eyes of the player to `to`.
fn aim(core: &Core, to: &Position) -> (f64, f64) {
    let here = &core.player().position;
    let up = unit(here.coordinates);
    let way = unit([0, 1, 2].map(|k| to.coordinates[k] - here.coordinates[k] - 1.7 * up[k]));
    let body = Body {
        radius: RADIUS,
        region_grid: NonZeroU32::new(100).unwrap(),
    };
    let frame = Frame::surface(Region::at(up, body.region_grid), body).unwrap();
    let [east, north] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(|axis| {
        let [to, from] = [axis, [0.0; 3]].map(|at| frame.to_parent(at));
        let axis = [0, 1, 2].map(|k| to[k] - from[k]);
        let off = dot(axis, up);
        unit([0, 1, 2].map(|k| axis[k] - off * up[k]))
    });
    let rise = dot(way, up);
    let level = [0, 1, 2].map(|k| way[k] - rise * up[k]);
    let heading = dot(level, east).atan2(dot(level, north));
    (heading, rise.clamp(-1.0, 1.0).asin())
}

/// What the steps said, up to `most` of them, or up to the step that `until` takes.
fn steps(core: &mut Core, most: u32, mut until: impl FnMut(&Core, &[Event]) -> bool) -> Vec<Event> {
    let mut said = Vec::new();
    for _ in 0..most {
        let events = core.step().unwrap();
        let done = until(core, &events);
        said.extend(events);
        if done {
            break;
        }
    }
    said
}

fn hurt_by(target: &PathId, events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::Hurt { by } if by == target))
}

#[test]
fn a_pack_hunter_closes_on_an_unarmed_standing_player_hurts_them_and_kills_them() {
    let mut core = game();
    let hunter = near(&mut core, STALKER, 30.0);
    let stood = core.player().position.clone();
    let began = core.time();
    assert_eq!(core.condition().health, 100);

    let mut closest = apart(&hunter.position, &stood);
    // More steps than the time that a death may take, which is asserted below.
    let said = steps(&mut core, 40 * MINUTE, |core, _| {
        let now = core.entity(&hunter.id).unwrap().expect("the hunter");
        closest = closest.min(apart(&now.position, &stood));
        core.condition().dead
    });
    assert!(closest < 3.0, "{closest}");
    assert!(hurt_by(&hunter.id, &said), "{said:?}");
    assert!(core.condition().dead);
    assert_eq!(core.condition().health, 0);
    // They stood where they were.
    assert_eq!(core.player().position, stood);
    // Between 4 and 30 game minutes.
    let took = core.time().0 - began.0;
    let minute = 60 * GameTime::SECOND.0;
    assert!((4 * minute..=30 * minute).contains(&took), "{took}");
    assert_eq!(core.step(), Err(CommandError::Dead));

    // The death is in the save.
    let (loaded, report) = Core::load(setting(), &core.save().unwrap()).unwrap();
    assert_eq!(report.differences, []);
    assert!(loaded.condition().dead);
}

#[test]
fn a_player_with_a_ranged_weapon_kills_the_hunter_before_it_reaches_them() {
    let mut core = armed(BOW);
    let hunter = near(&mut core, STALKER, 40.0);
    let bow = id(BOW);
    let killed = Event::Killed {
        target: hunter.id.clone(),
    };
    // Left alone, from a save of this moment, it comes for the player and bites: it hunts.
    let (mut left, _) = Core::load(setting(), &core.save().unwrap()).unwrap();
    let said = steps(&mut left, 10 * MINUTE, |_, events| {
        hurt_by(&hunter.id, events)
    });
    assert!(hurt_by(&hunter.id, &said), "{said:?}");
    // It comes for a second before the player shoots.
    steps(&mut core, MINUTE * 2 / 5, |_, _| false);
    let mut died = false;
    for _ in 0..10 * MINUTE {
        let now = entity(&core, &hunter.id);
        // At the middle of the hunter, which is 2 m long.
        let up = unit(now.position.coordinates);
        let middle = Position {
            body: now.position.body.clone(),
            coordinates: [0, 1, 2].map(|k| now.position.coordinates[k] + up[k]),
        };
        let (heading, pitch) = aim(&core, &middle);
        core.attack(Some(bow.clone()), heading, pitch).unwrap();
        if core.step().unwrap().contains(&killed) {
            // It is farther than any bite and any blow of a bare hand.
            assert!(apart(&now.position, &core.player().position) > 5.0);
            died = true;
            break;
        }
    }
    assert!(died);
    assert_eq!(core.entity(&hunter.id), Ok(None));
    assert_eq!(core.condition().health, 100);
}

#[test]
fn a_player_with_a_close_up_weapon_kills_the_hunter_that_comes_to_them() {
    let mut core = armed(SPEAR);
    let hunter = near(&mut core, STALKER, 20.0);
    let stood = core.player().position.clone();
    let spear = id(SPEAR);
    let killed = Event::Killed {
        target: hunter.id.clone(),
    };
    let mut died = false;
    for _ in 0..10 * MINUTE {
        // Wherever the aim is.
        core.attack(Some(spear.clone()), 0.0, FRAC_PI_2).unwrap();
        if core.step().unwrap().contains(&killed) {
            died = true;
            break;
        }
    }
    assert!(died);
    // It came: a spear does not reach 20 m.
    assert!(apart(&core.player().position, &stood) == 0.0);
    assert_eq!(core.entity(&hunter.id), Ok(None));
    // A spear reaches farther than a bite, so it dies before it has bitten.
    assert_eq!(core.condition().health, 100);
}

#[test]
fn a_grazer_ends_farther_from_the_player_than_it_began() {
    let mut core = game();
    let grazer = near(&mut core, BROWSER, 10.0);
    let here = core.player().position.clone();
    let began = apart(&grazer.position, &here);
    steps(&mut core, 2 * MINUTE, |_, _| false);
    let ended = apart(&entity(&core, &grazer.id).position, &core.player().position);
    assert!(ended > began + 5.0, "{began} {ended}");
}

#[test]
fn a_herd_near_the_player_moves_away_together() {
    let mut core = game();
    near(&mut core, DROVER, 8.0);
    let here = core.player().position.clone();
    // Those of the nearest one's herd.
    let mut herd = animals(&core, DROVER);
    let parent = herd[0].parent.clone();
    herd.retain(|one| one.parent == parent && apart(&one.position, &here) < 30.0);
    assert!(herd.len() > 1, "{herd:?}");
    steps(&mut core, MINUTE, |_, _| false);
    let ways: Vec<[f64; 3]> = herd
        .iter()
        .map(|one| unit(off(&entity(&core, &one.id).position, &one.position)))
        .collect();
    for way in &ways {
        assert!(dot(*way, ways[0]) > 0.99, "{ways:?}");
    }
    // Away from the player: the middle of them ends farther than it was.
    let after: Vec<Entity> = herd.iter().map(|one| entity(&core, &one.id)).collect();
    let [began, ended] = [&herd, &after].map(|herd| {
        let sum = herd.iter().fold([0.0; 3], |sum, one| {
            let way = off(&one.position, &here);
            [0, 1, 2].map(|k| sum[k] + way[k])
        });
        length(sum) / herd.len() as f64
    });
    assert!(ended > began + 5.0, "{began} {ended}");
}

#[test]
fn a_flier_near_the_player_keeps_a_height_above_the_ground() {
    let mut core = game();
    let flier = near(&mut core, GLIDER, 10.0);
    steps(&mut core, MINUTE, |_, _| false);
    let height = length(entity(&core, &flier.id).position.coordinates) - RADIUS;
    assert!(height > 1.0, "{height}");
    let later = steps(&mut core, MINUTE, |_, _| false);
    let still = length(entity(&core, &flier.id).position.coordinates) - RADIUS;
    assert!((still - height).abs() < 0.01, "{height} {still} {later:?}");
}

#[test]
fn after_the_player_has_left_and_come_back_every_animal_is_on_its_roaming_place() {
    let mut core = game();
    near(&mut core, BROWSER, 10.0);
    let here = core.player().position.clone();
    steps(&mut core, 2 * MINUTE, |_, _| false);
    // A game loaded from a save has every animal where it roams.
    let roaming = |core: &Core| {
        let (loaded, _) = Core::load(setting(), &core.save().unwrap()).unwrap();
        loaded.nearby(300.0).unwrap()
    };
    assert_ne!(core.nearby(300.0).unwrap(), roaming(&core));
    let away = beside(&core, &here, 1_000.0);
    go(&mut core, &away);
    core.step().unwrap();
    go(&mut core, &here);
    let found = core.nearby(300.0).unwrap();
    assert!(found.iter().any(|one| one.kind == EntityKind::Animal));
    assert_eq!(found, roaming(&core));
}
