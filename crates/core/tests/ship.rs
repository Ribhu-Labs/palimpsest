//! Which way an entity faces (Issue 303, ADR 0018): the ship has a direction, landed and flown,
//! and nothing else that is near on the demo's planet has one. That of an animal is held in
//! `wildlife.rs`.

use std::{fs, path::Path, process};

use palimpsest_core::{
    command::{Command, Core},
    flight::{self, Attractor, Input, Motion},
    lookup::{Entity, EntityKind},
    path_id::PathId,
    setting::Setting,
};
use proptest::{array::uniform2, array::uniform3, collection::vec, prelude::*};

const BODY: &str = "auth:/rim/lode/pebble";
const SHIP: &str = "auth:/rim/tern";

/// A region of a grid, and a place in it: where the centre of a site is.
#[derive(Clone, Copy, Debug)]
struct Spot {
    face: u8,
    i: u32,
    j: u32,
    part: [f64; 2],
    grid: u32,
}

/// Every latitude and longitude, both poles, where the third axis of the body is straight up or
/// straight down, and the equator, on whose two sides a level ship has its nose differently.
fn anywhere() -> impl Strategy<Value = Spot> {
    let free = (1..=64_u32).prop_flat_map(|grid| {
        (0..6_u8, 0..grid, 0..grid, uniform2(0.001..0.999_f64)).prop_map(
            move |(face, i, j, part)| Spot {
                face,
                i,
                j,
                part,
                grid,
            },
        )
    });
    // The middle of the middle region of an odd grid is the middle of its face.
    let middle = (0..6_u8, 0..32_u32).prop_map(|(face, half)| Spot {
        face,
        i: half,
        j: half,
        part: [0.5; 2],
        grid: 2 * half + 1,
    });
    prop_oneof![3 => free, 1 => middle]
}

/// A site in the region of the spot. The ship stands at `home` at the start.
fn site(spot: Spot, name: &str) -> String {
    let Spot { face, i, j, .. } = spot;
    format!("{BODY}/r{face}-{i}-{j}/{name}")
}

