//! A setting: the content packs of one game, merged in load order
//! (`docs/adr/0004-content-pack-format.md`).

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    num::NonZeroU32,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use serde::Deserialize;
use toml::Value;

use crate::{
    celestial::{Orbit, Rotation},
    clock::GameTime,
    combat::{UNARMED, Weapon},
    environment::Environment,
    fact::Position,
    galaxy_map::{LIGHT_YEAR, light_years},
    generators::{
        self, Behaviour, BiomeKind, BodyPlan, Building, Cell, Content, Diet, GalaxyParams,
        GenerateError, GeneratorSet, LineParams, MOST_PORTS, Params, PortParams, RegionParams,
        ResidentParams, Site, SiteKind, SiteParams, Species, SpeciesParams, SystemParams,
        TerrainParams,
    },
    life::HARMS,
    lookup::is_step,
    pack::{
        MOST_TEXT, NewText, Pack, PackRecord, Problem, Problems, RecordKey, read_text, record_name,
        with_large_stack,
    },
    path_id::{Layer, PathId},
    record::{Kind, RecordType, SITE_KINDS},
    region::Region,
    ship::{fuel_capacity, jump_range, reach},
    transport::{LINE_KINDS, Line, MOST_VEHICLES},
};

/// The content of a setting's file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingFile {
    id: String,
    /// Directories, relative to the file.
    packs: Vec<String>,
}

/// The most steps of `parent` from a body to one without a parent.
pub const MOST_PARENTS: usize = 8;

/// The furthest that the drive of a module kind reaches, in light years.
pub const MOST_JUMP_RANGE: f64 = 100.0;

/// The loader looks for a neighbour of the starting system in the cells this far from it along
/// each side of the lattice.
/// shortcut: where the generated neighbours in these cells are all replaced by systems without a
/// body, and no system of the packs is near enough, the start is refused, though a cell further out
/// could be in reach; look further if a setting needs that.
const FIRST_JUMP_CELLS: u32 = 8;

/// The ship of a setting, as the packs together give it.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredShip {
    pub id: PathId,
    pub name: String,
    /// The authored site where it stands at the start.
    pub site: PathId,
    /// Where it stands there, as for a building.
    pub position: [f64; 2],
    /// Of the hull, in kg.
    pub mass: f64,
    pub bays: u32,
    /// The IDs of its module kinds, in the order of the bays.
    pub modules: Vec<String>,
}

/// What a module of a ship is, as the packs together give it. The units are those of its
/// fields, in `record.rs`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleKind {
    pub name: String,
    pub role: String,
    pub mass: f64,
    pub price: u32,
    pub size: [u32; 3],
    pub joins: Vec<String>,
    pub thrust: Option<f64>,
    pub fuel_capacity: Option<u32>,
    pub jump_range: Option<f64>,
}

/// One game: the authored layer of its world. `==` also compares the directory of each
/// pack, as the path that was formed for it ([`Setting::directory`]), and the text of its
/// files by its hash, but not the path of the setting's file.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    id: String,
    packs: Vec<Pack>,
    /// Where each pack was read from, by its ID.
    directories: BTreeMap<String, PathBuf>,
    /// The content hash of each pack, by its ID.
    hashes: BTreeMap<String, String>,
    records: BTreeMap<RecordKey, Record>,
    params: GeneratorParams,
}

/// The parameters of the generators: what the packs set, and the defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GeneratorParams {
    pub galaxy: GalaxyParams,
    pub port: PortParams,
    pub line: LineParams,
    pub region: RegionParams,
    pub resident: ResidentParams,
    pub site: SiteParams,
    pub species: SpeciesParams,
    pub system: SystemParams,
    pub terrain: TerrainParams,
}

/// A record as all packs together give it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record(BTreeMap<String, Field>);

#[derive(Clone, Debug, PartialEq)]
struct Field {
    value: Value,
    /// The IDs of the packs that set it, in load order. The last one gave the value. All
    /// fields that a pack sets share the text of its ID.
    packs: Vec<Arc<str>>,
}

impl Record {
    /// The value of a field. In a table its path is `<table>.<field>`.
    pub fn get(&self, path: &str) -> Option<&Value> {
        self.0.get(path).map(|field| &field.value)
    }

    pub(crate) fn float(&self, path: &str) -> Option<f64> {
        self.get(path)?.as_float()
    }

    /// The value of a field that is a list of `N` floats.
    pub(crate) fn floats<const N: usize>(&self, path: &str) -> Option<[f64; N]> {
        let list = self.get(path)?.as_array()?;
        let floats: Option<Vec<f64>> = list.iter().map(Value::as_float).collect();
        floats?.try_into().ok()
    }

    pub(crate) fn integer(&self, path: &str) -> Option<u32> {
        self.get(path)?.as_integer()?.try_into().ok()
    }

    /// The value of a field that is a list of strings.
    pub(crate) fn strings(&self, path: &str) -> Option<Vec<String>> {
        let list = self.get(path)?.as_array()?.iter();
        list.map(|value| value.as_str().map(str::to_owned))
            .collect()
    }
}

/// One line of the conflict report: where the value of a field comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldSource<'a> {
    pub record_type: RecordType,
    pub id: &'a str,
    pub field: &'a str,
    /// The pack that set the value.
    pub pack: &'a str,
    /// The packs whose value it replaced, in load order.
    pub overrode: &'a [Arc<str>],
}

impl Setting {
    /// Reads the setting's file and its packs, or reports what is wrong with them. The
    /// setting's file has to be a regular file or a link to one.
    pub fn load(path: &Path) -> Result<Self, Problems> {
        Self::read(path, None)
    }

    /// What [`Setting::load`] gives if a record file has this text. It writes nothing, so
    /// an editor can check a change before it writes it. `pack` is the ID of a pack of the
    /// setting, and `file` one of its record files, as [`PackRecord::file`] has it, such as
    /// `records/places.toml`.
    ///
    /// If the setting has no such pack or file, that is the first problem of the report,
    /// except when the setting's own file cannot be read or parsed: then the report is that
    /// of [`Setting::load`]. The file on disk must still be a regular file that opens, but
    /// what is in it is not read: `text` counts towards the 1 MiB of the pack in place of it.
    /// The reasons are in `docs/adr/0004-content-pack-format.md`, "What the editors use".
    pub fn load_with_text(
        path: &Path,
        pack: &str,
        file: &str,
        text: &str,
    ) -> Result<Self, Problems> {
        let mut new = NewText {
            pack,
            file,
            text,
            found: false,
        };
        Self::read(path, Some(&mut new))
    }

