//! Regions, the ground, and places seen from an origin.

use godot::prelude::*;

use crate::{
    Core,
    shared::{answer, place},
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
            let offsets = offsets.as_slice();
            let grid = offsets.iter().flat_map(|north| {
                let row = offsets.iter();
                row.map(|east| view.position(*east, *north))
            });
            // One call for all: each call of the core makes a generated body and its terrain anew.
            let ground = self.game.grounds(&view.body, &grid.collect::<Vec<_>>());
            let ground = ground.map_err(|error| error.to_string())?;
            let places = ground.into_iter().map(|ground| {
                let place = ground.map(|ground| view.place(ground));
                place.filter(|place| place.is_finite())
            });
            let places: Option<PackedVector3Array> = places.collect();
            Ok(places.unwrap_or_default())
        }))
    }
}
