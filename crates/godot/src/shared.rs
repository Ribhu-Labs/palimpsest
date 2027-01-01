//! Helpers for any area to use.

use std::{
    cell::OnceCell,
    ops::{Deref, DerefMut},
    str::FromStr,
};

use godot::prelude::*;
use palimpsest_core::{
    command::{self, Command},
    fact::Position,
    frame::Frame,
    generators::{self, BodyKind},
    lookup::{Entity, EntityKind, LookupError, within},
    path_id::PathId,
    record::RecordType,
    region::Region,
    ship::ShipState,
};

use crate::Core;

/// `DEHYDRATE` of `godot/main.gd`, the widest radius that the client asks in a frame.
const DEHYDRATE: f64 = 250.0;

/// The core's game, and beside it what `nearby` gave for [`DEHYDRATE`] (ADR 0016, "Fewer calls of
/// `nearby` and `sky`") and what `ship` gave, until the game next changes. Every change goes through
/// [`DerefMut`], which forgets both.
pub(crate) struct Game {
    core: command::Core,
    /// `None` inside: the core gave an error for that radius.
    near: OnceCell<Option<Vec<Entity>>>,
    ship: OnceCell<Result<Option<ShipState>, LookupError>>,
}

impl From<command::Core> for Game {
    fn from(core: command::Core) -> Self {
        let (near, ship) = (OnceCell::new(), OnceCell::new());
        Self { core, near, ship }
    }
}

impl Deref for Game {
    type Target = command::Core;

    fn deref(&self) -> &command::Core {
        &self.core
    }
}

impl DerefMut for Game {
    fn deref_mut(&mut self) -> &mut command::Core {
        self.near.take();
        self.ship.take();
        &mut self.core
    }
}

impl Game {
    /// What [`command::Core::ship`] answers. Before the first take-off or refit that works out the
    /// sites of a region, so it is kept.
    pub(crate) fn ship(&self) -> Result<&Option<ShipState>, &LookupError> {
        self.ship.get_or_init(|| self.core.ship()).as_ref()
    }

    /// What [`command::Core::nearby`] answers. Up to [`DEHYDRATE`] it is taken from the kept
    /// answer, where there is one.
    pub(crate) fn nearby(&self, radius: f64) -> Result<Vec<Entity>, LookupError> {
        if radius <= DEHYDRATE {
            let kept = self.near.get_or_init(|| self.core.nearby(DEHYDRATE).ok());
            if let Some(all) = kept {
                let here = &self.core.player().position;
                let near = all.iter().filter(|it| within(&it.position, here, radius));
                return Ok(near.cloned().collect());
            }
        }
        // A wider one, one that is no number, and any where `DEHYDRATE` is refused (ADR 0016, D3).
        self.core.nearby(radius)
    }
}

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
        let here = &self.game.player().position;
        let origin = Position {
            body: here.body.clone(),
            coordinates: coordinates(origin)?,
        };
        let found = self.game.body(&origin.body).and_then(|body| {
            let radius = body.radius?;
            let frame = match body.region_grid {
                Some(region_grid) => {
                    self.game.region(&origin)?;
                    let shape = generators::Body {
                        radius,
                        region_grid,
                    };
                    Frame::surface(Region::at(origin.coordinates, region_grid), shape)
                }
                // Without regions the view stands over the ship. On foot, where a load can put
                // the player at such a body, there is none.
                None => {
                    let ship = self.game.ship().ok()?.as_ref()?;
                    Frame::over(here.coordinates, radius).filter(|_| ship.aboard())
                }
            };
            Some((frame?, body.kind, radius))
        });
        let (frame, kind, radius) =
            found.ok_or("the origin is in no region of the player's body")?;
        let start = frame.to_child(origin.coordinates);
        if !start.iter().all(|part| part.is_finite()) {
            return Err("the origin is too far away for a number".to_owned());
        }
        Ok(View {
            frame,
            start,
            body: origin.body,
            kind,
            radius,
        })
    }
}

/// The player's body from an origin.
pub(crate) struct View {
    pub(crate) body: PathId,
    /// The kind of that body.
    pub(crate) kind: BodyKind,
    /// Its radius, in metres.
    pub(crate) radius: f64,
    /// Of the region that the origin is in, or over the ship at a body without regions.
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
    pub(crate) fn way(&self, way: [f64; 3]) -> Vector3 {
        // `to_child` also moves by where the frame starts. A way as long as that is from the
        // centre of the body loses next to nothing when the move is taken off again.
        let centre = self.frame.to_child([0.0; 3]);
        let long = -centre[2];
        let end = self.frame.to_child(way.map(|part| part * long));
        to_godot([0, 1, 2].map(|k| end[k] / long - centre[k] / long))
    }