    fn read(path: &Path, mut new: Option<&mut NewText>) -> Result<Self, Problems> {
        let at = Problem {
            file: Some(path.display().to_string()),
            ..Problem::default()
        };
        // Opening a FIFO to read it waits for a writer, if it has none. `metadata` follows a link.
        let text = fs::metadata(path).and_then(|found| {
            if !found.is_file() {
                return Err(io::Error::other("is not a regular file"));
            }
            read_text(fs::File::open(path)?, &mut { MOST_TEXT })
        });
        let text = text.map_err(|error| error.to_string());
        let file = text.and_then(|text| {
            with_large_stack(|| toml::from_str(&text))
                .map_err(|error| format!("cannot start a thread to read it: {error}"))?
                .map_err(|error| no_setting(&text, &error))
        });
        let SettingFile { id, packs: names } =
            file.map_err(|message| Problems(vec![at.with(None, message)]))?;

        let mut problems = Problems::default();
        if let Err(message) = Kind::PlainName.check(&id.clone().into()) {
            problems.push(at.with(Some("id"), message));
        }
        let mut packs: Vec<Pack> = Vec::new();
        let (mut directories, mut hashes) = (BTreeMap::new(), BTreeMap::new());
        for name in names {
            let start = Path::new(&name).components().next();
            if let Some(Component::Prefix(_) | Component::RootDir) = start {
                let message = format!("must be relative to the setting's file, not {name}");
                problems.push(at.with(Some("packs"), message));
                continue;
            }
            let dir = path.parent().unwrap_or(Path::new("")).join(&name);
            match Pack::read(&dir, &name, new.as_deref_mut()) {
                Err(Problems(more)) => more.into_iter().for_each(|p| problems.push(p)),
                Ok((pack, _)) if packs.iter().any(|p| p.manifest.id == pack.manifest.id) => {
                    let at = Problem {
                        pack: Some(pack.manifest.id),
                        ..at.clone()
                    };
                    problems.push(at.with(Some("packs"), "the setting has this pack twice"));
                }
                Ok((pack, hash)) => {
                    hashes.insert(pack.manifest.id.clone(), hash);
                    directories.insert(pack.manifest.id.clone(), dir);
                    packs.push(pack);
                }
            }
        }
        if let Some(new) = new.filter(|new| !new.found) {
            let refused = Problem {
                pack: Some(new.pack.to_owned()),
                file: Some(new.file.to_owned()),
                message: "the setting has no such pack, or the pack no such record file".into(),
                ..Problem::default()
            };
            // First, so that a full report has it too.
            problems.0.insert(0, refused);
            problems.0.truncate(Problems::MOST);
        }
        let packs = in_load_order(problems.or(packs)?)?;
        let records = merge(&packs);
        let params = generator_params(&records);
        let setting = Self {
            id,
            packs,
            directories,
            hashes,
            records,
            params,
        };
        setting.incomplete().or(())?;
        setting.unusable().or(setting)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// In load order.
    pub fn packs(&self) -> &[Pack] {
        &self.packs
    }

    /// The directory that the pack with this ID was read from: that of the setting's file
    /// joined with the entry of the pack in it. Links and `..` are left as they are.
    pub fn directory(&self, pack: &str) -> Option<&Path> {
        self.directories.get(pack).map(PathBuf::as_path)
    }

    /// The content hash of the pack with this ID: of the bytes of the files that were read,
    /// `pack.toml` and the record files, and their names. With [`Setting::load_with_text`]
    /// it is of that text for that file.
    pub fn content_hash(&self, pack: &str) -> Option<&str> {
        self.hashes.get(pack).map(String::as_str)
    }

    /// The records of a type with their IDs, in the order of the IDs.
    pub fn records(&self, record_type: RecordType) -> impl Iterator<Item = (&str, &Record)> {
        let of_type = move |((found, _), _): &(&RecordKey, _)| *found == record_type;
        let records = self.records.iter().filter(of_type);
        records.map(|((_, id), record)| (id.as_str(), record))
    }

    pub fn record(&self, record_type: RecordType, id: &str) -> Option<&Record> {
        self.records.get(&(record_type, id.to_owned()))
    }

    /// Which pack set each field of each record, in the order of the records.
    pub fn conflict_report(&self) -> Vec<FieldSource<'_>> {
        let sources = self.records.iter().flat_map(|((record_type, id), record)| {
            record.0.iter().filter_map(move |(path, field)| {
                let (pack, overrode) = field.packs.split_last()?;
                Some(FieldSource {
                    record_type: *record_type,
                    id,
                    field: path,
                    pack,
                    overrode,
                })
            })
        });
        sources.collect()
    }

    /// The generators' parameters. The kinds of item that `site` picks from are the
    /// `item_kind` records that protect against nothing and have no `damage`.
    pub fn generator_params(&self) -> &GeneratorParams {
        &self.params
    }

    /// What the generators need to know of a body, if it is in the setting and has
    /// regions.
    pub fn body(&self, id: &str) -> Option<generators::Body> {
        let record = self.record(RecordType::Body, id)?;
        Some(generators::Body {
            radius: record.float("radius")?,
            region_grid: NonZeroU32::new(record.integer("region_grid")?)?,
        })
    }

    /// How many cells of generated systems the realm has along each side, if packs give it any.
    pub fn system_grid(&self, realm: &str) -> Option<NonZeroU32> {
        let record = self.record(RecordType::Realm, realm)?;
        NonZeroU32::new(record.integer("system_grid")?)
    }

    /// The realm, its grid and the cell of the path `<realm>/<slot>`, if the realm has that cell.
    pub(crate) fn cell_at(&self, path: &str) -> Option<(PathId, NonZeroU32, Cell)> {
        let (realm, slot) = path.split_once('/')?;
        let realm = PathId::new(Layer::Auth, realm).ok()?;
        let grid = self.system_grid(realm.as_str())?;
        Some((realm, grid, Cell::from_slot(slot, grid)?))
    }

    /// Whether packs give the system with this ID a body that a ship can jump to, which is one
    /// with a gravity.
    pub(crate) fn has_goal(&self, system: &str) -> bool {
        let prefix = format!("{system}/");
        let mut bodies = self.records(RecordType::Body);
        bodies.any(|(id, body)| id.starts_with(&prefix) && body.float("gm").is_some())
    }

    /// The environment of a body, if packs give it one.
    pub(crate) fn environment(&self, body: &str) -> Option<Environment> {
        let record = self.record(RecordType::Body, body)?;
        // All or none: `incomplete` checks it.
        Some(Environment {
            pressure: record.float("environment.pressure")?,
            oxygen: record.float("environment.oxygen")?,
            temperature: record.float("environment.temperature")?,
            radiation: record.float("environment.radiation")?,
            toxicity: record.float("environment.toxicity")?,
        })
    }

