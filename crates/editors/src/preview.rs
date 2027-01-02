//! The preview of a generator: a form with its inputs, and what the core makes of them. Nothing
//! is made here but the picture of a terrain, whose heights are the core's.

use std::num::NonZeroU32;

use palimpsest_core::{
    environment::Environment,
    generators::{
        Body, Cell, Content, GalaxyParams, GeneratorSet, LineParams, MOST_CELL, MOST_CHANCE,
        MOST_OCTAVES, MOST_PORTS, MOST_RESIDENTS, MOST_SPECIES, MOST_WAVES, Params, PortParams,
        RegionParams, ResidentParams, SiteKind, SiteParams, SpeciesParams, SystemParams, Terrain,
        TerrainParams, Wildlife,
    },
    path_id::{Layer, PathId},
    record::RecordType,
    region::Region,
    setting::Setting,
};

use crate::{
    http::Answer,
    pages::{Query, escape, link, list, page_with, row, table},
};

/// How many heights the picture of a terrain has along each side.
const CELLS: u32 = 64;

/// The page of the generator that a query names, or else the list of all.
pub fn answer(setting: &Setting, query: &Query) -> Option<Answer> {
    let set = GeneratorSet::standard();
    let Some(name) = query.get("generator") else {
        return Some(Answer::new(200, generators(&set)));
    };
    let generator = set.iter().find(|generator| generator.name() == *name)?;
    let mut form = Form {
        typed: query,
        fields: String::new(),
        problems: Vec::new(),
    };
    let inputs = inputs(&mut form, setting, &set, generator.name());

    let title = format!("Generator {name}");
    let region = link(
        "/preview",
        &[("generator", "region")],
        "the region generator",
    );
    let any = format!(
        "<p>The form takes any ID of a site in a region. In the game there is such a site only if \
         {region} makes it from the same seed and it is of the kind shown there. The game runs that \
         generator with the parameters that the preview of the region takes when you change none \
         of them."
    );
    let notes = match generator.name() {
        "site" => format!("{any}</p>\n"),
        "resident" => format!(
            "{any} Only a settlement has residents.</p>\n\
             <p>The residents live and work in the buildings that the site generator makes for a \
             settlement there, with the parameters of the setting.</p>\n"
        ),
        "port" => "<p>The table has, for each slot, the regions in which the game looks for its \
                   port. The preview shows no ports: it does not look up which of these regions \
                   has a settlement.</p>\n"
            .to_owned(),
        "line" => "<p>The lines join the ports that a game of this seed has on the body, with \
                   all but the line generator run as in the game: at most 31 ports, so at most \
                   30 lines. A line of a pack that takes the place of one is not shown.</p>\n"
            .to_owned(),
        "system" => "<p>In the game only a cell of a realm with a system_grid has a generated \
                     system, and none where a pack has a system. The form does not look up \
                     whether the game has this system.</p>\n"
            .to_owned(),
        _ => String::new(),
    };
    let starts = match generator.name() {
        "region" => {
            ", but for a generated body with the chances that the game uses there. A chance \
             written exactly as the form writes the game's follows the parent and the seed when \
             you change them, and one written in any other way stays"
        }
        _ => "",
    };
    let mut body = format!(
        "<p>Version {}. The form starts with the parameters of the setting{starts}. What a pack \
         puts in the place of something generated is not shown.</p>\n{notes}\
         <form action=\"/preview\">\n<input type=\"hidden\" name=\"generator\" value=\"{name}\">\n\
         {}<p><button>Run</button></p>\n</form>\n",
        generator.version(),
        form.fields
    );
    // Without a seed the form has not been sent.
    if !query.contains_key("seed") {
        return Some(Answer::new(200, page_with(&title, "", &body)));
    }
    let output = inputs.and_then(|inputs| {
        let content = set.generate(inputs.seed, &inputs.parent, &inputs.params);
        let content = form.or_problem(content)?;
        let hash = form.or_problem(content.hash())?;
        let content = output(&content, &inputs);
        Some(format!(
            "<h2>Output</h2>\n<p>Hash <code>{hash}</code></p>\n{content}"
        ))
    });
    let Some(output) = output else {
        body = format!("<h2>Not run</h2>\n{}\n{body}", list(form.problems));
        return Some(Answer::new(422, page_with(&title, "", &body)));
    };
    Some(Answer::new(200, page_with(&title, "", &(body + &output))))
}

