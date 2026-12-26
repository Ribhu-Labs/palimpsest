//! The core in Godot: a class `Core`, which is one game. Every method calls the core and
//! converts values, and no game state is kept outside the core (AGENTS.md, rule 2;
//! `docs/adr/0015-godot-binding-and-headless-tests.md`). `save` and `load` also write and read
//! the file of a save, and `read_narrator` sets the HTTP provider. It is tested in Godot,
//! `godot/tests/`, and which provider `read_narrator` sets by the tests in this file.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    str::FromStr,
};

use godot::prelude::*;
use palimpsest_core::{
    clock::GameTime,
    command::{self, Command},
    fact::{FactKind, MacroFact, PlayerFact, Position},
    frame::Frame,
    generators::SiteKind,
    lookup::{Entity, EntityKind, LookupError},
    narrator::FakeProvider,
    path_id::PathId,
    record::RecordType,
    region::Region,
    save::MOST_BYTES,
    setting::Setting,
    sky,
};
use palimpsest_narrator_http::{Config, HttpProvider};

struct Palimpsest;

#[gdextension]
unsafe impl ExtensionLibrary for Palimpsest {}

/// One game. A command answers with `ok` if it was done, and else with the reason why not,
/// and then it changed nothing. An empty answer means that the call itself failed: gdext
/// caught a panic.
///
/// A query that cannot always answer gives a `Variant`: its answer, or a `String` that says why
/// there is none; after a panic it is `null`. An empty answer of `region` or `ground` is no
/// fault: each says when. A place in the world of Godot is a `Vector3` from an *origin*, which
/// is three coordinates of a place on the player's body: +X is east, +Y is up and -Z is north,
/// in the middle of the region that the origin is in
/// (`docs/adr/0016-client-rendering-and-floating-origin.md`, D2).
#[derive(GodotClass)]
#[class(no_init)]
struct Core {
    game: command::Core,
    differences: i64,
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
        answer(game.map(|game| {
            Gd::from_object(Self {
                game,
                differences: 0,
            })
        }))
    }

    /// The game of a save, or, if it does not load, a `String` that says why. It worked only if
    /// the result `is Core`: after a panic that gdext caught it is `null` (ADR 0015, D8).
    /// `setting` and `path` are paths of the operating system. Of what the core reports
    /// of a changed world only `differences` is kept.
    #[func]
    fn load(setting: GString, path: GString) -> Variant {
        let game = Setting::load(Path::new(&setting.to_string()))
            .map_err(|problems| problems.to_string())
            .and_then(|setting| {
                let bytes = read(&path.to_string())
                    .map_err(|error| format!("the save was not read: {error}"))?;
                command::Core::load(setting, &bytes).map_err(|error| error.to_string())
            });
        answer(game.map(|(game, report)| {
            Gd::from_object(Self {
                game,
                differences: report.differences.len() as i64,
            })
        }))
    }

    /// How many differences between the save and the world the load that made this game found, and 0
    /// for a new game. What they are is not given: their names are texts of the save.
    #[func]
    fn differences(&self) -> i64 {
        self.differences
    }

    /// Writes a save of this game to a file, in place of what is there, and makes its directory if
    /// it is missing. It answers as a command does, but it is none and logs no fact. If it does not
    /// work, an older save there is as it was. `path` is a path of the operating system.
    #[func]
    fn save(&self, path: GString) -> GString {
        let bytes = self.game.save().map_err(|error| error.to_string());
        said(bytes.and_then(|bytes| {
            write(&path.to_string(), &bytes)
                .map_err(|error| format!("the save was not written: {error}"))
        }))
    }

    /// The directories of the packs of the setting, in load order, as paths of the operating
    /// system. The client looks for its pieces there: the core knows nothing of them.
    #[func]
    fn pack_directories(&self) -> PackedStringArray {
        let setting = self.game.setting();
        let ids = setting.packs().iter().map(|pack| &pack.manifest.id);
        let directories = ids.filter_map(|id| setting.directory(id));
        directories
            .map(|path| GString::from(&*path.to_string_lossy()))
            .collect()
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
        self.near(radius, &origin, |_| true)
    }

    /// The items that the player can reach, in the form of `nearby`.
    #[func]
    fn in_reach(&self, origin: PackedFloat64Array) -> Variant {
        self.near(command::REACH, &origin, |entity| {
            matches!(entity.kind, EntityKind::Item(_))
        })
    }

    /// The items that the player carries, in the order of the IDs: an `Array[Dictionary]`. Each
    /// has the path ID `id` and the `kind`.
    #[func]
    fn carried(&self) -> Variant {
        let carried = self.game.contents(&self.game.player().id);
        answer(carried.map(|items| {
            let items = items.iter().map(|item| {
                vdict! { "id" => item.id.as_str(), "kind" => kind(&item.kind).as_str() }
            });
            items.collect::<Array<VarDictionary>>()
        }))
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

    /// The markets that have the centre of their site within `radius` metres of the player, in the
    /// order of the IDs of the sites: an `Array[Dictionary]`. Each has the path ID `id`, the `name`
    /// of its site, the `good`, the `stock` and the `price`. Near is not at: the core decides where a
    /// consult can be.
    #[func]
    fn markets_near(&self, radius: f64) -> Variant {
        let setting = self.game.setting();
        let markets = || setting.records(RecordType::Market).map(|(id, _)| id);
        answer(self.game.nearby(radius).map(|near| {
            let sites = near
                .iter()
                .filter(|it| matches!(it.kind, EntityKind::Site(_)));
            let near = sites
                .flat_map(|site| markets().filter(|id| site_of(id) == site.id.as_str()))
                .filter_map(|id| Some((id, self.game.market(&id.parse().ok()?)?)));
            let near = near.map(|(id, market)| {
                vdict! {
                    "id" => id,
                    "name" => self.name(RecordType::Site, site_of(id)),
                    "good" => market.good.as_str(),
                    "stock" => market.stock,
                    "price" => market.price,
                }
            });
            near.collect::<Array<VarDictionary>>()
        }))
    }

    /// The names of the anomalies that the player can use where they are, in the order of the IDs: a
    /// `PackedStringArray`.
    #[func]
    fn anomalies_in_reach(&self) -> Variant {
        answer(self.game.nearby(command::ANOMALY_REACH).map(|near| {
            let is_anomaly = |it: &&Entity| matches!(it.kind, EntityKind::Site(SiteKind::Anomaly));
            let names = near
                .iter()
                .filter(is_anomaly)
                .map(|site| self.name(RecordType::Site, site.id.as_str()));
            names.map(GString::from).collect::<PackedStringArray>()
        }))
    }

    /// Where the player can go in the realm that they are in, an `Array[Dictionary]`: first the bodies
    /// that have regions, then the authored sites, both in the order of the IDs. Each has the `name`
    /// and what `teleport` takes, `body` and `position`. A body has no place of its own, so this is
    /// one on its ground at the equator, far from the poles (ADR 0016, M4).
    #[func]
    fn destinations(&self) -> Variant {
        let places = self.places().map_err(|error| error.to_string());
        answer(places.map(|places| {
            let places = places.iter().map(|(name, place)| {
                vdict! {
                    "name" => *name,
                    "body" => place.body.as_str(),
                    "position" => &PackedFloat64Array::from(place.coordinates),
                }
            });
            places.collect::<Array<VarDictionary>>()
        }))
    }

    /// The last news of a market: a `Dictionary` with the path ID `market`, the `name` of its site,
    /// and whether the consult is still `open`. If it is not, the `text` is what the player was
    /// told, and the `source` is `narrator` or `fallback`; else both are empty. The whole is empty
    /// if the player never asked. It is read from the fact log, so a load has it too.
    #[func]
    fn news(&self) -> VarDictionary {
        // shortcut: a game with no consult reads the whole log each time, until the log is so long
        // that a frame feels it. Then the core has to say which fact it was.
        for fact in self.game.facts().iter().rev() {
            let (market, source, text) = match fact.kind() {
                FactKind::Player(PlayerFact::Consulted { market }) => (market, "", ""),
                FactKind::Macro(MacroFact::NarratorShift(accepted)) => {
                    let shift = accepted.shift();
                    (&shift.market, "narrator", shift.text.as_str())
                }
                FactKind::Macro(MacroFact::FallbackShift(shift)) => {
                    (&shift.market, "fallback", shift.text.as_str())
                }
                _ => continue,
            };
            return vdict! {
                "market" => market.as_str(),
                "name" => self.name(RecordType::Site, site_of(market.as_str())),
                "open" => source.is_empty(),
                "source" => source,
                "text" => text,
            };
        }
        VarDictionary::new()
    }

    /// Which way the player walks in the next steps, and how fast: `direction` has a part to the
    /// right and a part forward, as seen from `heading`. That is an angle in radians from north to
    /// east, along the axes of the region that the player is in. It stays until the next call.
    #[func]
    fn set_move_input(&mut self, direction: Vector2, heading: f64) {
        let direction = [direction.x, direction.y].map(f64::from);
        self.game.set_move_input(direction, heading);
    }

    /// In the next step that is not refused the player jumps, if they are on the ground then.
    #[func]
    fn jump(&mut self) {
        self.game.jump();
    }

    /// Takes one live step. It answers as a command does.
    #[func]
    fn step(&mut self) -> GString {
        said(self.game.step())
    }

    /// Lets a number of time units pass, at most 30 standard days in one call. A longer wait is
    /// refused, and the answer says why.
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

    /// Takes the item with this path ID, if the player can reach it.
    #[func]
    fn take(&mut self, item: GString) -> GString {
        self.act(path_id(&item).map(|item| Command::Take { item }))
    }

    /// Puts the item with this path ID, which the player carries, where the player is.
    // Rust keeps the name `drop` for itself.
    #[func(rename = drop)]
    fn drop_item(&mut self, item: GString) -> GString {
        self.act(path_id(&item).map(|item| Command::Drop { item }))
    }

    /// Goes through the anomaly that is in reach. Where there are more, it is the first by ID.
    #[func]
    fn use_anomaly(&mut self) -> GString {
        self.act(Ok(Command::UseAnomaly))
    }

    /// Asks for news at the market with this path ID. `news` has what comes of it, at once or after
    /// a `pump`, a step or a wait.
    #[func]
    fn consult(&mut self, market: GString) -> GString {
        self.act(path_id(&market).map(|market| Command::ConsultNarrator { market }))
    }

    /// Takes an answer of the narrator, if there is one. The client calls it in each frame: it never
    /// waits. It answers as a command does.
    #[func]
    fn pump(&mut self) -> GString {
        self.game.pump();
        "ok".into()
    }

    /// Sets the provider of `narrator.toml`, if that file is beside the setting. Without it the
    /// provider stays as it is: none after `new_game` and `load`, and then the fallback answers. It
    /// answers as a command does, but it is none. No session script calls it (ADR 0016, M6).
    #[func]
    fn read_narrator(&mut self, setting: GString) -> GString {
        said(read_narrator(
            &mut self.game,
            Path::new(&setting.to_string()),
        ))
    }

    /// Sets the recorded fake of the core, for a session. `transcript` is a path of the operating
    /// system. It answers as a command does, but it is none.
    #[func]
    fn set_recorded_narrator(&mut self, transcript: GString) -> GString {
        let text = fs::read_to_string(transcript.to_string()).map_err(|error| error.to_string());
        let fake = text.and_then(|text| {
            FakeProvider::from_transcript(&text).map_err(|error| error.to_string())
        });
        said(fake.map(|fake| self.game.set_provider(Some(Box::new(fake)))))
    }
}

