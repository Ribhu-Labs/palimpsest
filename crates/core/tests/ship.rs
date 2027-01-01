//! Which way an entity faces (Issue 303, ADR 0018): the ship has a direction, landed and flown,
//! and nothing else that is near on the demo's planet has one. That of an animal is held in
//! `wildlife.rs`. And the modules of the ship (Issue 299, ADR 0020, "Refit").

use std::{fs, path::Path, process};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event},
    fact::{Fact, FactKind, PlayerFact},
    flight::{self, Attractor, Input, Motion},
    generators::{Content, GenerateError, Generator, GeneratorSet, Params},
    lookup::{Entity, EntityKind, LookupError},
    path_id::PathId,
    setting::Setting,
    ship::{ModulePlace, ShipState},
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

proptest! {
    /// Issue 318: the landing place of a site is where a landing puts the ship.
    #[test]
    fn the_landing_place_of_a_site_is_where_a_landing_puts_the_ship(
        spot in anywhere(),
        radius in 1_500.0..1.0e7_f64,
    ) {
        let mut core = beside_the_ship(setting("landing", radius, spot, [0.0, 0.0], true));
        let yard = id(&site(spot, "yard"));
        let place = core.landing_place(&yard).unwrap().expect("a site has a landing place");
        core.command(Command::TakeOff).unwrap();
        core.command(Command::Land { site: yard }).unwrap();
        prop_assert_eq!(entity(&core, &id(SHIP)).position, place);
        for none in [site(spot, "nowhere"), BODY.to_owned()] {
            prop_assert_eq!(core.landing_place(&id(&none)).unwrap(), None);
        }
    }
}