fn generators(set: &GeneratorSet) -> String {
    let rows = set.iter().map(|generator| {
        let name = generator.name();
        let link = link("/preview", &[("generator", name)], name);
        let version = generator.version();
        format!("<tr><th scope=\"row\">{link}</th><td>{version}</td></tr>\n")
    });
    let rows: String = rows.collect();
    page_with("Generators", "", &table(&["Generator", "Version"], &rows))
}

/// The fields of the form as HTML, and what is wrong with the values in them.
struct Form<'a> {
    typed: &'a Query<'a>,
    fields: String,
    problems: Vec<String>,
}

impl Form<'_> {
    /// Adds a field and reads it. It has what was typed, or else the value `ours`. `what` says
    /// which values `read` takes. A value with the very text of the hidden `filled.<name>` that
    /// [`Form::chance`] adds counts as not typed.
    fn field<T>(
        &mut self,
        name: &str,
        ours: &str,
        what: &str,
        read: impl FnOnce(&str) -> Option<T>,
    ) -> Option<T> {
        let filled = self.typed.get(format!("filled.{name}").as_str());
        let typed = self.typed.get(name).filter(|typed| filled != Some(*typed));
        let text = typed.map_or(ours, |typed| typed);
        self.fields += &format!(
            "<p><label>{name}<br>\n<input name=\"{name}\" value=\"{}\" size=\"64\"> \
             <small>{what}</small></label></p>\n",
            escape(text)
        );
        let value = read(text.trim());
        if value.is_none() {
            self.problems
                .push(format!("field `{name}`: must be {what}"));
        }
        value
    }

    /// `what` has the range of the generator, which refuses what is outside it.
    fn float(&mut self, name: &str, ours: f64, what: &str) -> Option<f64> {
        let read = |text: &str| text.parse().ok().filter(|x: &f64| x.is_finite());
        self.field(name, &format!("{ours:?}"), what, read)
    }

    /// A [`Form::float`] whose `ours` follows from the parent and the seed. A browser sends every
    /// field, so a hidden one beside it holds this `ours`, and a value that comes back with the
    /// very text of it counts as not typed, also one that a user typed.
    fn chance(&mut self, name: &str, ours: f64, what: &str) -> Option<f64> {
        let value = self.float(name, ours, what);
        self.fields +=
            &format!("<input type=\"hidden\" name=\"filled.{name}\" value=\"{ours:?}\">\n");
        value
    }

    /// `most` is the generator's, which refuses a larger number.
    fn integer(&mut self, name: &str, ours: u32, most: u32) -> Option<u32> {
        let what = format!("a whole number from 0 to {most}");
        self.field(name, &ours.to_string(), &what, |text| text.parse().ok())
    }

    /// The parent of what is in a site. `ours` is the ID of a site.
    fn site(&mut self, bodies: Bodies, ours: &str) -> Option<PathId> {
        let what = "the path ID of a site, in the layer gen, in a region of a body with regions";
        self.field("parent", ours, what, |text| {
            let site = generated(text)?;
            let (region, _) = site.path().rsplit_once('/')?;
            let (_, body, slot) = bodies.of_region(region)?;
            Region::from_slot(slot, body.region_grid)?;
            Some(site)
        })
    }

    /// The value, or `None` and one problem more.
    fn or_problem<T>(&mut self, made: Result<T, impl ToString>) -> Option<T> {
        made.map_err(|error| self.problems.push(error.to_string()))
            .ok()
    }
}