/// A moon with 1 m/s^2 at its surface, a ship of 3 t with 30 kN at `home`, `at` metres from its
/// centre, and a second site `yard` if it is wanted, at the same place.
fn setting(name: &str, radius: f64, spot: Spot, at: [f64; 2], with_yard: bool) -> Setting {
    let Spot {
        part: [p, q], grid, ..
    } = spot;
    let gm = radius * radius;
    let [x, y] = at;
    let home = site(spot, "home");
    let mut records = format!(
        "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n\
         [[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\n\
         [[body]]\nid = '{BODY}'\nname = 'Pebble'\nkind = 'moon'\nradius = {radius:?}\n\
         region_grid = {grid}\ngm = {gm:?}\n\
         [[player]]\nid = 'auth:/rim/player'\nbody = '{BODY}'\nposition = [0.0, 0.0, 1.0]\n\
         [[site]]\nid = '{home}'\nname = 'Home'\nkind = 'wild'\nposition = [{p:?}, {q:?}]\n\
         [[ship]]\nid = '{SHIP}'\nname = 'Tern'\nsite = '{home}'\nposition = [{x:?}, {y:?}]\n\
         mass = 1000.0\nbays = 1\nmodules = ['engine']\n\
         [[module_kind]]\nid = 'engine'\nname = 'Engine'\nrole = 'engine'\nmass = 2000.0\n\
         price = 1\nsize = [1, 1, 1]\njoins = ['front']\nthrust = 30000.0\n\
         [[generator_params]]\nid = 'terrain'\nparams.amplitude = 10.0\n\
         params.wavelength = 2000.0\nparams.octaves = 1\n"
    );
    if with_yard {
        records += &format!(
            "[[site]]\nid = '{}'\nname = 'Yard'\nkind = 'wild'\nposition = [{p:?}, {q:?}]\n",
            site(spot, "yard")
        );
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ship-{name}-{}", process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    fs::write(dir.join("setting.toml"), "id = 'scratch'\npacks = ['pack']").unwrap();
    fs::write(dir.join("pack/pack.toml"), "id = 'pack'\nversion = '1.0.0'").unwrap();
    fs::write(dir.join("pack/records/a.toml"), records).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let length = a.iter().map(|x| x * x).sum::<f64>().sqrt();
    a.map(|x| x / length)
}

fn apart<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    (0..N).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// The top of what has this direction, along the axes of its body.
fn top([x, y, z, w]: [f64; 4]) -> [f64; 3] {
    [
        2.0 * (x * z + w * y),
        2.0 * (y * z - w * x),
        1.0 - 2.0 * (x * x + y * y),
    ]
}

fn entity(core: &Core, id: &PathId) -> Entity {
    core.entity(id).unwrap().expect("it is in the world")
}

/// The direction of the ship, which every query that gives the ship gives alike, and which is a
/// unit quaternion.
fn direction(core: &Core) -> [f64; 4] {
    let ship = entity(core, &id(SHIP));
    assert_eq!(ship.kind, EntityKind::Ship);
    let near = core.nearby(60.0).unwrap();
    assert!(near.contains(&ship), "{ship:?} {near:?}");
    assert!(core.contents(&ship.parent).unwrap().contains(&ship));
    let direction = ship.direction.expect("the ship faces somewhere");
    let length = direction.iter().map(|x| x * x).sum::<f64>();
    assert!((length - 1.0).abs() < 1.0e-9, "{direction:?}");
    direction
}

fn teleport(core: &mut Core, coordinates: [f64; 3]) {
    let mut to = core.player().position.clone();
    to.coordinates = coordinates;
    core.command(Command::Teleport { to }).unwrap();
}

/// A game with the player beside the ship.
fn beside_the_ship(setting: Setting) -> Core {
    let mut core = Core::new_game(setting, 7).unwrap_or_else(|e| panic!("{e}"));
    let to = core.ship().unwrap().expect("there is a ship").position;
    teleport(&mut core, to.coordinates);
    core
}

/// Takes off with the landed ship, whose site has this up. Two quaternions that differ only in
/// their sign are one rotation, and half their angle is about the length between them.
fn takes_off_from(core: &mut Core, up: [f64; 3]) -> Result<(), TestCaseError> {
    let own = unit(entity(core, &id(SHIP)).position.coordinates);
    let landed = direction(core);
    core.command(Command::TakeOff).unwrap();
    let flown = direction(core);
    let turn = apart(landed, flown).min(apart(landed.map(|x| -x), flown));
    prop_assert!(turn <= apart(up, own) + 1.0e-6, "{:?} {:?}", landed, flown);
    Ok(())
}

/// Any input, mostly a small one.
fn any_input() -> impl Strategy<Value = Input> {
    let part = || prop_oneof![8 => -1.5..1.5_f64, 1 => any::<f64>()];
    (uniform3(part()), uniform3(part()), any::<bool>()).prop_map(|(thrust, turn, assistance)| {
        Input {
            thrust,
            turn,
            assistance,
        }
    })
}

proptest! {
    /// A1 of Issue 303, the landing, and the landed ship of its decisions: it stands upright on the
    /// plane of its site, whatever it did before it landed there, and a take-off, which leaves it
    /// level, turns it by no more than from the up of the site to the up of its own place.
    #[test]
    fn a_landed_ship_stands_upright_on_the_plane_of_its_site(
        spot in anywhere(),
        radius in 1_500.0..1.0e7_f64,
        at in uniform2(-100.0..100.0_f64),
        input in any_input(),
        steps in 1..90_u32,
        away in uniform3(-1.0..1.0_f64),
    ) {
        prop_assume!(away != [0.0; 3]);
        let mut core = beside_the_ship(setting("landed", radius, spot, at, true));
        let home = id(&site(spot, "home"));
        let up = unit(entity(&core, &home).position.coordinates);
        let before = direction(&core);
        prop_assert!(apart(top(before), up) < 1.0e-9, "{:?} {:?}", top(before), up);
        takes_off_from(&mut core, up)?;

        teleport(&mut core, unit(away).map(|x| x * radius * 2.0));
        core.set_flight_input(input);
        for _ in 0..steps {
            core.step().unwrap();
        }
        let yard = id(&site(spot, "yard"));
        core.command(Command::Land { site: yard.clone() }).unwrap();
        let up = unit(entity(&core, &yard).position.coordinates);
        let landed = direction(&core);
        prop_assert!(apart(top(landed), up) < 1.0e-9, "{:?} {:?}", top(landed), up);
        takes_off_from(&mut core, up)?;
    }

    /// A1 of Issue 303: in flight the direction is the attitude, which every step turns as the
    /// turn input says.
    #[test]
    fn the_direction_of_a_flown_ship_follows_the_turn_input(
        spot in anywhere(),
        radius in 1_500.0..1.0e7_f64,
        inputs in vec((any_input(), 1..30_u32), 1..4),
    ) {
        let mut core = beside_the_ship(setting("flown", radius, spot, [0.0, 0.0], false));
        core.command(Command::TakeOff).unwrap();
        for (input, steps) in inputs {
            core.set_flight_input(input);
            for _ in 0..steps {
                let before = direction(&core);
                let from = Motion {
                    place: core.player().position.coordinates,
                    velocity: core.flight().unwrap().unwrap().velocity,
                    attitude: before,
                };
                let ship = flight::Ship { mass: 3_000.0, thrust: 30_000.0 };
                let body = Attractor { gm: radius * radius, radius, ground: radius };
                let turned = flight::step(from, ship, body, input, 1.0 / 60.0).attitude;
                core.step().unwrap();
                prop_assert!(apart(direction(&core), turned) < 1.0e-9);
                prop_assert_eq!(direction(&core), core.flight().unwrap().unwrap().attitude);
            }
        }
    }

    /// A landed ship whose site the world no longer has stands upright where it is.
    #[test]
    fn a_landed_ship_without_its_site_stands_upright_where_it_is(
        spot in anywhere(),
        radius in 1_500.0..1.0e7_f64,
    ) {
        let mut core = beside_the_ship(setting("gone", radius, spot, [0.0, 0.0], true));
        core.command(Command::TakeOff).unwrap();
        core.command(Command::Land { site: id(&site(spot, "yard")) }).unwrap();
        let save = core.save().unwrap();
        let without = setting("gone-after", radius, spot, [0.0, 0.0], false);
        let (core, _) = Core::load(without, &save).unwrap_or_else(|e| panic!("{e}"));
        let ship = entity(&core, &id(SHIP));
        prop_assert_ne!(ship.parent, id(&site(spot, "yard")));
        let up = unit(ship.position.coordinates);
        let found = direction(&core);
        prop_assert!(apart(top(found), up) < 1.0e-9, "{:?} {:?}", top(found), up);
    }
}

/// Buildings, lockers and residents get no direction in milestone 2, and vehicles none yet.
#[test]
fn of_what_is_near_on_the_demos_planet_only_the_ship_has_a_direction() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/demo/setting.toml");
    let setting = Setting::load(&path).unwrap_or_else(|e| panic!("{e}"));
    let mut core = Core::new_game(setting, 1).unwrap_or_else(|e| panic!("{e}"));
    let lies = core.nearby(3.0).unwrap().into_iter();
    let item = lies
        .filter(|it| matches!(it.kind, EntityKind::Item(_)))
        .map(|it| it.id)
        .next()
        .expect("an item is in reach at the start");
    core.command(Command::Take { item: item.clone() }).unwrap();
    core.command(Command::Drop { item: item.clone() }).unwrap();
    // Far enough for a generated settlement, which has lockers and residents.
    let near = core.nearby(10_000.0).unwrap();
    // The dropped item and the ship come from what is stored, and the rest from the lookup.
    assert!(near.iter().any(|it| it.id == item));
    let mut kinds = Vec::new();
    for found in near {
        assert_eq!(
            found.direction.is_some(),
            found.kind == EntityKind::Ship,
            "{found:?}"
        );
        let kind = match found.kind {
            EntityKind::Site(_) => "site",
            EntityKind::Building(_) => "building",
            EntityKind::Container => "container",
            EntityKind::Item(_) => "item",
            EntityKind::Resident => "resident",
            EntityKind::Vehicle(_) => "vehicle",
            EntityKind::Ship => "ship",
            _ => "unknown",
        };
        if !kinds.contains(&kind) {
            assert_eq!(entity(&core, &found.id).direction, found.direction);
            kinds.push(kind);
        }
    }
    kinds.sort_unstable();
    let all = [
        "building",
        "container",
        "item",
        "resident",
        "ship",
        "site",
        "vehicle",
    ];
    assert_eq!(kinds, all);
}