/// Buildings, lockers and residents get no direction in milestone 2.
#[test]
fn of_what_is_near_on_the_demos_planet_only_the_ship_and_the_vehicles_have_a_direction() {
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
            matches!(found.kind, EntityKind::Ship | EntityKind::Vehicle(_)),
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

// -- refit ---------------------------------------------------------------------------

/// A module kind of a test. Its ID is `m` followed by its place in the list.
#[derive(Clone, Debug)]
struct Kind {
    /// The sides that another module may sit at.
    front: bool,
    back: bool,
    price: u32,
    mass: f64,
    size: [u32; 3],
    thrust: Option<f64>,
    fuel: Option<u32>,
    range: Option<f64>,
}

/// A kind that joins at both sides, costs 1, weighs 1 t and has no figure.
const PLAIN: Kind = Kind {
    front: true,
    back: true,
    price: 1,
    mass: 1000.0,
    size: [1, 1, 1],
    thrust: None,
    fuel: None,
    range: None,
};

/// The mass of the hull of the ship of [`Yard::setting`].
const HULL: f64 = 1000.0;

/// The settlement where the ship of [`Yard::setting`] stands.
const DOCK: &str = "auth:/rim/lode/pebble/r0-2-2/dock";

/// A ship at the centre of a site of a moon with 1 m/s^2.
#[derive(Clone, Debug)]
struct Yard {
    kinds: Vec<Kind>,
    /// The kinds in the bays at the start, by their places in `kinds`.
    fitted: Vec<usize>,
    bays: u32,
    money: u32,
    /// Of the site of the ship.
    site: &'static str,
}

fn name(kind: usize) -> String {
    format!("m{kind}")
}

impl Yard {
    fn setting(&self, scratch: &str) -> Setting {
        let Yard {
            kinds,
            fitted,
            bays,
            money,
            site,
        } = self;
        let fitted: Vec<_> = fitted.iter().map(|k| name(*k)).collect();
        let mut records = format!(
            "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n\
             [[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\n\
             [[body]]\nid = '{BODY}'\nname = 'Pebble'\nkind = 'moon'\nradius = 1500.0\n\
             region_grid = 5\ngm = 2.25e6\n\
             environment.pressure = 0.0\nenvironment.oxygen = 0.0\n\
             environment.temperature = 290.0\nenvironment.radiation = 0.0\n\
             environment.toxicity = 0.0\n\
             [[generator_params]]\nid = 'terrain'\nparams.amplitude = 10.0\n\
             params.wavelength = 2000.0\nparams.octaves = 1\n\
             [[player]]\nid = 'auth:/rim/player'\nbody = '{BODY}'\n\
             position = [0.0, 0.0, 1.0]\nmoney = {money}\n\
             [[site]]\nid = '{DOCK}'\nname = 'Dock'\nkind = '{site}'\nposition = [0.5, 0.5]\n\
             [[ship]]\nid = '{SHIP}'\nname = 'Tern'\nsite = '{DOCK}'\nposition = [0.0, 0.0]\n\
             mass = {HULL:?}\nbays = {bays}\nmodules = {fitted:?}\n"
        );
        for (k, kind) in kinds.iter().enumerate() {
            let sides = [(kind.front, "'front'"), (kind.back, "'back'")];
            let joins: Vec<_> = sides.iter().filter(|s| s.0).map(|s| s.1).collect();
            let Kind {
                price, mass, size, ..
            } = kind;
            records += &format!(
                "[[module_kind]]\nid = 'm{k}'\nname = 'M{k}'\nrole = 'part'\nmass = {mass:?}\n\
                 price = {price}\nsize = {size:?}\njoins = [{}]\n",
                joins.join(", ")
            );
            if let Some(thrust) = kind.thrust {
                records += &format!("thrust = {thrust:?}\n");
            }
            if let Some(fuel) = kind.fuel {
                records += &format!("fuel_capacity = {fuel}\n");
            }
            if let Some(range) = kind.range {
                records += &format!("jump_range = {range:?}\n");
            }
        }
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("refit-{scratch}-{}", process::id()));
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

    /// A game with the player at the place of the ship.
    fn game(&self, scratch: &str) -> Core {
        beside_the_ship(self.setting(scratch))
    }

    fn price(&self, module: &str) -> u64 {
        let k = module
            .strip_prefix('m')
            .and_then(|k| k.parse::<usize>().ok());
        let kind = k.and_then(|k| self.kinds.get(k));
        kind.map_or(0, |kind| kind.price.into())
    }

    fn worth(&self, modules: &[String]) -> u64 {
        modules.iter().map(|module| self.price(module)).sum()
    }

    fn kind(&self, module: &str) -> &Kind {
        &self.kinds[module[1..].parse::<usize>().unwrap()]
    }

    /// The rule of a refit, worked out apart from the core: the modules and the money after it,
    /// or why it is refused (ADR 0020, D30 to D32).
    fn model(
        &self,
        modules: &[String],
        money: u64,
        bay: u32,
        module: &str,
    ) -> Result<(Vec<String>, u64), CommandError> {
        let at = bay as usize;
        let empty = at == modules.len() && bay < self.bays;
        if !(at < modules.len() || empty && !module.is_empty()) {
            return Err(CommandError::NoSuchBay(bay));
        }
        let known = (0..self.kinds.len()).any(|k| name(k) == module);
        if !module.is_empty() && !known {
            return Err(CommandError::NoSuchModuleKind(module.to_owned()));
        }
        if modules.get(at).is_some_and(|old| old == module) {
            return Err(CommandError::AlreadyFitted(module.to_owned()));
        }
        let mut new = modules.to_vec();
        match (at < new.len(), module.is_empty()) {
            (true, true) => _ = new.remove(at),
            (true, false) => new[at] = module.to_owned(),
            (false, _) => new.push(module.to_owned()),
        }
        // The pairs that the change makes, by the place of their front module.
        let made = |front: usize| {
            if module.is_empty() {
                front + 1 == at
            } else {
                front + 1 == at || front == at
            }
        };
        for (_, pair) in new.windows(2).enumerate().filter(|(k, _)| made(*k)) {
            if !self.kind(&pair[0]).back || !self.kind(&pair[1]).front {
                return Err(CommandError::NoJoint {
                    front: pair[0].clone(),
                    rear: pair[1].clone(),
                });
            }
        }
        let (paid, returned) = (
            self.price(module),
            modules.get(at).map_or(0, |old| self.price(old)),
        );
        let left = money
            .checked_add(returned)
            .and_then(|had| had.checked_sub(paid));
        match left {
            Some(left) => Ok((new, left)),
            None => Err(CommandError::CannotPayFor(module.to_owned())),
        }
    }
}

fn ship_of(core: &Core) -> ShipState {
    core.ship().unwrap().expect("there is a ship")
}

fn refit(core: &mut Core, bay: u32, module: &str) -> Result<Vec<Event>, CommandError> {
    let module = module.to_owned();
    core.command(Command::Refit { bay, module })
}

/// What a caller can read of a game.
type Read = (ShipState, u64, GameTime, String, Vec<Fact>);

fn all(core: &Core) -> Read {
    let hash = core.state_hash();
    let facts = core.facts().to_vec();
    (ship_of(core), core.money(), core.time(), hash, facts)
}

/// Checks that the query and the command both refuse with this, and that the command changes
/// nothing.
fn refused(core: &mut Core, bay: u32, module: &str, error: CommandError) {
    let before = all(core);
    assert_eq!(core.refit_plan(bay, module), Err(error.clone()));
    assert_eq!(refit(core, bay, module), Err(error), "{bay} {module}");
    assert_eq!(all(core), before);
}

/// Any price, mostly a small one, and the ends.
fn any_price() -> impl Strategy<Value = u32> {
    prop_oneof![4 => 0..5_u32, 1 => Just(u32::MAX), 1 => any::<u32>()]
}

prop_compose! {
    /// Any module kind: any sides, and any of the three figures or none.
    fn any_kind()(
        front in any::<bool>(),
        back in any::<bool>(),
        price in any_price(),
        mass in 1.0..50_000.0_f64,
        size in uniform3(1..5_u32),
        thrust in proptest::option::of(1.0..1.0e6_f64),
        fuel in proptest::option::of(prop_oneof![0..100_u32, Just(u32::MAX)]),
        range in proptest::option::of(0.5..100.0_f64),
    ) -> Kind {
        Kind { front, back, price, mass, size, thrust, fuel, range }
    }
}

prop_compose! {
    /// Any ship: kinds, up to all its bays filled with any of them, joined or not, and money.
    fn any_yard()(
        kinds in vec(any_kind(), 1..5),
        bays in 1..6_u32,
        picks in vec(any::<prop::sample::Index>(), 0..6),
        money in prop_oneof![0..10_u32, Just(u32::MAX), any::<u32>()],
    ) -> Yard {
        let fitted = picks.iter().take(bays as usize).map(|p| p.index(kinds.len()));
        let fitted = fitted.collect();
        Yard { kinds, fitted, bays, money, site: "settlement" }
    }
}

/// Any bay and module of a refit: a kind of the yard, none, or one that no pack has.
fn any_change() -> impl Strategy<Value = (u32, usize)> {
    (0..7_u32, 0..6_usize)
}

fn module_of(yard: &Yard, pick: usize) -> String {
    match pick {
        0 => String::new(),
        1 => "nothing".to_owned(),
        _ => name((pick - 2) % yard.kinds.len()),
    }
}

/// Checks the figures of the ship against its modules.
fn figures_follow(yard: &Yard, ship: &ShipState) -> Result<(), TestCaseError> {
    let kinds: Vec<_> = ship
        .modules
        .iter()
        .map(|module| yard.kind(module))
        .collect();
    let mass = kinds.iter().fold(HULL, |mass, kind| mass + kind.mass);
    let thrust = kinds
        .iter()
        .filter_map(|kind| kind.thrust)
        .fold(0.0, |a, b| a + b);
    prop_assert_eq!((ship.mass, ship.thrust), (mass, thrust));
    let fuel = kinds.iter().filter_map(|kind| kind.fuel);
    prop_assert_eq!(ship.fuel_capacity, fuel.fold(0, u32::saturating_add));
    let ranges = kinds.iter().filter_map(|kind| kind.range);
    prop_assert_eq!(ship.jump_range, ranges.reduce(f64::max));

    // A row along the forward axis, the first in front, with its middle at the ship's place.
    prop_assert_eq!(ship.layout.len(), kinds.len());
    let length: f64 = kinds.iter().map(|kind| 3.0 * f64::from(kind.size[1])).sum();
    let mut front = length / 2.0;
    for (kind, place) in kinds.iter().zip(&ship.layout) {
        let ModulePlace { size, offset, .. } = *place;
        prop_assert_eq!(size, kind.size);
        let half = 1.5 * f64::from(kind.size[1]);
        prop_assert_eq!(offset, [0.0, front - half, 0.0]);
        front -= 2.0 * half;
    }
    prop_assert_eq!(front, -length / 2.0);
    Ok(())
}

proptest! {
    /// R1, R2 and R6 of Issue 299: any refits of any ship do what the rule says, the query gives
    /// what the command then does, and each refusal changes nothing.
    #[test]
    fn a_refit_does_what_the_query_says_and_the_rule_allows(
        yard in any_yard(),
        changes in vec(any_change(), 1..10),
    ) {
        let mut core = yard.game("rule");
        for (bay, pick) in changes {
            let module = module_of(&yard, pick);
            let before = all(&core);
            let plan = core.refit_plan(bay, &module);
            prop_assert_eq!(all(&core), before.clone(), "a query changes nothing");
            match yard.model(&before.0.modules, before.1, bay, &module) {
                Err(error) => {
                    prop_assert_eq!(plan, Err(error.clone()));
                    prop_assert_eq!(refit(&mut core, bay, &module), Err(error));
                    prop_assert_eq!(all(&core), before);
                }
                Ok((modules, money)) => {
                    let plan = plan.unwrap();
                    prop_assert_eq!(refit(&mut core, bay, &module), Ok(vec![Event::Refitted]));
                    let ship = ship_of(&core);
                    prop_assert_eq!(&ship.modules, &modules);
                    prop_assert_eq!((core.money(), plan.balance), (money, money));
                    prop_assert_eq!(core.time(), before.2, "no time passes");
                    prop_assert_eq!(&ship.position, &before.0.position);
                    prop_assert_eq!(ship.fuel, ship.fuel_capacity);
                    figures_follow(&yard, &ship)?;
                    prop_assert_eq!(
                        (plan.mass, plan.thrust, plan.fuel_capacity, plan.jump_range),
                        (ship.mass, ship.thrust, ship.fuel_capacity, ship.jump_range)
                    );
                    let fact = core.facts().last().unwrap().kind().clone();
                    let FactKind::Player(PlayerFact::Refitted {
                        modules: held, fuel, paid, returned, balance, ..
                    }) = fact else {
                        panic!("{fact:?}");
                    };
                    prop_assert_eq!(held, modules);
                    prop_assert_eq!((fuel, paid), (ship.fuel, plan.paid));
                    prop_assert_eq!((returned, balance), (plan.returned, money));
                    // Whether it can take off, on a copy of the game.
                    let save = core.save().unwrap();
                    let setting = core.setting().clone();
                    let (mut copy, _) = Core::load(setting, &save).unwrap();
                    prop_assert_eq!(copy.command(Command::TakeOff).is_ok(), plan.can_take_off);
                }
            }
        }
    }

    /// A2 of Issue 299, a trade conserves money: after any refits and refusals, what the player
    /// has and the prices of the modules of the ship are what they were at the start.
    #[test]
    fn a_trade_conserves_money(
        yard in any_yard(),
        changes in vec(any_change(), 0..20),
    ) {
        let mut core = yard.game("money");
        let whole = |core: &Core| core.money() + yard.worth(&ship_of(core).modules);
        let start = whole(&core);
        prop_assert_eq!(core.money(), u64::from(yard.money));
        for (bay, pick) in changes {
            _ = refit(&mut core, bay, &module_of(&yard, pick));
            prop_assert_eq!(whole(&core), start);
        }
    }

    /// A6 of Issue 299: from any legal ship, every module can be taken out, and the same ship
    /// bought back for the same money.
    #[test]
    fn every_module_can_be_taken_out_and_the_ship_bought_back_for_the_same_money(
        kinds in vec(any_kind(), 1..5),
        picks in vec(any::<prop::sample::Index>(), 0..6),
        spare in 0..3_u32,
        money in prop_oneof![0..10_u32, Just(u32::MAX), any::<u32>()],
    ) {
        // Legal: each module joins the one before it.
        let mut fitted: Vec<usize> = Vec::new();
        for pick in picks {
            let next: Vec<usize> = (0..kinds.len())
                .filter(|k| fitted.last().is_none_or(|last| kinds[*last].back && kinds[*k].front))
                .collect();
            if !next.is_empty() {
                fitted.push(next[pick.index(next.len())]);
            }
        }
        let bays = (fitted.len() as u32 + spare).max(1);
        let yard = Yard { kinds, fitted, bays, money, site: "settlement" };
        let mut core = yard.game("back");
        let start = ship_of(&core).modules;
        for bay in (0..start.len()).rev() {
            prop_assert_eq!(refit(&mut core, bay as u32, ""), Ok(vec![Event::Refitted]));
        }
        prop_assert_eq!(core.money(), u64::from(money) + yard.worth(&start));
        for (bay, module) in start.iter().enumerate() {
            prop_assert_eq!(refit(&mut core, bay as u32, module), Ok(vec![Event::Refitted]));
        }
        prop_assert_eq!(ship_of(&core).modules, start);
        prop_assert_eq!(core.money(), u64::from(money));
    }
}

/// A yard with an engine that joins at the front alone, a part that joins at both sides, and a
/// part that joins nowhere: `engine`, `part` and the odd one, with 3 bays and 10 of money.
fn small_yard() -> Yard {
    let engine = Kind {
        back: false,
        price: 8,
        thrust: Some(30_000.0),
        ..PLAIN
    };
    let part = Kind {
        price: 4,
        fuel: Some(40),
        range: Some(20.0),
        ..PLAIN
    };
    let odd = Kind {
        front: false,
        back: false,
        ..PLAIN
    };
    Yard {
        kinds: vec![engine, part, odd],
        fitted: vec![1, 0],
        bays: 3,
        money: 10,
        site: "settlement",
    }
}

const ENGINE: &str = "m0";
const PART: &str = "m1";
const ODD: &str = "m2";

/// R1 and A4 of Issue 299: each refusal of what is asked of a ship.
#[test]
fn a_refit_that_cannot_be_is_refused_and_changes_nothing() {
    let mut core = small_yard().game("refusals");
    refused(&mut core, 3, PART, CommandError::NoSuchBay(3));
    refused(&mut core, 2, "", CommandError::NoSuchBay(2));
    refused(&mut core, u32::MAX, PART, CommandError::NoSuchBay(u32::MAX));
    let unknown = CommandError::NoSuchModuleKind("nothing".to_owned());
    refused(&mut core, 0, "nothing", unknown);
    let same = CommandError::AlreadyFitted(PART.to_owned());
    refused(&mut core, 0, PART, same);
    let joint = |front: &str, rear: &str| CommandError::NoJoint {
        front: front.to_owned(),
        rear: rear.to_owned(),
    };
    // Behind the engine, in front of the engine, and behind the part.
    refused(&mut core, 2, PART, joint(ENGINE, PART));
    refused(&mut core, 0, ODD, joint(ODD, ENGINE));
    refused(&mut core, 1, ODD, joint(PART, ODD));
    // What the old module brings counts: 4 and the 4 for the part pay for an engine of 8, and 3
    // and 4 do not.
    let mut exact = Yard {
        money: 4,
        fitted: vec![1],
        ..small_yard()
    }
    .game("exact");
    refit(&mut exact, 0, ENGINE).unwrap();
    assert_eq!(exact.money(), 0);
    let mut short = Yard {
        money: 3,
        fitted: vec![1],
        ..small_yard()
    }
    .game("short");
    let cannot = CommandError::CannotPayFor(ENGINE.to_owned());
    refused(&mut short, 0, ENGINE, cannot);
}

/// R1 and A4 of Issue 299: the player is on foot, alive and at most 15 m from the ship.
#[test]
fn only_a_living_player_beside_the_landed_ship_refits_it() {
    let yard = small_yard();
    let mut core = yard.game("near");
    let at = ship_of(&core).position;
    let off = |core: &mut Core, by: f64| {
        let [x, y, z] = at.coordinates;
        teleport(core, [x + by, y, z]);
    };
    off(&mut core, 15.1);
    refused(&mut core, 1, "", CommandError::TooFarFromShip);
    off(&mut core, 14.9);
    assert!(core.refit_plan(1, "").is_ok());
    core.command(Command::TakeOff).unwrap();
    refused(&mut core, 1, "", CommandError::Aboard);

    // A moon without oxygen: the player is dead within a day.
    let mut core = yard.game("dead");
    let duration = GameTime(GameTime::DAY.0);
    core.command(Command::Wait { duration }).unwrap();
    assert!(core.condition().dead);
    refused(&mut core, 1, "", CommandError::Dead);
}

/// R1 and A4 of Issue 299: a settlement, and a ship.
#[test]
fn a_ship_that_is_at_no_settlement_cannot_be_refitted() {
    for site in ["ruin", "cave", "wild"] {
        let yard = Yard {
            site,
            ..small_yard()
        };
        let mut core = yard.game(site);
        refused(&mut core, 1, "", CommandError::NotAtSettlement);
    }
    // The settlement is gone from the world.
    let mut core = small_yard().game("there");
    refit(&mut core, 1, "").unwrap();
    let save = core.save().unwrap();
    let setting = small_yard().setting("gone-site");
    let without = |records: Setting| {
        Core::load(records, &save)
            .unwrap_or_else(|e| panic!("{e}"))
            .0
    };
    assert!(without(setting).refit_plan(0, "").is_ok());
    let gone = Yard {
        site: "wild",
        ..small_yard()
    };
    let mut core = without(gone.setting("gone-kind"));
    refused(&mut core, 0, "", CommandError::NotAtSettlement);

    // No ship at all.
    let mut core = Core::new_game(without_a_ship(), 7).unwrap();
    assert_eq!(core.refit_plan(0, ""), Err(CommandError::NoShip));
    assert_eq!(refit(&mut core, 0, ""), Err(CommandError::NoShip));
    assert_eq!(core.facts(), []);
}

fn without_a_ship() -> Setting {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v1/setting.toml");
    Setting::load(&path).unwrap_or_else(|e| panic!("{e}"))
}

/// A generator that fails.
struct Fails;

impl Generator for Fails {
    fn name(&self) -> &'static str {
        "region"
    }

    fn version(&self) -> u32 {
        2
    }

    fn generate(&self, _: u64, _: &PathId, _: &Params) -> Result<Content, GenerateError> {
        Err("no path".parse::<PathId>().unwrap_err().into())
    }
}