/// What a generator gets.
struct Inputs {
    seed: u64,
    parent: PathId,
    params: Params,
    /// The region of the body whose terrain is shown, for a terrain.
    region: Option<(Region, NonZeroU32)>,
}

/// The ID of a region or a site in the layer in which the game generates for it. The game makes the
/// sites of a region from its ID in the layer gen, and generates nothing in a site that a pack
/// made. The seed of a generator comes from the whole ID, so the layer counts.
fn generated(text: &str) -> Option<PathId> {
    let id: PathId = text.parse().ok()?;
    (id.layer() == Layer::Gen).then_some(id)
}

/// The bodies with regions of a game of the setting and of the seed in the form: a body of a
/// generated system has its size and its environment from both.
#[derive(Clone, Copy)]
struct Bodies<'a> {
    setting: &'a Setting,
    set: &'a GeneratorSet,
    seed: u64,
}

impl Bodies<'_> {
    fn get(self, id: &PathId) -> Option<Body> {
        let shape = self.setting.body_in_game(self.set, self.seed, id);
        shape.ok().flatten()
    }

    fn habitat(self, id: &PathId) -> Option<Environment> {
        let environment = self.setting.habitat_in_game(self.set, self.seed, id);
        environment.ok().flatten()
    }

    /// The body that the path of a region has before its slot, with its ID, and that slot. A body
    /// of a pack and a generated one never have the same path.
    fn of_region(self, region: &str) -> Option<(PathId, Body, &str)> {
        let (body, slot) = region.rsplit_once('/')?;
        let in_layer = |layer| {
            let id = PathId::new(layer, body).ok()?;
            let body = self.get(&id)?;
            Some((id, body))
        };
        let (id, body) = in_layer(Layer::Auth).or_else(|| in_layer(Layer::Gen))?;
        Some((id, body, slot))
    }
}