impl Core {
    fn act(&mut self, command: Result<Command, String>) -> GString {
        said(command.and_then(|command| {
            let events = self.game.command(command);
            events.map_err(|error| error.to_string())
        }))
    }

    fn near(
        &self,
        radius: f64,
        origin: &PackedFloat64Array,
        wanted: impl Fn(&Entity) -> bool,
    ) -> Variant {
        answer(self.view(origin).and_then(|view| {
            let near = self.game.nearby(radius);
            let near = near.map_err(|error| error.to_string())?;
            let near = near.iter().filter(|entity| wanted(entity)).map(|entity| {
                vdict! {
                    "id" => entity.id.as_str(),
                    "kind" => kind(&entity.kind).as_str(),
                    "place" => view.place(entity.position.coordinates),
                }
            });
            Ok(near.collect::<Array<VarDictionary>>())
        }))
    }

    fn places(&self) -> Result<Vec<(&str, Position)>, LookupError> {
        let setting = self.game.setting();
        let here = realm_of(self.game.player().position.body.as_str());
        let ids = |of| {
            setting
                .records(of)
                .filter(|(id, _)| realm_of(id) == here)
                .map(|(id, _)| id)
        };
        let mut places = Vec::new();
        for id in ids(RecordType::Body) {
            let (Some(shape), Ok(body)) = (setting.body(id), id.parse()) else {
                continue;
            };
            let coordinates = [shape.radius, 0.0, 0.0];
            if let Some(ground) = self.game.ground(&Position { body, coordinates })? {
                places.push((self.name(RecordType::Body, id), ground));
            }
        }
        for id in ids(RecordType::Site) {
            let Ok(path) = id.parse() else { continue };
            // A save that somebody edited can have an item with the ID of a site.
            if let Some(site) = self.game.entity(&path)?
                && matches!(site.kind, EntityKind::Site(_))
            {
                places.push((self.name(RecordType::Site, id), site.position));
            }
        }
        Ok(places)
    }

