//! Helpers for any area to use.

use std::str::FromStr;

use godot::prelude::*;
use palimpsest_core::{
    command::Command, fact::Position, frame::Frame, lookup::EntityKind, path_id::PathId,
    record::RecordType, region::Region,
};

use crate::Core;

impl Core {
    pub(crate) fn act(&mut self, command: Result<Command, String>) -> GString {
        said(command.and_then(|command| {
            let events = self.game.command(command);
            events.map_err(|error| error.to_string())
        }))
    }

    /// The name that a pack gives, or the ID if none does.
    pub(crate) fn name<'a>(&'a self, of: RecordType, id: &'a str) -> &'a str {
        let record = self.game.setting().record(of, id);
        let name = record.and_then(|record| record.get("name")?.as_str());
        name.unwrap_or(id)
    }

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
    pub(crate) frame: Frame,
    /// The origin in that frame.
    start: [f64; 3],
}

impl View {
    /// The place of these coordinates of the body. Only the difference goes into 32 bits.
    pub(crate) fn place(&self, coordinates: [f64; 3]) -> Vector3 {
        let place = self.frame.to_child(coordinates);
        to_godot([0, 1, 2].map(|k| place[k] - self.start[k]))
    }

    /// The rotation of the node of a piece for `Entity::direction`. A piece has +Y up and its
    /// front at +Z (`docs/pieces.md`), so its +X is the left of what it shows.
    pub(crate) fn rotation(&self, direction: [f64; 4]) -> Quaternion {
        let [x, y, z, w] = direction.map(|part| part as f32);
        // Its columns are the entity's right, forward and up, along the axes of the body.
        let own = Basis::from_quaternion(Quaternion::new(x, y, z, w));
        let [right, forward, up] = [own.col_a(), own.col_b(), own.col_c()]
            .map(|axis| self.way([axis.x, axis.y, axis.z].map(f64::from)));
        Basis::from_cols(-right, up, forward).get_quaternion()
    }

    /// A way along the axes of the body as it is in Godot: turned as a place, but not moved.
    fn way(&self, way: [f64; 3]) -> Vector3 {
        // `to_child` also moves by where the frame starts. A way as long as that is from the
        // centre of the body loses next to nothing when the move is taken off again.
        let centre = self.frame.to_child([0.0; 3]);
        let long = -centre[2];
        let end = self.frame.to_child(way.map(|part| part * long));
        to_godot([0, 1, 2].map(|k| end[k] / long - centre[k] / long))
    }

    /// The position at the height of the origin, so many metres east and north of it.
    pub(crate) fn position(&self, east: f64, north: f64) -> Position {
        let [x, y, up] = self.start;
        Position {
            body: self.body.clone(),
            coordinates: self.frame.to_parent([x + east, y + north, up]),
        }
    }
}

pub(crate) fn to_godot([east, north, up]: [f64; 3]) -> Vector3 {
    Vector3::new(east as f32, up as f32, -north as f32)
}

/// `ok`, or why it was not done. The events do not reach Godot (ADR 0015, D8).
pub(crate) fn said<T>(done: Result<T, impl ToString>) -> GString {
    done.map_or_else(|why| GString::from(&why.to_string()), |_| "ok".into())
}

/// What was found, or a `String` that says why it was not.
pub(crate) fn answer(found: Result<impl ToGodot, impl ToString>) -> Variant {
    match found {
        Ok(found) => found.to_variant(),
        Err(why) => GString::from(&why.to_string()).to_variant(),
    }
}

pub(crate) fn kind(kind: &EntityKind) -> String {
    match kind {
        EntityKind::Site(kind) => format!("site/{}", kind.name()),
        EntityKind::Building(kind) => format!("building/{}", kind.name()),
        EntityKind::Container => "container".to_owned(),
        EntityKind::Item(kind) => format!("item/{kind}"),
        EntityKind::Resident => "resident".to_owned(),
        // A kind that the core gains later is shown too, as a plain box (`godot/kit.gd`).
        _ => "other".to_owned(),
    }
}

pub(crate) fn place(body: &GString, position: &PackedFloat64Array) -> Result<Position, String> {
    Ok(Position {
        body: path_id(body)?,
        coordinates: coordinates(position)?,
    })
}

pub(crate) fn path_id(text: &GString) -> Result<PathId, String> {
    PathId::from_str(&text.to_string()).map_err(|error| error.to_string())
}

fn coordinates(position: &PackedFloat64Array) -> Result<[f64; 3], String> {
    let numbers = position.as_slice();
    let three = numbers.try_into();
    three.map_err(|_| format!("a position has three coordinates, not {}", numbers.len()))
}
