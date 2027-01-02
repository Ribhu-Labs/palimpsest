//! The types of record in a content pack, and the fields of each
//! (`docs/adr/0004-content-pack-format.md`).

use std::{f64::consts::PI, ops::RangeInclusive};

use toml::Value;

use crate::{
    generators::{Behaviour, BiomeKind, BodyPlan, BuildingKind, Diet, SiteKind},
    narrator::{self, MOST_TEXT, PROMPT, REFUSED},
    path_id::{Layer, MOST_SEGMENT, PathId, is_segment},
    transport::{LINE_KINDS, LineKind},
};

/// What a record describes. A pack file has a list of tables for each:
/// `[[realm]]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordType {
    Realm,
    System,
    Body,
    Site,
    Building,
    Item,
    /// Its stock and price change in each macro tick.
    Market,
    /// Where the player is when a game starts.
    Player,
    ItemKind,
    /// Its ID is the name of a generator.
    GeneratorParams,
    /// What the narrator is told, and what the fallback says. Its ID is the name of the use.
    NarratorPrompt,
    /// Its ID is directly under a realm, so that it does not change when the ship moves.
    Ship,
    /// What a module of a ship is, such as an engine.
    ModuleKind,
    /// A line of the transport network (ADR 0021). It is directly under a system or a body, and
    /// its stops are sites under the same.
    Line,
    /// A kind of animal of a body. It is directly under the body.
    Species,
}

impl RecordType {
    pub const ALL: [Self; 15] = [
        Self::Realm,
        Self::System,
        Self::Body,
        Self::Site,
        Self::Building,
        Self::Item,
        Self::Market,
        Self::Player,
        Self::ItemKind,
        Self::GeneratorParams,
        Self::NarratorPrompt,
        Self::Ship,
        Self::ModuleKind,
        Self::Line,
        Self::Species,
    ];

