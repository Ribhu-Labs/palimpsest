//! The law: what `Core::nearby` gives for a narrow radius is what it gives for a wide one, cut at
//! the narrow one by `lookup::within`. The binding keeps one wide answer and narrows it
//! (`docs/adr/0016-client-rendering-and-floating-origin.md`, "Fewer calls of `nearby` and `sky`").

use std::{
    f64::consts::{FRAC_PI_2, TAU},
    fs,
    path::Path,
    process,
    sync::LazyLock,
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core, MOST_WAIT},
    fact::Position,
    flight::Input,
    lookup::{Entity, EntityKind, within},
    path_id::{Layer, PathId},
    setting::Setting,
};
use proptest::{
    array::{uniform2, uniform3},
    prelude::*,
    sample::Index,
};

const PLANET: &str = "auth:/corrowan/dassery/tannerow";
/// The radius of the planet.
const RADIUS: f64 = 3_900_000.0;
/// How many regions a side of a face of the planet has: in the demo, and in two more settings
/// here, where a region is some 200 m and some 20 m wide.
const DEMO_GRID: u32 = 2_048;
const FINE_GRID: u32 = 30_000;
const SMALL_GRID: u32 = 300_000;
/// The ship of the demo, and that of the setting with generated systems.
const SHIP: &str = "auth:/corrowan/tallow-wren";
const TERN: &str = "auth:/rim/tern";
const LINE: &str = "auth:/corrowan/dassery/tannerow/margin-line";
/// An item of the settings of `demo_with`, 5 km from the centre of its authored site.
const FAR: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0/far-lamp";
/// A thing's distance is a radius up to this. A farther one is mostly seen from high up, where a
/// query that wide reads many regions.
const MOST_EDGE: f64 = 400.0;

fn load(path: &str) -> Setting {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    Setting::load(&path).unwrap_or_else(|e| panic!("{e}"))
}

/// The demo with another grid of regions on its planet and the item `FAR`, as a pack can give them.
fn demo_with(grid: u32) -> Setting {
    let name = format!("nearby-{}-{grid}", process::id());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(dir.join("grid/records")).unwrap();
    // A pack is named by a path relative to the setting: up to the root and down again.
    let up = "../".repeat(dir.components().count());
    let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
    let packs = packs.canonicalize().unwrap();
    let packs = format!("{up}{}", packs.to_str().unwrap().trim_start_matches('/'));
    let setting = format!("id = 'demo'\npacks = ['{packs}/demo', '{packs}/demo-addon', 'grid']\n");
    let pack = "id = 'grid'\nversion = '1.0.0'\n";
    let body = format!("[[body]]\nid = '{PLANET}'\nregion_grid = {grid}\n");
    let item = format!("[[item]]\nid = '{FAR}'\nkind = 'hand-lamp'\nposition = [5000.0, 0.0]\n");
    fs::write(dir.join("setting.toml"), setting).unwrap();
    fs::write(dir.join("grid/pack.toml"), pack).unwrap();
    fs::write(dir.join("grid/records/body.toml"), body).unwrap();
    fs::write(dir.join("grid/records/item.toml"), item).unwrap();
    let setting = load(dir.join("setting.toml").to_str().unwrap());
    fs::remove_dir_all(&dir).unwrap();
    setting
}

static DEMO: LazyLock<Setting> = LazyLock::new(|| load("../../settings/demo/setting.toml"));
static FINE: LazyLock<Setting> = LazyLock::new(|| demo_with(FINE_GRID));
static SMALL: LazyLock<Setting> = LazyLock::new(|| demo_with(SMALL_GRID));
/// Generated systems, as `core_api.rs` has them.
static GENERATED: LazyLock<Setting> =
    LazyLock::new(|| load("tests/fixtures/saves/v1-generated/setting.toml"));

/// The setting and the body of a case.
#[derive(Clone, Copy, Debug)]
enum On {
    Demo,
    /// A body of a generated system: the system of a cell, and which of its bodies.
    Generated(u8, Index),
}

