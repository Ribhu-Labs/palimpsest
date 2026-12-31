//! The law: what `Core::nearby` gives for a narrow radius is what it gives for a wide one, cut at
//! the narrow one by `lookup::within`. The binding keeps one wide answer and narrows it
//! (`docs/adr/0016-client-rendering-and-floating-origin.md`, "Fewer calls of `nearby` and `sky`").

use std::{
    f64::consts::{FRAC_PI_2, TAU},
    fs,
    path::Path,
    process,
    sync::{
        LazyLock,
        atomic::{AtomicU32, Ordering},
    },
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::Position,
    generators::SiteKind,
    lookup::{Entity, EntityKind, within},
    path_id::PathId,
    setting::Setting,
};
use proptest::{array::uniform2, prelude::*, sample::Index};

const PLANET: &str = "auth:/corrowan/dassery/tannerow";
/// The radius of the planet.
const RADIUS: f64 = 3_900_000.0;
/// How many regions a side of a face has: in the demo, and here besides, where a region is some
/// 200 m wide, so that a thing of a generated site can be across a border from the site.
const GRIDS: [u32; 2] = [2_048, 30_000];
/// The authored site where the demo's ship stands.
const GANTRY: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
const LINE: &str = "auth:/corrowan/dassery/tannerow/margin-line";

/// The demo, and the demo with the finer grid of regions.
static SETTINGS: LazyLock<[Setting; 2]> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let demo = Setting::load(&root.join("settings/demo/setting.toml")).unwrap();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("nearby-{}", process::id()));
    fs::create_dir_all(dir.join("fine/records")).unwrap();
    // A pack is named by a path relative to the setting: up to the root and down again.
    let up = "../".repeat(dir.components().count());
    let packs = root.canonicalize().unwrap().join("packs");
    let packs = format!("{up}{}", packs.to_str().unwrap().trim_start_matches('/'));
    let setting = format!("id = 'demo'\npacks = ['{packs}/demo', '{packs}/demo-addon', 'fine']\n");
    let grid = GRIDS[1];
    let body = format!("[[body]]\nid = '{PLANET}'\nregion_grid = {grid}\n");
    fs::write(dir.join("setting.toml"), setting).unwrap();
    fs::write(
        dir.join("fine/pack.toml"),
        "id = 'fine'\nversion = '1.0.0'\n",
    )
    .unwrap();
    fs::write(dir.join("fine/records/body.toml"), body).unwrap();
    let fine = Setting::load(&dir.join("setting.toml")).unwrap_or_else(|e| panic!("{e}"));
    fs::remove_dir_all(&dir).unwrap();
    [demo, fine]
});

/// What the player is put near.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    /// Whatever is at a place anywhere, which can be nothing.
    Anywhere,
    /// Whatever is at a border of a region.
    Border,
    Site,
    Authored,
    /// A thing of a site that is across a border from the region that its ID names.
    Stray,
    Resident,
    Vehicle,
    Dropped,
    Ship,
}

const TARGETS: [Target; 9] = [
    Target::Anywhere,
    Target::Border,
    Target::Site,
    Target::Authored,
    Target::Stray,
    Target::Resident,
    Target::Vehicle,
    Target::Dropped,
    Target::Ship,
];

