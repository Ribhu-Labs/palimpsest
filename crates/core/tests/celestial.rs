//! Bodies on rails, through the public API: the values of the demo, and what the queries of
//! `celestial` give and refuse. The rules are in
//! `docs/adr/0007-frames-and-celestial-motion.md`, and Kepler's laws are in the acceptance
//! test of A7.

use std::path::Path;

use palimpsest_core::{
    record::RecordType,
    setting::{Record, Setting},
};
use toml::Value;

const STAR: &str = "auth:/corrowan/dassery/dassery-prime";
const PLANET: &str = "auth:/corrowan/dassery/tannerow";
const MOON: &str = "auth:/corrowan/dassery/pellerby";
const OUTER: &str = "auth:/corrowan/dassery/outer-planet";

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
fn the_planet_and_the_moon_of_the_demo_differ_in_gravity() {
    let setting = demo();
    let [planet, moon] = [PLANET, MOON].map(|id| {
        let body = setting.record(RecordType::Body, id).unwrap();
        float(body, "gm") / (float(body, "radius") * float(body, "radius"))
    });
    assert!(planet > 2.0 * moon, "{planet} {moon}");
}