/// A body with regions.
struct Globe {
    id: PathId,
    radius: f64,
    /// How far a region is across, about.
    across: f64,
}

fn globe(id: PathId, radius: f64, grid: u32) -> Globe {
    let across = FRAC_PI_2 * radius / f64::from(grid);
    Globe { id, radius, across }
}

fn planet(grid: u32) -> Globe {
    globe(id(PLANET), RADIUS, grid)
}

/// The body of a case, in its game.
fn globe_of(core: &Core, on: On) -> Globe {
    let (cell, pick) = match on {
        On::Demo => return planet(DEMO_GRID),
        On::Generated(cell, pick) => (cell, pick),
    };
    // Where the system of the cell has no body with regions, that of the next cell that has one.
    let bodies = (0..=u8::MAX)
        .map(|step| cell.wrapping_add(step))
        .map(|cell| {
            let system = id(&format!("gen:/rim/s{}-{}", cell / 16, cell % 16));
            let mut bodies = core.system(&system);
            bodies.retain(|body| body.region_grid.is_some());
            bodies
        })
        .find(|bodies| !bodies.is_empty())
        .expect("a system has a body with regions");
    let body = pick.get(&bodies);
    let grid = body.region_grid.expect("kept above").get();
    globe(body.id.clone(), body.radius.expect("it has regions"), grid)
}

/// What a case puts the player near.
#[derive(Clone, Copy, Debug)]
enum Hub {
    /// A place anywhere, which can have nothing near it.
    Anywhere,
    /// A border of a region.
    Border,
    Site,
    /// The demo's authored site with the ship, and on a generated body a site.
    Authored,
    /// A vehicle of the demo's line, and on a generated body a site.
    Vehicle,
    /// A port of the body, and a site where it has none.
    Port,
    /// A vehicle of a generated line, and a site where the body has none in the world.
    GeneratedVehicle,
    /// An item that the player on foot has moved, or one that lies where it was.
    Dropped,
}

#[derive(Clone, Debug)]
struct Case {
    seed: u64,
    on: On,
    /// How many of the longest waits pass, and how long one more is.
    waits: (u32, u64),
    aboard: bool,
    /// The direction of a place from the centre of the body.
    spot: [f64; 3],
    hub: Hub,
    /// Which of several sites, vehicles or things.
    pick: [Index; 2],
    /// Where the player is from the thing: an angle, and the square root of a part of 300 m.
    bearing: f64,
    away: f64,
    /// Metres above the ground, or below it.
    height: f64,
    /// What the pilot asks for in the live steps, and how many there are.
    input: Input,
    steps: u32,
    radii: [f64; 2],
}

/// Every face of the cube, and both poles.
fn direction() -> impl Strategy<Value = [f64; 3]> {
    let face = (0..6_usize, uniform2(-1.0..=1.0_f64)).prop_map(|(face, [a, b])| {
        let mut direction = [0.0; 3];
        direction[face / 2] = if face % 2 == 0 { 1.0 } else { -1.0 };
        direction[(face / 2 + 1) % 3] = a;
        direction[(face / 2 + 2) % 3] = b;
        direction
    });
    let near_pole = prop_oneof![Just([0.0; 2]), uniform2(-1.0e-4..1.0e-4_f64)];
    let pole = (prop_oneof![Just(1.0), Just(-1.0)], near_pole).prop_map(|(z, [a, b])| [a, b, z]);
    prop_oneof![8 => face, 1 => pole]
}

/// Up to 250 m and somewhat beyond, 0 and negative ones too.
fn radius() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => 0.0..250.0_f64,
        2 => 250.0..320.0_f64,
        1 => Just(250.0),
        1 => Just(0.0),
        1 => -10.0..0.0_f64,
    ]
}

