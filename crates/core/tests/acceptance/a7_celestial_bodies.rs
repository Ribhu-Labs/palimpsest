//! A7: where the bodies of the demo are at any game time matches Kepler's laws, and is
//! computed from the time and not by stepping. What is expected is worked out here from the
//! fields of the records, by formulas of this file's own.

use std::{f64::consts::TAU, path::Path};

use palimpsest_core::{
    clock::GameTime,
    path_id::PathId,
    record::RecordType,
    setting::{Record, Setting},
    sky,
};
use toml::Value;

/// 10,000 game years: 3,652,500 standard days, in time units.
const END: u64 = 18_934_560_000_000;

fn demo() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Setting::load(&root.join("settings/demo/setting.toml")).unwrap_or_else(|e| panic!("{e}"))
}

fn float(record: &Record, field: &str) -> f64 {
    let value = record.get(field).and_then(Value::as_float);
    value.unwrap_or_else(|| panic!("no {field}"))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let apart = [0, 1, 2].map(|k| a[k] - b[k]);
    dot(apart, apart).sqrt()
}

fn seconds(time: u64) -> f64 {
    time as f64 / 60.0
}

/// An orbit as the records give it, and what Kepler's laws make of it.
struct Orbit {
    body: PathId,
    parent: PathId,
    /// The gravitational parameter of the parent.
    gm: f64,
    /// Half the long axis of the ellipse, in metres, and the eccentricity.
    a: f64,
    e: f64,
    /// The mean anomaly at time 0, and how much it grows in a second.
    m0: f64,
    n: f64,
    /// In seconds.
    period: f64,
    /// Unit vectors: from the parent to the nearest point of the orbit, a quarter turn on from
    /// there, and at a right angle to the plane.
    nearest: [f64; 3],
    onward: [f64; 3],
    normal: [f64; 3],
}

impl Orbit {
    /// Every body of the setting that goes round another.
    fn all(setting: &Setting) -> Vec<Self> {
        let bodies = setting.records(RecordType::Body);
        let orbits = bodies.filter_map(|(id, body)| Self::of(setting, id, body));
        let orbits: Vec<_> = orbits.collect();
        assert_eq!(orbits.len(), 3);
        orbits
    }

    fn of(setting: &Setting, id: &str, body: &Record) -> Option<Self> {
        let parent = body.get("parent")?.as_str()?;
        let gm = float(setting.record(RecordType::Body, parent).unwrap(), "gm");
        let element = |name: &str| float(body, &format!("orbit.{name}"));
        let a = element("semi_major_axis");
        let period = TAU * (a * a * a / gm).sqrt();
        let (si, ci) = element("inclination").sin_cos();
        let (sn, cn) = element("ascending_node").sin_cos();
        let (sw, cw) = element("argument_of_periapsis").sin_cos();
        Some(Self {
            body: id.parse().unwrap(),
            parent: parent.parse().unwrap(),
            gm,
            a,
            e: element("eccentricity"),
            m0: element("mean_anomaly_at_epoch"),
            n: TAU / period,
            period,
            nearest: [cn * cw - sn * sw * ci, sn * cw + cn * sw * ci, sw * si],
            onward: [-cn * sw - sn * cw * ci, -sn * sw + cn * cw * ci, cw * si],
            normal: [sn * si, -cn * si, ci],
        })
    }

    /// Where the core has the body, from its parent at the same time.
    fn position(&self, setting: &Setting, time: u64) -> [f64; 3] {
        let at = |body| {
            let found = sky::position(setting, body, GameTime(time));
            found.unwrap().position
        };
        let (body, parent) = (at(&self.body), at(&self.parent));
        [0, 1, 2].map(|k| body[k] - parent[k])
    }

    /// The mean anomaly of a body that is at `position`, in closed form.
    fn mean_anomaly(&self, position: [f64; 3]) -> f64 {
        let (x, y) = (dot(position, self.nearest), dot(position, self.onward));
        let from_parent = y.atan2(x);
        let narrow = ((1.0 - self.e) / (1.0 + self.e)).sqrt();
        let from_middle = 2.0 * (narrow * (from_parent / 2.0).tan()).atan();
        from_middle - self.e * from_middle.sin()
    }

