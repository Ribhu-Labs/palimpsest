//! Bodies on rails, through the public API: the values of the demo, and what the queries of
//! `sky` give and refuse. The rules are in
//! `docs/adr/0007-frames-and-celestial-motion.md`, and Kepler's laws are in the acceptance
//! test of A7.

use std::{
    f64::consts::{FRAC_PI_2, PI},
    fs,
    path::{Path, PathBuf},
    process,
};

use palimpsest_core::{
    clock::GameTime,
    fact::Position,
    path_id::PathId,
    record::RecordType,
    setting::{Record, Setting},
    sky::{self, InSky, SkyError},
};
use proptest::{array::uniform3, prelude::*};
use toml::Value;

const STAR: &str = "auth:/corrowan/dassery/dassery-prime";
const PLANET: &str = "auth:/corrowan/dassery/tannerow";
const MOON: &str = "auth:/corrowan/dassery/pellerby";
const OUTER: &str = "auth:/corrowan/dassery/outer-planet";
/// The one body of the second realm.
const STENNICK: &str = "auth:/ullendry/cawdry/stennick";

fn demo() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Setting::load(&root.join("settings/demo/setting.toml")).unwrap_or_else(|e| panic!("{e}"))
}

/// A float of a record of the setting.
fn float(record: &Record, field: &str) -> f64 {
    let value = record.get(field).and_then(Value::as_float);
    value.unwrap_or_else(|| panic!("no {field}"))
}

#[test]
fn every_body_of_the_demo_has_the_motion_that_it_can_have() {
    let setting = demo();
    let bodies = setting.records(RecordType::Body);
    let parents = bodies.map(|(id, body)| (id, body.get("parent").and_then(Value::as_str)));
    let expected = [
        (STAR, None),
        (OUTER, Some(STAR)),
        (MOON, Some(PLANET)),
        (PLANET, Some(STAR)),
        (STENNICK, None),
    ];
    assert_eq!(parents.collect::<Vec<_>>(), expected);

    let mut most_eccentric = 0.0;
    for (id, parent) in expected {
        let body = setting.record(RecordType::Body, id).unwrap();
        for field in ["gm", "rotation_period", "axial_tilt"] {
            assert!(float(body, field) > 0.0, "{id} {field}");
        }
        let Some(parent) = parent else { continue };
        let parent = setting.record(RecordType::Body, parent).unwrap();
        // A solver that is wrong on an orbit may still be right on a circle in the plane.
        let eccentricity = float(body, "orbit.eccentricity");
        for angle in [
            "inclination",
            "ascending_node",
            "argument_of_periapsis",
            "mean_anomaly_at_epoch",
        ] {
            assert_ne!(float(body, &format!("orbit.{angle}")), 0.0, "{id} {angle}");
        }
        assert!(eccentricity > 0.0, "{id}");
        if eccentricity > most_eccentric {
            most_eccentric = eccentricity;
        }
        let nearest = float(body, "orbit.semi_major_axis") * (1.0 - eccentricity);
        assert!(
            nearest > float(parent, "radius") + float(body, "radius"),
            "{id}"
        );
    }
    assert!(most_eccentric >= 0.2);
}

#[test]
fn the_bodies_of_the_demo_with_a_surface_differ_in_gravity() {
    let setting = demo();
    let [planet, moon, stennick] = [PLANET, MOON, STENNICK].map(|id| {
        let body = setting.record(RecordType::Body, id).unwrap();
        float(body, "gm") / (float(body, "radius") * float(body, "radius"))
    });
    assert!(planet > 2.0 * moon, "{planet} {moon}");
    assert!(planet > 1.5 * stennick, "{planet} {stennick}");
    assert!(stennick > 1.5 * moon, "{stennick} {moon}");
}

// -- the queries --------------------------------------------------------------