    /// The environment of a body that can have wildlife: one with an environment and with
    /// regions, so that it has ground.
    pub fn habitat(&self, body: &str) -> Option<Environment> {
        self.body(body)?;
        self.environment(body)
    }

    /// The authored species of a body, in the order of their IDs.
    pub(crate) fn authored_species(&self, body: &PathId) -> impl Iterator<Item = Species> {
        let prefix = format!("{body}/");
        let records = self.records(RecordType::Species);
        let under = records.filter(move |(id, _)| id.starts_with(&prefix));
        under.map(|(id, record)| species(id, record).expect("checked when the setting loaded"))
    }

    /// The sites of a region, in the order of their paths: the generated ones, and in
    /// place of them the authored ones at their paths. There is nothing generated in
    /// an authored site. `None` if the setting has no such body with regions.
    pub fn sites(
        &self,
        generators: &GeneratorSet,
        world_seed: u64,
        body: &PathId,
        region: Region,
    ) -> Result<Option<Vec<Site>>, GenerateError> {
        let Some(surface) = self.body(body.as_str()) else {
            return Ok(None);
        };
        let chances = self.params.region.clone();
        self.sites_on(generators, world_seed, body, surface, chances, region)
            .map(Some)
    }

    /// [`Setting::sites`] of a body with these regions and with these chances of `region`,
    /// whoever made it.
    pub(crate) fn sites_on(
        &self,
        generators: &GeneratorSet,
        world_seed: u64,
        body: &PathId,
        surface: generators::Body,
        chances: RegionParams,
        region: Region,
    ) -> Result<Vec<Site>, GenerateError> {
        let params = Params::Region {
            body: surface,
            params: chances,
        };
        let parent = body.child(&region.slot())?;
        let Content::Region(mut sites) = generators.generate(world_seed, &parent, &params)? else {
            unreachable!("the region generator makes sites");
        };
        // shortcut: this reads every authored site, so index them by region when a
        // setting has thousands.
        let prefix = format!("{body}/{}/", region.slot());
        let authored = self.records(RecordType::Site).map(|(id, _)| id);
        for id in authored.filter(|id| id.starts_with(&prefix)) {
            let site = self.site(id).expect("checked when the setting loaded");
            sites.retain(|generated| generated.id.path() != site.id.path());
            sites.push(site);
        }
        sites.sort_by(|a, b| a.id.path().cmp(b.id.path()));
        Ok(sites)
    }

    /// The buildings that the generator makes in the generated site `site` of this kind, with
    /// the parameters of the setting. The game has these there, and the residents of a settlement
    /// get them. Whether the world has such a site is not looked up.
    pub fn buildings(
        &self,
        generators: &GeneratorSet,
        world_seed: u64,
        site: &PathId,
        kind: SiteKind,
    ) -> Result<Vec<Building>, GenerateError> {
        let params = Params::Site {
            kind,
            params: self.params.site.clone(),
        };
        let Content::Site(buildings) = generators.generate(world_seed, site, &params)? else {
            unreachable!("the site generator makes buildings");
        };
        Ok(buildings)
    }

    /// The ship, if a pack has one.
    pub fn ship(&self) -> Option<AuthoredShip> {
        let (id, record) = self.records(RecordType::Ship).next()?;
        Some(AuthoredShip {
            id: id.parse().ok()?,
            name: record.get("name")?.as_str()?.to_owned(),
            site: record.get("site")?.as_str()?.parse().ok()?,
            position: record.floats("position")?,
            mass: record.float("mass")?,
            bays: record.integer("bays")?,
            modules: record.strings("modules")?,
        })
    }

    /// The module kind with this ID, if a pack has it.
    pub fn module_kind(&self, id: &str) -> Option<ModuleKind> {
        let record = self.record(RecordType::ModuleKind, id)?;
        let size = record.get("size")?.as_array()?.iter();
        let size: Option<Vec<u32>> = size.map(|x| x.as_integer()?.try_into().ok()).collect();
        Some(ModuleKind {
            name: record.get("name")?.as_str()?.to_owned(),
            role: record.get("role")?.as_str()?.to_owned(),
            mass: record.float("mass")?,
            price: record.integer("price")?,
            size: size?.try_into().ok()?,
            joins: record.strings("joins")?,
            thrust: record.float("thrust"),
            fuel_capacity: record.integer("fuel_capacity"),
            jump_range: record.float("jump_range"),
        })
    }

    /// What a use of an item of this kind gives, as the fields `feeds`, `waters` and `heals` of
    /// its record. A kind that no pack has gives nothing.
    pub(crate) fn use_of(&self, item_kind: &str) -> (bool, bool, u32) {
        let record = self.record(RecordType::ItemKind, item_kind);
        let is = |path| record.and_then(|record| record.get(path)?.as_bool()) == Some(true);
        let heals = record.and_then(|record| record.integer("heals"));
        (is("feeds"), is("waters"), heals.unwrap_or(0))
    }

    /// The weapon that an item of this kind is, if its record gives it a `damage` (ADR 0022,
    /// C2).
    pub(crate) fn weapon(&self, item_kind: &str) -> Option<Weapon> {
        let record = self.record(RecordType::ItemKind, item_kind)?;
        Some(Weapon {
            damage: record.integer("damage")?,
            reach: record.float("reach").unwrap_or(UNARMED.reach),
            ranged: record.get("ranged").and_then(Value::as_bool) == Some(true),
        })
    }

    /// Against which of the harms a carried item of this kind protects, as the field `protects`
    /// of its record. A kind that no pack has protects against none.
    pub(crate) fn protects(&self, item_kind: &str) -> [bool; 4] {
        let record = self.record(RecordType::ItemKind, item_kind);
        let list = record.and_then(|record| record.get("protects")?.as_array());
        HARMS.map(|harm| {
            list.is_some_and(|list| list.iter().any(|name| name.as_str() == Some(harm)))
        })
    }

    /// The line with this ID, if a pack has it.
    pub(crate) fn line(&self, id: &str) -> Option<Line> {
        let record = self.record(RecordType::Line, id)?;
        let kind = record.get("kind")?.as_str()?;
        let stops = record.strings("stops")?.into_iter();
        let stops: Option<Vec<PathId>> = stops.map(|stop| stop.parse().ok()).collect();
        Some(Line {
            id: id.parse().ok()?,
            name: record.get("name")?.as_str()?.to_owned(),
            kind: LINE_KINDS.into_iter().find(|k| k.name() == kind)?,
            stops: stops?,
            minutes: record.integer("minutes")?,
            vehicles: record.integer("vehicles")?,
            capacity: record.integer("capacity")?,
            fare: record.integer("fare")?,
        })
    }