fn any_case() -> impl Strategy<Value = Case> {
    let cell = (any::<u8>(), any::<Index>()).prop_map(|(cell, body)| On::Generated(cell, body));
    let on = prop_oneof![3 => Just(On::Demo), 2 => cell];
    // Up to ten years.
    let longest = prop_oneof![12 => Just(0), 3 => 1..4_u32, 1 => 4..=120_u32];
    let waits = (longest, 0..MOST_WAIT.0);
    let game = (any::<u64>(), on, waits, proptest::bool::weighted(0.3));
    let hub = prop_oneof![
        Just(Hub::Anywhere),
        Just(Hub::Border),
        Just(Hub::Site),
        Just(Hub::Authored),
        Just(Hub::Vehicle),
        Just(Hub::Port),
        Just(Hub::GeneratedVehicle),
        Just(Hub::Dropped),
    ];
    let height = prop_oneof![
        10 => Just(0.0),
        2 => -300.0..300.0_f64,
        2 => 0.0..1.0e4_f64,
        1 => 1.0e4..1.0e6_f64,
    ];
    let picks = uniform2(any::<Index>());
    let place = (direction(), hub, picks, 0.0..TAU, 0.0..1.0_f64, height);
    let axes = || uniform3(-1.0..=1.0_f64);
    let input = (axes(), axes(), any::<bool>()).prop_map(|(thrust, turn, assistance)| Input {
        thrust,
        turn,
        assistance,
    });
    // A step costs, so many of them are rare.
    let steps = prop_oneof![16 => Just(0), 15 => 1..=60_u32, 1 => 60..=600_u32];
    (game, place, input, steps, uniform2(radius())).prop_map(
        |((seed, on, waits, aboard), place, input, steps, radii)| {
            let (spot, hub, pick, bearing, away, height) = place;
            Case {
                seed,
                on,
                waits,
                aboard,
                spot,
                hub,
                pick,
                bearing,
                away,
                height,
                input,
                steps,
                radii,
            }
        },
    )
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn length(vector: [f64; 3]) -> f64 {
    let [x, y, z] = vector;
    (x * x + y * y + z * z).sqrt()
}

/// The distance, worked out as `within` does it, so that a radius of this is at the edge.
fn apart(a: &Position, b: &Position) -> f64 {
    length([0, 1, 2].map(|k| a.coordinates[k] - b.coordinates[k]))
}

/// Two ways at a right angle to each other and to `up`.
fn tangents(up: [f64; 3]) -> [[f64; 3]; 2] {
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [0, 1, 2].map(|k| a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3])
    };
    let unit = |a: [f64; 3]| a.map(|x| x / length(a));
    let other = if up[0].abs() < up[1].abs() {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let first = unit(cross(up, other));
    [first, unit(cross(up, first))]
}

/// The ground of a body under or over these coordinates.
fn ground(core: &Core, globe: &Globe, coordinates: [f64; 3]) -> Position {
    let body = globe.id.clone();
    let to = Position { body, coordinates };
    core.ground(&to).unwrap().expect("the body has ground")
}

/// The ground about so many metres from `from` at a bearing.
fn walk(core: &Core, globe: &Globe, from: [f64; 3], metres: f64, bearing: f64) -> Position {
    let [first, second] = tangents(from);
    let size = length(from);
    let (sin, cos) = bearing.sin_cos();
    let to = [0, 1, 2]
        .map(|k| from[k] / size * globe.radius + metres * (first[k] * cos + second[k] * sin));
    ground(core, globe, to)
}

fn teleport(core: &mut Core, to: Position) {
    core.command(Command::Teleport { to }).unwrap();
}

/// The sites in the region of `from` and in those after it at a bearing, a region at a time.
fn sites(core: &Core, globe: &Globe, from: [f64; 3], bearing: f64) -> impl Iterator<Item = Entity> {
    (0..200).flat_map(move |step| {
        let way = f64::from(step) * globe.across;
        let there = walk(core, globe, from, way, bearing);
        let mut inside = core.contents(&core.region(&there).unwrap()).unwrap();
        inside.retain(|it| matches!(it.kind, EntityKind::Site(_)));
        inside
    })
}

