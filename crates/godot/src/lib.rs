//! The core in Godot: a class `Core`, which is one game. Every method calls the core and
//! converts values, and no game state is kept outside the core (AGENTS.md, rule 2;
//! `docs/adr/0015-godot-binding-and-headless-tests.md`). It is tested in Godot only:
//! `godot/tests/`.

use std::{path::Path, str::FromStr};

use godot::prelude::*;
use palimpsest_core::{
    clock::GameTime,
    command::{self, Command},
    fact::Position,
    frame::Frame,
    lookup::EntityKind,
    path_id::PathId,
    record::RecordType,
    region::Region,
    setting::Setting,
    sky,
};

struct Palimpsest;

#[gdextension]
unsafe impl ExtensionLibrary for Palimpsest {}

/// One game. A command answers with `ok` if it was done, and else with the reason why not,
/// and then it changed nothing. An empty answer means that the call itself failed: gdext
/// caught a panic.
///
/// A query that cannot always answer gives a `Variant`: its answer, or a `String` that says why
/// there is none. A place in the world of Godot is a `Vector3` from an *origin*, which is three
/// coordinates of a place on the player's body: +X is east, +Y is up and -Z is north, in the
/// middle of the region that the origin is in
/// (`docs/adr/0016-client-rendering-and-floating-origin.md`, D2).
#[derive(GodotClass)]
#[class(no_init)]
struct Core {
    game: command::Core,
}

#[godot_api]
impl Core {
    /// The time units in a game second.
    #[constant]
    const SECOND: i64 = GameTime::SECOND.0 as i64;

    /// A new game, or, if none starts, a `String` that says why. It worked only if the result
    /// `is Core`: after a panic that gdext caught it is `null` (ADR 0015, D8). `setting` is a
    /// path of the operating system. A seed below 0 is a seed like any other.
    #[func]
    fn new_game(setting: GString, seed: i64) -> Variant {
        let game = Setting::load(Path::new(&setting.to_string()))
            .map_err(|problems| problems.to_string())
            .and_then(|setting| {
                command::Core::new_game(setting, seed.cast_unsigned())
                    .map_err(|error| error.to_string())
            });
        answer(game.map(|game| Gd::from_object(Self { game })))
    }

    /// The game time in time units, or the largest `int` if it is past that.
    #[func]
    fn time(&self) -> i64 {
        i64::try_from(self.game.time().0).unwrap_or(i64::MAX)
    }

    /// The path ID of the body that the player is on.
    #[func]
    fn player_body(&self) -> GString {
        self.game.player().position.body.as_str().into()
    }

    /// Three coordinates, in metres from the centre of the body. A `Vector3` has 32 bits for
    /// each and would round them.
    #[func]
    fn player_position(&self) -> PackedFloat64Array {
        self.game.player().position.coordinates.into()
    }

    /// The path ID of the region that a position on a body is in, or an empty text if it is in
    /// none. The text is empty too if `body` is no path ID or `position` has not three
    /// coordinates. The client's first frame relies on that: it has no origin yet.
    #[func]
    fn region(&self, body: GString, position: PackedFloat64Array) -> GString {
        let region = place(&body, &position).map(|place| self.game.region(&place));
        let region = region.ok().flatten();
        region.map_or_else(GString::new, |id| id.as_str().into())
    }

    /// The gravity under the player, in metres per second squared: a `float`.
    #[func]
    fn gravity(&self) -> Variant {
        answer(self.game.gravity())
    }

    /// Where the player is from an origin: a `Vector3`.
    #[func]
    fn player_place(&self, origin: PackedFloat64Array) -> Variant {
        let here = self.game.player().position.coordinates;
        answer(self.view(&origin).map(|view| view.place(here)))
    }

    /// What is within `radius` metres of the player, in the order of the IDs: an
    /// `Array[Dictionary]`. Each has the path ID `id`, the `kind`, such as `building/house` or
    /// `item/hand-lamp`, and the `place` from the origin.
    #[func]
    fn nearby(&self, radius: f64, origin: PackedFloat64Array) -> Variant {
        answer(self.view(&origin).and_then(|view| {
            let near = self
                .game
                .nearby(radius)
                .map_err(|error| error.to_string())?;
            let near = near.iter().map(|entity| {
                vdict! {
                    "id" => entity.id.as_str(),
                    "kind" => kind(&entity.kind).as_str(),
                    "place" => view.place(entity.position.coordinates),
                }
            });
            Ok(near.collect::<Array<VarDictionary>>())
        }))
    }