    /// The player's ID and where the record puts the player, if a pack has one.
    pub(crate) fn player(&self) -> Option<(PathId, Position)> {
        let (id, record) = self.records(RecordType::Player).next()?;
        let start = Position {
            body: record.get("body")?.as_str()?.parse().ok()?,
            coordinates: record.floats("position")?,
        };
        Some((id.parse().ok()?, start))
    }

    /// What the player has at the start of a game, as their record says.
    pub(crate) fn start_money(&self) -> u32 {
        let record = self.records(RecordType::Player).next();
        record
            .and_then(|(_, record)| record.integer("money"))
            .unwrap_or(0)
    }

    /// The authored site with this ID, if it is in a region of a body.
    pub(crate) fn site(&self, id: &str) -> Option<Site> {
        let record = self.record(RecordType::Site, id)?;
        let (region, _) = id.rsplit_once('/')?;
        let (body, region) = region.rsplit_once('/')?;
        let grid = self.body(body)?.region_grid;
        let region = Region::from_slot(region, grid)?;
        let kind = record.get("kind")?.as_str()?;
        let part = record.floats("position")?;
        Some(Site {
            id: id.parse().ok()?,
            kind: SITE_KINDS.into_iter().find(|k| k.name() == kind)?,
            direction: region.direction(grid, part),
        })
    }

    /// A problem in a field of a merged record. It is in the pack that set the field,
    /// or else in the last pack that has the record.
    fn problem(&self, key: &RecordKey, field: &str, message: impl Into<String>) -> Problem {
        let record = self.records.get(key);
        let source = record.and_then(|record| record.0.get(field)?.packs.last());
        let at = self.packs.iter().rev().find_map(|pack| {
            let record = pack.records.get(key)?;
            let id = &pack.manifest.id;
            source
                .is_none_or(|source| **source == **id)
                .then_some((id, record))
        });
        let at = Problem {
            pack: at.map(|(id, _)| id.clone()),
            file: at.map(|(_, record)| record.file.clone()),
            record: Some(record_name(key.0, &key.1)),
            ..Problem::default()
        };
        at.with(Some(field), message)
    }