/// A place where the region changes, found from the spot of the case at its bearing.
fn border(core: &Core, globe: &Globe, case: &Case) -> Position {
    let at = |metres: f64| walk(core, globe, case.spot, metres, case.bearing);
    let region = core.region(&at(0.0));
    let (mut inside, mut outside) = (0.0, 2.0 * globe.across);
    for _ in 0..30 {
        let middle = (inside + outside) / 2.0;
        if core.region(&at(middle)) == region {
            inside = middle;
        } else {
            outside = middle;
        }
    }
    at(outside)
}

/// The vehicles of one of the generated lines that leave a stop.
fn of_a_generated_line(core: &Core, stop: &PathId, pick: Index) -> Vec<Entity> {
    let mut leaving = core.departures(stop, 16);
    leaving.retain(|departure| departure.line.layer() == Layer::Gen);
    if leaving.is_empty() {
        return Vec::new();
    }
    core.contents(&pick.get(&leaving).line).unwrap()
}

/// Puts the player near what the case is about, and gives the ID of a thing there, if there is one.
fn arrange(core: &mut Core, case: &Case) -> Option<PathId> {
    let (longest, rest) = case.waits;
    let waits = (0..longest).map(|_| MOST_WAIT).chain([GameTime(rest)]);
    for duration in waits {
        core.command(Command::Wait { duration }).unwrap();
    }
    let generated = matches!(case.on, On::Generated(..));
    if case.aboard {
        // The ship goes with a player who is aboard, to any body.
        let ship = id(if generated { TERN } else { SHIP });
        let ship = core.entity(&ship).unwrap().expect("the game has its ship");
        teleport(core, ship.position);
        core.command(Command::TakeOff).unwrap();
    }
    let globe = globe_of(core, case.on);
    let anywhere = walk(core, &globe, case.spot, 0.0, 0.0);
    let site = |core: &Core| {
        let found = sites(core, &globe, case.spot, case.bearing);
        let found: Vec<Entity> = found.take(2).collect();
        (!found.is_empty()).then(|| case.pick[0].get(&found).position.clone())
    };
    let port = |core: &Core| {
        let ports = core.ports(&globe.id).unwrap();
        (!ports.is_empty()).then(|| case.pick[0].get(&ports).site.clone())
    };
    let hub = match case.hub {
        Hub::Anywhere => None,
        Hub::Border => Some(border(core, &globe, case)),
        Hub::Authored if !generated => {
            let ship = core.entity(&id(SHIP)).unwrap().expect("the demo has it");
            Some(ship.position)
        }
        Hub::Vehicle if !generated => {
            let vehicles = core.contents(&id(LINE)).unwrap();
            let some = !vehicles.is_empty();
            some.then(|| case.pick[0].get(&vehicles).position.clone())
        }
        Hub::Port => port(core)
            .map(|stop| {
                core.entity(&stop)
                    .unwrap()
                    .expect("a port is a site")
                    .position
            })
            .or_else(|| site(core)),
        Hub::GeneratedVehicle => {
            let stop = port(core);
            let vehicles = stop.map(|stop| of_a_generated_line(core, &stop, case.pick[1]));
            let vehicles = vehicles.unwrap_or_default();
            let some = !vehicles.is_empty();
            some.then(|| case.pick[0].get(&vehicles).position.clone())
                .or_else(|| site(core))
        }
        Hub::Site | Hub::Dropped | Hub::Authored | Hub::Vehicle => site(core),
    };
    let hub = hub.unwrap_or(anywhere);
    teleport(core, hub.clone());
    let mut things = core.nearby(150.0).unwrap();
    things.retain(|thing| match case.hub {
        Hub::Vehicle if !generated => matches!(thing.kind, EntityKind::Vehicle(_)),
        Hub::GeneratedVehicle => {
            matches!(thing.kind, EntityKind::Vehicle(_)) && thing.parent.layer() == Layer::Gen
        }
        Hub::Dropped => matches!(thing.kind, EntityKind::Item(_)),
        _ => true,
    });
    let thing = (!things.is_empty()).then(|| case.pick[1].get(&things).clone());
    let mut at = thing.as_ref().map_or(hub, |thing| thing.position.clone());
    let moved = thing
        .as_ref()
        .filter(|_| matches!(case.hub, Hub::Dropped) && !case.aboard);
    if let Some(thing) = moved {
        let item = thing.id.clone();
        teleport(core, at.clone());
        core.command(Command::Take { item: item.clone() }).unwrap();
        at = walk(
            core,
            &globe,
            at.coordinates,
            60.0 * case.away,
            case.bearing + 1.0,
        );
        teleport(core, at.clone());
        core.command(Command::Drop { item }).unwrap();
    }
    // The square makes a short way more likely than a long one.
    let metres = 300.0 * case.away * case.away;
    let mut player = walk(core, &globe, at.coordinates, metres, case.bearing);
    let size = length(player.coordinates);
    player.coordinates = player.coordinates.map(|x| x * (1.0 + case.height / size));
    teleport(core, player);
    core.set_flight_input(case.input);
    for _ in 0..case.steps {
        // A hostile body can kill the player on the way, and then no step goes on.
        if core.condition().dead {
            break;
        }
        core.step().unwrap();
    }
    thing.map(|thing| thing.id)
}