/// Adds the fields of a generator to the form, and reads them. Every field is there before the
/// first missing value ends this.
fn inputs(form: &mut Form, setting: &Setting, set: &GeneratorSet, name: &str) -> Option<Inputs> {
    let what = format!("a whole number from 0 to {}", u64::MAX);
    let seed = form.field("seed", "0", &what, |text| text.parse().ok());
    let ours = setting.generator_params();
    // The first body that has regions, and the first of these.
    let mut bodies = setting.records(RecordType::Body).map(|(id, _)| id);
    let body = bodies.find(|id| setting.body(id).is_some()).unwrap_or("");
    let first = "r0-0-0";
    let child = |parent: &str, slot| {
        let parent: Option<PathId> = parent.parse().ok();
        let child = parent.and_then(|parent| parent.child(slot).ok());
        child.map_or(String::new(), |child| child.to_string())
    };
    let region = child(body, first);
    let site = child(&region, "site-0");
    // With a wrong seed there is nothing to run, whatever the parent is.
    let bodies = Bodies {
        setting,
        set,
        seed: seed.unwrap_or_default(),
    };

    let (parent, params, region) = match name {
        // One cell, so what a request computes does not grow with the realm.
        "galaxy" => {
            // The first realm that has generated systems.
            let mut realms = setting.records(RecordType::Realm).map(|(id, _)| id);
            let realm = realms.find(|id| setting.system_grid(id).is_some());
            let what = "the path ID of a realm with a system_grid";
            let parent = form.field("parent", realm.unwrap_or(""), what, |text| {
                Some((text.parse().ok()?, setting.system_grid(text)?))
            });
            // With no realm, only the parent is wrong.
            let grid = parent.as_ref();
            let grid = grid.map_or(NonZeroU32::MAX, |(_, grid): &(PathId, _)| *grid);
            let what = "the slot of a cell of the realm, such as s0-0";
            let cell = form.field("cell", "s0-0", what, |text| Cell::from_slot(text, grid));
            let what = format!("a number above 0 and at most {MOST_CELL:?}, in metres");
            let cell_size = form.float("params.cell_size", ours.galaxy.cell_size, &what);
            let (parent, grid) = parent?;
            let params = GalaxyParams {
                cell_size: cell_size?,
            };
            let params = Params::Galaxy {
                grid,
                cell: cell?,
                params,
            };
            (parent, params, None)
        }
        "terrain" => {
            let what = "the path ID of a body with regions";
            let parent = form.field("parent", body, what, |text| {
                let id = text.parse().ok()?;
                let body = bodies.get(&id)?;
                Some((id, body))
            });
            // With no body, only the parent is wrong.
            let grid = parent.as_ref();
            let grid = grid.map_or(NonZeroU32::MAX, |(_, body): &(PathId, _)| body.region_grid);
            let what = "the slot of a region of the body, such as r0-0-0. The picture is of it";
            let read = |text: &str| Region::from_slot(text, grid);
            let region = form.field("region", first, what, read);
            let what = "a number from 0 to the radius of the body, in metres";
            let amplitude = form.float("params.amplitude", ours.terrain.amplitude, what);
            let what = format!(
                "a number above 0, in metres. The radius of the body is at most {MOST_WAVES} \
                 times this"
            );
            let wavelength = form.float("params.wavelength", ours.terrain.wavelength, &what);
            let octaves = form.integer("params.octaves", ours.terrain.octaves, MOST_OCTAVES);
            let (parent, body) = parent?;
            let params = TerrainParams {
                amplitude: amplitude?,
                wavelength: wavelength?,
                octaves: octaves?,
            };
            let params = Params::Terrain { body, params };
            (parent, params, Some((region?, grid)))
        }
        // The slots of one body, which bound what a request computes.
        "port" => {
            let what = "the path ID of a body with regions";
            let parent = form.field("parent", body, what, |text| {
                let id = text.parse().ok()?;
                let body = bodies.get(&id)?;
                Some((id, body))
            });
            let ports = form.integer("params.ports", ours.port.ports, MOST_PORTS);
            let (parent, body) = parent?;
            let params = PortParams { ports: ports? };
            (parent, Params::Port { body, params }, None)
        }
        // The ports of one body, at most `MOST_PORTS`, which bound what a request computes.
        "line" => {
            let what = "the path ID of a body with regions";
            let parent = form.field("parent", body, what, |text| {
                let id = text.parse().ok()?;
                let body = bodies.get(&id)?;
                Some((id, body))
            });
            let most = u32::MAX;
            let seats = form.integer("params.seats", ours.line.seats, most);
            let fare = form.integer("params.fare", ours.line.fare, most);
            let (parent, body) = parent?;
            let ports = setting.line_ports(set, seed?, &parent);
            let params = Params::Line {
                radius: body.radius,
                ports: form.or_problem(ports)?,
                params: LineParams {
                    seats: seats?,
                    fare: fare?,
                },
            };
            (parent, params, None)
        }
        "region" => {
            let what = "the path ID of a region, in the layer gen, of a body with regions";
            let parent = form.field("parent", &region, what, |text| {
                let parent = generated(text)?;
                let (id, body, _) = bodies.of_region(parent.path())?;
                Some((parent, id, body))
            });
            // Those of the game on the parent's body, and of the setting while there is none.
            let chances = parent.as_ref().and_then(|(_, id, _)| {
                let chances = setting.region_chances_in_game(set, bodies.seed, id);
                chances.ok()
            });
            let chances = chances.unwrap_or_else(|| ours.region.clone());
            let what = format!(
                "a number from 0 to {MOST_CHANCE}. The four together are at most {MOST_CHANCE}"
            );
            let settlement = form.chance("params.settlement", chances.settlement, &what);
            let ruin = form.chance("params.ruin", chances.ruin, &what);
            let cave = form.chance("params.cave", chances.cave, &what);
            let wild = form.chance("params.wild", chances.wild, &what);
            let (parent, _, body) = parent?;
            let params = RegionParams {
                settlement: settlement?,
                ruin: ruin?,
                cave: cave?,
                wild: wild?,
            };
            (parent, Params::Region { body, params }, None)
        }
        "site" => {
            let parent = form.site(bodies, &site);
            let kinds = [
                SiteKind::Settlement,
                SiteKind::Ruin,
                SiteKind::Cave,
                SiteKind::Wild,
            ];
            let read = |text: &str| kinds.into_iter().find(|kind| kind.name() == text);
            let kind = form.field("kind", "settlement", "settlement, ruin, cave or wild", read);
            let what = format!("a number from 0 to {MOST_CHANCE}");
            let building = form.float("params.building_chance", ours.site.building_chance, &what);
            let container =
                form.float("params.container_chance", ours.site.container_chance, &what);
            let item = form.float("params.item_chance", ours.site.item_chance, &what);
            let params = SiteParams {
                item_kinds: ours.site.item_kinds.clone(),
                building_chance: building?,
                container_chance: container?,
                item_chance: item?,
            };
            let params = Params::Site {
                kind: kind?,
                params,
            };
            (parent?, params, None)
        }
        "resident" => {
            let parent = form.site(bodies, &site);
            let residents =
                form.integer("params.residents", ours.resident.residents, MOST_RESIDENTS);
            let parent = parent?;
            if !form.typed.contains_key("seed") {
                return None;
            }
            // They live and work in what the game has there.
            let made = setting.buildings(set, seed?, &parent, SiteKind::Settlement);
            let made = form.or_problem(made)?.into_iter();
            let buildings = made.map(|b| (b.id, b.kind)).collect();
            let params = ResidentParams {
                residents: residents?,
            };
            (parent, Params::Resident { buildings, params }, None)
        }
        // One body, whose slots bound what a request computes.
        "species" => {
            // The first body of a pack that can have wildlife.
            let mut of_packs = setting.records(RecordType::Body).map(|(id, _)| id);
            let body = of_packs.find(|id| setting.habitat(id).is_some());
            let what = "the path ID of a body with an environment and regions";
            let parent = form.field("parent", body.unwrap_or(""), what, |text| {
                let id = text.parse().ok()?;
                let environment = bodies.habitat(&id)?;
                Some((id, environment))
            });
            let species = form.integer("params.species", ours.species.species, MOST_SPECIES);
            let (parent, environment) = parent?;
            let params = SpeciesParams { species: species? };
            let params = Params::Species {
                environment,
                params,
            };
            (parent, params, None)
        }
        // One system, whose slots bound what a request computes.
        "system" => {
            // In the first realm that has generated systems, or else in the first realm.
            let realms = || setting.records(RecordType::Realm).map(|(id, _)| id);
            let realm = realms().find(|id| setting.system_grid(id).is_some());
            let realm = realm.or_else(|| realms().next()).unwrap_or("");
            let ours_id = child(realm, "s0-0");
            let what = "the path ID of a system, in the layer gen";
            let parent = form.field("parent", &ours_id, what, generated);
            let what = format!("a number from 0 to {MOST_CHANCE}");
            let planet = form.float("params.planet_chance", ours.system.planet_chance, &what);
            let moon = form.float("params.moon_chance", ours.system.moon_chance, &what);
            let params = SystemParams {
                planet_chance: planet?,
                moon_chance: moon?,
            };
            (parent?, Params::System { params }, None)
        }
        _ => {
            form.problems
                .push("the editors have no form for it".to_owned());
            return None;
        }
    };
    let seed = seed?;
    Some(Inputs {
        seed,
        parent,
        params,
        region,
    })
}