    /// What the merged records lack: a field, or another record that they name.
    fn incomplete(&self) -> Problems {
        let mut problems = Problems::default();
        // The bodies that another one orbits.
        let bodies = self.records(RecordType::Body).map(|(_, body)| body);
        let orbiting = bodies.filter(|body| body.0.keys().any(|path| path.starts_with("orbit.")));
        let orbited: BTreeSet<_> = orbiting
            .filter_map(|body| body.get("parent")?.as_str())
            .collect();
        let first_player = self.records(RecordType::Player).next().map(|(id, _)| id);
        let first_ship = self.records(RecordType::Ship).next().map(|(id, _)| id);
        for (key, record) in &self.records {
            let (record_type, id) = (key.0, &key.1);
            let mut add = |field: &str, message: String| {
                problems.push(self.problem(key, field, message));
            };
            for field in record_type.fields(id) {
                if field.required && record.get(field.path).is_none() {
                    add(field.path, "is missing, and no pack sets it".to_owned());
                }
            }
            if record_type == RecordType::Body {
                // A pack may set any part of a body, but its motion needs these together.
                let paths = record_type.field_paths(id);
                let table = |prefix| {
                    let fields = paths.iter().copied();
                    fields.filter(|p| p.starts_with(prefix)).collect::<Vec<_>>()
                };
                let orbit = table("orbit.");
                let has = |path: &&str| record.get(path).is_some();
                let environment = table("environment.");
                if environment.iter().any(has) {
                    for path in environment.iter().filter(|p| !has(p)) {
                        add(path, "is missing, and an environment needs it".to_owned());
                    }
                }
                let mut lacks: Vec<&str> = Vec::new();
                if orbit.iter().any(has) {
                    lacks.push("parent");
                    lacks.extend(orbit);
                }
                if ["rotation_period", "axial_tilt"].iter().any(has) {
                    lacks.extend(["rotation_period", "axial_tilt"]);
                }
                if orbited.contains(id.as_str()) {
                    lacks.push("gm");
                }
                for path in lacks.iter().filter(|path| !has(path)) {
                    let message = "is missing, and the motion that packs give needs it";
                    add(path, message.to_owned());
                }
            }
            let parents: &[_] = match record_type {
                RecordType::System | RecordType::Player | RecordType::Ship => &[RecordType::Realm],
                RecordType::Body => &[RecordType::System],
                RecordType::Species => &[RecordType::Body],
                RecordType::Building | RecordType::Market => &[RecordType::Site],
                RecordType::Item => &[RecordType::Site, RecordType::Building],
                // A site is under a region, which has no record: see `unusable`.
                RecordType::Realm
                | RecordType::Site
                | RecordType::ItemKind
                | RecordType::GeneratorParams
                | RecordType::NarratorPrompt
                | RecordType::ModuleKind => &[],
                RecordType::Line => &[RecordType::System, RecordType::Body],
            };
            let parent = id.rsplit_once('/').map_or("", |(parent, _)| parent);
            if record_type == RecordType::Realm && parent != "auth:" {
                add("id", "must have one segment".to_owned());
            }
            if !parents.is_empty() && parents.iter().all(|t| self.record(*t, parent).is_none()) {
                let parents: Vec<_> = parents.iter().map(|t| t.name()).collect();
                let message = format!(
                    "must be directly under a {} that a pack has",
                    parents.join(" or a ")
                );
                add("id", message);
            }
            let in_a_site = matches!(record_type, RecordType::Item | RecordType::Market);
            if in_a_site && self.record(RecordType::Building, id).is_some() {
                add("id", "a building has this ID".to_owned());
            }
            if record_type == RecordType::Market && self.record(RecordType::Item, id).is_some() {
                add("id", "an item has this ID".to_owned());
            }
            if matches!(record_type, RecordType::Player | RecordType::Ship)
                && self.record(RecordType::System, id).is_some()
            {
                add("id", "a system has this ID".to_owned());
            }
            if record_type == RecordType::Player
                && let Some(first) = first_player.filter(|first| first != id)
            {
                let message = format!("a setting has one player, and {first} is one too");
                add("id", message);
            }
            if record_type == RecordType::Ship {
                if self.record(RecordType::Player, id).is_some() {
                    add("id", "the player has this ID".to_owned());
                }
                if let Some(first) = first_ship.filter(|first| first != id) {
                    add(
                        "id",
                        format!("a setting has one ship, and {first} is one too"),
                    );
                }
                let modules = record.strings("modules").unwrap_or_default();
                if let Some(bays) = record.integer("bays")
                    && modules.len() > bays as usize
                {
                    let count = modules.len();
                    let message = format!("has {count} modules, more than the {bays} of `bays`");
                    add("modules", message);
                }
                for kind in modules {
                    if self.record(RecordType::ModuleKind, &kind).is_none() {
                        add("modules", format!("no module_kind has the ID {kind}"));
                    }
                }
            }
            if record_type == RecordType::Species && self.record(RecordType::Line, id).is_some() {
                add("id", "a line has this ID".to_owned());
            }
            // A region is directly under its body, as a line and a species can be. Its ID is in
            // the `gen` layer, so such a record can have its path and not its ID.
            if matches!(record_type, RecordType::Line | RecordType::Species)
                && let Some((body, slot)) = id.rsplit_once('/')
                && let Some(body) = self.body(body)
                && Region::from_slot(slot, body.region_grid).is_some()
            {
                add("id", "a region of its body has this path".to_owned());
            }
            // Those of `line` are in the `gen` layer too. A line of a pack takes their place.
            if record_type == RecordType::Species
                && let Some((_, slot)) = id.rsplit_once('/')
                && (2..=MOST_PORTS).any(|port| slot == format!("line-{port}"))
            {
                add("id", "a generated line can have this path".to_owned());
            }
            if record_type == RecordType::Line {
                if self.record(RecordType::Body, id).is_some() {
                    add("id", "a body has this ID".to_owned());
                }
                if let Some(stops) = record.strings("stops") {
                    if stops.len() < 2 {
                        let count = stops.len();
                        add(
                            "stops",
                            format!("a line needs two stops or more, not {count}"),
                        );
                    }
                    for stop in stops {
                        if self.record(RecordType::Site, &stop).is_none() {
                            add("stops", format!("no site has the ID {stop}"));
                        } else if !is_step(parent, &stop) {
                            let why = "as the line is";
                            add("stops", format!("must be under {parent}, {why}: {stop}"));
                        }
                    }
                }
            }
            if record_type == RecordType::Site {
                let anomaly = SiteKind::Anomaly.name();
                let is_anomaly =
                    |site: &Record| site.get("kind").and_then(Value::as_str) == Some(anomaly);
                let leads_to = record.get("leads_to").and_then(Value::as_str);
                let other = leads_to.and_then(|id| self.record(RecordType::Site, id));
                // Whether some pack left it an anomaly with the field `leads_to`.
                let was_whole = || {
                    let (mut kind, mut leads) = (None, false);
                    let of_packs = self.packs.iter().filter_map(|pack| pack.records.get(key));
                    of_packs.map(|record| &record.fields).any(|fields| {
                        kind = fields.get("kind").and_then(Value::as_str).or(kind);
                        leads |= fields.contains_key("leads_to");
                        leads && kind == Some(anomaly)
                    })
                };
                let mut wrong = |message: String| add("leads_to", message);
                match leads_to {
                    None if is_anomaly(record) => {
                        wrong("is missing, and an anomaly needs it".into())
                    }
                    // A later pack made it another kind, and no pack can take `leads_to` out.
                    Some(_) if !is_anomaly(record) && was_whole() => {
                        let why = "because the site has the field leads_to";
                        add("kind", format!("must be {anomaly}, {why}"));
                    }
                    Some(_) if !is_anomaly(record) => {
                        wrong(format!("only a site of the kind {anomaly} has it"));
                    }
                    Some(other) if other == id => wrong("must be another anomaly".into()),
                    Some(id) if !other.is_some_and(is_anomaly) => {
                        wrong(format!("no anomaly has the ID {id}"));
                    }
                    _ => {}
                }
            }
            let named = match record_type {
                RecordType::Body => Some(("parent", RecordType::Body)),
                RecordType::Item => Some(("kind", RecordType::ItemKind)),
                RecordType::Player => Some(("body", RecordType::Body)),
                RecordType::Ship => Some(("site", RecordType::Site)),
                _ => None,
            };
            if let Some((field, named)) = named
                && let Some(id) = record.get(field).and_then(Value::as_str)
                && self.record(named, id).is_none()
            {
                add(field, format!("no {} has the ID {id}", named.name()));
            }
        }
        problems
    }

    /// The orbit of a body around its parent, and the `gm` of that. `None` if packs give the
    /// body none.
    pub(crate) fn orbit(&self, body: &Record) -> Option<(Orbit, f64)> {
        let parent = self.record(RecordType::Body, body.get("parent")?.as_str()?)?;
        let orbit = Orbit {
            semi_major_axis: body.float("orbit.semi_major_axis")?,
            eccentricity: body.float("orbit.eccentricity")?,
            inclination: body.float("orbit.inclination")?,
            ascending_node: body.float("orbit.ascending_node")?,
            argument_of_periapsis: body.float("orbit.argument_of_periapsis")?,
            mean_anomaly_at_epoch: body.float("orbit.mean_anomaly_at_epoch")?,
        };
        Some((orbit, parent.float("gm")?))
    }

    /// The rotation of a body. `None` if packs give it none.
    pub(crate) fn rotation(&self, body: &Record) -> Option<Rotation> {
        Some(Rotation {
            period: body.float("rotation_period")?,
            axial_tilt: body.float("axial_tilt")?,
        })
    }

    /// What is wrong with the `parent` of a body, if anything is. The bodies of a system form
    /// trees that are not deep.
    fn wrong_parent(&self, id: &str) -> Option<String> {
        let parent = |id: &str| self.record(RecordType::Body, id)?.get("parent")?.as_str();
        let system = |id: &str| id.rsplit_once('/').map(|(system, _)| system.to_owned());
        let mut chain = vec![id];
        while let Some(next) = parent(chain[chain.len() - 1]) {
            let is_first = chain.len() == 1;
            if is_first && next == id {
                return Some("must be another body".to_owned());
            }
            if system(next) != system(id) {
                let system = system(id).unwrap_or_default();
                let message =
                    format!("must be directly under {system}, as this body is, not {next}");
                return is_first.then_some(message);
            }
            if let Some(start) = chain.iter().position(|body| *body == next) {
                // One body of a cycle reports it. One that only leads into it has no fault.
                let reports = start == 0 && chain.iter().all(|body| id <= *body);
                chain.push(next);
                return reports.then(|| format!("a cycle of parents: {}", chain.join(", ")));
            }
            if chain.len() > MOST_PARENTS {
                return Some(format!(
                    "is more than {MOST_PARENTS} steps of `parent` from a body without one"
                ));
            }
            chain.push(next);
        }
        None
    }