/// The law for every pair of `others`, and where there is a thing within `MOST_EDGE`, of its
/// distance and the floats next to it too. The thing is in the answer at its distance, and not
/// just under it.
fn holds(core: &Core, thing: Option<&PathId>, others: &[f64]) -> Result<(), TestCaseError> {
    let here = core.player().position.clone();
    let mut radii = others.to_vec();
    let edge = thing.map(|it| {
        let thing = core.entity(it).unwrap().expect("it was near");
        (it, apart(&thing.position, &here))
    });
    let edge = edge.filter(|(_, at)| *at <= MOST_EDGE);
    if let Some((_, at)) = edge {
        radii.extend([at.next_down(), at, at.next_up()]);
    }
    let answers: Vec<_> = radii.iter().map(|radius| core.nearby(*radius)).collect();
    for (wide, answer) in radii.iter().zip(&answers) {
        let Ok(all) = answer else { continue };
        for (narrow, own) in radii.iter().zip(&answers).filter(|(it, _)| *it <= wide) {
            let near = all.iter().filter(|it| within(&it.position, &here, *narrow));
            let near: Vec<Entity> = near.cloned().collect();
            prop_assert_eq!(own, &Ok(near), "narrow {} of wide {}", narrow, wide);
        }
    }
    if let Some((thing, at)) = edge {
        // Of the last three answers, those just under the distance and at it.
        let has = |from_the_end: usize| {
            let near = answers[answers.len() - from_the_end].as_ref();
            near.unwrap().iter().any(|it| it.id == *thing)
        };
        prop_assert!(!has(3) && has(2), "{} is at {}", thing, at);
    }
    Ok(())
}

proptest! {
    #[test]
    fn a_narrow_query_gives_what_a_wide_one_has_within_its_radius(case in any_case()) {
        let setting = match case.on {
            On::Demo => &DEMO,
            On::Generated(..) => &GENERATED,
        };
        let mut core = Core::new_game(Setting::clone(setting), case.seed).unwrap();
        let thing = arrange(&mut core, &case);
        // 250 m is what the binding keeps.
        let [first, second] = case.radii;
        holds(&core, thing.as_ref(), &[250.0, first, second])?;
    }
}

// -- one real thing of each kind ------------------------------------------

fn game(setting: &Setting) -> Core {
    Core::new_game(setting.clone(), 7).unwrap()
}

/// A site and what is in it, in its buildings and in their containers.
fn all_of(core: &Core, site: Entity) -> Vec<Entity> {
    let mut found = vec![site];
    let mut next = 0;
    while let Some(it) = found.get(next) {
        let inside = core.contents(&it.id).unwrap();
        found.extend(inside);
        next += 1;
    }
    found
}