#[test]
fn a_refit_where_the_site_cannot_be_told_is_refused() {
    let mut core = small_yard().game("fails");
    refit(&mut core, 1, "").unwrap();
    let save = core.save().unwrap();
    let mut generators = GeneratorSet::standard();
    generators.insert(Box::new(Fails));
    let setting = core.setting().clone();
    let (mut core, _) = Core::load_with(setting, generators, &save).unwrap();
    let error = "no path".parse::<PathId>().unwrap_err();
    let lookup = CommandError::Lookup(LookupError::from(GenerateError::from(error)));
    let before = (core.money(), core.facts().to_vec());
    assert_eq!(core.refit_plan(0, ""), Err(lookup.clone()));
    assert_eq!(refit(&mut core, 0, ""), Err(lookup));
    assert_eq!((core.money(), core.facts().to_vec()), before);
}

/// ADR 0020, D30 and D31: a changed pack leaves a module of a kind that it has no more, or a
/// ship whose record is gone.
#[test]
fn what_no_pack_has_now_joins_nothing_brings_nothing_and_can_be_taken_out() {
    // The odd kind is in front of the engine.
    let old = Yard {
        fitted: vec![2, 0],
        ..small_yard()
    };
    let mut core = old.game("old");
    core.command(Command::TakeOff).unwrap();
    core.command(Command::Land { site: id(DOCK) }).unwrap();
    let save = core.save().unwrap();
    // A yard whose packs have the engine and the part, and not the odd kind.
    let yard = Yard {
        kinds: small_yard().kinds[..2].to_vec(),
        fitted: vec![0],
        ..small_yard()
    };
    let load = Core::load(yard.setting("new"), &save);
    let mut core = load.unwrap_or_else(|e| panic!("{e}")).0;
    let at = ship_of(&core).position.coordinates;
    teleport(&mut core, at);
    let ship = ship_of(&core);
    assert_eq!(ship.modules, [ODD, ENGINE]);
    assert_eq!((ship.mass, ship.fuel_capacity), (HULL + 1000.0, 0));
    let unknown: ModulePlace = ship.layout[0];
    assert_eq!((unknown.size, unknown.offset), ([0; 3], [0.0, 1.5, 0.0]));
    assert_eq!(ship.layout[1].offset, [0.0, 0.0, 0.0]);
    // No pack sells it now, and nothing joins it: not the part that would take the engine's bay.
    let gone = CommandError::NoSuchModuleKind(ODD.to_owned());
    refused(&mut core, 1, ODD, gone);
    let joint = CommandError::NoJoint {
        front: ODD.to_owned(),
        rear: PART.to_owned(),
    };
    refused(&mut core, 1, PART, joint);
    let plan = core.refit_plan(0, "").unwrap();
    assert_eq!((plan.returned, plan.balance), (0, 10));
    refit(&mut core, 0, "").unwrap();
    assert_eq!(
        (core.money(), ship_of(&core).modules),
        (10, vec![ENGINE.to_owned()])
    );

    // No record of the ship: no empty bay, but what is there can change.
    let save = core.save().unwrap();
    let load = Core::load(records_without_ship(&yard), &save);
    let mut core = load.unwrap_or_else(|e| panic!("{e}")).0;
    let at = ship_of(&core).position.coordinates;
    teleport(&mut core, at);
    assert_eq!(ship_of(&core).mass, 1000.0, "the hull weighs nothing");
    refused(&mut core, 1, ENGINE, CommandError::NoSuchBay(1));
    refit(&mut core, 0, "").unwrap();
    refused(&mut core, 0, ENGINE, CommandError::NoSuchBay(0));
    // No mass and no thrust: what the ship gives is no number, and it does not take off.
    let ship = ship_of(&core);
    assert_eq!((ship.mass, ship.thrust, ship.fuel_capacity), (0.0, 0.0, 0));
    assert_eq!((ship.jump_range, ship.layout), (None, vec![]));
    let heavy = CommandError::TooHeavy(id(BODY));
    assert_eq!(core.command(Command::TakeOff), Err(heavy));
}