    /// Complete records that cannot be used: a parent that a body cannot have, an axis of an
    /// orbit that is too large for the `gm` it goes with, a site or the start of the player
    /// outside every region, a market whose numbers contradict each other, and parameters that a
    /// standard generator refuses. The generators know their own limits, and so does the motion,
    /// so this runs each of them once.
    fn unusable(&self) -> Problems {
        let mut problems = Problems::default();
        for (id, body) in self.records(RecordType::Body) {
            let mut add = |field, message| {
                let key = (RecordType::Body, id.to_owned());
                problems.push(self.problem(&key, field, message));
            };
            if let Some(message) = self.wrong_parent(id) {
                add("parent", message);
            }
            // Whether there is an answer does not depend on the time.
            if let Some((orbit, gm)) = self.orbit(body)
                && orbit.position(gm, GameTime(0)).is_none()
            {
                let message =
                    format!("divided by the `gm` of its parent, {gm:?}, is too large for a number");
                add("orbit.semi_major_axis", message);
            }
            if let Some(rotation) = self.rotation(body)
                && rotation.axes(GameTime(0)).is_none()
            {
                add("rotation_period", "gives no rotation".to_owned());
            }
        }
        for (id, _) in self.records(RecordType::Site) {
            if self.site(id).is_none() {
                let key = (RecordType::Site, id.to_owned());
                let message = "must be directly under a region of a body with a region_grid";
                problems.push(self.problem(&key, "id", message));
            }
        }

        for (id, record) in self.records(RecordType::Species) {
            let key = (RecordType::Species, id.to_owned());
            let body = id.rsplit_once('/').map_or("", |(body, _)| body);
            if self.habitat(body).is_none() {
                let message = "must be under a body with an environment and a region_grid";
                problems.push(self.problem(&key, "id", message));
            }
            if record.strings("biomes").is_some_and(|list| list.is_empty()) {
                problems.push(self.problem(&key, "biomes", "must name one biome or more"));
            }
        }

        for (id, record) in self.records(RecordType::Market) {
            let key = (RecordType::Market, id.to_owned());
            for (field, most) in [("stock", "capacity"), ("min_price", "max_price")] {
                if let (Some(value), Some(bound)) = (record.integer(field), record.integer(most))
                    && value > bound
                {
                    let message = format!("must not be above the {most}, {bound}");
                    problems.push(self.problem(&key, field, message));
                }
            }
        }

        for (id, record) in self.records(RecordType::Player) {
            let key = (RecordType::Player, id.to_owned());
            let body = record.get("body").and_then(Value::as_str).unwrap_or("");
            if self.body(body).is_none() {
                let message = format!("must be a body with a region_grid, not {body}");
                problems.push(self.problem(&key, "body", message));
            }
            // From the centre no direction leads to a region.
            if record.floats("position") == Some([0.0; 3]) {
                let message = "must not be the centre of the body";
                problems.push(self.problem(&key, "position", message));
            }
        }

        for (id, record) in self.records(RecordType::ModuleKind) {
            if record
                .float("jump_range")
                .is_some_and(|range| range > MOST_JUMP_RANGE)
            {
                let key = (RecordType::ModuleKind, id.to_owned());
                let message = format!("must not be above {MOST_JUMP_RANGE} light years");
                problems.push(self.problem(&key, "jump_range", message));
            }
        }

        for (id, record) in self.records(RecordType::Line) {
            // So that a query that looks at every vehicle of a line ends soon.
            if record
                .integer("vehicles")
                .is_some_and(|vehicles| vehicles > MOST_VEHICLES)
            {
                let key = (RecordType::Line, id.to_owned());
                let message = format!("must not be above {MOST_VEHICLES} vehicles");
                problems.push(self.problem(&key, "vehicles", message));
            }
            if let Some(market) = record.get("supplied_by").and_then(|value| value.as_str())
                && self.record(RecordType::Market, market).is_none()
            {
                let key = (RecordType::Line, id.to_owned());
                let message = format!("no market has the ID {market}");
                problems.push(self.problem(&key, "supplied_by", message));
            }
        }

        let of = |generator: &str| (RecordType::GeneratorParams, generator.to_owned());
        let params = self.params.clone();
        let body = generators::Body {
            radius: 1.0,
            region_grid: NonZeroU32::MIN,
        };
        let mut runs = vec![
            (
                of("galaxy"),
                "params",
                Params::Galaxy {
                    grid: NonZeroU32::MIN,
                    cell: Cell { i: 0, j: 0 },
                    params: params.galaxy,
                },
            ),
            (
                of("port"),
                "params",
                Params::Port {
                    body,
                    params: params.port,
                },
            ),
            (
                of("region"),
                "params",
                Params::Region {
                    body,
                    params: params.region,
                },
            ),
            (
                of("resident"),
                "params",
                Params::Resident {
                    buildings: Vec::new(),
                    params: params.resident,
                },
            ),
            (
                of("site"),
                "params",
                Params::Site {
                    kind: SiteKind::Wild,
                    params: params.site,
                },
            ),
            (
                of("species"),
                "params",
                // Whether there is an error does not depend on the environment.
                Params::Species {
                    environment: Environment {
                        pressure: 0.0,
                        oxygen: 0.0,
                        temperature: 0.0,
                        radiation: 0.0,
                        toxicity: 0.0,
                    },
                    params: params.species,
                },
            ),
            (
                of("system"),
                "params",
                Params::System {
                    params: params.system,
                },
            ),
        ];
        // Which terrain is possible depends on the body too.
        for (id, _) in self.records(RecordType::Body) {
            if let Some(body) = self.body(id) {
                let (key, field) = match self.records.contains_key(&of("terrain")) {
                    true => (of("terrain"), "params"),
                    false => ((RecordType::Body, id.to_owned()), "radius"),
                };
                let params = params.terrain.clone();
                runs.push((key, field, Params::Terrain { body, params }));
            }
        }
        // The bodies that `system` makes are in no record, so the terrain is tried at both ends
        // of their sizes. Without a `terrain` record the defaults fit both.
        let mut realms = self.records(RecordType::Realm);
        if realms.any(|(id, _)| self.system_grid(id).is_some()) {
            for radius in [generators::SMALLEST_RADIUS, generators::LARGEST_RADIUS] {
                let body = generators::Body { radius, ..body };
                let params = params.terrain.clone();
                runs.push((of("terrain"), "params", Params::Terrain { body, params }));
            }
        }
        let set = GeneratorSet::standard();
        let parent = PathId::new(Layer::Gen, "any/r0-0-0").expect("a valid path");
        for (key, field, params) in runs {
            if let Err(error) = set.generate(0, &parent, &params) {
                problems.push(self.problem(&key, field, error.to_string()));
            }
        }
        // Last, so that the size of a cell is one that the run of `galaxy` above took.
        if problems.0.is_empty() {
            self.outside_their_cells(&mut problems);
        }
        if problems.0.is_empty() {
            self.first_jump(&mut problems);
        }
        problems
    }

