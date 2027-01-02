//! Fighting on the ground: the attack, the throw, and what a live step tells of a fight (ADR 0016,
//! D16).

use godot::prelude::*;
use palimpsest_core::{command::Event, frame::Frame, path_id::PathId};

use crate::{
    Core,
    shared::{path_id, said},
};

/// The most outcomes that are kept until the client takes them. Then the oldest goes.
const MOST_OUTCOMES: usize = 64;

/// What a step told of one animal or resident.
pub(crate) struct Outcome {
    /// `hit`, `killed` or `hurt`.
    outcome: &'static str,
    id: PathId,
    /// What a person sees of it: its body plan, or `resident`.
    what: &'static str,
}

#[godot_api(secondary)]
impl Core {
    /// Attacks with the item with this path ID, or with none for an empty `item`, the way that a
    /// camera looks which has `heading`, from north to east, and `pitch`, upwards, in radians
    /// along the axes of the view from `origin`. The next step resolves it.
    #[func]
    fn attack(
        &mut self,
        item: GString,
        origin: PackedFloat64Array,
        heading: f64,
        pitch: f64,
    ) -> GString {
        said(self.view(&origin).and_then(|view| {
            let item = (!item.is_empty()).then(|| path_id(&item)).transpose()?;
            let place = self.game.player().position.coordinates;
            let (heading, pitch) = from_the_horizon_at(place, view.frame, [heading, pitch]);
            let done = self.game.attack(item, heading, pitch);
            done.map_err(|error| error.to_string())
        }))
    }

    /// Throws the item with this path ID, which the player carries, toward `heading`, as that of
    /// `set_move_input`, and `pitch`, in radians above the horizon.
    // Rust names the method apart from the core's, which it calls.
    #[func(rename = throw)]
    fn throw_item(&mut self, item: GString, heading: f64, pitch: f64) -> GString {
        said(path_id(&item).and_then(|item| {
            let done = self.game.throw(item, heading, pitch);
            done.map_err(|error| error.to_string())
        }))
    }

    /// What the steps since the last call told of a fight, in their order, and no more than the
    /// newest `MOST_OUTCOMES`: an `Array[Dictionary]`,
    /// each with `outcome` (`hit`, `killed` or `hurt`), the path ID `id` of the animal or resident
    /// that was hit or killed, or of the animal that hurt the player, and `what` a person sees of
    /// it: the body plan of an animal, or `resident`. A species and a resident have no name.
    #[func]
    fn take_outcomes(&mut self) -> Array<VarDictionary> {
        let all = self.outcomes.drain(..).map(|it| {
            vdict! { "outcome" => it.outcome, "id" => it.id.as_str(), "what" => it.what }
        });
        all.collect()
    }
}

impl Core {
    /// Keeps what a step tells of a fight, for `take_outcomes`.
    pub(crate) fn keep(&mut self, events: &[Event]) {
        for event in events {
            let (outcome, id) = match event {
                Event::Hit { target } => ("hit", target),
                Event::Killed { target } => ("killed", target),
                Event::Hurt { by } => ("hurt", by),
                _ => continue,
            };
            let what = self.seen(id);
            if self.outcomes.len() == MOST_OUTCOMES {
                self.outcomes.pop_front();
            }
            self.outcomes.push_back(Outcome {
                outcome,
                id: id.clone(),
                what,
            });
        }
    }

    /// What a person sees of the animal or resident with this ID, which is on the player's body.
    /// The ID of an animal is that of its herd, `herd-<species slot>`, and a number.
    fn seen(&self, id: &PathId) -> &'static str {
        let herd = id.path().rsplit('/').nth(1);
        let Some(slot) = herd.and_then(|herd| herd.strip_prefix("herd-")) else {
            return "resident";
        };
        let species = self.game.species(&self.game.player().position.body);
        let mut species = species.into_iter().flatten();
        let found = species.find(|species| species.id.slot() == slot);
        found.map_or("animal", |species| species.body_plan.name())
    }
}