    /// How far the mean anomaly may be off: 1e-9 radians, and what rounding makes of the angle
    /// that the body went through since time 0.
    fn off_by(&self, time: u64) -> f64 {
        1e-9 + 8.0 * f64::EPSILON * self.n * seconds(time)
    }

    /// Times all over the 10,000 years, and close together at both ends of them: over the
    /// first three revolutions and the last one.
    fn times(&self) -> Vec<u64> {
        let hundredths = |k: u64| (k as f64 * self.period * 60.0 / 100.0) as u64;
        let mut times = vec![0, 1, 2, END - 2, END - 1, END, END + 1, END + 2];
        times.extend((1..300).map(hundredths));
        times.extend((1..100).map(|k| END - hundredths(k)));
        times.extend((1..1_000).map(|k| END / 1_000 * k));
        times
    }
}

/// The angle from -pi to pi that is `angle` but for whole turns.
fn without_turns(angle: f64) -> f64 {
    angle - TAU * (angle / TAU).round()
}

#[test]
fn every_body_is_on_its_ellipse_at_any_time() {
    let setting = demo();
    for orbit in Orbit::all(&setting) {
        // The parent is at one focus of the ellipse, and this is the other one.
        let focus = orbit.nearest.map(|x| -2.0 * orbit.a * orbit.e * x);
        for time in orbit.times() {
            let at = orbit.position(&setting, time);
            let both = distance(at, [0.0; 3]) + distance(at, focus);
            let off = (both - 2.0 * orbit.a).abs() / orbit.a;
            assert!(off <= 1e-9, "{} {time}: {off} of its axis", orbit.body);
            let off = dot(at, orbit.normal).abs() / orbit.a;
            assert!(off <= 1e-9, "{} {time}: {off} from its plane", orbit.body);
        }
    }
}

/// The tests here take the position of a body less that of its parent. Each of these two has
/// lost what lies between two numbers at its distance.
#[test]
fn the_distance_of_a_parent_hides_no_error() {
    let setting = demo();
    for orbit in Orbit::all(&setting) {
        for time in orbit.times() {
            let parent = sky::position(&setting, &orbit.parent, GameTime(time));
            let far = distance(parent.unwrap().position, [0.0; 3]);
            assert!(
                1e-9 * orbit.a >= 10.0 * f64::EPSILON * far,
                "{}",
                orbit.body
            );
        }
        // Only the star is where the system starts.
        let is_star = orbit.parent.slot() == "dassery-prime";
        let parent = sky::position(&setting, &orbit.parent, GameTime(0)).unwrap();
        assert_eq!(parent.position == [0.0; 3], is_star, "{}", orbit.parent);
    }
}

#[test]
fn every_body_is_there_when_keplers_laws_say() {
    let setting = demo();
    for orbit in Orbit::all(&setting) {
        for time in orbit.times() {
            let found = orbit.mean_anomaly(orbit.position(&setting, time));
            let expected = orbit.m0 + orbit.n * seconds(time);
            let off = without_turns(found - expected).abs();
            let within = orbit.off_by(time);
            assert!(off <= within, "{} {time}: {off} {within}", orbit.body);
        }
    }
}

#[test]
fn a_period_later_every_body_is_in_the_same_place() {
    let setting = demo();
    for orbit in Orbit::all(&setting) {
        // A period is no whole number of time units. In what is left the body goes on, and
        // nowhere faster than at the point nearest to its parent.
        let period = (orbit.period * 60.0).round() as u64;
        let left = orbit.n * (seconds(period) - orbit.period).abs();
        let fastest = ((1.0 + orbit.e) / (1.0 - orbit.e)).sqrt();
        for time in orbit.times() {
            let later = time + period;
            let [now, then] = [time, later].map(|time| orbit.position(&setting, time));
            assert_ne!(now, [0.0; 3]);
            let off = distance(now, then) / orbit.a;
            let within = 1e-9 + fastest * (orbit.off_by(later) + left);
            assert!(off <= within, "{} {time}: {off} {within}", orbit.body);
        }
    }
}

