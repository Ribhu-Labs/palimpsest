//! Where a living resident is at a game time, worked out from what the `resident` generator gives
//! and the time alone (`docs/adr/0009-lazy-resident-schedules.md`).

use std::{cell::Cell, collections::BTreeMap, f64::consts::PI};

use crate::{
    clock::GameTime,
    combat::Kills,
    fact::StoredLine,
    generators::Resident,
    live::{STEP, walk_speed},
    lookup::dot,
    path_id::PathId,
    sky,
    system::Bodies,
    wildlife::Acting,
};

/// The game that asks: its time, how many schedules it has evaluated, what it has killed, the
/// animals that act, and the suspended lines.
#[derive(Clone, Copy)]
pub(crate) struct Now<'a> {
    pub time: GameTime,
    pub evaluations: &'a Cell<u64>,
    pub kills: &'a Kills,
    pub acting: &'a Acting,
    /// The suspended lines, whose vehicles finish their run and then stand.
    pub suspended: &'a BTreeMap<PathId, StoredLine>,
}

/// The local hour of a site at a game time.
pub(crate) struct LocalHour<'a> {
    /// From 0 to 24.
    hour: f64,
    /// How many game seconds an hour lasts.
    seconds: f64,
    /// How fast a resident walks there, in metres per game second.
    speed: f64,
    evaluations: &'a Cell<u64>,
}

impl<'a> LocalHour<'a> {
    /// `site` is the direction of the site from the centre of `body`, along the axes that turn
    /// with it.
    pub fn at(bodies: Bodies, body: &PathId, site: [f64; 3], now: Now<'a>) -> Self {
        let (hour, seconds) = by_the_star(bodies, body, site, now.time).unwrap_or_else(|| {
            let (today, hour) = (now.time.0 % GameTime::DAY.0, GameTime::DAY.0 / 24);
            let seconds = hour / GameTime::SECOND.0;
            (today as f64 / hour as f64, seconds as f64)
        });
        // A live step has a sixtieth of a second of motion, and a time unit is a sixtieth of a
        // game second, so the sixtieths cancel out.
        let speed = walk_speed(bodies, body) / STEP as f64;
        Self {
            hour,
            seconds,
            speed,
            evaluations: now.evaluations,
        }
    }

    /// Evaluates the schedule of a resident whose home and work are at these places in the
    /// site. Gives the building that they are in, or `None` on the way between the two, and
    /// their place in the site.
    pub fn place<'r>(
        &self,
        resident: &'r Resident,
        home: [f64; 2],
        work: [f64; 2],
    ) -> (Option<&'r PathId>, [f64; 2]) {
        self.evaluations.set(self.evaluations.get() + 1);
        let start = f64::from(resident.shift_start);
        let end = start + f64::from(resident.shift_length);
        // They are back when the shift ends.
        let (since, left) = (self.hour - start, end - self.hour);
        let away = if since < left { since } else { left };
        let walked = away * self.seconds * self.speed;
        let way = [0, 1].map(|k| work[k] - home[k]);
        let length = libm::hypot(way[0], way[1]);
        if away <= 0.0 {
            (Some(&resident.home), home)
        } else if walked >= length {
            (Some(&resident.work), work)
        } else {
            let part = walked / length;
            (None, [0, 1].map(|k| home[k] + way[k] * part))
        }
    }
}

/// The hour that the star gives, which is 12 when it is highest, and how many game seconds one
/// lasts. `None` for a body without a rotation, for the origin itself, and for a body whose place
/// cannot be told: its system has more than one body without a parent, or the body, or one that
/// it goes round, has a parent and no orbit.
fn by_the_star(
    bodies: Bodies,
    body: &PathId,
    site: [f64; 3],
    time: GameTime,
) -> Option<(f64, f64)> {
    let rotation = bodies.rotation(body)??;
    let from_star = sky::position_of(bodies, body, time).ok()?.position;
    if from_star == [0.0; 3] {
        return None;
    }
    let axes = sky::orientation_of(bodies, body, time).ok()?;
    let to_star = axes.map(|axis| -dot(from_star, axis));
    let longitude = |way: [f64; 3]| libm::atan2(way[1], way[0]);
    let hour = 12.0 + (longitude(site) - longitude(to_star)) * 12.0 / PI;
    // A longitude is from -pi to pi, so this was from -12 to 36.
    Some((libm::fmod(hour + 24.0, 24.0), rotation.period / 24.0))
}