/// The first `count` things that are wanted, each with its site, of the sites from the start of
/// the game on.
fn find(
    core: &Core,
    globe: &Globe,
    count: usize,
    wanted: impl Fn(&Entity, &Entity) -> bool,
) -> Vec<(Entity, Entity)> {
    let start = core.player().position.coordinates;
    let found: Vec<_> = sites(core, globe, start, 0.0)
        .flat_map(|site| {
            let things = all_of(core, site.clone()).into_iter();
            things.map(move |thing| (site.clone(), thing))
        })
        .filter(|(site, thing)| wanted(site, thing))
        .take(count)
        .collect();
    assert_eq!(found.len(), count, "there are such things");
    found
}

/// Stands a few metres off a thing, and asks the law there.
fn at_its_edge(core: &mut Core, globe: &Globe, thing: &Entity) {
    let from = walk(core, globe, thing.position.coordinates, 7.0, 1.0);
    teleport(core, from);
    holds(core, Some(&thing.id), &[250.0]).unwrap();
}

/// The law at the edge of the first thing of a kind that a generated site has.
fn at_the_edge_of_a(kind: fn(&EntityKind) -> bool) {
    let mut core = game(&DEMO);
    let wanted = |site: &Entity, thing: &Entity| site.id.layer() == Layer::Gen && kind(&thing.kind);
    for (_, thing) in find(&core, &planet(DEMO_GRID), 1, wanted) {
        at_its_edge(&mut core, &planet(DEMO_GRID), &thing);
    }
}

#[test]
fn the_law_holds_at_a_site() {
    at_the_edge_of_a(|kind| matches!(kind, EntityKind::Site(_)));
}

#[test]
fn the_law_holds_at_a_building() {
    at_the_edge_of_a(|kind| matches!(kind, EntityKind::Building(_)));
}

#[test]
fn the_law_holds_at_a_container() {
    at_the_edge_of_a(|kind| *kind == EntityKind::Container);
}

#[test]
fn the_law_holds_at_an_item() {
    at_the_edge_of_a(|kind| matches!(kind, EntityKind::Item(_)));
}

#[test]
fn the_law_holds_at_a_resident() {
    at_the_edge_of_a(|kind| *kind == EntityKind::Resident);
}

#[test]
fn the_law_holds_at_a_vehicle() {
    let mut core = game(&DEMO);
    let vehicles = core.contents(&id(LINE)).unwrap();
    at_its_edge(&mut core, &planet(DEMO_GRID), &vehicles[0]);
}

/// The market that supplies the demo's line has run dry after two of the longest waits.
#[test]
fn the_law_holds_at_a_vehicle_of_a_suspended_line() {
    let mut core = game(&DEMO);
    for _ in 0..2 {
        let duration = MOST_WAIT;
        core.command(Command::Wait { duration }).unwrap();
    }
    let line = core.line(&id(LINE)).unwrap();
    assert_eq!(core.departures(&line.stops[0], 1), []);
    let vehicles = core.contents(&id(LINE)).unwrap();
    assert_eq!(vehicles.len(), line.vehicles as usize);
    at_its_edge(&mut core, &planet(DEMO_GRID), &vehicles[0]);
}

#[test]
fn the_law_holds_at_a_vehicle_of_a_generated_line() {
    let mut core = game(&GENERATED);
    // Each generated line joins the first port of a body to another one (ADR 0021), so from the
    // last port there is one.
    let mut bodies = core.system(&id("gen:/rim/s0-1")).into_iter();
    let (body, port) = bodies
        .find_map(|body| {
            let mut ports = core.ports(&body.id).unwrap();
            let last = (ports.len() > 1).then(|| ports.pop())??;
            Some((body, last))
        })
        .expect("a body of the system has two ports");
    let grid = body.region_grid.expect("it has ports").get();
    let globe = globe(body.id, body.radius.expect("it has ports"), grid);
    let departure = core.departures(&port.site, 1).remove(0);
    assert_eq!(departure.line.layer(), Layer::Gen);
    // Half a minute after it leaves, that vehicle is on its way.
    let time = GameTime(departure.time.0 + 30 * GameTime::SECOND.0);
    let place = core.vehicle(&departure.line, departure.vehicle, time);
    let place = place.unwrap().expect("the line has that vehicle").position;
    let duration = GameTime(time.0 - core.time().0);
    core.command(Command::Wait { duration }).unwrap();
    let slot = format!("vehicle-{}", departure.vehicle);
    let vehicle = departure.line.child(&slot).unwrap();
    let vehicle = core.entity(&vehicle).unwrap().expect("it runs");
    assert_eq!(vehicle.parent, departure.line);
    assert_eq!(Some(&vehicle.position), place.as_ref());
    at_its_edge(&mut core, &globe, &vehicle);
}