/// The settings that one test makes. They are gone when it ends, unless it fails.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let name = format!("celestial-{name}-{}", process::id());
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        fs::create_dir_all(dir.join("pack/records")).unwrap();
        fs::write(dir.join("setting.toml"), "id = 'scratch'\npacks = ['pack']").unwrap();
        let manifest = "id = 'pack'\nversion = '1.0.0'";
        fs::write(dir.join("pack/pack.toml"), manifest).unwrap();
        Self(dir)
    }

    /// A setting with one system, `auth:/rim/lode`, and these bodies in it: the slot of each,
    /// and its fields after `name` and `kind`.
    fn setting(&self, bodies: &[(&str, String)]) -> Setting {
        let mut text = "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n".to_owned();
        text += "[[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\n";
        for (slot, fields) in bodies {
            text += &format!("[[body]]\nid = 'auth:/rim/lode/{slot}'\nname = 'x'\n");
            text += &format!("kind = 'moon'\n{fields}\n");
        }
        fs::write(self.0.join("pack/records/a.toml"), &text).unwrap();
        let setting = Setting::load(&self.0.join("setting.toml"));
        setting.unwrap_or_else(|e| panic!("{e}\n{text}"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
}

fn body(slot: &str) -> PathId {
    format!("auth:/rim/lode/{slot}").parse().unwrap()
}

fn on(slot: &str, coordinates: [f64; 3]) -> Position {
    Position {
        body: body(slot),
        coordinates,
    }
}

fn rotation(period: f64, tilt: f64) -> String {
    format!("rotation_period = {period:?}\naxial_tilt = {tilt:?}\n")
}

/// An orbit whose angles are all 0, but for the mean anomaly.
fn circle(parent: &str, axis: f64, mean_anomaly: f64) -> String {
    format!(
        "parent = 'auth:/rim/lode/{parent}'\norbit.semi_major_axis = {axis:?}\n\
         orbit.eccentricity = 0.0\norbit.inclination = 0.0\norbit.ascending_node = 0.0\n\
         orbit.argument_of_periapsis = 0.0\norbit.mean_anomaly_at_epoch = {mean_anomaly:?}\n"
    )
}

#[track_caller]
fn assert_near(found: [f64; 3], expected: [f64; 3]) {
    let near = |k: usize| (found[k] - expected[k]).abs() < 1e-9;
    assert!((0..3).all(near), "{found:?} is not {expected:?}");
}

/// What is seen of this body.
#[track_caller]
fn seen(sky: &[InSky], slot: &str) -> InSky {
    let found = sky.iter().find(|seen| seen.body == body(slot));
    found
        .unwrap_or_else(|| panic!("no {slot} in {sky:?}"))
        .clone()
}

/// Its packs are those of a game that was saved before bodies moved.
#[test]
fn a_setting_without_motion_gets_an_error_that_names_what_is_missing() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1/setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let pebble = body("pebble");
    let no_origin = SkyError::NoOrigin("auth:/rim/lode".parse().unwrap());
    let found = sky::position(&setting, &pebble, GameTime(0));
    assert_eq!(found, Err(no_origin.clone()));
    let found = sky::sky(&setting, &on("pebble", [0.0, 0.0, -1.0]), GameTime(0));
    assert_eq!(found, Err(no_origin.clone()));
    let lacks = SkyError::Lacks {
        body: pebble.clone(),
        field: "rotation_period",
    };
    let found = sky::orientation(&setting, &pebble, GameTime(0));
    assert_eq!(found, Err(lacks.clone()));

    // What a person reads names them too.
    assert!(no_origin.to_string().contains("auth:/rim/lode"));
    let shown = lacks.to_string();
    assert!(shown.contains("auth:/rim/lode/pebble") && shown.contains("rotation_period"));
}

#[test]
fn a_query_names_the_body_and_the_field_that_it_needs() {
    let scratch = Scratch::new("lacks");
    let lacks = |slot, field| SkyError::Lacks {
        body: body(slot),
        field,
    };
    let still = "radius = 1.0e6\nregion_grid = 5\n";
    let setting = scratch.setting(&[
        ("a", format!("{still}gm = 1.0e13")),
        ("b", format!("{still}parent = 'auth:/rim/lode/a'")),
        (
            "c",
            format!("{still}gm = 1.0e13\nparent = 'auth:/rim/lode/b'"),
        ),
        ("d", format!("{still}{}", circle("c", 1e8, 0.0))),
    ]);
    let now = GameTime(0);
    // The one without a parent is at the origin, whatever else it lacks.
    assert_eq!(
        sky::position(&setting, &body("a"), now).unwrap().position,
        [0.0; 3]
    );
    let found = sky::position(&setting, &body("b"), now);
    assert_eq!(found, Err(lacks("b", "orbit")));
    // It has an orbit, and what it goes round has none.
    let found = sky::position(&setting, &body("d"), now);
    assert_eq!(found, Err(lacks("c", "orbit")));
    let found = sky::sky(&setting, &on("a", [1.0, 0.0, 0.0]), now);
    assert_eq!(found, Err(lacks("a", "rotation_period")));

    let turning = rotation(1e5, 0.0);
    let setting = scratch.setting(&[
        ("a", format!("radius = 1.0e6\n{turning}")),
        ("b", format!("{still}{turning}parent = 'auth:/rim/lode/a'")),
    ]);
    let found = sky::sky(&setting, &on("a", [1.0, 0.0, 0.0]), now);
    assert_eq!(found, Err(lacks("a", "region_grid")));
    let found = sky::sky(&setting, &on("b", [1.0, 0.0, 0.0]), now);
    assert_eq!(found, Err(lacks("b", "orbit")));

    for id in [
        "auth:/rim/lode/gone",
        "gen:/rim/lode/a",
        "auth:/rim/lode",
        "auth:/rim",
    ] {
        let id: PathId = id.parse().unwrap();
        let gone = SkyError::NoSuchBody(id.clone());
        assert_eq!(sky::position(&setting, &id, now), Err(gone.clone()));
        assert_eq!(sky::orientation(&setting, &id, now), Err(gone.clone()));
        let nowhere = Position {
            body: id.clone(),
            coordinates: [1.0, 0.0, 0.0],
        };
        assert_eq!(sky::sky(&setting, &nowhere, now), Err(gone.clone()));
        assert!(gone.to_string().contains(id.as_str()));
    }
}

/// The star is still. The planet turns once in 86,400 seconds and hardly moves, and its first
/// axis points away from the star when the game starts.
fn star_and_planet(scratch: &Scratch, tilt: f64, mean_anomaly: f64) -> Setting {
    let planet = format!(
        "radius = 1.0e6\nregion_grid = 1\n{}{}",
        rotation(86_400.0, tilt),
        circle("star", 1e11, mean_anomaly)
    );
    scratch.setting(&[
        ("planet", planet),
        ("star", "radius = 1.0e9\ngm = 1.0e-9".to_owned()),
    ])
}

#[test]
fn a_day_goes_from_noon_to_sunset_to_midnight_to_sunrise() {
    let scratch = Scratch::new("day");
    let setting = star_and_planet(&scratch, 0.0, 0.0);
    // On the equator, on the side of the star.
    let here = on("planet", [-1e6, 0.0, 0.0]);
    let far = 1e11 - 1e6;
    let rise = 1e6 / 1e11;
    for (hour, direction) in [
        (0, [0.0, 0.0, 1.0]),
        (6, [-1.0, 0.0, -rise]),
        (12, [0.0, 0.0, -1.0]),
        (18, [1.0, 0.0, -rise]),
        (24, [0.0, 0.0, 1.0]),
    ] {
        let time = GameTime(hour * 3_600 * GameTime::SECOND.0);
        let sky = sky::sky(&setting, &here, time).unwrap();
        assert_eq!(sky.len(), 1, "{sky:?}");
        let star = seen(&sky, "star");
        assert_near(star.direction, direction);
        if hour == 0 {
            assert!((star.angular_radius - (1e9f64 / far).asin()).abs() < 1e-12);
        }
    }
}

/// The body has one region a face. The star is over the centre of this one, 30 degrees from
/// where the player is.
#[test]
fn a_direction_is_along_the_axes_at_the_centre_of_the_region() {
    let scratch = Scratch::new("off-centre");
    let setting = star_and_planet(&scratch, 0.0, 0.0);
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let here = on("planet", [-1e6 * cos, -1e6 * sin, 0.0]);
    let star = seen(&sky::sky(&setting, &here, GameTime(0)).unwrap(), "star");
    // The player is that much to the east, and up from where they are is another direction.
    assert_near(star.direction, [-1e6 * sin / 1e11, 0.0, 1.0]);
}

#[test]
fn a_tilt_makes_a_summer_and_a_winter() {
    let scratch = Scratch::new("seasons");
    // At the north pole the star is as high as the tilt when the pole leans to it.
    for (mean_anomaly, height) in [(FRAC_PI_2, 0.4f64.sin()), (-FRAC_PI_2, -0.4f64.sin())] {
        let setting = star_and_planet(&scratch, 0.4, mean_anomaly);
        let here = on("planet", [0.0, 0.0, 1.0]);
        for hour in [0, 7] {
            let time = GameTime(hour * 3_600 * GameTime::SECOND.0);
            let star = seen(&sky::sky(&setting, &here, time).unwrap(), "star");
            let [.., up] = star.direction;
            assert!((up - height).abs() < 1e-4, "{star:?}");
        }
    }
}

#[test]
fn a_moon_goes_along_with_its_planet() {
    let scratch = Scratch::new("moon");
    let planet = format!(
        "radius = 1.0e6\ngm = 1.0e13\n{}",
        circle("star", 1e11, FRAC_PI_2)
    );
    let setting = scratch.setting(&[
        ("star", "radius = 1.0e9\ngm = 1.0e20".to_owned()),
        ("planet", planet),
        (
            "moon",
            format!("radius = 1.0e5\n{}", circle("planet", 1e8, PI)),
        ),
    ]);
    let at = |slot| sky::position(&setting, &body(slot), GameTime(0)).unwrap();
    let (star, planet, moon) = (at("star"), at("planet"), at("moon"));
    assert_eq!((star.position, star.iterations), ([0.0; 3], 0));
    assert_near(planet.position.map(|x| x / 1e11), [0.0, 1.0, 0.0]);
    assert_near(moon.position.map(|x| x / 1e11), [-1e-3, 1.0, 0.0]);
    assert_eq!(moon.iterations, 2 * planet.iterations);
}

#[test]
fn an_orientation_is_the_axes_that_turn_with_the_body() {
    let scratch = Scratch::new("orientation");
    let setting = star_and_planet(&scratch, FRAC_PI_2, 0.0);
    let time = GameTime(6 * 3_600 * GameTime::SECOND.0);
    let [first, second, pole] = sky::orientation(&setting, &body("planet"), time).unwrap();
    assert_near(first, [0.0, 0.0, 1.0]);
    assert_near(second, [-1.0, 0.0, 0.0]);
    assert_near(pole, [0.0, -1.0, 0.0]);
}

/// Two systems with a star each, and nothing else.
fn two_systems(scratch: &Scratch) -> Setting {
    let star = format!("radius = 1.0e9\nregion_grid = 1\n{}", rotation(1e6, 0.0));
    let other = "[[system]]\nid = 'auth:/rim/other'\nname = 'Other'\n\
                 [[body]]\nid = 'auth:/rim/other/star'\nname = 'x'\nkind = 'star'\n";
    // The text of the second system follows on that of the first star.
    scratch.setting(&[("star", format!("{star}{other}{star}"))])
}

#[test]
fn each_system_has_an_origin_of_its_own() {
    let scratch = Scratch::new("origins");
    let setting = two_systems(&scratch);
    for id in ["auth:/rim/lode/star", "auth:/rim/other/star"] {
        let found = sky::position(&setting, &id.parse().unwrap(), GameTime(0));
        assert_eq!(found.map(|found| found.position), Ok([0.0; 3]), "{id}");
    }
}

#[test]
fn a_sky_has_only_the_bodies_of_its_own_system() {
    let scratch = Scratch::new("systems");
    let setting = two_systems(&scratch);
    let here = on("star", [0.0, 1e9, 0.0]);
    let sky = sky::sky(&setting, &here, GameTime(0));
    assert_eq!(sky, Ok(Vec::new()));
}

/// The second body is right where the player can be, over the first one.
#[test]
fn a_body_that_the_player_is_in_is_all_round() {
    let scratch = Scratch::new("inside");
    let ground = format!(
        "radius = 1.0e6\nregion_grid = 1\ngm = 1.0e13\n{}",
        rotation(1e5, 0.0)
    );
    let setting = scratch.setting(&[
        ("ground", ground),
        (
            "near",
            format!("radius = 500.0\n{}", circle("ground", 2e6, 0.0)),
        ),
    ]);
    for (above, direction, angular_radius) in [
        (0.0, [0.0; 3], PI),
        (1.0, [0.0, 0.0, -1.0], PI),
        (-499.0, [0.0, 0.0, 1.0], PI),
        (500.0, [0.0, 0.0, -1.0], FRAC_PI_2),
        (1_000.0, [0.0, 0.0, -1.0], PI / 6.0),
    ] {
        let here = on("ground", [2e6 + above, 0.0, 0.0]);
        let near = seen(&sky::sky(&setting, &here, GameTime(0)).unwrap(), "near");
        assert_near(near.direction, direction);
        assert!(
            (near.angular_radius - angular_radius).abs() < 1e-9,
            "{above} {near:?}"
        );
    }
}

/// A pack can give a body any radius, if the terrain has a wavelength to go with it.
#[test]
fn the_radius_of_the_ground_does_not_change_the_sky() {
    let scratch = Scratch::new("radius");
    let sky = |radius: f64| {
        let ground = format!(
            "radius = {radius:?}\nregion_grid = 1\ngm = 1.0e13\n{}",
            rotation(1e5, 0.3)
        );
        // The text of the terrain follows on that of the last body.
        let moon = format!(
            "radius = 1.0e3\n{}[[generator_params]]\nid = 'terrain'\n\
             params.wavelength = {radius:?}\n",
            circle("ground", 1e8, 1.0)
        );
        let setting = scratch.setting(&[("ground", ground), ("moon", moon)]);
        let here = on("ground", [9e5, 4e5, -2e5]);
        sky::sky(&setting, &here, GameTime(1_000)).unwrap()
    };
    let expected = sky(1e6);
    for radius in [1e4, 1e12, 1e30, 1e300, f64::MAX] {
        assert_eq!(sky(radius), expected, "{radius:e}");
    }
}

#[test]
fn a_place_that_is_none_has_no_sky() {
    let scratch = Scratch::new("no-place");
    let setting = star_and_planet(&scratch, 0.0, 0.0);
    let at = |coordinates| sky::sky(&setting, &on("planet", coordinates), GameTime(0));
    assert!(at([0.0, -1e18, 1e18]).is_ok());
    let far = 1e18f64.next_up();
    for coordinates in [
        [0.0; 3],
        [far, 0.0, 0.0],
        [0.0, -far, 0.0],
        [0.0, 0.0, f64::MAX],
        [f64::NAN, 1.0, 1.0],
        [1.0, f64::INFINITY, 1.0],
        [1.0, 1.0, f64::NEG_INFINITY],
    ] {
        assert_eq!(
            at(coordinates),
            Err(SkyError::NoSuchPlace),
            "{coordinates:?}"
        );
    }
    assert_eq!(
        SkyError::NoSuchPlace.to_string(),
        "a position has three coordinates from -1e18 to 1e18 that are not all zero"
    );
}

#[test]
fn the_sky_of_the_demo_has_every_other_body_in_order() {
    let setting = demo();
    let here = Position {
        body: PLANET.parse().unwrap(),
        coordinates: [-189_247.0, 3_888_720.0, 228_133.0],
    };
    let sky = sky::sky(&setting, &here, GameTime::DAY).unwrap();
    let ids: Vec<_> = sky.iter().map(|seen| seen.body.as_str()).collect();
    assert_eq!(ids, [STAR, OUTER, MOON]);
}

fn finite() -> impl Strategy<Value = f64> {
    any::<f64>().prop_filter("finite", |x| x.is_finite())
}

/// Any number from 1 to 1e18 as often in one power of ten as in another, and both ends.
fn magnitude() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(1.0),
        Just(1e18),
        (0.0..18.0).prop_map(|power: f64| 10f64.powf(power)),
    ]
}