/// The heading and the pitch, as the core takes them from a player at `place`, of the way that has
/// these along the axes of `frame`. The core aims from the horizon under the player, and the view
/// is level in the middle of a region (ADR 0016, D16).
fn from_the_horizon_at(place: [f64; 3], frame: Frame, [heading, pitch]: [f64; 2]) -> (f64, f64) {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // The axes of the frame, east, north and up, in those of the body.
    let start = frame.to_parent([0.0; 3]);
    let [east, north, above] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| {
        let end = frame.to_parent(axis);
        [0, 1, 2].map(|k| end[k] - start[k])
    });
    // libm, as what is worked out here goes into the core (AGENTS.md, rule 4).
    let (sin, cos) = libm::sincos(heading);
    let (rise, run) = libm::sincos(pitch);
    let way = [0, 1, 2].map(|k| (east[k] * sin + north[k] * cos) * run + above[k] * rise);
    let far = libm::sqrt(dot(place, place));
    let up = place.map(|part| part / far);
    let height = dot(way, up);
    let along = [0, 1, 2].map(|k| way[k] - height * up[k]);
    // The core takes the heading along the axes of the frame, and lays that way down on the
    // player's horizon.
    let tilt = dot(along, above) / dot(up, above);
    let level = [0, 1, 2].map(|k| along[k] - tilt * up[k]);
    let heading = libm::atan2(dot(level, east), dot(level, north));
    (heading, libm::atan2(height, libm::sqrt(dot(along, along))))
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_PI_2;

    use super::*;

    /// What the core makes of the heading and the pitch that it is given is the way of the camera,
    /// at several tilts between the player's horizon and that of the view, headings and pitches,
    /// straight up and down among them. As the core does (`Live::aim`), it lays the way of the
    /// heading along the axes of the frame down on the player's horizon.
    #[test]
    fn what_the_core_aims_at_is_where_the_camera_looks() {
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let middles = [
            [1.0, 0.0, 0.0],
            [0.3, -0.8, 0.5],
            [0.0, 0.0, -1.0],
            [-0.6, 0.6, 0.5],
        ];
        for middle in middles {
            let frame = Frame::over(middle, 100_000.0).unwrap();
            let start = frame.to_parent([0.0; 3]);
            // The place in the view, and the axes of the view in the body.
            let [east, north, above] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
                .map(|axis| frame.to_parent(axis))
                .map(|end| [0, 1, 2].map(|k| end[k] - start[k]));
            for off in [
                [0.0; 3],
                [800.0, -800.0, 0.0],
                [3_000.0, 2_000.0, 500.0],
            ] {
                let place = frame.to_parent(off);
                let up = place.map(|part| part / dot(place, place).sqrt());
                for heading in [-3.0_f64, -1.0, 0.0, 0.7, 2.5] {
                    for pitch in [-FRAC_PI_2, -1.2, -0.04, 0.0, 0.9, FRAC_PI_2] {
                        let [sin, cos] = [heading.sin(), heading.cos()];
                        let camera = [0, 1, 2].map(|k| {
                            (east[k] * sin + north[k] * cos) * pitch.cos() + above[k] * pitch.sin()
                        });
                        let (heading, pitch) =
                            from_the_horizon_at(place, frame, [heading, pitch]);
                        let [sin, cos] = [heading.sin(), heading.cos()];
                        let way = [0, 1, 2].map(|k| east[k] * sin + north[k] * cos);
                        let rise = dot(way, up);
                        let level = [0, 1, 2].map(|k| way[k] - rise * up[k]);
                        let level = level.map(|part| part / dot(level, level).sqrt());
                        let core =
                            [0, 1, 2].map(|k| level[k] * pitch.cos() + up[k] * pitch.sin());
                        let off_by = [0, 1, 2].map(|k| core[k] - camera[k]);
                        assert!(dot(off_by, off_by) < 1e-18, "{middle:?} {place:?}: {off_by:?}");
                    }
                }
            }
        }
        // What is no number stays none, and the core refuses it.
        let frame = Frame::over([1.0, 0.0, 0.0], 100_000.0).unwrap();
        let place = [100_000.0, 0.0, 0.0];
        for angles in [[f64::NAN, 0.0], [0.0, f64::INFINITY]] {
            let (heading, pitch) = from_the_horizon_at(place, frame, angles);
            assert!(!(heading.is_finite() && pitch.is_finite()), "{angles:?}");
        }
    }
}