#[test]
fn the_law_holds_at_an_item_that_was_dropped() {
    let mut core = game(&DEMO);
    let near = core.nearby(250.0).unwrap();
    let mut items = near
        .iter()
        .filter(|it| matches!(it.kind, EntityKind::Item(_)));
    let item = items.next().expect("an item is near the start").clone();
    teleport(&mut core, item.position.clone());
    let take = Command::Take {
        item: item.id.clone(),
    };
    core.command(take).unwrap();
    let away = walk(
        &core,
        &planet(DEMO_GRID),
        item.position.coordinates,
        30.0,
        0.0,
    );
    teleport(&mut core, away);
    let drop = Command::Drop {
        item: item.id.clone(),
    };
    core.command(drop).unwrap();
    let dropped = core.entity(&item.id).unwrap().expect("it lies there");
    at_its_edge(&mut core, &planet(DEMO_GRID), &dropped);
}

#[test]
fn the_law_holds_at_the_landed_ship() {
    let mut core = game(&DEMO);
    let ship = core.entity(&id(SHIP)).unwrap().expect("the demo has it");
    at_its_edge(&mut core, &planet(DEMO_GRID), &ship);
}

/// Stands a metre from each thing, on its far side from the centre of its site, so that the site
/// is farther off than the thing, and asks the law there.
fn from_beyond(core: &mut Core, globe: &Globe, things: Vec<(Entity, Entity)>, wide: f64) {
    for (site, thing) in things {
        let (from, to) = (site.position.coordinates, thing.position.coordinates);
        let out = [0, 1, 2].map(|k| to[k] - from[k]);
        let beyond = [0, 1, 2].map(|k| to[k] + out[k] / length(out));
        let beyond = ground(core, globe, beyond);
        teleport(core, beyond);
        holds(core, Some(&thing.id), &[wide]).unwrap();
    }
}

#[test]
fn the_law_holds_for_a_thing_across_a_border_from_its_site() {
    let mut core = game(&FINE);
    let globe = planet(FINE_GRID);
    let stray = |site: &Entity, thing: &Entity| {
        site.id.layer() == Layer::Gen && core.region(&thing.position) != core.region(&site.position)
    };
    let strays = find(&core, &globe, 3, stray);
    from_beyond(&mut core, &globe, strays, 100.0);
}

/// The site generator puts a thing at most 56.5 m from the centre of its site: 45.5 m and 33.5 m
/// along the two axes of a corner lot (`generators.rs`, `SiteGenerator`). On regions this small
/// the site's region can then be more than 30 m from a player a metre beyond the thing, where a
/// `SITE_REACH` of 30 m misses it.
#[test]
fn the_law_holds_at_the_far_edge_of_a_site() {
    let mut core = game(&SMALL);
    let globe = planet(SMALL_GRID);
    let far = |site: &Entity, thing: &Entity| {
        site.id.layer() == Layer::Gen && apart(&site.position, &thing.position) > 50.0
    };
    let things = find(&core, &globe, 4, far);
    from_beyond(&mut core, &globe, things, 40.0);
}

/// A pack can put a thing any distance from the centre of its site, and a query reads every
/// authored site of the body (`lookup.rs`, `sites_near`).
#[test]
fn the_law_holds_at_a_thing_far_from_its_authored_site() {
    let mut core = game(&FINE);
    let lamp = core.entity(&id(FAR)).unwrap().expect("the pack has it");
    at_its_edge(&mut core, &planet(FINE_GRID), &lamp);
}