    /// With a full tank the starting ship reaches another system, for every seed
    /// (`docs/adr/0020-ships-flight-and-the-drive.md`, D40).
    fn first_jump(&self, problems: &mut Problems) {
        let Some(ship) = self.ship() else {
            return;
        };
        let mut steps = ship.site.path().split('/');
        let (Some(realm), Some(system)) = (steps.next(), steps.next()) else {
            return;
        };
        let Some(grid) = self.system_grid(&format!("auth:/{realm}")) else {
            return;
        };
        let kinds: Vec<_> = ship.modules.iter().map(|id| self.module_kind(id)).collect();
        let Some(range) = jump_range(&kinds) else {
            return;
        };
        let reach = reach(range, fuel_capacity(&kinds));
        let size = self.params.galaxy.cell_size;
        // The most that the systems of two neighbouring cells are apart (ADR 0019, D5).
        let neighbours = 2.28 * size / LIGHT_YEAR;
        if reach < neighbours {
            let key = (RecordType::Ship, ship.id.to_string());
            let message = format!(
                "the drive reaches {reach} light years with a full tank, and the first jump needs \
                 {neighbours:.2}"
            );
            problems.push(self.problem(&key, "modules", message));
            return;
        }

        // Where the system with this path can be: the least and the most of each coordinate.
        let place = |path: &str| {
            let record = self.record(RecordType::System, &format!("auth:/{path}"));
            match record.and_then(|record| record.floats::<3>("position")) {
                Some(at) => Some(at.map(|x| [x, x])),
                None => self.cell_at(path).map(|(_, _, cell)| cell.bounds(size)),
            }
        };
        let home = format!("{realm}/{system}");
        let mut refused = |message: String| {
            let key = (RecordType::System, format!("auth:/{home}"));
            problems.push(self.problem(&key, "position", message));
        };
        let Some(start) = place(&home) else {
            refused("is missing, so that the starting system is not on the map".to_owned());
            return;
        };
        // From the place in `start` to the place in `there` that are farthest apart.
        let near = |there: [[f64; 2]; 3]| {
            let apart = [0, 1, 2].map(|axis| {
                let one = there[axis][1] - start[axis][0];
                let other = start[axis][1] - there[axis][0];
                if one > other { one } else { other }
            });
            light_years([0.0; 3], apart) <= reach
        };

        let of_realm = format!("auth:/{realm}/");
        let mut authored = self.records(RecordType::System).filter_map(|(id, _)| {
            let path = id.strip_prefix("auth:/")?;
            let goal = id.starts_with(&of_realm) && path != home && self.has_goal(id);
            goal.then(|| place(path)).flatten()
        });
        let around = |axis: usize| {
            let [least, most] = start[axis];
            // A float too large or too small for a cast gives the cell at that end.
            let at = ((least / 2.0 + most / 2.0) / size) as u32;
            let at = at.min(grid.get() - 1);
            let last = at.saturating_add(FIRST_JUMP_CELLS).min(grid.get() - 1);
            at.saturating_sub(FIRST_JUMP_CELLS)..=last
        };
        let mut generated = around(0).flat_map(|i| around(1).map(move |j| Cell { i, j }));
        // A cell that a pack replaces is among the systems of the packs.
        let generated = generated.any(|cell| {
            let path = format!("{realm}/{}", cell.slot());
            let replaced = self.record(RecordType::System, &format!("auth:/{path}"));
            path != home && replaced.is_none() && near(cell.bounds(size))
        });
        if !generated && !authored.any(near) {
            refused(format!(
                "no other system is within {reach} light years of the start for every seed"
            ));
        }
    }

    /// The systems at a cell of their realm with a `position` that the generator could not give
    /// to that cell (`docs/adr/0019-generated-systems.md`, D18).
    fn outside_their_cells(&self, problems: &mut Problems) {
        let size = self.params.galaxy.cell_size;
        for (id, record) in self.records(RecordType::System) {
            let cell = id
                .parse::<PathId>()
                .ok()
                .and_then(|id| self.cell_at(id.path()));
            let (Some((_, _, cell)), Some(at)) = (cell, record.floats::<3>("position")) else {
                continue;
            };
            let bounds = cell.bounds(size);
            if at
                .iter()
                .zip(bounds)
                .any(|(x, [least, most])| !(least..=most).contains(x))
            {
                let [x, y, z] = bounds.map(|[least, most]| format!("from {least:?} to {most:?}"));
                let message = format!(
                    "must be a place that the cell {} can have, or be left out: in metres, \
                     x {x}, y {y} and z {z}",
                    cell.slot()
                );
                let key = (RecordType::System, id.to_owned());
                problems.push(self.problem(&key, "position", message));
            }
        }
    }
}

/// The species that a record gives.
fn species(id: &str, record: &Record) -> Option<Species> {
    let text = |path| record.get(path)?.as_str();
    let (body_plan, diet, behaviour) = (text("body_plan")?, text("diet")?, text("behaviour")?);
    let biomes = record.strings("biomes")?;
    Some(Species {
        id: id.parse().ok()?,
        body_plan: BodyPlan::ALL.into_iter().find(|x| x.name() == body_plan)?,
        size: record.float("size")?,
        diet: Diet::ALL.into_iter().find(|x| x.name() == diet)?,
        behaviour: Behaviour::ALL.into_iter().find(|x| x.name() == behaviour)?,
        speed: record.float("speed")?,
        density: record.float("density")?,
        biomes: BiomeKind::ALL
            .into_iter()
            .filter(|kind| biomes.iter().any(|name| name == kind.name()))
            .collect(),
        proportions: record.floats("proportions")?,
        colour: record.integer("colour")?,
    })
}