/// ADR 0020, D31: only the pairs that a change makes are checked.
#[test]
fn a_pair_that_does_not_join_stops_no_change_of_another_bay() {
    // The odd kind joins nothing, and stands two bays in front of the one that changes.
    let yard = Yard {
        fitted: vec![2, 1, 0],
        ..small_yard()
    };
    let mut core = yard.game("broken-pair");
    refit(&mut core, 2, "").unwrap();
    assert_eq!(ship_of(&core).modules, [ODD, PART]);
}

/// The records of `yard`, but that the ship of the packs has another ID.
fn records_without_ship(yard: &Yard) -> Setting {
    let path =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("refit-no-ship-{}", process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(path.join("pack/records")).unwrap();
    fs::write(
        path.join("setting.toml"),
        "id = 'scratch'\npacks = ['pack']",
    )
    .unwrap();
    fs::write(
        path.join("pack/pack.toml"),
        "id = 'pack'\nversion = '1.0.0'",
    )
    .unwrap();
    let records = format!(
        "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n\
         [[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\n\
         [[body]]\nid = '{BODY}'\nname = 'Pebble'\nkind = 'moon'\nradius = 1500.0\n\
         region_grid = 5\ngm = 2.25e6\n\
         [[generator_params]]\nid = 'terrain'\nparams.amplitude = 10.0\n\
         params.wavelength = 2000.0\nparams.octaves = 1\n\
         [[player]]\nid = 'auth:/rim/player'\nbody = '{BODY}'\n\
         position = [0.0, 0.0, 1.0]\nmoney = {}\n\
         [[site]]\nid = '{DOCK}'\nname = 'Dock'\nkind = 'settlement'\nposition = [0.5, 0.5]\n\
         [[module_kind]]\nid = 'm0'\nname = 'M0'\nrole = 'part'\nmass = 1000.0\n\
         price = 8\nsize = [1, 1, 1]\njoins = ['front']\nthrust = 30000.0\n",
        yard.money
    );
    fs::write(path.join("pack/records/a.toml"), records).unwrap();
    let setting = Setting::load(&path.join("setting.toml"));
    fs::remove_dir_all(&path).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// R2 of Issue 299 at the ends: no module, and what a ship without thrust is refused.
#[test]
fn a_ship_without_modules_or_without_thrust_does_not_take_off() {
    let yard = small_yard();
    let mut core = yard.game("empty");
    assert!(core.refit_plan(1, "").is_ok_and(|plan| !plan.can_take_off));
    refit(&mut core, 1, "").unwrap();
    let heavy = CommandError::TooHeavy(id(BODY));
    assert_eq!(core.command(Command::TakeOff), Err(heavy.clone()));
    refit(&mut core, 0, "").unwrap();
    let ship = ship_of(&core);
    assert_eq!((ship.modules, ship.layout), (vec![], vec![]));
    assert_eq!((ship.mass, ship.thrust, ship.fuel), (HULL, 0.0, 0));
    assert_eq!((ship.fuel_capacity, ship.jump_range), (0, None));
    assert_eq!(core.command(Command::TakeOff), Err(heavy));
}

/// A module that is too heavy for the body is put in all the same, and can be taken out again.
#[test]
fn a_refit_is_never_refused_for_weight() {
    let ballast = Kind {
        mass: 1.0e9,
        price: 0,
        ..PLAIN
    };
    let mut yard = small_yard();
    yard.kinds.push(ballast);
    let mut core = yard.game("heavy");
    let plan = core.refit_plan(0, "m3").unwrap();
    assert!(!plan.can_take_off);
    refit(&mut core, 0, "m3").unwrap();
    let heavy = CommandError::TooHeavy(id(BODY));
    assert_eq!(core.command(Command::TakeOff), Err(heavy));
    refit(&mut core, 0, PART).unwrap();
    core.command(Command::TakeOff).unwrap();
}

/// The state hash covers which modules the ship has: two kinds alike but in their names.
#[test]
fn the_state_hash_covers_the_modules() {
    let mut yard = small_yard();
    yard.kinds.push(yard.kinds[1].clone());
    let game = |module: &str| {
        let mut core = yard.game("hash");
        refit(&mut core, 2, "").unwrap_err();
        refit(&mut core, 0, "").unwrap();
        refit(&mut core, 0, "").unwrap();
        refit(&mut core, 0, module).unwrap();
        core
    };
    let (one, other) = (game(PART), game("m3"));
    let shown = |core: &Core| (core.money(), core.time(), ship_of(core).fuel);
    assert_eq!(shown(&one), shown(&other));
    assert_ne!(one.state_hash(), other.state_hash());
}

/// What the live steps before a refit did is in the log before it, and the player stays put.
#[test]
fn a_refit_moves_nobody() {
    let mut core = small_yard().game("steps");
    core.set_move_input([1.0, 0.0], 0.0);
    for _ in 0..3 {
        core.step().unwrap();
    }
    let here = core.player().position.clone();
    refit(&mut core, 1, "").unwrap();
    assert_eq!(core.player().position, here);
    let kinds: Vec<_> = core.facts().iter().map(Fact::kind).collect();
    let [
        ..,
        FactKind::Player(PlayerFact::Moved { to }),
        FactKind::Player(PlayerFact::Refitted { .. }),
    ] = kinds[..]
    else {
        panic!("{kinds:?}");
    };
    assert_eq!(*to, here);
}