#[test]
fn the_periods_around_one_parent_go_with_the_axes() {
    let setting = demo();
    let orbits = Orbit::all(&setting);
    let star = "auth:/corrowan/dassery/dassery-prime".parse().unwrap();
    let around: Vec<_> = orbits.iter().filter(|orbit| orbit.parent == star).collect();
    let [first, second] = around[..] else {
        panic!("not two bodies");
    };
    // The period of each as the core has it: from how far it goes in less than half of it.
    let [one, other] = [first, second].map(|orbit| {
        let time = (orbit.period * 60.0 * 0.45) as u64;
        let at = |time| orbit.mean_anomaly(orbit.position(&setting, time));
        seconds(time) / (at(time) - at(0)).rem_euclid(TAU)
    });
    let periods = (one / other) * (one / other);
    let axes = first.a / second.a;
    let off = (periods / (axes * axes * axes) - 1.0).abs();
    // Each angle is within 2e-9 radians, of more than 2.8, and counts twice.
    assert!(off <= 3e-9, "{off}");
}

/// The two-body problem in small steps, by the classic Runge-Kutta method: the place and the
/// speed of a body, `time` seconds after `state`.
fn stepped(gm: f64, mut state: [f64; 6], time: f64, steps: u32) -> [f64; 6] {
    let change = |[x, y, z, u, v, w]: [f64; 6]| {
        let far = (x * x + y * y + z * z).sqrt();
        let pull = -gm / (far * far * far);
        [u, v, w, x * pull, y * pull, z * pull]
    };
    let after = |state: [f64; 6], change: [f64; 6], step: f64| {
        [0, 1, 2, 3, 4, 5].map(|k: usize| state[k] + change[k] * step)
    };
    let step = time / f64::from(steps);
    for _ in 0..steps {
        let a = change(state);
        let b = change(after(state, a, step / 2.0));
        let c = change(after(state, b, step / 2.0));
        let d = change(after(state, c, step));
        let mean = [0, 1, 2, 3, 4, 5].map(|k| (a[k] + 2.0 * b[k] + 2.0 * c[k] + d[k]) / 6.0);
        state = after(state, mean, step);
    }
    state
}

#[test]
fn every_body_is_where_small_steps_of_gravity_bring_it() {
    let setting = demo();
    for orbit in Orbit::all(&setting) {
        // The angle from the middle of the ellipse at time 0, by halving.
        let (mut low, mut high) = (orbit.m0 - 1.0, orbit.m0 + 1.0);
        for _ in 0..100 {
            let middle = (low + high) / 2.0;
            if middle - orbit.e * middle.sin() < orbit.m0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        let (sin, cos) = low.sin_cos();
        let short = (1.0 - orbit.e * orbit.e).sqrt();
        let speed = orbit.n * orbit.a / (1.0 - orbit.e * cos);
        let on = |x: f64, y: f64| [0, 1, 2].map(|k| x * orbit.nearest[k] + y * orbit.onward[k]);
        let [x, y, z] = on(orbit.a * (cos - orbit.e), orbit.a * short * sin);
        let [u, v, w] = on(-speed * sin, speed * short * cos);

        let (mut state, mut time) = ([x, y, z, u, v, w], 0);
        for sixteenth in 0..=48 {
            let next = (f64::from(sixteenth) * orbit.period * 60.0 / 16.0) as u64;
            state = stepped(orbit.gm, state, seconds(next - time), 1_000);
            time = next;
            let [x, y, z, ..] = state;
            let off = distance(orbit.position(&setting, time), [x, y, z]) / orbit.a;
            assert!(off <= 1e-6, "{} {time}: {off} of its axis", orbit.body);
        }
    }
}

#[test]
fn no_time_takes_more_work_or_depends_on_another() {
    let setting = demo();
    for Orbit { body, period, .. } in Orbit::all(&setting) {
        let at = |time| sky::position(&setting, &body, GameTime(time)).unwrap();
        let early = (period * 10.0) as u64;
        let first = at(early);
        assert!(first.iterations > 0, "{body}");
        assert_ne!(at(END).position, first.position, "{body}");
        assert_eq!(at(early), first, "{body}");
        for time in (0..=100).map(|k| END / 100 * k) {
            assert_eq!(at(time).iterations, first.iterations, "{body} {time}");
        }
    }
}