#[derive(Clone, Debug)]
struct Case {
    fine: bool,
    waited: u64,
    /// The direction of a place from the centre of the planet.
    spot: [f64; 3],
    target: Target,
    /// Which of several sites, vehicles or things.
    pick: [Index; 2],
    /// Where the player is from the target: an angle, and the square root of a part of 300 m.
    bearing: f64,
    away: f64,
    /// Metres above the ground, or below it.
    height: f64,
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
    // Residents and vehicles move with the time.
    let waited = prop_oneof![1 => Just(0), 4 => 0..2 * GameTime::DAY.0];
    let target = proptest::sample::select(TARGETS.to_vec());
    let pick = uniform2(any::<Index>());
    let height = prop_oneof![4 => Just(0.0), 1 => -300.0..300.0_f64];
    let place = (direction(), target, pick, 0.0..TAU, 0.0..1.0_f64, height);
    // A query of small regions costs more.
    let fine = proptest::bool::weighted(0.25);
    (fine, waited, place, uniform2(radius())).prop_map(
        |(fine, waited, (spot, target, pick, bearing, away, height), radii)| Case {
            // A generated site of the demo's regions is too far from a border for that.
            fine: fine || target == Target::Stray,
            waited,
            spot,
            target,
            pick,
            bearing,
            away,
            height,
            radii,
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

/// The place on the ground about so many metres from `from` at a bearing.
fn walk(core: &Core, from: [f64; 3], metres: f64, bearing: f64) -> Position {
    let [first, second] = tangents(from);
    let size = length(from);
    let (sin, cos) = bearing.sin_cos();
    let to =
        [0, 1, 2].map(|k| from[k] / size * RADIUS + metres * (first[k] * cos + second[k] * sin));
    let to = Position {
        body: id(PLANET),
        coordinates: to,
    };
    core.ground(&to).unwrap().expect("the planet has ground")
}

fn teleport(core: &mut Core, to: Position) {
    core.command(Command::Teleport { to }).unwrap();
}

/// How far a region of the grid is across, about.
fn across(case: &Case) -> f64 {
    FRAC_PI_2 * RADIUS / f64::from(GRIDS[usize::from(case.fine)])
}

/// A place where the region changes, found from the spot at a bearing.
fn border(core: &Core, case: &Case) -> Position {
    let start = walk(core, case.spot, 0.0, 0.0);
    let region = core.region(&start);
    let (mut inside, mut outside) = (0.0, 2.0 * across(case));
    for _ in 0..30 {
        let middle = (inside + outside) / 2.0;
        let there = walk(core, case.spot, middle, case.bearing);
        if core.region(&there) == region {
            inside = middle;
        } else {
            outside = middle;
        }
    }
    walk(core, case.spot, outside, case.bearing)
}

/// The position of a site of the wanted kind, in the region of the spot or in one of those
/// after it at a bearing.
fn site(core: &Core, case: &Case, wanted: fn(SiteKind) -> bool) -> Option<Position> {
    (0..20).find_map(|step| {
        let way = f64::from(step) * across(case);
        let there = walk(core, case.spot, way, case.bearing);
        let inside = core.contents(&core.region(&there)?).unwrap();
        let sites: Vec<Entity> = inside
            .into_iter()
            .filter(|it| matches!(it.kind, EntityKind::Site(kind) if wanted(kind)))
            .collect();
        (!sites.is_empty()).then(|| case.pick[0].get(&sites).position.clone())
    })
}

/// Whether a thing of a site is across a border from the region that its ID names.
fn is_stray(core: &Core, thing: &Entity) -> bool {
    let region = core.region(&thing.position).expect("it is on the planet");
    let in_a_region = !matches!(thing.kind, EntityKind::Ship | EntityKind::Vehicle(_));
    in_a_region && !thing.id.path().starts_with(&format!("{}/", region.path()))
}

/// Puts the player near what the case is about, and gives the ID of that thing, if there is one.
fn arrange(core: &mut Core, case: &Case) -> Option<PathId> {
    if case.waited > 0 {
        let duration = GameTime(case.waited);
        core.command(Command::Wait { duration }).unwrap();
    }
    let authored = |core: &Core| core.entity(&id(GANTRY)).unwrap().unwrap().position;
    let anywhere = walk(core, case.spot, 0.0, 0.0);
    let hub = match case.target {
        Target::Anywhere => None,
        Target::Border => Some(border(core, case)),
        Target::Site | Target::Dropped => site(core, case, |_| true),
        // These have several buildings, so they reach farthest from their centre.
        Target::Stray => site(core, case, |kind| {
            matches!(kind, SiteKind::Settlement | SiteKind::Ruin)
        }),
        Target::Resident => site(core, case, |kind| kind == SiteKind::Settlement),
        Target::Authored | Target::Ship => Some(authored(core)),
        Target::Vehicle => {
            let vehicles = core.contents(&id(LINE)).unwrap();
            let some = !vehicles.is_empty();
            some.then(|| case.pick[0].get(&vehicles).position.clone())
        }
    };
    let hub = hub.unwrap_or(anywhere);
    teleport(core, hub.clone());
    let mut things = core.nearby(150.0).unwrap();
    things.retain(|thing| match case.target {
        Target::Stray => is_stray(core, thing),
        Target::Resident => thing.kind == EntityKind::Resident,
        Target::Vehicle => matches!(thing.kind, EntityKind::Vehicle(_)),
        Target::Ship => thing.kind == EntityKind::Ship,
        Target::Dropped => matches!(thing.kind, EntityKind::Item(_)),
        _ => true,
    });
    let thing = (!things.is_empty()).then(|| case.pick[1].get(&things).clone());
    let mut at = thing.as_ref().map_or(hub, |thing| thing.position.clone());
    if let Some(thing) = thing.as_ref().filter(|_| case.target == Target::Dropped) {
        let item = thing.id.clone();
        teleport(core, at.clone());
        core.command(Command::Take { item: item.clone() }).unwrap();
        at = walk(core, at.coordinates, 60.0 * case.away, case.bearing + 1.0);
        teleport(core, at.clone());
        core.command(Command::Drop { item }).unwrap();
    }
    // The square makes a short way more likely than a long one.
    let metres = 300.0 * case.away * case.away;
    let mut player = walk(core, at.coordinates, metres, case.bearing);
    let size = length(player.coordinates);
    player.coordinates = player.coordinates.map(|x| x * (1.0 + case.height / size));
    teleport(core, player);
    thing.map(|thing| thing.id)
}

/// How many cases had something in the widest answer, and how many lost something by a
/// narrowing.
static FILLED: AtomicU32 = AtomicU32::new(0);
static CUT: AtomicU32 = AtomicU32::new(0);
/// By target, how many cases had the thing at the very edge: in at its distance, and out just
/// under it.
static AT_THE_EDGE: [AtomicU32; TARGETS.len()] = [const { AtomicU32::new(0) }; TARGETS.len()];

fn the_law_holds(case: &Case) -> Result<(), TestCaseError> {
    let setting = SETTINGS[usize::from(case.fine)].clone();
    let mut core = Core::new_game(setting, 7).unwrap();
    let target = arrange(&mut core, case);
    let here = core.player().position.clone();
    // Every case has the wide radius that the binding keeps.
    let mut radii = vec![250.0];
    radii.extend(case.radii);
    // Where there is a thing, the radii have its distance and the ones next to it.
    let edge = target.map(|it| {
        let thing = core.entity(&it).unwrap().expect("it was near");
        (it, apart(&thing.position, &here))
    });
    if let Some((_, at)) = edge {
        radii.extend([at.next_down(), at, at.next_up()]);
    }
    radii.sort_by(f64::total_cmp);
    let answers: Vec<_> = radii.iter().map(|radius| core.nearby(*radius)).collect();
    let mut cut = false;
    for (wide, answer) in radii.iter().zip(&answers) {
        let Ok(all) = answer else { continue };
        for (narrow, own) in radii.iter().zip(&answers).filter(|(it, _)| *it <= wide) {
            let near = all.iter().filter(|it| within(&it.position, &here, *narrow));
            let near: Vec<Entity> = near.cloned().collect();
            cut |= near.len() < all.len();
            prop_assert_eq!(own, &Ok(near), "narrow {} of wide {}", narrow, wide);
        }
    }
    if let Some((thing, at)) = edge {
        let has = |radius: f64| {
            let answer = &answers[radii.partition_point(|it| it.total_cmp(&radius).is_lt())];
            let near = answer.as_ref().unwrap();
            near.iter().any(|it| it.id == thing)
        };
        prop_assert!(has(at) && !has(at.next_down()), "{thing} is at {at}");
        let target = TARGETS.iter().position(|it| *it == case.target).unwrap();
        AT_THE_EDGE[target].fetch_add(1, Ordering::Relaxed);
    }
    let widest = answers.last().unwrap().as_ref();
    FILLED.fetch_add(
        u32::from(widest.is_ok_and(|it| !it.is_empty())),
        Ordering::Relaxed,
    );
    CUT.fetch_add(u32::from(cut), Ordering::Relaxed);
    Ok(())
}

proptest! {
    // Without `#[test]`: the test below runs it, and then looks at what the cases had.
    fn every_narrow_answer_is_the_wide_one_cut(case in any_case()) {
        the_law_holds(&case)?;
    }
}

#[test]
fn a_narrow_query_gives_what_a_wide_one_has_within_its_radius() {
    every_narrow_answer_is_the_wide_one_cut();
    let cases = ProptestConfig::default().cases;
    let [filled, cut] = [&FILLED, &CUT].map(|count| count.load(Ordering::Relaxed));
    let edges = AT_THE_EDGE
        .each_ref()
        .map(|count| count.load(Ordering::Relaxed));
    let edges: Vec<(Target, u32)> = TARGETS.into_iter().zip(edges).collect();
    println!("{cases} cases, {filled} with something, {cut} cut, at the edge: {edges:?}");
    // Else the law was asked of too little.
    assert!(
        filled > cases / 2 && cut > cases / 2,
        "{filled} {cut} of {cases}"
    );
    for (target, count) in edges {
        assert!(
            count > cases / 100,
            "{target:?} at the edge in {count} of {cases} cases"
        );
    }
}
