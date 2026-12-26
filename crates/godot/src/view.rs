//! Regions, the ground, and places seen from an origin.

use godot::prelude::*;
use palimpsest_core::{fact::Position, frame::Frame, path_id::PathId, region::Region};

use crate::{
    Core,
    shared::{answer, coordinates, place, to_godot},
};

#[godot_api(secondary)]
impl Core {
    /// The path ID of the region that a position on a body is in, or an empty text if it is in
    /// none. The text is empty too if `body` is no path ID or `position` has not three
    /// coordinates. The client's first frame relies on that: it has no origin yet.
    #[func]
    fn region(&self, body: GString, position: PackedFloat64Array) -> GString {
        let region = place(&body, &position).map(|place| self.game.region(&place));
        let region = region.ok().flatten();
        region.map_or_else(GString::new, |id| id.as_str().into())
    }

    /// Where the player is from an origin: a `Vector3`.
    #[func]
    fn player_place(&self, origin: PackedFloat64Array) -> Variant {
        let here = self.game.player().position.coordinates;
        answer(self.view(&origin).map(|view| view.place(here)))
    }

    /// How far the north of the origin `from` is turned to the east when it is seen from the
    /// origin `to`: a `float`, in radians. A heading along the axes of `from` and this together
    /// are the same heading along those of `to`.
    #[func]
    fn turn(&self, from: PackedFloat64Array, to: PackedFloat64Array) -> Variant {
        let views = self
            .view(&from)
            .and_then(|from| Ok((from, self.view(&to)?)));
        answer(views.map(|(from, to)| {
            let ends = [0.0, 1.0].map(|north| from.frame.to_parent([0.0, north, 0.0]));
            let [start, end] = ends.map(|end| to.frame.to_child(end));
            // Not that of std: the heading goes into the core (AGENTS.md rule 4).
            libm::atan2(end[0] - start[0], end[1] - start[1])
        }))
    }

    /// The ground above or below a grid of places around an origin: a `PackedVector3Array` of
    /// places from the origin. The grid has a row for each of the `offsets`, which are metres to
    /// the north, and in it a place for each of them, as metres to the east. If one place has no
    /// ground, or one too far for the 32 bits of a `Vector3`, the array is empty.
    #[func]
    fn ground(&self, origin: PackedFloat64Array, offsets: PackedFloat64Array) -> Variant {
        answer(self.view(&origin).and_then(|view| {
            let mut places = PackedVector3Array::new();
            for north in offsets.as_slice() {
                for east in offsets.as_slice() {
                    let ground = self.game.ground(&view.position(*east, *north));
                    let ground = ground.map_err(|error| error.to_string())?;
                    let place = ground.map(|ground| view.place(ground.coordinates));
                    let Some(place) = place.filter(|place| place.is_finite()) else {
                        return Ok(PackedVector3Array::new());
                    };
                    places.push(place);
                }
            }
            Ok(places)
        }))
    }
}

impl Core {
    pub(crate) fn view(&self, origin: &PackedFloat64Array) -> Result<View, String> {
        let origin = Position {
            body: self.game.player().position.body.clone(),
            coordinates: coordinates(origin)?,
        };
        let shape = self.game.setting().body(origin.body.as_str());
        let shape = shape.filter(|_| self.game.region(&origin).is_some());
        let frame = shape.and_then(|shape| {
            Frame::surface(Region::at(origin.coordinates, shape.region_grid), shape)
        });
        let frame = frame.ok_or("the origin is in no region of the player's body")?;
        let start = frame.to_child(origin.coordinates);
        if !start.iter().all(|part| part.is_finite()) {
            return Err("the origin is too far away for a number".to_owned());
        }
        Ok(View {
            frame,
            start,
            body: origin.body,
        })
    }
}

/// The player's body from an origin.
pub(crate) struct View {
    body: PathId,
    /// Of the region that the origin is in.
    frame: Frame,
    /// The origin in that frame.
    start: [f64; 3],
}

impl View {
    /// The place of these coordinates of the body. Only the difference goes into 32 bits.
    pub(crate) fn place(&self, coordinates: [f64; 3]) -> Vector3 {
        let place = self.frame.to_child(coordinates);
        to_godot([0, 1, 2].map(|k| place[k] - self.start[k]))
    }

    /// The position at the height of the origin, so many metres east and north of it.
    fn position(&self, east: f64, north: f64) -> Position {
        let [x, y, up] = self.start;
        Position {
            body: self.body.clone(),
            coordinates: self.frame.to_parent([x + east, y + north, up]),
        }
    }
}