/// Any radius from that of a small body with terrain to the largest number.
fn radius() -> impl Strategy<Value = f64> {
    prop_oneof![
        1e4..1e11,
        Just(f64::MAX),
        (4.0..308.0).prop_map(|power: f64| 10f64.powf(power)),
    ]
}

/// Any motion that a pack can give a body, around this parent if there is one.
fn motion(parent: Option<&'static str>) -> impl Strategy<Value = String> {
    let gm = prop_oneof![
        Just(f64::MIN_POSITIVE),
        Just(f64::MAX),
        (-307.0..308.0).prop_map(|power: f64| 10f64.powf(power)),
    ];
    let period = prop_oneof![Just(1e-3), magnitude()];
    let eccentricity = prop_oneof![Just(0.0), Just(1.0f64.next_down()), 0.0..1.0];
    let angles = [0.0..=PI, 0.0..=PI];
    let others = [finite(), finite(), finite()];
    (gm, period, magnitude(), eccentricity, angles, others).prop_map(
        move |(gm, period, axis, eccentricity, [tilt, inclination], [node, periapsis, mean])| {
            let mut text = format!("gm = {gm:?}\n{}", rotation(period, tilt));
            if let Some(parent) = parent {
                text += &format!(
                    "parent = 'auth:/rim/lode/{parent}'\norbit.semi_major_axis = {axis:?}\n\
                     orbit.eccentricity = {eccentricity:?}\norbit.inclination = {inclination:?}\n\
                     orbit.ascending_node = {node:?}\norbit.argument_of_periapsis = {periapsis:?}\n\
                     orbit.mean_anomaly_at_epoch = {mean:?}\n"
                );
            }
            text
        },
    )
}