/// Why `text` does not parse as a setting. Its path is the caller's choice, so it can be the
/// text of any file, and the `Display` of `error` would quote it. This has nothing of it but
/// the name of a field that a setting does not have.
fn no_setting(text: &str, error: &toml::de::Error) -> String {
    let start = error.span().map_or(0, |span| span.start);
    let (mut line, mut column) = (1, 1);
    for (_, c) in text.char_indices().take_while(|(at, _)| *at < start) {
        (line, column) = match c {
            '\n' => (line + 1, 1),
            _ => (line, column + 1),
        };
    }
    // For a value of the wrong type `serde` quotes the value, and then says what fits.
    let message = error.message();
    let reason = match message.rsplit_once(", expected ") {
        Some((start, fits)) if start.starts_with("invalid type: ") => {
            format!("invalid type, expected {fits}")
        }
        _ => message.to_owned(),
    };
    format!("TOML parse error at line {line}, column {column}: {reason}")
}

/// Each pack after its dependencies: the next pack is always the first one of the
/// setting's list whose dependencies are all loaded.
fn in_load_order(mut waiting: Vec<Pack>) -> Result<Vec<Pack>, Problems> {
    let problem = |pack: &str, message: String| {
        let at = Problem {
            pack: Some(pack.to_owned()),
            file: Some("pack.toml".to_owned()),
            ..Problem::default()
        };
        at.with(Some("dependencies"), message)
    };
    let find = |packs: &[Pack], id: &str| packs.iter().position(|pack| pack.manifest.id == id);

    let mut problems = Problems::default();
    for Pack { manifest, .. } in &waiting {
        for needed in &manifest.dependencies {
            let found = find(&waiting, &needed.id).map(|k| waiting[k].manifest.version);
            let but = match found {
                None => "which the setting does not list".to_owned(),
                Some(version) if version < needed.version => {
                    format!("but the setting has {version}")
                }
                Some(_) => continue,
            };
            let (id, version) = (&needed.id, needed.version);
            let message = format!("needs the pack `{id}`, version {version} or later, {but}");
            problems.push(problem(&manifest.id, message));
        }
    }
    problems.or(())?;

    let mut ordered = Vec::new();
    while !waiting.is_empty() {
        let unmet = |pack: &Pack| {
            let mut needed = pack.manifest.dependencies.iter();
            needed.find_map(|needed| find(&waiting, &needed.id))
        };
        if let Some(ready) = waiting.iter().position(|pack| unmet(pack).is_none()) {
            ordered.push(waiting.remove(ready));
            continue;
        }
        // Every pack that waits needs another one that waits, so this comes round.
        let mut chain = vec![0];
        while let Some(next) = unmet(&waiting[chain[chain.len() - 1]]) {
            if let Some(start) = chain.iter().position(|k| *k == next) {
                chain.drain(..start);
                chain.push(next);
                break;
            }
            chain.push(next);
        }
        let ids: Vec<_> = chain
            .iter()
            .map(|k| waiting[*k].manifest.id.as_str())
            .collect();
        let message = format!("a cycle of dependencies: {}", ids.join(", "));
        return Err(Problems(vec![problem(ids[0], message)]));
    }
    Ok(ordered)
}

/// The records of all packs. A later pack replaces the fields that it sets and leaves
/// the others.
fn merge(packs: &[Pack]) -> BTreeMap<RecordKey, Record> {
    let mut records: BTreeMap<RecordKey, Record> = BTreeMap::new();
    for pack in packs {
        let id: Arc<str> = pack.manifest.id.as_str().into();
        for (key, PackRecord { fields, .. }) in &pack.records {
            let record = records.entry(key.clone()).or_default();
            for (path, value) in fields {
                let field = record.0.entry(path.clone()).or_insert_with(|| Field {
                    value: value.clone(),
                    packs: Vec::new(),
                });
                field.value = value.clone();
                field.packs.push(id.clone());
            }
        }
    }
    records
}

fn generator_params(records: &BTreeMap<RecordKey, Record>) -> GeneratorParams {
    let get = |generator: &str| {
        let key = (RecordType::GeneratorParams, generator.to_owned());
        records.get(&key).cloned().unwrap_or_default()
    };
    let GeneratorParams {
        galaxy,
        port,
        line,
        region,
        resident,
        site,
        species,
        system,
        terrain,
    } = GeneratorParams::default();
    let (g, r, h) = (get("galaxy"), get("region"), get("resident"));
    let (s, y, t) = (get("site"), get("system"), get("terrain"));
    let w = get("species");
    let p = get("port");
    let l = get("line");
    // No generated site has a kind that protects (ADR 0022, E7), nor a weapon (C2).
    let kinds = records.iter().filter(|((t, _), record)| {
        let protects = record.strings("protects");
        let weapon = record.get("damage").is_some();
        *t == RecordType::ItemKind && !weapon && protects.is_none_or(|list| list.is_empty())
    });
    GeneratorParams {
        galaxy: GalaxyParams {
            cell_size: g.float("params.cell_size").unwrap_or(galaxy.cell_size),
        },
        port: PortParams {
            ports: p.integer("params.ports").unwrap_or(port.ports),
        },
        line: LineParams {
            seats: l.integer("params.seats").unwrap_or(line.seats),
            fare: l.integer("params.fare").unwrap_or(line.fare),
        },
        region: RegionParams {
            settlement: r.float("params.settlement").unwrap_or(region.settlement),
            ruin: r.float("params.ruin").unwrap_or(region.ruin),
            cave: r.float("params.cave").unwrap_or(region.cave),
            wild: r.float("params.wild").unwrap_or(region.wild),
        },
        resident: ResidentParams {
            residents: h.integer("params.residents").unwrap_or(resident.residents),
        },
        site: SiteParams {
            item_kinds: kinds.map(|((_, id), _)| id.clone()).collect(),
            building_chance: s
                .float("params.building_chance")
                .unwrap_or(site.building_chance),
            container_chance: s
                .float("params.container_chance")
                .unwrap_or(site.container_chance),
            item_chance: s.float("params.item_chance").unwrap_or(site.item_chance),
        },
        species: SpeciesParams {
            species: w.integer("params.species").unwrap_or(species.species),
        },
        system: SystemParams {
            planet_chance: y
                .float("params.planet_chance")
                .unwrap_or(system.planet_chance),
            moon_chance: y.float("params.moon_chance").unwrap_or(system.moon_chance),
        },
        terrain: TerrainParams {
            amplitude: t.float("params.amplitude").unwrap_or(terrain.amplitude),
            wavelength: t.float("params.wavelength").unwrap_or(terrain.wavelength),
            octaves: t.integer("params.octaves").unwrap_or(terrain.octaves),
        },
    }
}