    /// Its name in a pack file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Realm => "realm",
            Self::System => "system",
            Self::Body => "body",
            Self::Site => "site",
            Self::Building => "building",
            Self::Item => "item",
            Self::Market => "market",
            Self::Player => "player",
            Self::ItemKind => "item_kind",
            Self::GeneratorParams => "generator_params",
            Self::NarratorPrompt => "narrator_prompt",
            Self::Ship => "ship",
            Self::ModuleKind => "module_kind",
            Self::Line => "line",
            Self::Species => "species",
        }
    }

    /// What the ID of such a record must be.
    pub(crate) fn id_kind(self) -> Kind {
        match self {
            Self::ItemKind | Self::ModuleKind => Kind::PlainName,
            Self::GeneratorParams => Kind::OneOf(|| {
                vec![
                    "galaxy", "line", "port", "region", "resident", "site", "species", "system",
                    "terrain",
                ]
            }),
            Self::NarratorPrompt => Kind::OneOf(|| vec![PROMPT]),
            _ => Kind::AuthoredId,
        }
    }

    /// The path of every field but the ID that the loader takes in the record `id`, in the
    /// order in which `record.rs` declares them. That of a field in a table is
    /// `<table>.<field>`, such as `params.octaves`. The ID decides them for the parameters
    /// of a generator, and an unknown generator has none.
    pub fn field_paths(self, id: &str) -> Vec<&'static str> {
        self.fields(id).iter().map(|field| field.path).collect()
    }

    /// Every field but the ID. The path of a field in a table is `<table>.<field>`.
    pub(crate) fn fields(self, id: &str) -> &'static [FieldType] {
        const NAME: FieldType = required("name", Kind::Name);
        match self {
            // `generators::Species` says what each one means, and authored and generated
            // species have the same.
            Self::Species => {
                const {
                    &[
                        required(
                            "body_plan",
                            Kind::OneOf(|| BodyPlan::ALL.map(BodyPlan::name).to_vec()),
                        ),
                        required("size", Kind::Float(SIZE)),
                        required("diet", Kind::OneOf(|| Diet::ALL.map(Diet::name).to_vec())),
                        required(
                            "behaviour",
                            Kind::OneOf(|| Behaviour::ALL.map(Behaviour::name).to_vec()),
                        ),
                        required("speed", Kind::Float(SPEED)),
                        required("density", Kind::Float(DENSITY)),
                        // One or more: checked after the merge.
                        required(
                            "biomes",
                            Kind::List(&Kind::OneOf(|| {
                                BiomeKind::ALL.map(BiomeKind::name).to_vec()
                            })),
                        ),
                        required("proportions", Kind::Triple(PROPORTION)),
                        required("colour", Kind::Colour),
                    ]
                }
            }
            Self::Realm => {
                const {
                    &[
                        NAME,
                        // Cells of generated systems along each side; without it, none.
                        optional("system_grid", Kind::Integer(1)),
                    ]
                }
            }
            Self::System => {
                const {
                    &[
                        NAME,
                        // In metres, in the frame of its realm. A system at a cell of the grid
                        // has the place of the cell without it, and with it only one that the
                        // cell can have (ADR 0019, D18). Any other without it is not on the map.
                        optional("position", Kind::Triple(FINITE)),
                    ]
                }
            }
            Self::ItemKind => {
                const {
                    &[
                        NAME,
                        // What a use of such an item gives: `life` says what each one does.
                        optional("feeds", Kind::Bool),
                        optional("waters", Kind::Bool),
                        // In points of health.
                        optional("heals", Kind::Integer(0)),
                        // Against what a carried item of this kind protects.
                        optional(
                            "protects",
                            Kind::List(&Kind::OneOf(|| crate::life::HARMS.to_vec())),
                        ),
                        // A kind with `damage` is a weapon (ADR 0022, C2). `reach` is in
                        // metres.
                        optional("damage", Kind::Integer(1)),
                        optional("reach", Kind::Float(REACH)),
                        optional("ranged", Kind::Bool),
                    ]
                }
            }
            Self::Body => {
                const {
                    &[
                        NAME,
                        required("kind", Kind::OneOf(|| vec!["star", "planet", "moon"])),
                        optional("parent", Kind::AuthoredId),
                        required("radius", Kind::Float(POSITIVE)),
                        // A body without it has no regions, as a star has none.
                        optional("region_grid", Kind::Integer(1)),
                        // The motion of the body: `celestial` says what each one means.
                        optional("gm", Kind::Float(POSITIVE)),
                        optional("rotation_period", Kind::Float(TURN)),
                        optional("axial_tilt", Kind::Float(HALF_TURN)),
                        optional("orbit.semi_major_axis", Kind::Float(AXIS)),
                        optional("orbit.eccentricity", Kind::Float(ECCENTRICITY)),
                        optional("orbit.inclination", Kind::Float(HALF_TURN)),
                        optional("orbit.ascending_node", Kind::Float(FINITE)),
                        optional("orbit.argument_of_periapsis", Kind::Float(FINITE)),
                        optional("orbit.mean_anomaly_at_epoch", Kind::Float(FINITE)),
                        // `environment` says what each one means.
                        optional("environment.pressure", Kind::Float(PRESSURE)),
                        optional("environment.oxygen", Kind::Float(SHARE)),
                        optional("environment.temperature", Kind::Float(TEMPERATURE)),
                        optional("environment.radiation", Kind::Float(RADIATION)),
                        optional("environment.toxicity", Kind::Float(SHARE)),
                    ]
                }
            }
            Self::Site => {
                const {
                    &[
                        NAME,
                        required(
                            "kind",
                            Kind::OneOf(|| SITE_KINDS.map(SiteKind::name).to_vec()),
                        ),
                        // How far across its region it is, along `i` and along `j`.
                        required("position", Kind::Pair(ACROSS)),
                        // Of an anomaly alone, which needs it: `Setting::incomplete` checks it.
                        optional("leads_to", Kind::AuthoredId),
                    ]
                }
            }
            // Positions in a site are in metres from its centre.
            Self::Building => {
                const {
                    &[
                        required(
                            "kind",
                            Kind::OneOf(|| BUILDING_KINDS.map(BuildingKind::name).to_vec()),
                        ),
                        required("position", Kind::Pair(FINITE)),
                        required("footprint", Kind::Pair(POSITIVE)),
                    ]
                }
            }
            Self::Item => {
                const {
                    &[
                        required("kind", Kind::PlainName),
                        required("position", Kind::Pair(FINITE)),
                    ]
                }
            }
            // Stocks are in units of the good, and prices in the smallest unit of money.
            Self::Market => {
                const {
                    &[
                        required("good", Kind::PlainName),
                        required("stock", Kind::Integer(0)),
                        required("target_stock", Kind::Integer(0)),
                        required("capacity", Kind::Integer(0)),
                        required("production_per_tick", Kind::Integer(0)),
                        required("consumption_per_tick", Kind::Integer(0)),
                        required("base_price", Kind::Integer(0)),
                        required("min_price", Kind::Integer(0)),
                        required("max_price", Kind::Integer(0)),
                    ]
                }
            }
            // A position on a body is in metres from its centre and turns with it.
            Self::Player => {
                const {
                    &[
                        required("body", Kind::AuthoredId),
                        required("position", Kind::Triple(FINITE)),
                        // At the start of a game, in the smallest unit of money.
                        optional("money", Kind::Integer(0)),
                    ]
                }
            }
            // The fields of the generator's parameters. What is left out keeps the
            // generator's default, and the generator says which values it takes.
            Self::GeneratorParams => match id {
                "galaxy" => const { &[optional("params.cell_size", Kind::Float(FINITE))] },
                "port" => const { &[optional("params.ports", Kind::Integer(0))] },
                "line" => {
                    const {
                        &[
                            optional("params.seats", Kind::Integer(0)),
                            optional("params.fare", Kind::Integer(0)),
                        ]
                    }
                }
                "region" => {
                    const {
                        &[
                            optional("params.settlement", Kind::Float(FINITE)),
                            optional("params.ruin", Kind::Float(FINITE)),
                            optional("params.cave", Kind::Float(FINITE)),
                            optional("params.wild", Kind::Float(FINITE)),
                        ]
                    }
                }
                "resident" => const { &[optional("params.residents", Kind::Integer(0))] },
                // Its item kinds are those of the `item_kind` records that protect against nothing
                // and have no `damage`.
                "site" => {
                    const {
                        &[
                            optional("params.building_chance", Kind::Float(FINITE)),
                            optional("params.container_chance", Kind::Float(FINITE)),
                            optional("params.item_chance", Kind::Float(FINITE)),
                        ]
                    }
                }
                "system" => {
                    const {
                        &[
                            optional("params.planet_chance", Kind::Float(FINITE)),
                            optional("params.moon_chance", Kind::Float(FINITE)),
                        ]
                    }
                }
                "species" => const { &[optional("params.species", Kind::Integer(0))] },
                "terrain" => {
                    const {
                        &[
                            optional("params.amplitude", Kind::Float(FINITE)),
                            optional("params.wavelength", Kind::Float(FINITE)),
                            optional("params.octaves", Kind::Integer(0)),
                        ]
                    }
                }
                _ => &[],
            },
            // What stands in braces is filled in: `narrator` says how.
            Self::NarratorPrompt => {
                const {
                    &[
                        required("system", Kind::Text),
                        required("request", Kind::Text),
                        required("fallback_more", Kind::Template),
                        required("fallback_less", Kind::Template),
                        required("fallback_same", Kind::Template),
                    ]
                }
            }
            // `position` is where it stands at the start, on the plane of the site, as that
            // of a building.
            Self::Ship => {
                const {
                    &[
                        NAME,
                        required("site", Kind::AuthoredId),
                        required("position", Kind::Pair(FINITE)),
                        // Of the hull alone, in kg.
                        required("mass", Kind::Float(POSITIVE)),
                        // How many modules it holds.
                        required("bays", Kind::Integer(1)),
                        // Module kinds, in the order of the bays.
                        required("modules", Kind::List(&Kind::PlainName)),
                    ]
                }
            }
            Self::ModuleKind => {
                const {
                    &[
                        NAME,
                        required("role", Kind::PlainName),
                        // In kg.
                        required("mass", Kind::Float(POSITIVE)),
                        // In the smallest unit of money.
                        required("price", Kind::Integer(0)),
                        // Cells of 3 m along the ship's right, forward and up.
                        required("size", Kind::Cells),
                        // The sides of it where another module may sit.
                        required("joins", Kind::List(&Kind::OneOf(|| SIDES.to_vec()))),
                        // In newtons.
                        optional("thrust", Kind::Float(POSITIVE)),
                        // In units of fuel.
                        optional("fuel_capacity", Kind::Integer(0)),
                        // In light years, at most `setting::MOST_JUMP_RANGE`: checked
                        // after the merge.
                        optional("jump_range", Kind::Float(POSITIVE)),
                    ]
                }
            }
            Self::Line => {
                const {
                    &[
                        NAME,
                        required(
                            "kind",
                            Kind::OneOf(|| LINE_KINDS.map(LineKind::name).to_vec()),
                        ),
                        // Authored sites, in the order in which a vehicle comes to them from
                        // the first. Two or more: checked after the merge.
                        required("stops", Kind::List(&Kind::AuthoredId)),
                        // Game minutes that each leg from one stop to the next takes.
                        required("minutes", Kind::Integer(1)),
                        // At most `transport::MOST_VEHICLES`: checked after the merge.
                        required("vehicles", Kind::Integer(1)),
                        // Seats of one vehicle.
                        required("capacity", Kind::Integer(0)),
                        // In the smallest unit of money.
                        required("fare", Kind::Integer(0)),
                        // The market that supplies it: a market of the setting, checked after
                        // the merge. A line without one always runs.
                        optional("supplied_by", Kind::AuthoredId),
                    ]
                }
            }
        }
    }
}