proptest! {
    /// Within the ranges that load, whatever the time. The loader refuses an axis that divided
    /// by the `gm` is no number, and says so.
    #[test]
    fn a_query_gives_numbers_that_are_finite(
        star in motion(None),
        planet in motion(Some("star")),
        moon in motion(Some("planet")),
        radii in [radius(), radius(), radius()],
        direction in uniform3(-1.0..=1.0).prop_filter("a centre", |x| *x != [0.0; 3]),
        height in magnitude(),
        time: u64,
    ) {
        let scratch = Scratch::new("finite");
        let bodies = [("star", star), ("planet", planet), ("moon", moon)];
        // The terrain of each body needs a wavelength that is not too short for its radius.
        let widest = radii.into_iter().fold(0.0, f64::max);
        let mut text =
            format!("[[generator_params]]\nid = 'terrain'\nparams.wavelength = {widest:?}\n");
        for ((slot, motion), radius) in bodies.iter().zip(radii) {
            text += &format!(
                "[[body]]\nid = 'auth:/rim/lode/{slot}'\nname = 'x'\nkind = 'moon'\n\
                 radius = {radius:?}\nregion_grid = 7\n{motion}"
            );
        }
        let above = "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n\
                     [[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\n";
        fs::write(scratch.0.join("pack/records/a.toml"), above.to_owned() + &text).unwrap();
        let setting = match Setting::load(&scratch.0.join("setting.toml")) {
            Ok(setting) => setting,
            Err(problems) => {
                let no_period = |p: &palimpsest_core::pack::Problem| {
                    p.field.as_deref() == Some("orbit.semi_major_axis")
                };
                prop_assert!(problems.0.iter().all(no_period), "{}", problems);
                return Ok(());
            }
        };
        let is_unit = |v: [f64; 3]| (v.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1e-9;
        for time in [0, 1, time, u64::MAX].map(GameTime) {
            for (slot, _) in &bodies {
                let place = sky::position(&setting, &body(slot), time).unwrap();
                prop_assert!(place.position.iter().all(|x| x.is_finite()), "{:?}", place);
                let axes = sky::orientation(&setting, &body(slot), time).unwrap();
                prop_assert!(axes.into_iter().all(is_unit), "{:?}", axes);
                let here = on(slot, direction.map(|x| x * height));
                let sky = sky::sky(&setting, &here, time).unwrap();
                prop_assert_eq!(sky.len(), 2);
                for seen in sky {
                    let at_its_centre = seen.direction == [0.0; 3];
                    prop_assert!(is_unit(seen.direction) || at_its_centre, "{:?}", seen);
                    prop_assert!((0.0..=PI).contains(&seen.angular_radius), "{:?}", seen);
                }
            }
        }
    }
}