/// What a generator made, as HTML.
fn output(content: &Content, inputs: &Inputs) -> String {
    let slot = |id: &PathId| {
        let below = id.path().strip_prefix(inputs.parent.path());
        below.map_or(id.path(), |slot| &slot[1..]).to_owned()
    };
    let mut rows = String::new();
    let head: &[&str] = match content {
        Content::Galaxy(system) => {
            rows += &row(&[slot(&system.id), floats(&system.position)]);
            &["Slot", "Metres in the frame of the realm"]
        }
        Content::Terrain(terrain) => {
            let region = inputs.region.iter();
            return region
                .map(|(region, grid)| map(terrain, *region, *grid))
                .collect();
        }
        Content::Region(sites) => {
            for site in sites {
                let direction = floats(&site.direction);
                rows += &row(&[slot(&site.id), site.kind.name().to_owned(), direction]);
            }
            &["Slot", "Kind", "Direction from the centre of the body"]
        }
        Content::Site(buildings) => {
            let mut add = |id, kind: &str, position, size: &[f64]| {
                rows += &row(&[slot(id), kind.to_owned(), floats(position), floats(size)]);
            };
            for b in buildings {
                add(&b.id, b.kind.name(), &b.position, &b.footprint);
                for item in &b.items {
                    add(&item.id, &item.kind, &item.position, &[]);
                }
                for container in &b.containers {
                    add(&container.id, "container", &container.position, &[]);
                    for item in &container.items {
                        add(&item.id, &item.kind, &item.position, &[]);
                    }
                }
            }
            &["Slot", "Kind", "Metres from the centre", "Size in metres"]
        }
        Content::System(bodies) => {
            for body in bodies {
                let orbit = body.orbit.map_or(String::new(), |orbit| {
                    floats(&[
                        orbit.semi_major_axis,
                        orbit.eccentricity,
                        orbit.inclination,
                        orbit.ascending_node,
                        orbit.argument_of_periapsis,
                        orbit.mean_anomaly_at_epoch,
                    ])
                });
                let at = body.environment;
                rows += &row(&[
                    slot(&body.id),
                    body.kind.name().to_owned(),
                    body.parent.as_ref().map_or(String::new(), slot),
                    floats(&[body.radius]),
                    body.region_grid
                        .map_or(String::new(), |grid| grid.to_string()),
                    floats(&[body.gm]),
                    floats(&[body.rotation.period, body.rotation.axial_tilt]),
                    orbit,
                    floats(&[
                        at.pressure,
                        at.oxygen,
                        at.temperature,
                        at.radiation,
                        at.toxicity,
                    ]),
                ]);
            }
            &[
                "Slot",
                "Kind",
                "Goes round",
                "Radius in metres",
                "Regions along a side of a face",
                "gm in m^3/s^2",
                "Seconds of a turn, axial tilt",
                "Orbit: semi-major axis, eccentricity, inclination, ascending node, argument of \
                 periapsis, mean anomaly at epoch",
                "Environment: pressure, oxygen, temperature, radiation, toxicity",
            ]
        }
        Content::Species(wildlife) => return animals(wildlife, slot),
        Content::Port(slots) => {
            for one in slots {
                let regions: Vec<_> = one.regions.iter().map(|region| region.slot()).collect();
                rows += &row(&[slot(&one.id), regions.join(", ")]);
            }
            &["Slot", "Candidate regions, the first tried first"]
        }
        Content::Line(lines) => {
            for line in lines {
                let stops = line.stops.iter().map(slot).collect::<Vec<_>>();
                let mut cells = vec![slot(&line.id), line.name.clone()];
                cells.push(line.kind.name().to_owned());
                cells.extend(stops);
                let numbers = [line.minutes, line.vehicles, line.capacity, line.fare];
                cells.extend(numbers.map(|number| number.to_string()));
                rows += &row(&cells);
            }
            &[
                "Slot",
                "Name",
                "Kind",
                "From the lowest port",
                "To",
                "Game minutes of the leg",
                "Vehicles",
                "Seats of a vehicle",
                "Fare",
            ]
        }
        Content::Resident(residents) => {
            for r in residents {
                let shift = [r.shift_start, r.shift_length].map(|hours| hours.to_string());
                let [start, length] = shift;
                rows += &row(&[slot(&r.id), slot(&r.home), slot(&r.work), start, length]);
            }
            &[
                "Slot",
                "Home",
                "Work",
                "Hour when work starts",
                "Hours of work",
            ]
        }
    };
    if rows.is_empty() {
        return "<p>The generator makes nothing there.</p>".to_owned();
    }
    table(head, &rows)
}