pub(crate) const SITE_KINDS: [SiteKind; 5] = [
    SiteKind::Settlement,
    SiteKind::Ruin,
    SiteKind::Cave,
    SiteKind::Wild,
    SiteKind::Anomaly,
];

pub(crate) const BUILDING_KINDS: [BuildingKind; 5] = [
    BuildingKind::House,
    BuildingKind::Workshop,
    BuildingKind::Store,
    BuildingKind::Ruin,
    BuildingKind::Shelter,
];

const SIDES: [&str; 6] = ["front", "back", "left", "right", "top", "bottom"];

pub(crate) struct FieldType {
    pub path: &'static str,
    pub kind: Kind,
    pub required: bool,
}

const fn required(path: &'static str, kind: Kind) -> FieldType {
    FieldType {
        path,
        kind,
        required: true,
    }
}

const fn optional(path: &'static str, kind: Kind) -> FieldType {
    FieldType {
        path,
        kind,
        required: false,
    }
}

/// What to call the floats of a range, and the range.
type Floats = (&'static str, RangeInclusive<f64>);

const FINITE: Floats = ("a finite float, such as 1.0", f64::MIN..=f64::MAX);
/// From the smallest normal `f64`: the frames and the terrain take no smaller radius.
const POSITIVE: Floats = (
    "a finite float above 0 and not below 2.2250738585072014e-308, such as 1.0",
    f64::MIN_POSITIVE..=f64::MAX,
);
/// Inside a region, far enough from its edge that no rounding puts the place in the
/// next region (a property test of `region` shows it).
const ACROSS: Floats = ("a float from 0.001 to 0.999", 0.001..=0.999);

/// The time of a turn, in seconds. Why the ranges of a motion end where they do is in
/// `docs/adr/0007-frames-and-celestial-motion.md`.
const TURN: Floats = ("a float from 1.0e-3 to 1.0e18", 1.0e-3..=1.0e18);
const HALF_TURN: Floats = ("a float from 0.0 to 3.141592653589793", 0.0..=PI);
/// In metres.
const AXIS: Floats = ("a float from 1.0 to 1.0e18", 1.0..=1.0e18);
/// The reach of a weapon, in metres.
const REACH: Floats = (
    "a float above 0 and at most 300.0",
    f64::MIN_POSITIVE..=300.0,
);
const ECCENTRICITY: Floats = ("a float from 0.0 to below 1.0", 0.0..=1.0f64.next_down());

/// The ranges of an environment. Why they end where they do is in
/// `docs/adr/0022-life-wildlife-and-combat.md`.
const PRESSURE: Floats = ("a float from 0.0 to 1.0e9", 0.0..=1.0e9);
const SHARE: Floats = ("a float from 0.0 to 1.0", 0.0..=1.0);
const TEMPERATURE: Floats = ("a float from 0.0 to 1.0e5", 0.0..=1.0e5);
const RADIATION: Floats = ("a float from 0.0 to 1.0e3", 0.0..=1.0e3);

/// The ranges of a species. Why they end where they do is in
/// `docs/adr/0022-life-wildlife-and-combat.md`.
const SIZE: Floats = ("a float from 0.01 to 100.0", 0.01..=100.0);
const SPEED: Floats = ("a float from 0.0 to 100.0", 0.0..=100.0);
const DENSITY: Floats = ("a float from 0.0 to 1.0e4", 0.0..=1.0e4);
const PROPORTION: Floats = ("a float from 0.01 to 10.0", 0.01..=10.0);

/// The most characters of the `name` of a record. The ADR, "The first record types", says why.
const MOST_NAME: usize = 64;

/// The values that a field takes. A TOML integer is not a float.
pub(crate) enum Kind {
    Text,
    Bool,
    /// The `name` of a record. It can be empty.
    Name,
    /// What the fallback says: a text that keeps to rule 4 of D3 in ADR 0011 when it is filled in.
    Template,
    PlainName,
    AuthoredId,
    OneOf(fn() -> Vec<&'static str>),
    /// From this to the largest `u32`.
    Integer(i64),
    Float(Floats),
    Pair(Floats),
    Triple(Floats),
    /// Three integers from 1 to the largest `u32`.
    Cells,
    /// An integer from 0 to `0xFFFFFF`.
    Colour,
    /// A list of any length, each value of it of this kind.
    List(&'static Kind),
}

impl Kind {
    /// What is wrong with `value`, if anything is.
    pub fn check(&self, value: &Value) -> Result<(), String> {
        let float = |floats: &Floats, value: &Value| {
            let within = |x| floats.1.contains(&x);
            value.as_float().is_some_and(within)
        };
        let list = |length, name, floats: &Floats| {
            let within =
                |list: &Vec<_>| list.len() == length && list.iter().all(|x| float(floats, x));
            (
                value.as_array().is_some_and(within),
                format!("{name} of these in brackets: {}", floats.0),
            )
        };
        let text = value.as_str();
        let (fits, what) = match self {
            Self::Text => (text.is_some(), "a string".to_owned()),
            Self::Bool => (value.is_bool(), "true or false".to_owned()),
            Self::Name => (
                text.is_some_and(|text| {
                    text.chars().count() <= MOST_NAME && !text.contains(narrator::is_refused)
                }),
                format!("a string of at most {MOST_NAME} characters, with {REFUSED}"),
            ),
            Self::Template => (
                text.is_some_and(narrator::is_template),
                format!(
                    "a string of 1 to {MOST_TEXT} characters, counted with the longest good and \
                     percentage in it, with a letter or a digit among them, and {REFUSED}"
                ),
            ),
            Self::PlainName => (
                text.is_some_and(is_segment),
                format!("a plain name of at most {MOST_SEGMENT} bytes, such as hand-lamp"),
            ),
            Self::AuthoredId => {
                let id = text.and_then(|text| text.parse::<PathId>().ok());
                (
                    id.is_some_and(|id| id.layer() == Layer::Auth),
                    format!(
                        "a path ID in the auth layer, such as auth:/realm/system, of at most \
                         {} bytes with at most {MOST_SEGMENT} in a segment",
                        Layer::Auth.most_text()
                    ),
                )
            }
            Self::OneOf(names) => (
                text.is_some_and(|text| names().contains(&text)),
                format!("one of {}", names().join(", ")),
            ),
            Self::Integer(least) => (
                value
                    .as_integer()
                    .is_some_and(|x| (*least..=u32::MAX.into()).contains(&x)),
                format!("an integer from {least} to {}", u32::MAX),
            ),
            Self::Float(floats) => (float(floats, value), floats.0.to_owned()),
            Self::Pair(floats) => list(2, "two", floats),
            Self::Triple(floats) => list(3, "three", floats),
            Self::Cells => {
                let cells = |x: &Value| Self::Integer(1).check(x).is_ok();
                let within = |list: &Vec<_>| list.len() == 3 && list.iter().all(cells);
                (
                    value.as_array().is_some_and(within),
                    format!(
                        "three of these in brackets: an integer from 1 to {}",
                        u32::MAX
                    ),
                )
            }
            Self::Colour => (
                value
                    .as_integer()
                    .is_some_and(|x| (0..=0xFF_FFFF).contains(&x)),
                "an integer from 0 to 16777215, such as 0x336699".to_owned(),
            ),
            Self::List(each) => {
                let what = "must be a list in brackets";
                let Some(list) = value.as_array() else {
                    return Err(format!("{what}, not {value}"));
                };
                let check = |value| each.check(value);
                return list
                    .iter()
                    .try_for_each(check)
                    .map_err(|why| format!("{what}, each of which {why}"));
            }
        };
        if fits {
            Ok(())
        } else {
            Err(format!("must be {what}, not {value}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `stops` of a line are such a list.
    #[test]
    fn a_list_of_path_ids_takes_authored_ids_alone() {
        let list = Kind::List(&Kind::AuthoredId);
        let of = |ids: &[&str]| list.check(&ids.to_vec().into());
        assert_eq!(of(&["auth:/a/b", "auth:/a/c"]), Ok(()));
        assert_eq!(of(&[]), Ok(()));
        let why = of(&["auth:/a/b", "gen:/a/b"]).unwrap_err();
        let expected =
            "must be a list in brackets, each of which must be a path ID in the auth layer";
        assert!(why.starts_with(expected), "{why}");
        assert!(why.ends_with("not \"gen:/a/b\""), "{why}");
    }
}
