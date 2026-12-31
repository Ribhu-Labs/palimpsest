//! B3: an authored system is exactly what the packs say, in place of the generated one at its
//! path, and every other system of the realm is the same with and without it.

use std::{fs, num::NonZeroU32, path::Path, process};

use palimpsest_core::{
    command::{Command, CommandError, Core},
    fact::Position,
    lookup::Entity,
    path_id::PathId,
    setting::Setting,
};

/// An authored system in the cell s3-4, with one body, in the slot `planet-1`. It has no
/// `position`.
const OWN: &str = "
[[system]]
id = 'auth:/rim/s3-4'
name = 'Own'
[[body]]
id = 'auth:/rim/s3-4/planet-1'
name = 'Own moon'
kind = 'moon'
radius = 1_500.0
region_grid = 5
gm = 2.25e6
";

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

/// The setting with generated systems, with one more pack if it has these records.
fn setting(name: &str, own: Option<&str>) -> Setting {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b3-{name}-{}", process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    let mut packs = Vec::new();
    for (pack, from, file) in [
        ("pack", "v1/pack", "world.toml"),
        ("ship", "v1-ship/pack", "ship.toml"),
        ("galaxy", "v1-generated/pack", "galaxy.toml"),
    ] {
        fs::create_dir_all(dir.join(pack).join("records")).unwrap();
        for file in ["pack.toml".to_owned(), format!("records/{file}")] {
            let from = fixtures.join(from).join(&file);
            fs::copy(from, dir.join(pack).join(&file)).unwrap();
        }
        packs.push(format!("'{pack}'"));
    }
    if let Some(records) = own {
        fs::create_dir_all(dir.join("own/records")).unwrap();
        fs::write(dir.join("own/pack.toml"), "id = 'own'\nversion = '1.0.0'").unwrap();
        fs::write(dir.join("own/records/a.toml"), records).unwrap();
        packs.push("'own'".to_owned());
    }
    let text = format!("id = 'b3'\npacks = [{}]", packs.join(", "));
    fs::write(dir.join("setting.toml"), text).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// What is near one point of this system, if it has a body with regions: the point on the x axis,
/// at the reference radius, of the first such body in the order of the IDs.
fn near(core: &mut Core, system: &PathId) -> Option<Vec<Entity>> {
    let body = core
        .system(system)
        .into_iter()
        .find(|body| body.region_grid.is_some())?;
    let to = Position {
        body: body.id,
        coordinates: [body.radius.unwrap(), 0.0, 0.0],
    };
    core.command(Command::Teleport { to }).unwrap();
    Some(core.nearby(3_000.0).unwrap())
}

#[test]
fn an_authored_system_is_whole_and_no_other_system_changes_with_it() {
    let without = setting("without", None);
    let with = setting("with", Some(OWN));
    let grid = without.system_grid("auth:/rim").unwrap().get();
    let mut without = Core::new_game(without, 7).unwrap();
    let mut with = Core::new_game(with, 7).unwrap();
    let replaced = id("gen:/rim/s3-4");
    assert!(without.system(&replaced).len() > 1);

    // The authored system is exactly what the pack says.
    let own = with.system(&id("auth:/rim/s3-4"));
    let [body] = &own[..] else {
        panic!("{own:?}");
    };
    assert_eq!(body.id, id("auth:/rim/s3-4/planet-1"));
    assert_eq!(
        (body.radius, body.gm, body.parent.clone()),
        (Some(1_500.0), Some(2.25e6), None)
    );
    assert_eq!(body.region_grid.unwrap().get(), 5);
    assert!(body.rotation.is_none() && body.orbit.is_none());
    assert_eq!(with.environment(&body.id), None);

    // No body of the generated system at its path is there.
    assert!(with.system(&replaced).is_empty());
    for body in without.system(&replaced) {
        assert_eq!(with.body(&body.id), None, "{}", body.id);
        let to = Position {
            body: body.id.clone(),
            coordinates: [body.radius.unwrap(), 0.0, 0.0],
        };
        let refused = Err(CommandError::NoSuchBody(body.id));
        assert_eq!(with.command(Command::Teleport { to }), refused);
    }

    // The other authored system of the realm is what its packs say, with and without it.
    let lode = id("auth:/rim/lode");
    let bodies = with.system(&lode);
    let said: Vec<_> = bodies
        .iter()
        .map(|body| {
            let grid = body.region_grid.map(NonZeroU32::get);
            (body.id.as_str(), body.radius, grid, body.gm)
        })
        .collect();
    let moon = |id, gm| (id, Some(1_500.0), Some(5), Some(gm));
    assert_eq!(
        said,
        [
            moon("auth:/rim/lode/pebble", 2.25e6),
            moon("auth:/rim/lode/pebble-2", 4.5e6),
        ]
    );
    for body in &bodies {
        assert_eq!(
            (&body.parent, body.rotation, body.orbit),
            (&None, None, None)
        );
        assert_eq!(with.environment(&body.id), None, "{}", body.id);
    }
    assert_eq!(without.system(&lode), bodies);
    assert_eq!(
        with.system_position(&lode).unwrap(),
        without.system_position(&lode).unwrap()
    );
    let found = near(&mut without, &lode).unwrap();
    let lamp = id("auth:/rim/lode/pebble/r0-3-3/site-1/lamp");
    assert!(found.iter().any(|found| found.id == lamp), "{found:?}");
    assert_eq!(near(&mut with, &lode), Some(found));

    // Every other generated system is the same: its place, its bodies and what is near a point.
    let mut inhabited = 0;
    for (i, j) in (0..grid).flat_map(|i| (0..grid).map(move |j| (i, j))) {
        let system = id(&format!("gen:/rim/s{i}-{j}"));
        if system == replaced {
            continue;
        }
        let place = without.system_position(&system).unwrap();
        assert!(place.is_some(), "{system}");
        assert_eq!(with.system_position(&system).unwrap(), place, "{system}");
        let bodies = without.system(&system);
        assert_eq!(with.system(&system), bodies, "{system}");
        for body in &bodies {
            let environment = without.environment(&body.id);
            assert_eq!(with.environment(&body.id), environment, "{}", body.id);
        }
        let found = near(&mut without, &system);
        assert_eq!(near(&mut with, &system), found, "{system}");
        let own = format!("{system}/");
        let mut found = found.into_iter().flatten();
        inhabited += usize::from(found.any(|found| found.id.as_str().starts_with(&own)));
    }
    // Not only empty land.
    assert!(inhabited > 10, "{inhabited}");
}
