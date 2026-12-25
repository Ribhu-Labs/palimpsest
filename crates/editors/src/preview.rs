//! The preview of a generator: a form with its inputs, and what the core makes of them. Nothing
//! is made here but the picture of a terrain, whose heights are the core's.

use std::num::NonZeroU32;

use palimpsest_core::{
    generators::{
        Content, GeneratorSet, Params, RegionParams, ResidentParams, SiteKind, SiteParams, Terrain,
        TerrainParams,
    },
    path_id::PathId,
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
    let output = inputs(&mut form, setting, &set, generator.name()).and_then(|inputs| {
        let Inputs { seed, parent, .. } = &inputs;
        let content = set.generate(*seed, parent, &inputs.params);
        let content = form.or_problem(content)?;
        let hash = form.or_problem(content.hash())?;
        let content = output(&content, &inputs);
        Some(format!(
            "<h2>Output</h2>\n<p>Hash <code>{hash}</code></p>\n{content}"
        ))
    });

    let title = format!("Generator {name}");
    let homes = match generator.name() {
        "resident" => {
            "<p>The residents live and work in the buildings that the site generator makes for a \
             settlement there, with the parameters of the setting.</p>\n"
        }
        _ => "",
    };
    let mut body = format!(
        "<p>Version {}. The form starts with the parameters of the setting. What a pack puts in \
         the place of something generated is not shown.</p>\n{homes}\
         <form action=\"/preview\">\n<input type=\"hidden\" name=\"generator\" value=\"{name}\">\n\
         {}<p><button>Run</button></p>\n</form>\n",
        generator.version(),
        form.fields
    );
    // Without a seed the form has not been sent.
    if !query.contains_key("seed") {
        return Some(Answer::new(200, page_with(&title, "", &body)));
    }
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
    /// which values `read` takes.
    fn field<T>(
        &mut self,
        name: &str,
        ours: &str,
        what: &str,
        read: impl FnOnce(&str) -> Option<T>,
    ) -> Option<T> {
        let text = self.typed.get(name).map_or(ours, |typed| typed);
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

    fn float(&mut self, name: &str, ours: f64) -> Option<f64> {
        let read = |text: &str| text.parse().ok().filter(|x: &f64| x.is_finite());
        self.field(
            name,
            &format!("{ours:?}"),
            "a finite number, such as 0.5",
            read,
        )
    }

    fn integer(&mut self, name: &str, ours: u32) -> Option<u32> {
        let what = format!("a whole number from 0 to {}", u32::MAX);
        self.field(name, &ours.to_string(), &what, |text| text.parse().ok())
    }

    fn id(&mut self, ours: &str) -> Option<PathId> {
        self.field("parent", ours, "a path ID", |text| text.parse().ok())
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
    let region = format!("{}/{first}", body.replacen("auth:", "gen:", 1));
    let site = format!("{region}/site-0");

    let (parent, params, region) = match name {
        "terrain" => {
            let what = "the path ID of a body with regions";
            let parent = form.field("parent", body, what, |text| {
                Some((text.parse().ok()?, setting.body(text)?))
            });
            // With no body, only the parent is wrong.
            let grid = parent.as_ref();
            let grid = grid.map_or(NonZeroU32::MAX, |(_, body): &(PathId, _)| body.region_grid);
            let what = "the slot of a region of the body, such as r0-0-0. The picture is of it";
            let read = |text: &str| Region::from_slot(text, grid);
            let region = form.field("region", first, what, read);
            let amplitude = form.float("params.amplitude", ours.terrain.amplitude);
            let wavelength = form.float("params.wavelength", ours.terrain.wavelength);
            let octaves = form.integer("params.octaves", ours.terrain.octaves);
            let (parent, body) = parent?;
            let params = TerrainParams {
                amplitude: amplitude?,
                wavelength: wavelength?,
                octaves: octaves?,
            };
            let params = Params::Terrain { body, params };
            (parent, params, Some((region?, grid)))
        }
        "region" => {
            let what = "the path ID of a region, in the layer gen, of a body with regions";
            let parent = form.field("parent", &region, what, |text| {
                let parent: PathId = text.parse().ok()?;
                let (body, _) = parent.path().rsplit_once('/')?;
                let body = setting.body(&format!("auth:/{body}"))?;
                Some((parent, body))
            });
            let settlement = form.float("params.settlement", ours.region.settlement);
            let ruin = form.float("params.ruin", ours.region.ruin);
            let cave = form.float("params.cave", ours.region.cave);
            let wild = form.float("params.wild", ours.region.wild);
            let (parent, body) = parent?;
            let params = RegionParams {
                settlement: settlement?,
                ruin: ruin?,
                cave: cave?,
                wild: wild?,
            };
            (parent, Params::Region { body, params }, None)
        }
        "site" => {
            let parent = form.id(&site);
            let kinds = [
                SiteKind::Settlement,
                SiteKind::Ruin,
                SiteKind::Cave,
                SiteKind::Wild,
            ];
            let read = |text: &str| kinds.into_iter().find(|kind| kind.name() == text);
            let kind = form.field("kind", "settlement", "settlement, ruin, cave or wild", read);
            let building = form.float("params.building_chance", ours.site.building_chance);
            let container = form.float("params.container_chance", ours.site.container_chance);
            let item = form.float("params.item_chance", ours.site.item_chance);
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
            let parent = form.id(&site);
            let residents = form.integer("params.residents", ours.resident.residents);
            let parent = parent?;
            // They live and work in what the site generator puts there in the game.
            let settlement = Params::Site {
                kind: SiteKind::Settlement,
                params: ours.site.clone(),
            };
            let made = set.generate(seed?, &parent, &settlement);
            let Content::Site(buildings) = form.or_problem(made)? else {
                unreachable!("the site generator makes buildings");
            };
            let buildings = buildings.into_iter().map(|b| (b.id, b.kind)).collect();
            let params = ResidentParams {
                residents: residents?,
            };
            (parent, Params::Resident { buildings, params }, None)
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
        Content::Terrain(terrain) => return map(terrain, inputs.region),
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

fn floats(values: &[f64]) -> String {
    let values: Vec<_> = values.iter().map(|value| format!("{value:?}")).collect();
    values.join(", ")
}

/// The heights of the ground in one region, as a picture in which lighter is higher.
fn map(terrain: &Terrain, region: Option<(Region, NonZeroU32)>) -> String {
    let Some((region, grid)) = region else {
        return String::new();
    };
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