/// The biomes of a body, and the species that live in them.
fn animals(wildlife: &Wildlife, slot: impl Fn(&PathId) -> String) -> String {
    let biomes = wildlife.biomes.iter().map(|biome| {
        let temperature = floats(&[biome.temperature]);
        row(&[biome.kind.name().to_owned(), temperature])
    });
    let biomes = table(&["Biome", "Kelvin"], &biomes.collect::<String>());
    let species = wildlife.species.iter().map(|one| {
        let biomes: Vec<_> = one.biomes.iter().map(|biome| biome.name()).collect();
        row(&[
            slot(&one.id),
            one.body_plan.name().to_owned(),
            floats(&[one.size]),
            one.diet.name().to_owned(),
            one.behaviour.name().to_owned(),
            floats(&[one.speed]),
            floats(&[one.density]),
            biomes.join(", "),
            floats(&one.proportions),
            format!("#{:06x}", one.colour),
        ])
    });
    let head = [
        "Slot",
        "Body plan",
        "Size in metres",
        "Diet",
        "Behaviour",
        "Metres a second",
        "Animals per km^2",
        "Lives in",
        "Proportions: girth, limbs, head",
        "Colour",
    ];
    let species = table(&head, &species.collect::<String>());
    format!("<h2>Biomes</h2>\n{biomes}\n<h2>Species</h2>\n{species}")
}