    /// The coordinates of the place at the height of the origin, so many metres east and north
    /// of it.
    pub(crate) fn position(&self, east: f64, north: f64) -> [f64; 3] {
        let [x, y, up] = self.start;
        self.frame.to_parent([x + east, y + north, up])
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
        EntityKind::Ship => "ship".to_owned(),
        EntityKind::Animal => "animal".to_owned(),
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

/// The kept answers of `nearby` and `ship` beside the core's own. A test here names no Godot type
/// (ADR 0015, D7).
#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path, process};

    use palimpsest_core::{setting::Setting, ship::ShipState};

    use super::*;

    /// The radii that the client asks in a drawn frame, in its order.
    const FRAME: [f64; 5] = [
        200.0,
        DEHYDRATE,
        command::REACH,
        60.0,
        command::ANOMALY_REACH,
    ];

    /// Radii of all sorts, those that are no distance among them.
    const RADII: [f64; 16] = [
        f64::NEG_INFINITY,
        -1.0,
        0.0,
        0.01,
        3.0,
        5.0,
        60.0,
        200.0,
        DEHYDRATE,
        250.001,
        1_000.0,
        10_000.0,
        100_000.0,
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
    ];

    fn demo() -> Setting {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../godot/tests/fixtures/setting.toml"
        );
        Setting::load(Path::new(path)).unwrap()
    }

    fn new_game(setting: Setting, seed: u64) -> command::Core {
        command::Core::new_game(setting, seed).unwrap()
    }

    fn game() -> Game {
        new_game(demo(), 7).into()
    }

    /// A game with the player in a generated settlement, where residents are near.
    fn game_in_a_settlement() -> Game {
        let mut game = game();
        let body = game.player().position.body.clone();
        let coordinates = [-190_209.0, 3_888_983.8, 221_389.9];
        let to = Position { body, coordinates };
        game.command(Command::Teleport { to }).unwrap();
        game
    }

    /// A game on a small body with regions so small that 250 m reach too many of them.
    fn game_of_small_regions() -> Game {
        let directory = env::temp_dir().join(format!("palimpsest-godot-near-{}", process::id()));
        let records = directory.join("pack/records");
        fs::create_dir_all(&records).unwrap();
        let setting = "id = \"still\"\npacks = [\"pack\"]\n";
        let pack = "id = \"still\"\nversion = \"0.1.0\"\n";
        let world = r#"
            realm = [{ id = "auth:/still", name = "Still" }]
            system = [{ id = "auth:/still/air", name = "Air" }]
            body = [{ id = "auth:/still/air/stone", name = "Stone", kind = "moon", radius = 9_000.0, region_grid = 700 }]
            player = [{ id = "auth:/still/player", body = "auth:/still/air/stone", position = [0.0, 0.0, 1.0] }]
        "#;
        fs::write(directory.join("setting.toml"), setting).unwrap();
        fs::write(directory.join("pack/pack.toml"), pack).unwrap();
        fs::write(records.join("world.toml"), world).unwrap();
        let setting = Setting::load(&directory.join("setting.toml")).unwrap();
        fs::remove_dir_all(&directory).unwrap();
        new_game(setting, 7).into()
    }

    fn assert_answers_as_the_core(game: &Game, when: &str) {
        for radius in RADII {
            let own = command::Core::nearby(game, radius);
            assert_eq!(game.nearby(radius), own, "{when}: {radius}");
        }
    }

    /// Asks, changes the game so that the answer changes, and asks again.
    fn assert_forgotten(game: &mut Game, when: &str, change: impl FnOnce(&mut Game)) {
        // Something is kept.
        game.nearby(DEHYDRATE).unwrap();
        let before = command::Core::nearby(game, DEHYDRATE).unwrap();
        change(game);
        let now = command::Core::nearby(game, DEHYDRATE).unwrap();
        assert_ne!(now, before, "{when} shows in the answer");
        assert_answers_as_the_core(game, when);
    }

    /// Takes an item that the player can reach. It asks the core, so that nothing is kept from
    /// before the take.
    fn take(game: &mut Game) -> PathId {
        let near = command::Core::nearby(game, command::REACH).unwrap();
        let mut items = near
            .into_iter()
            .filter(|it| matches!(it.kind, EntityKind::Item(_)));
        let item = items.next().unwrap().id;
        game.command(Command::Take { item: item.clone() }).unwrap();
        item
    }