    /// The ground above or below a grid of places around an origin: a `PackedVector3Array` of
    /// places from the origin. The grid has a row for each of the `offsets`, which are metres to
    /// the north, and in it a place for each of them, as metres to the east. If one place has no
    /// ground that a number reaches, there are none.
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

    /// The other bodies of the system as the player sees them, in the order of the IDs, those
    /// below the horizon too: an `Array[Dictionary]`. Each has the path ID `id`, the `kind`
    /// (`star`, `planet` or `moon`), the `direction` as a unit `Vector3`, along the axes of an
    /// origin in the player's region, and the `angular_radius` in radians.
    #[func]
    fn sky(&self) -> Variant {
        let setting = self.game.setting();
        let seen = sky::sky(setting, &self.game.player().position, self.game.time());
        answer(seen.map(|bodies| {
            let bodies = bodies.iter().map(|seen| {
                let record = setting.record(RecordType::Body, seen.body.as_str());
                let kind = record.and_then(|record| record.get("kind")?.as_str());
                vdict! {
                    "id" => seen.body.as_str(),
                    "kind" => kind.unwrap_or_default(),
                    "direction" => to_godot(seen.direction),
                    "angular_radius" => seen.angular_radius,
                }
            });
            bodies.collect::<Array<VarDictionary>>()
        }))
    }

    /// Lets a number of time units pass.
    #[func]
    fn wait(&mut self, units: i64) -> GString {
        let units = u64::try_from(units).map_err(|_| "a wait cannot be negative".to_owned());
        self.act(units.map(|units| Command::Wait {
            duration: GameTime(units),
        }))
    }

    /// Puts the player on the body with this path ID, at three coordinates like those of
    /// `player_position`.
    #[func]
    fn teleport(&mut self, body: GString, position: PackedFloat64Array) -> GString {
        self.act(place(&body, &position).map(|to| Command::Teleport { to }))
    }
}

impl Core {
    fn act(&mut self, command: Result<Command, String>) -> GString {
        let done = command.and_then(|command| {
            let events = self.game.command(command);
            events.map_err(|error| error.to_string())
        });
        GString::from(&done.err().unwrap_or_else(|| "ok".to_owned()))
    }

    fn view(&self, origin: &PackedFloat64Array) -> Result<View, String> {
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
        Ok(View {
            frame,
            start: frame.to_child(origin.coordinates),
            body: origin.body,
        })
    }
}

/// The player's body from an origin.
struct View {
    body: PathId,
    /// Of the region that the origin is in.
    frame: Frame,
    /// The origin in that frame.
    start: [f64; 3],
}

impl View {
    /// The place of these coordinates of the body. Only the difference goes into 32 bits.
    fn place(&self, coordinates: [f64; 3]) -> Vector3 {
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

fn to_godot([east, north, up]: [f64; 3]) -> Vector3 {
    Vector3::new(east as f32, up as f32, -north as f32)
}

/// What was found, or a `String` that says why it was not.
fn answer(found: Result<impl ToGodot, impl ToString>) -> Variant {
    match found {
        Ok(found) => found.to_variant(),
        Err(why) => GString::from(&why.to_string()).to_variant(),
    }
}

fn kind(kind: &EntityKind) -> String {
    match kind {
        EntityKind::Site(kind) => format!("site/{}", kind.name()),
        EntityKind::Building(kind) => format!("building/{}", kind.name()),
        EntityKind::Container => "container".to_owned(),
        EntityKind::Item(kind) => format!("item/{kind}"),
        // A kind that the core gains later is shown too, as a plain box (`godot/kit.gd`).
        _ => "other".to_owned(),
    }
}

fn place(body: &GString, position: &PackedFloat64Array) -> Result<Position, String> {
    Ok(Position {
        body: PathId::from_str(&body.to_string()).map_err(|error| error.to_string())?,
        coordinates: coordinates(position)?,
    })
}

fn coordinates(position: &PackedFloat64Array) -> Result<[f64; 3], String> {
    let numbers = position.as_slice();
    let three = numbers.try_into();
    three.map_err(|_| format!("a position has three coordinates, not {}", numbers.len()))
}