fn floats(values: &[f64]) -> String {
    let values: Vec<_> = values.iter().map(|value| format!("{value:?}")).collect();
    values.join(", ")
}

/// The heights of the ground in one region, as a picture in which lighter is higher.
fn map(terrain: &Terrain, region: Region, grid: NonZeroU32) -> String {
    let across = |cell: u32| (f64::from(cell) + 0.5) / f64::from(CELLS);
    let mut heights = Vec::new();
    for i in 0..CELLS {
        for j in 0..CELLS {
            let direction = region.direction(grid, [across(i), across(j)]);
            heights.push((i, j, terrain.height(direction)));
        }
    }
    let all = || heights.iter().map(|(_, _, height)| *height);
    let (low, high) = (
        all().fold(f64::MAX, f64::min),
        all().fold(f64::MIN, f64::max),
    );
    let mut cells = String::new();
    for (i, j, height) in heights {
        // Flat ground gives 0 / 0, which is the darkest.
        let shade = 40 + (200.0 * ((height - low) / (high - low))) as u8;
        let y = CELLS - 1 - j;
        cells += &format!(
            "<rect x=\"{i}\" y=\"{y}\" width=\"1\" height=\"1\" fill=\"#{shade:02x}{shade:02x}{shade:02x}\"/>\n"
        );
    }
    format!(
        "<p>Region {}: the ground is from {low:.1} m to {high:.1} m above the radius of the body. \
         The first number of a region's slot after its face counts to the right here, and the \
         second one up. Lighter is higher.</p>\n\
         <svg role=\"img\" aria-label=\"Map of the heights\" width=\"512\" height=\"512\" \
         viewBox=\"0 0 {CELLS} {CELLS}\" shape-rendering=\"crispEdges\">\n{cells}</svg>",
        region.slot()
    )
}