    /// How often the core worked out where a resident is for what `ask` asked. Each query of
    /// the core does it anew, and one that reads more settlements more often.
    fn worked(game: &Game, ask: impl FnOnce()) -> u64 {
        let before = game.schedule_evaluations();
        ask();
        game.schedule_evaluations() - before
    }

    fn frame(game: &Game) {
        for radius in FRAME {
            game.nearby(radius).unwrap();
        }
    }

    /// What one query of the core for the widest radius of a frame works out.
    fn one_query(game: &Game) -> u64 {
        let one = worked(game, || {
            command::Core::nearby(game, DEHYDRATE).unwrap();
        });
        assert!(one > 0, "no resident is worked out, so nothing is counted");
        one
    }

    #[test]
    fn whatever_was_asked_first_every_radius_is_answered_as_by_the_core() {
        for (place, mut game) in [
            ("at the start", game()),
            ("in a settlement", game_in_a_settlement()),
        ] {
            for first in RADII {
                // Changes nothing that is near.
                game.jump();
                _ = game.nearby(first);
                assert_answers_as_the_core(&game, &format!("{place}, after {first}"));
            }
        }
    }

    #[test]
    fn a_step_forgets_the_answer() {
        let mut game = game();
        let item = take(&mut game);
        // An item in the air is elsewhere after each step.
        game.throw(item, 0.0, 1.0).unwrap();
        assert_forgotten(&mut game, "a step", |game| {
            game.step().unwrap();
        });
    }

    #[test]
    fn a_command_forgets_the_answer() {
        let mut game = game();
        assert_forgotten(&mut game, "a command", |game| {
            take(game);
        });
    }

    /// The binding makes a new `Game` for a load, so a kept answer can meet the loaded game only
    /// if that is put in place of the core's game.
    #[test]
    fn a_load_in_place_forgets_the_answer() {
        let mut game = game();
        let save = game.save().unwrap();
        take(&mut game);
        assert_forgotten(&mut game, "a load", |game| {
            **game = command::Core::load(demo(), &save).unwrap().0;
        });
    }

    /// As for a load.
    #[test]
    fn a_new_game_in_place_forgets_the_answer() {
        let mut game = game();
        assert_forgotten(&mut game, "a new game", |game| {
            **game = new_game(demo(), 8);
        });
    }

    #[test]
    fn the_questions_of_a_frame_are_one_query_of_the_core() {
        let mut game = game_in_a_settlement();
        let one = one_query(&game);
        game.jump();
        assert_eq!(worked(&game, || frame(&game)), one);
        // Until the game changes, also in a later frame.
        assert_eq!(worked(&game, || frame(&game)), 0);
    }

    #[test]
    fn a_very_wide_question_does_not_widen_the_later_ones() {
        let mut game = game_in_a_settlement();
        let one = one_query(&game);
        let wide = worked(&game, || {
            game.nearby(10_000.0).unwrap();
        });
        assert!(wide > one, "{wide} {one}");
        game.jump();
        assert_eq!(worked(&game, || frame(&game)), one);
    }

    #[test]
    fn a_narrow_question_is_answered_where_the_wide_one_is_refused() {
        let game = game_of_small_regions();
        assert!(command::Core::nearby(&game, DEHYDRATE).is_err());
        assert!(!command::Core::nearby(&game, 200.0).unwrap().is_empty());
        // Twice: also once it is known that the wide one is refused.
        assert_answers_as_the_core(&game, "the first time");
        assert_answers_as_the_core(&game, "the second time");
    }

    /// Each answer of the core has its own list of modules, so one list is one answer.
    #[test]
    fn the_ship_is_asked_of_the_core_once_until_the_game_changes() {
        let mut game = game();
        let (first, second) = (game.ship(), game.ship());
        let modules = |ship: &Option<ShipState>| ship.as_ref().unwrap().modules.as_ptr();
        assert_eq!(
            modules(first.as_ref().unwrap()),
            modules(second.as_ref().unwrap())
        );
        let stands = command::Core::ship(&game).unwrap().unwrap();
        let to = stands.position.clone();
        game.command(Command::Teleport { to }).unwrap();
        game.ship().unwrap();
        game.command(Command::TakeOff).unwrap();
        let flown = command::Core::ship(&game).unwrap();
        assert_ne!(flown.as_ref().unwrap().site, stands.site);
        assert_eq!(game.ship().ok(), Some(&flown));
    }

    /// If the client asks wider than this, a frame is two queries of the core again.
    #[test]
    fn the_kept_radius_is_the_dehydrate_of_the_client() {
        let script = include_str!("../../../godot/main.gd");
        let line = format!("\nconst DEHYDRATE := {DEHYDRATE:?}\n");
        assert!(script.contains(&line));
    }
}