    /// The name that a pack gives, or the ID if none does.
    fn name<'a>(&'a self, of: RecordType, id: &'a str) -> &'a str {
        let record = self.game.setting().record(of, id);
        let name = record.and_then(|record| record.get("name")?.as_str());
        name.unwrap_or(id)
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

/// Writes a file beside it first, so that `path` has the old bytes or all of the new ones.
fn write(path: &str, bytes: &[u8]) -> io::Result<()> {
    if let Some(directory) = Path::new(path).parent() {
        fs::create_dir_all(directory)?;
    }
    let new = format!("{path}.new");
    let mut file = File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(new, path)
}

/// No more than the core needs to see that it is too long: anyone can have written the file.
fn read(path: &str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let most = MOST_BYTES as u64 + 1;
    File::open(path)?.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// `Core::read_narrator` with no Godot type, so that a test can call it (ADR 0015, D7).
fn read_narrator(game: &mut command::Core, setting: &Path) -> Result<(), String> {
    let file = setting.with_file_name("narrator.toml");
    if !file.exists() {
        return Ok(());
    }
    let config = Config::load(&file)?;
    let provider = HttpProvider::new(config).map_err(|error| error.to_string())?;
    game.set_provider(Some(Box::new(provider)));
    Ok(())
}

/// `ok`, or why it was not done. The events do not reach Godot (ADR 0015, D8).
fn said<T>(done: Result<T, impl ToString>) -> GString {
    done.map_or_else(|why| GString::from(&why.to_string()), |_| "ok".into())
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
        EntityKind::Resident => "resident".to_owned(),
        // A kind that the core gains later is shown too, as a plain box (`godot/kit.gd`).
        _ => "other".to_owned(),
    }
}

/// The site of a market, which is directly under it.
fn site_of(market: &str) -> &str {
    market.rsplit_once('/').map_or("", |(site, _)| site)
}

/// The first name in the path of anything in the world.
fn realm_of(id: &str) -> Option<&str> {
    id.split('/').nth(1)
}

fn place(body: &GString, position: &PackedFloat64Array) -> Result<Position, String> {
    Ok(Position {
        body: path_id(body)?,
        coordinates: coordinates(position)?,
    })
}

fn path_id(text: &GString) -> Result<PathId, String> {
    PathId::from_str(&text.to_string()).map_err(|error| error.to_string())
}

fn coordinates(position: &PackedFloat64Array) -> Result<[f64; 3], String> {
    let numbers = position.as_slice();
    let three = numbers.try_into();
    three.map_err(|_| format!("a position has three coordinates, not {}", numbers.len()))
}

/// Which provider the game of a setting gets. A test here names no Godot type and sends no request
/// (ADR 0015, D7).
#[cfg(test)]
mod tests {
    use std::{
        env,
        net::TcpListener,
        process,
        sync::{Mutex, PoisonError},
        thread,
        time::{Duration, Instant},
    };

    use super::*;

    /// The threads of the process are counted, so one test at a time.
    static TURN: Mutex<()> = Mutex::new(());

    /// How many threads of a provider there are. A new thread has the name of the one that made it
    /// until it takes its own, so one with the name of this thread counts too.
    fn provider_threads() -> usize {
        let own = fs::read_to_string("/proc/thread-self/comm").unwrap();
        let threads = fs::read_dir("/proc/self/task").unwrap();
        // A thread can end meanwhile, and then it has no name.
        let names =
            threads.filter_map(|it| fs::read_to_string(it.unwrap().path().join("comm")).ok());
        names
            .filter(|name| name == "narrator\n" || *name == own)
            .count()
            - 1
    }

    /// What `read_narrator` says for a new game with this file beside the setting, and how many
    /// threads of a provider the game has then.
    fn read(narrator: Option<&str>) -> (Result<(), String>, usize) {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let demo = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../godot/tests/fixtures/setting.toml"
        );
        let mut game = command::Core::new_game(Setting::load(Path::new(demo)).unwrap(), 1).unwrap();
        let directory = env::temp_dir().join(format!("palimpsest-godot-{}", process::id()));
        fs::create_dir(&directory).unwrap();
        if let Some(text) = narrator {
            fs::write(directory.join("narrator.toml"), text).unwrap();
        }
        let said = read_narrator(&mut game, &directory.join("setting.toml"));
        fs::remove_dir_all(&directory).unwrap();
        // The thread of a provider that was dropped and not set is still there for a moment. On a
        // machine too slow for this time the test can miss that; it is never red for it.
        wait_for_no_thread(Duration::from_millis(500));
        let threads = provider_threads();
        drop(game);
        wait_for_no_thread(Duration::from_secs(30));
        assert_eq!(provider_threads(), 0, "after the game is dropped");
        (said, threads)
    }

    fn wait_for_no_thread(most: Duration) {
        let start = Instant::now();
        while provider_threads() > 0 && start.elapsed() < most {
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn with_a_file_the_game_gets_the_http_provider_and_nothing_is_sent() {
        let endpoint = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = endpoint.local_addr().unwrap();
        let file = format!("endpoint = \"http://{address}/v1\"\n");
        assert_eq!(read(Some(&file)), (Ok(()), 1));
        endpoint.set_nonblocking(true).unwrap();
        let came = endpoint.accept().map_err(|error| error.kind());
        assert_eq!(came.unwrap_err(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn without_a_file_the_game_gets_no_provider() {
        assert_eq!(read(None), (Ok(()), 0));
    }

    #[test]
    fn beside_a_broken_file_the_game_gets_no_provider_and_the_reason_is_given() {
        let (said, threads) = read(Some("endpoint = 5\n"));
        let why = said.unwrap_err();
        assert!(why.contains("narrator.toml: line 1: endpoint"), "{why}");
        assert_eq!(threads, 0);
    }
}
