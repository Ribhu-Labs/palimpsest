//! Content packs and settings, through the public API: the load order, the merge,
//! the conflict report, and every mistake that the loader reports. The rules are in
//! `docs/adr/0004-content-pack-format.md`.

use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::PI,
    ffi::OsStr,
    fs,
    ops::Deref,
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::{Path, PathBuf},
    process::{self, Command},
    sync::mpsc,
    thread,
    time::Duration,
};

use palimpsest_core::{
    command::{Command as Order, CommandError, Core},
    environment::Environment,
    generators::{
        Behaviour, BiomeKind, Body, BodyPlan, Content, Diet, GeneratorSet, Params, RegionParams,
        Site, SiteKind, SiteParams, Species, TerrainParams,
    },
    pack::{Pack, Problem, Problems},
    path_id::{Layer, PathId},
    record::RecordType,
    region::Region,
    save::LoadError,
    setting::{AuthoredShip, GeneratorParams, ModuleKind, Setting},
    ship::{ModulePlace, ShipState},
};
use proptest::{collection::vec, option, prelude::*, sample::select};
use toml::{Table, Value};

fn load(setting: &str) -> Result<Setting, Problems> {
    let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs");
    Setting::load(&packs.join(setting))
}

fn demo() -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Setting::load(&root.join("settings/demo/setting.toml")).unwrap_or_else(|e| panic!("{e}"))
}

fn load_order(setting: &Setting) -> Vec<&str> {
    let packs = setting.packs().iter();
    packs.map(|pack| pack.manifest.id.as_str()).collect()
}

/// Checks that these are the problems, in this order: pack, file, record, field and
/// a part of the message, with "" for a part of the place that is not named.
fn assert_problems(setting: &str, expected: &[[&str; 5]]) {
    let Err(Problems(problems)) = load(setting) else {
        panic!("{setting} loads");
    };
    let text = |part: &Option<String>| part.clone().unwrap_or_default();
    let found: Vec<_> = problems
        .iter()
        .map(|p| [&p.pack, &p.file, &p.record, &p.field].map(text))
        .collect();
    let places: Vec<_> = expected.iter().map(|e| [e[0], e[1], e[2], e[3]]).collect();
    assert_eq!(found, places, "{problems:#?}");
    for (problem, expected) in problems.iter().zip(expected) {
        let shown = problem.to_string();
        assert!(problem.message.contains(expected[4]), "{shown}");
        // What a person reads names the same place.
        assert!(expected.iter().all(|part| shown.contains(part)), "{shown}");
    }
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

// -- load order ---------------------------------------------------------------

#[test]
fn packs_that_do_not_depend_on_each_other_load_in_the_order_of_the_setting() {
    let setting = load("order/no-dependencies.toml").unwrap();
    assert_eq!(load_order(&setting), ["other", "base"]);
}

#[test]
fn a_pack_loads_after_its_dependencies() {
    // The setting lists addon, other, base and patch.
    let setting = load("order/dependencies.toml").unwrap();
    assert_eq!(load_order(&setting), ["other", "base", "addon", "patch"]);
}

#[test]
fn a_missing_dependency_is_reported_by_name() {
    let message = "needs the pack `gone`, version 2.1.0 or later, which the setting does not list";
    assert_problems(
        "dependencies/missing.toml",
        &[["lost", "pack.toml", "", "dependencies", message]],
    );
}

#[test]
fn a_dependency_with_a_version_that_is_too_low_is_reported_by_name() {
    // 1.9.0 is below 1.10.0 as a version, and above it as text.
    let message = "needs the pack `old`, version 1.10.0 or later, but the setting has 1.9.0";
    assert_problems(
        "dependencies/too-old.toml",
        &[["eager", "pack.toml", "", "dependencies", message]],
    );
}

#[test]
fn a_cycle_is_reported_by_the_names_of_the_packs_in_it() {
    // The pack `outside` only depends on the cycle.
    assert_problems(
        "dependencies/cycle.toml",
        &[[
            "a",
            "pack.toml",
            "",
            "dependencies",
            "a cycle of dependencies: a, b, c, a",
        ]],
    );
}

#[test]
fn a_setting_has_each_pack_once() {
    let Err(Problems(problems)) = load("dependencies/same-id.toml") else {
        panic!("it loads");
    };
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].pack.as_deref(), Some("old"));
    assert_eq!(problems[0].field.as_deref(), Some("packs"));
}

#[test]
fn a_setting_or_a_pack_that_is_not_there_is_reported() {
    let Err(Problems(problems)) = load("no-such-setting.toml") else {
        panic!("it loads");
    };
    let file = problems[0].file.as_deref().unwrap();
    assert!(file.ends_with("no-such-setting.toml"), "{file}");
    assert_eq!(problems.len(), 1);

    let Err(Problems(problems)) = load("dependencies/no-such-pack.toml") else {
        panic!("it loads");
    };
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].pack.as_deref(), Some("nowhere"));
    assert_eq!(problems[0].file.as_deref(), Some("pack.toml"));
}

// -- merge and conflict report ------------------------------------------------

#[test]
fn a_later_pack_changes_single_fields() {
    let setting = load("merge/setting.toml").unwrap();
    let anvil = setting.record(RecordType::Body, "auth:/rim/lode/anvil");
    let anvil = anvil.unwrap();
    let value = |field| anvil.get(field).unwrap().clone();
    assert_eq!(value("name"), Value::from("Third Anvil"));
    assert_eq!(value("radius"), Value::from(2_500_000.0));
    assert_eq!(value("kind"), Value::from("planet"));
    assert_eq!(value("region_grid"), Value::from(1000));

    // A table merges key by key: each pack set a parameter.
    let terrain = &setting.generator_params().terrain;
    let expected = TerrainParams {
        amplitude: 200.0,
        wavelength: 50_000.0,
        octaves: 4,
    };
    assert_eq!(*terrain, expected);

    let kinds: Vec<_> = setting.records(RecordType::ItemKind).collect();
    assert_eq!(kinds.len(), 1);
    assert_eq!(kinds[0].0, "rope");
    assert!(setting.record(RecordType::Realm, "rope").is_none());
}

#[test]
fn the_conflict_report_names_the_pack_of_every_field() {
    let setting = load("merge/setting.toml").unwrap();
    let report: Vec<_> = setting
        .conflict_report()
        .iter()
        .map(|source| {
            let (record_type, id) = (source.record_type.name(), source.id);
            let (field, pack) = (source.field, source.pack);
            let overrode = source.overrode.join(" ");
            format!("{record_type} {id} {field}: {pack} [{overrode}]")
        })
        .collect();
    let expected = [
        "realm auth:/rim name: first []",
        "system auth:/rim/lode name: first []",
        "body auth:/rim/lode/anvil kind: first []",
        "body auth:/rim/lode/anvil name: third [first second]",
        "body auth:/rim/lode/anvil radius: third [first]",
        "body auth:/rim/lode/anvil region_grid: first []",
        "item_kind rope name: third []",
        "generator_params terrain params.amplitude: second [first]",
        "generator_params terrain params.octaves: first []",
        "generator_params terrain params.wavelength: third []",
    ];
    assert_eq!(report, expected);
}

#[test]
fn a_game_gives_the_environment_of_a_body_as_the_packs_merge_it() {
    let setting = load("environment/setting.toml").unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new_game(setting, 0).unwrap();
    // The temperature is that of the later pack, and the rest that of the first.
    let expected = Environment {
        pressure: 60_000.0,
        oxygen: 0.1,
        temperature: 250.0,
        radiation: 0.002,
        toxicity: 0.3,
    };
    assert_eq!(
        core.environment(&id("auth:/rim/lode/anvil")),
        Some(expected)
    );
    // A body without the table, and an ID that is no body.
    assert_eq!(core.environment(&id("auth:/rim/lode/pebble")), None);
    assert_eq!(core.environment(&id("auth:/rim/lode")), None);
}

// -- mistakes -----------------------------------------------------------------

#[test]
fn each_mistake_in_a_pack_is_reported_with_its_place() {
    let expected = [
        ["big-integer.toml", "", "", "line 3"],
        ["duplicate-key.toml", "", "", "duplicate key"],
        [
            "empty-table.toml",
            r#"realm "auth:/empty-table""#,
            "colour",
            "a realm has no such field",
        ],
        [
            "generated-id.toml",
            r#"system "gen:/rim/lode""#,
            "id",
            "must be a path ID in the auth layer",
        ],
        [
            "infinite.toml",
            r#"body "auth:/rim/lode/infinite""#,
            "radius",
            "must be a finite float above 0 and not below 2.2250738585072014e-308, such as 1.0, not inf",
        ],
        [
            "integer-for-float.toml",
            r#"body "auth:/rim/lode/integer""#,
            "radius",
            "must be a finite float above 0 and not below 2.2250738585072014e-308, such as 1.0, not 3000000",
        ],
        [
            "nan-in-array.toml",
            r#"item "auth:/rim/lode/anvil/r0-0-0/site-0/coil""#,
            "position",
            "nan",
        ],
        ["no-id.toml", "realm number 2", "id", "is missing"],
        ["not-a-list.toml", "realm", "", "[[realm]]"],
        [
            "not-a-table.toml",
            r#"generator_params "site""#,
            "params",
            "must be a table, not 3",
        ],
        ["not-an-id.toml", r#"system "rim/lode""#, "id", "path ID"],
        ["number-as-id.toml", "item_kind number 1", "id", "a string"],
        [
            "out-of-range.toml",
            r#"body "auth:/rim/lode/flat""#,
            "region_grid",
            "must be an integer from 1 to 4294967295, not 0",
        ],
        [
            "quoted-path.toml",
            r#"generator_params "resident""#,
            r#""params.residents""#,
            "no such field",
        ],
        [
            "twice-2.toml",
            r#"item_kind "rope""#,
            "id",
            "records/twice-1.toml",
        ],
        [
            "unknown-choice.toml",
            r#"site "auth:/rim/lode/anvil/r0-0-0/site-0""#,
            "kind",
            "must be one of settlement, ruin, cave, wild, anomaly",
        ],
        [
            "unknown-field.toml",
            r#"realm "auth:/unknown-field""#,
            "colour",
            "a realm has no such field",
        ],
        [
            "unknown-generator.toml",
            r#"generator_params "weather""#,
            "id",
            "must be one of galaxy, line, port, region, resident, site, species, system, terrain",
        ],
        [
            "unknown-parameter.toml",
            r#"generator_params "terrain""#,
            "params.hight",
            "no such field",
        ],
        ["unknown-type.toml", "starship", "", "no such record type"],
        [
            "wrong-type.toml",
            r#"body "auth:/rim/lode/wrong""#,
            "name",
            "must be a string",
        ],
    ];
    let files = expected.map(|[file, ..]| format!("records/{file}"));
    let expected: Vec<_> = expected
        .iter()
        .zip(&files)
        .map(|(e, file)| ["broken", file.as_str(), e[1], e[2], e[3]])
        .collect();
    assert_problems("broken/setting.toml", &expected);
}

#[test]
fn an_item_kind_that_is_not_a_plain_name_is_reported() {
    let expected = [
        r#"item_kind """#,
        r#"item_kind "Rope""#,
        r#"item_kind "hand lamp""#,
        r#"item_kind "hand/lamp""#,
        r#"item_kind "hand\0lamp""#,
    ]
    .map(|record| {
        [
            "bad-names",
            "records/items.toml",
            record,
            "id",
            "must be a plain name",
        ]
    });
    assert_problems("bad-names/setting.toml", &expected);
}

#[test]
fn a_manifest_and_a_setting_are_checked() {
    let manifest = |text: &str| {
        let files = BTreeMap::from([("pack.toml".to_owned(), text.to_owned())]);
        Pack::parse("folder", &files)
    };
    assert!(manifest("id = 'a'\nversion = '1.0.0'").is_ok());
    for (text, message) in [
        ("version = '1.0.0'", "id"),
        ("id = 'a'", "version"),
        ("id = 'A'\nversion = '1.0.0'", "plain name"),
        ("id = 'a'\nversion = '1.0'", "major.minor.patch"),
        ("id = 'a'\nversion = '1.0.0.0'", "major.minor.patch"),
        ("id = 'a'\nversion = '1.0.x'", "major.minor.patch"),
        ("id = 'a'\nversion = '1.0.+1'", "major.minor.patch"),
        ("id = 'a'\nversion = '01.0.0'", "major.minor.patch"),
        ("id = 'a'\nversion = '1.0.0'\nauthor = 'b'", "author"),
        (
            "id = 'a'\nversion = '1.0.0'\n[[dependencies]]\nid = 'b'",
            "version",
        ),
        (
            "id = 'a'\nversion = '1.0.0'\n[[dependencies]]\nid = 'b'\nversion = '1.0.0'\nsoft = true",
            "unknown field `soft`",
        ),
    ] {
        let Problems(problems) = manifest(text).unwrap_err();
        assert_eq!(problems.len(), 1, "{text}");
        let shown = problems[0].to_string();
        assert!(
            shown.contains("pack.toml") && shown.contains(message),
            "{shown}"
        );
        assert!(shown.contains("folder") || shown.contains("`A`"), "{shown}");
    }
    let Problems(problems) = Pack::parse("folder", &BTreeMap::new()).unwrap_err();
    assert_eq!(problems[0].file.as_deref(), Some("pack.toml"));

    let Err(Problems(problems)) = load("dependencies/bad-setting.toml") else {
        panic!("it loads");
    };
    assert_eq!(problems[0].field.as_deref(), Some("id"));
}

#[test]
fn what_is_missing_from_the_merged_records_is_reported() {
    let place = |pack, record, field, message| {
        let file = if pack == "first" {
            "records/world.toml"
        } else {
            "records/changes.toml"
        };
        [pack, file, record, field, message]
    };
    let misspelt = r#"body "auth:/rim/lode/anvi""#;
    let tongs = r#"body "auth:/rim/lode/tongs""#;
    let hut = r#"item "auth:/rim/lode/anvil/r0-0-0/site-0/hut""#;
    let system = "must be directly under a system";
    assert_problems(
        "incomplete/setting.toml",
        &[
            place(
                "first",
                r#"realm "auth:/rim/inner""#,
                "id",
                "must have one segment",
            ),
            place(
                "first",
                r#"system "auth:/nowhere/lode""#,
                "id",
                "must be directly under a realm",
            ),
            place("first", r#"body "auth:/rim/dust/cinder""#, "id", system),
            place("second", misspelt, "kind", "is missing"),
            place("second", misspelt, "radius", "is missing"),
            place(
                "second",
                r#"body "auth:/rim/lode/anvil""#,
                "parent",
                "no body has the ID auth:/rim/lode/hammer",
            ),
            place(
                "first",
                r#"body "auth:/rim/lode/anvil/cinder""#,
                "id",
                system,
            ),
            // The pack that set the field, although a later one has the record.
            place(
                "first",
                r#"body "auth:/rim/lode/chisel""#,
                "parent",
                "no body has the ID auth:/rim/lode/no-first",
            ),
            // No pack set the radius, so the last one that has the record. Both set the
            // parent, so the last one too.
            place("second", tongs, "radius", "is missing"),
            place(
                "second",
                tongs,
                "parent",
                "no body has the ID auth:/rim/lode/no-second",
            ),
            place(
                "first",
                r#"building "auth:/rim/lode/anvil/r0-0-0/site-0/hut/shed""#,
                "id",
                "must be directly under a site",
            ),
            place(
                "second",
                r#"building "auth:/rim/lode/anvil/r0-0-0/site-1/hut""#,
                "id",
                "must be directly under a site",
            ),
            place(
                "first",
                r#"item "auth:/rim/lode/anvil/coil""#,
                "id",
                "must be directly under a site or a building",
            ),
            place("second", hut, "id", "a building has this ID"),
            place("second", hut, "kind", "no item_kind has the ID rope"),
            place(
                "first",
                r#"item "auth:/rim/lode/anvil/r0-0-0/site-1/coil""#,
                "id",
                "must be directly under a site or a building",
            ),
        ],
    );
}

#[test]
fn what_no_region_or_generator_can_use_is_reported() {
    let place = |record, field, message| ["unusable", "records/world.toml", record, field, message];
    let sites = "must be directly under a region of a body";
    assert_problems(
        "unusable/setting.toml",
        &[
            place(r#"site "auth:/rim/lode/forge/r0-0-0/site-0""#, "id", sites),
            place(r#"site "auth:/rim/lode/pebble/r0-0-2/site-0""#, "id", sites),
            place(
                r#"generator_params "region""#,
                "params",
                "add up to more than 1",
            ),
            place(
                r#"generator_params "resident""#,
                "params",
                "at most 1000 residents, not 1001",
            ),
            place(
                r#"generator_params "site""#,
                "params",
                "a chance is from 0 to 1",
            ),
            // No pack sets the terrain's parameters, so the body's radius is at fault.
            place(
                r#"body "auth:/rim/lode/pebble""#,
                "radius",
                "on a body of radius 100",
            ),
        ],
    );
}

#[test]
fn a_chance_that_no_pack_sets_counts_in_the_sum_with_its_default() {
    let dir = scratch("chances");
    let load = |more: &str| {
        let records = "[[generator_params]]\nid = 'region'\nparams.settlement = 0.6\n";
        load_records(&dir, &format!("{records}{more}"))
    };
    // 0.6 + 0.15 + 0.15 + 0.2 = 1.1.
    let (place, message) = only_problem(load(""));
    let record = r#"generator_params "region""#;
    assert_eq!(place, ["pack", "records/a.toml", record, "params"]);
    let expected = "the chances of all site kinds add up to more than 1: [0.6, 0.15, 0.15, 0.2]";
    assert_eq!(message, expected);
    // With another chance lowered they add up to 1.
    load("params.wild = 0.1").unwrap_or_else(|e| panic!("{e}"));
}

/// Reads one record of a pack, with the line `field` in it.
fn parse_field(record_type: &str, id: &str, field: &str) -> Result<Pack, Problems> {
    let record = format!("[[{record_type}]]\nid = '{id}'\n{field}");
    let files = BTreeMap::from([
        (
            "pack.toml".to_owned(),
            "id = 'pack'\nversion = '1.0.0'".to_owned(),
        ),
        ("records/a.toml".to_owned(), record),
    ]);
    Pack::parse("pack", &files)
}

/// The fields of a market but its good.
const MARKET_NUMBERS: [&str; 8] = [
    "stock",
    "target_stock",
    "capacity",
    "production_per_tick",
    "consumption_per_tick",
    "base_price",
    "min_price",
    "max_price",
];

#[test]
fn every_field_takes_its_values_and_refuses_others() {
    const INTEGER: (&[&str], &[&str]) = (
        &["0", "4294967295"],
        &["-1", "4294967296", "9223372036854775807", "1.0"],
    );
    // Its last number is the `f64` next to pi.
    const HALF_TURN: (&[&str], &[&str], &str) = (
        &["0.0", "3.141592653589793"],
        &["3.1415926535897936", "-5.0e-324", "1", "inf", "nan"],
        "must be a float from 0.0 to 3.141592653589793",
    );
    let finite = |field| {
        let good: &[_] = &["0.0", "-1.7976931348623157e308"];
        let bad: &[_] = &["1", "inf", "-inf", "nan", "'1.0'"];
        (field, good, bad, "must be a finite float, such as 1.0")
    };
    let count = |field| {
        let what = "must be an integer from 0 to 4294967295";
        (field, INTEGER.0, INTEGER.1, what)
    };
    let flag = |field| {
        let good: &[_] = &["true", "false"];
        let bad: &[_] = &["1", "0", "'true'", "[true]"];
        (field, good, bad, "must be true or false, not ")
    };
    // Longer than a name, and with characters that a name may not have.
    let any_text: &str = format!(r#""a\nb\u202Ec{}""#, "d".repeat(64)).leak();
    let texts: &[&str] = &["''", "'Any text'", any_text];
    let text = |field| (field, texts, &["1"][..], "must be a string, not ");
    // A character can have more than one byte.
    let quoted = |text: String| -> &str { format!("'{text}'").leak() };
    let [longest, too_long] = [64, 65].map(|length| quoted("\u{e9}".repeat(length)));
    let names: &[&str] = &["''", "'Any name'", longest];
    let no_names: &[&str] = &[too_long, "\"a\\nb\"", "\"a\\u007Fb\"", "\"a\\u202Eb\"", "1"];
    let what = "must be a string of at most 64 characters, with no control character, and none of \
                U+061C, U+200B, U+200E, U+200F, U+2028 to U+202E, U+2060 to U+206F, U+FEFF and \
                U+E0000 to U+E007F, not ";
    let a_name = ("name", names, no_names, what);
    // Of 280 characters, and with what stands for the longest good and percentage.
    let [longest, too_long] = [280, 281].map(|length| quoted("\u{e9}".repeat(length)));
    let [full, too_full] =
        [214, 215].map(|length| quoted("{good}{percent}".to_owned() + &"x".repeat(length)));
    // 288 characters as it is written, and 64 with the percentage in it.
    let braces = quoted("{percent}".repeat(32));
    let templates: &[&str] = &[
        "'x'",
        "'{good} by {percent}, {other}'",
        longest,
        full,
        braces,
    ];
    let no_templates: &[&str] = &[
        "''",
        too_long,
        too_full,
        "\"a\\nb\"",
        "\"a\\u007Fb\"",
        "\"a\\u202Eb\"",
        "' '",
        "1",
    ];
    let template = |field| {
        let what = "must be a string of 1 to 280 characters, counted with the longest good and \
                    percentage in it, with a letter or a digit among them, and no control \
                    character, and none of U+061C, U+200B, U+200E, U+200F, U+2028 to U+202E, \
                    U+2060 to U+206F, U+FEFF and U+E0000 to U+E007F, not ";
        (field, templates, no_templates, what)
    };
    let positive = |field| {
        let good: &[_] = &["2.2250738585072014e-308", "1.7976931348623157e308"];
        let bad: &[_] = &["0.0", "-1.0", "1", "inf", "nan"];
        let what = "must be a finite float above 0 and not below 2.2250738585072014e-308";
        (field, good, bad, what)
    };
    // Metres, from the centre of the site.
    let position = (
        "position",
        &["[0.0, -1.0e300]"][..],
        &[
            "[0.0]",
            "[0.0, 0.0, 0.0]",
            "[inf, 0.0]",
            "[0.0, inf]",
            "0.0",
        ][..],
        "must be two of these in brackets: a finite float, such as 1.0",
    );
    let fields = [
        (
            "realm",
            "auth:/a",
            vec![
                a_name,
                (
                    "system_grid",
                    &["1", "4294967295"],
                    &["0", "-1", "4294967296", "1.0", "'1'"],
                    "must be an integer from 1 to 4294967295",
                ),
            ],
        ),
        (
            "system",
            "auth:/a",
            vec![
                a_name,
                (
                    "position",
                    &["[0.0, -1.7976931348623157e308, 1.0]"],
                    &[
                        "[0.0, 0.0]",
                        "[0.0, 0.0, 0.0, 0.0]",
                        "[1, 0.0, 0.0]",
                        "[0.0, 0.0, nan]",
                        "[inf, 0.0, 0.0]",
                        "0.0",
                    ],
                    "must be three of these in brackets: a finite float, such as 1.0",
                ),
            ],
        ),
        (
            "body",
            "auth:/a",
            vec![
                a_name,
                (
                    "kind",
                    &["'star'", "'planet'", "'moon'"],
                    &["'comet'", "1"],
                    "must be one of star, planet, moon",
                ),
                (
                    "parent",
                    &["'auth:/a/b'"],
                    &["'gen:/a/b'", "'a/b'", "1"],
                    "must be a path ID in the auth layer",
                ),
                (
                    "radius",
                    &["2.2250738585072014e-308", "1.7976931348623157e308"],
                    &[
                        "0.0",
                        "2.0e-308",
                        "2.225073858507201e-308",
                        "-1.0",
                        "1",
                        "inf",
                        "nan",
                    ],
                    "must be a finite float above 0 and not below 2.2250738585072014e-308",
                ),
                (
                    "region_grid",
                    &["1", "4294967295"],
                    &["0", "4294967296", "1.0"],
                    "must be an integer from 1 to 4294967295",
                ),
                (
                    "gm",
                    &["2.2250738585072014e-308", "1.7976931348623157e308"],
                    &[
                        "0.0",
                        "2.0e-308",
                        "2.225073858507201e-308",
                        "-1.0",
                        "1",
                        "inf",
                        "nan",
                    ],
                    "must be a finite float above 0 and not below 2.2250738585072014e-308",
                ),
                (
                    "rotation_period",
                    &["1.0e-3", "1.0e18"],
                    &[
                        "0.0009999999999999998",
                        "1.0000000000000001e18",
                        "0.0",
                        "-1.0",
                        "1",
                        "inf",
                        "nan",
                    ],
                    "must be a float from 1.0e-3 to 1.0e18",
                ),
                ("axial_tilt", HALF_TURN.0, HALF_TURN.1, HALF_TURN.2),
                (
                    "orbit.semi_major_axis",
                    &["1.0", "1.0e18"],
                    &[
                        "0.9999999999999999",
                        "1.0000000000000001e18",
                        "0.0",
                        "-1.0",
                        "1",
                        "inf",
                        "nan",
                    ],
                    "must be a float from 1.0 to 1.0e18",
                ),
                (
                    "orbit.eccentricity",
                    // Up to the last number below 1.
                    &["0.0", "0.9999999999999999"],
                    &["1.0", "-5.0e-324", "0", "inf", "nan"],
                    "must be a float from 0.0 to below 1.0",
                ),
                ("orbit.inclination", HALF_TURN.0, HALF_TURN.1, HALF_TURN.2),
                finite("orbit.ascending_node"),
                finite("orbit.argument_of_periapsis"),
                finite("orbit.mean_anomaly_at_epoch"),
                (
                    "environment.pressure",
                    &["0.0", "1.0e9"],
                    &["-5.0e-324", "1000000000.0000001", "1", "inf", "nan"],
                    "must be a float from 0.0 to 1.0e9",
                ),
                (
                    "environment.oxygen",
                    &["0.0", "1.0"],
                    &["-5.0e-324", "1.0000000000000002", "1", "inf", "nan"],
                    "must be a float from 0.0 to 1.0",
                ),
                (
                    "environment.temperature",
                    &["0.0", "1.0e5"],
                    &["-5.0e-324", "100000.00000000001", "1", "inf", "nan"],
                    "must be a float from 0.0 to 1.0e5",
                ),
                (
                    "environment.radiation",
                    &["0.0", "1.0e3"],
                    &["-5.0e-324", "1000.0000000000001", "1", "inf", "nan"],
                    "must be a float from 0.0 to 1.0e3",
                ),
                (
                    "environment.toxicity",
                    &["0.0", "1.0"],
                    &["-5.0e-324", "1.0000000000000002", "1", "inf", "nan"],
                    "must be a float from 0.0 to 1.0",
                ),
            ],
        ),
        (
            "species",
            "auth:/a",
            vec![
                (
                    "body_plan",
                    &["'biped'", "'quadruped'", "'hexapod'", "'winged'"],
                    &["'serpent'", "1"],
                    "must be one of biped, quadruped, hexapod, winged",
                ),
                (
                    "size",
                    &["0.01", "100.0"],
                    &["0.009999999999999998", "100.00000000000001", "1", "nan"],
                    "must be a float from 0.01 to 100.0",
                ),
                (
                    "diet",
                    &["'plants'", "'meat'", "'both'"],
                    &["'air'", "1"],
                    "must be one of plants, meat, both",
                ),
                (
                    "behaviour",
                    &["'grazer'", "'herd'", "'pack-hunter'", "'flier'"],
                    &["'swimmer'", "1"],
                    "must be one of grazer, herd, pack-hunter, flier",
                ),
                (
                    "speed",
                    &["0.0", "100.0"],
                    &["-5.0e-324", "100.00000000000001", "1", "nan"],
                    "must be a float from 0.0 to 100.0",
                ),
                (
                    "density",
                    &["0.0", "1.0e4"],
                    &["-5.0e-324", "10000.000000000002", "1", "nan"],
                    "must be a float from 0.0 to 1.0e4",
                ),
                (
                    "biomes",
                    &["['polar-lowland']", "[]"],
                    &["['sea']", "'polar-lowland'", "[1]"],
                    "must be a list in brackets",
                ),
                (
                    "proportions",
                    &["[0.01, 10.0, 1.0]"],
                    &["[0.009, 1.0, 1.0]", "[1.0, 1.0, 10.1]", "[1.0, 1.0]"],
                    "must be three of these in brackets: a float from 0.01 to 10.0",
                ),
                (
                    "colour",
                    &["0", "0xFFFFFF"],
                    &["-1", "0x1000000", "1.0"],
                    "must be an integer from 0 to 16777215",
                ),
            ],
        ),
        (
            "site",
            "auth:/a",
            vec![
                a_name,
                (
                    "kind",
                    &["'settlement'", "'ruin'", "'cave'", "'wild'", "'anomaly'"],
                    &["'house'", "1"],
                    "must be one of settlement, ruin, cave, wild, anomaly",
                ),
                (
                    "position",
                    &["[0.001, 0.999]", "[0.999, 0.001]"],
                    &[
                        "[0.0009, 0.5]",
                        "[0.5, 0.0009]",
                        "[0.9991, 0.5]",
                        "[0.5, 0.9991]",
                        "[0.5]",
                        "[0.5, 0.5, 0.5]",
                        "0.5",
                    ],
                    "must be two of these in brackets: a float from 0.001 to 0.999",
                ),
                (
                    "leads_to",
                    &["'auth:/a/b/c/r0-0-0/d'"],
                    &["'gen:/a/b/c/r0-0-0/d'", "'a/b'", "1"],
                    "must be a path ID in the auth layer",
                ),
            ],
        ),
        (
            "building",
            "auth:/a",
            vec![
                (
                    "kind",
                    &["'house'", "'workshop'", "'store'", "'ruin'", "'shelter'"],
                    &["'cave'", "1"],
                    "must be one of house, workshop, store, ruin, shelter",
                ),
                position,
                (
                    "footprint",
                    &[
                        "[0.5, 12.0]",
                        "[2.2250738585072014e-308, 1.7976931348623157e308]",
                    ],
                    &[
                        "[0.0, 1.0]",
                        "[2.225073858507201e-308, 1.0]",
                        "[1.0, -1.0]",
                        "[1.0, inf]",
                        "[1.0]",
                        "[1.0, 1.0, 1.0]",
                    ],
                    "must be two of these in brackets: a finite float above 0 and not below 2.2250738585072014e-308",
                ),
            ],
        ),
        (
            "item",
            "auth:/a",
            vec![
                (
                    "kind",
                    &["'hand-lamp'"],
                    &["'Hand lamp'", "''", "1"],
                    "must be a plain name",
                ),
                position,
            ],
        ),
        (
            "market",
            "auth:/a",
            [(
                "good",
                &["'hand-lamp'"][..],
                &["'Hand lamp'", "''", "1"][..],
                "must be a plain name",
            )]
            .into_iter()
            .chain(MARKET_NUMBERS.map(count))
            .collect(),
        ),
        (
            "player",
            "auth:/a",
            vec![
                (
                    "body",
                    &["'auth:/a/b/c'"],
                    &["'gen:/a/b/c'", "'a/b/c'", "1"],
                    "must be a path ID in the auth layer",
                ),
                (
                    "position",
                    &["[0.0, 3.0e6, -1.0e300]"],
                    &[
                        "[0.0, 0.0]",
                        "[0.0, 0.0, 0.0, 0.0]",
                        "[1, 0.0, 0.0]",
                        "[0.0, 0.0, nan]",
                        "0.0",
                    ],
                    "must be three of these in brackets: a finite float, such as 1.0",
                ),
                count("money"),
            ],
        ),
        (
            "item_kind",
            "a",
            vec![
                a_name,
                flag("feeds"),
                flag("waters"),
                count("heals"),
                (
                    "protects",
                    &["[]", "['oxygen', 'temperature', 'radiation', 'toxins']"],
                    &["['pressure']", "'oxygen'", "[1]", "true"],
                    "must be a list in brackets",
                ),
                (
                    "damage",
                    &["1", "4294967295"],
                    &["0", "-1", "4294967296", "1.0"],
                    "must be an integer from 1 to 4294967295",
                ),
                (
                    "reach",
                    &["2.2250738585072014e-308", "300.0"],
                    &["0.0", "-1.0", "300.00000000000006", "1", "inf", "nan"],
                    "must be a float above 0 and at most 300.0",
                ),
                flag("ranged"),
            ],
        ),
        (
            "line",
            "auth:/a",
            vec![
                a_name,
                (
                    "kind",
                    &["'tram'", "'train'", "'bus'", "'shuttle'", "'ferry'"],
                    &["'taxi'", "1"],
                    "must be one of tram, train, bus, shuttle, ferry",
                ),
                (
                    "stops",
                    &["[]", "['auth:/a/b', 'auth:/a/b']"],
                    &["'auth:/a'", "['gen:/a/b']", "['a', 1]"],
                    "must be a list in brackets",
                ),
                (
                    "minutes",
                    &["1", "4294967295"],
                    &["0", "4294967296", "1.0"],
                    "must be an integer from 1 to 4294967295",
                ),
                (
                    "vehicles",
                    &["1", "4294967295"],
                    &["0", "4294967296", "1.0"],
                    "must be an integer from 1 to 4294967295",
                ),
                count("capacity"),
                count("fare"),
            ],
        ),
        (
            "ship",
            "auth:/a",
            vec![
                a_name,
                (
                    "site",
                    &["'auth:/a/b/c/r0-0-0/d'"],
                    &["'gen:/a/b/c/r0-0-0/d'", "'a/b'", "1"],
                    "must be a path ID in the auth layer",
                ),
                position,
                positive("mass"),
                (
                    "bays",
                    &["1", "4294967295"],
                    &["0", "4294967296", "1.0"],
                    "must be an integer from 1 to 4294967295",
                ),
                (
                    "modules",
                    &["[]", "['a', 'hand-lamp', 'a']"],
                    &["'a'", "['Hand lamp']", "['a', 1]", "['auth:/a']"],
                    "must be a list in brackets",
                ),
            ],
        ),
        (
            "module_kind",
            "a",
            vec![
                a_name,
                (
                    "role",
                    &["'engine'"],
                    &["'Main engine'", "''", "1"],
                    "must be a plain name",
                ),
                positive("mass"),
                count("price"),
                (
                    "size",
                    &["[1, 1, 1]", "[4294967295, 2, 3]"],
                    &[
                        "[0, 1, 1]",
                        "[1, 1, 4294967296]",
                        "[1.0, 1, 1]",
                        "[1, 1]",
                        "[1, 1, 1, 1]",
                        "1",
                    ],
                    "must be three of these in brackets: an integer from 1 to 4294967295",
                ),
                (
                    "joins",
                    &["[]", "['front', 'back', 'left', 'right', 'top', 'bottom']"],
                    &["'front'", "['aft']", "[1]"],
                    "must be a list in brackets",
                ),
                positive("thrust"),
                count("fuel_capacity"),
                positive("jump_range"),
            ],
        ),
        ("generator_params", "galaxy", vec![finite("cell_size")]),
        ("generator_params", "port", vec![count("ports")]),
        (
            "generator_params",
            "line",
            vec![count("seats"), count("fare")],
        ),
        (
            "generator_params",
            "region",
            ["settlement", "ruin", "cave", "wild"].map(finite).to_vec(),
        ),
        ("generator_params", "resident", vec![count("residents")]),
        (
            "generator_params",
            "site",
            ["building_chance", "container_chance", "item_chance"]
                .map(finite)
                .to_vec(),
        ),
        (
            "generator_params",
            "system",
            ["planet_chance", "moon_chance"].map(finite).to_vec(),
        ),
        (
            "generator_params",
            "terrain",
            vec![finite("amplitude"), finite("wavelength"), count("octaves")],
        ),
        (
            "narrator_prompt",
            "market-news",
            [text("system"), text("request")]
                .into_iter()
                .chain(["fallback_more", "fallback_less", "fallback_same"].map(template))
                .collect(),
        ),
    ];
    for (record_type, id, fields) in fields {
        for (name, good, bad, message) in fields {
            let field = match record_type {
                "generator_params" => format!("params.{name}"),
                _ => name.to_owned(),
            };
            for value in good {
                let read = parse_field(record_type, id, &format!("{field} = {value}"));
                assert!(read.is_ok(), "{record_type} {field} = {value}: {read:?}");
            }
            for value in bad {
                let read = parse_field(record_type, id, &format!("{field} = {value}"));
                let Err(Problems(problems)) = read else {
                    panic!("{record_type} takes {field} = {value}");
                };
                assert_eq!(problems.len(), 1, "{problems:?}");
                assert_eq!(problems[0].field.as_deref(), Some(field.as_str()));
                let shown = &problems[0].message;
                assert!(shown.starts_with(message), "{field} = {value}: {shown}");
            }
        }
    }
}

#[test]
fn every_type_of_record_takes_only_its_ids() {
    let types = RecordType::ALL.map(RecordType::name);
    for record_type in types {
        let takes: Vec<_> = ["auth:/a", "gen:/a", "a", "terrain", "market-news"]
            .into_iter()
            .filter(|id| parse_field(record_type, id, "").is_ok())
            .collect();
        let expected: &[_] = match record_type {
            "item_kind" | "module_kind" => &["a", "terrain", "market-news"],
            "generator_params" => &["terrain"],
            "narrator_prompt" => &["market-news"],
            _ => &["auth:/a"],
        };
        assert_eq!(takes, expected, "{record_type}");
    }
}

#[test]
fn the_field_paths_are_the_fields_that_the_loader_takes() {
    let body = [
        "name",
        "kind",
        "parent",
        "radius",
        "region_grid",
        "gm",
        "rotation_period",
        "axial_tilt",
        "orbit.semi_major_axis",
        "orbit.eccentricity",
        "orbit.inclination",
        "orbit.ascending_node",
        "orbit.argument_of_periapsis",
        "orbit.mean_anomaly_at_epoch",
        "environment.pressure",
        "environment.oxygen",
        "environment.temperature",
        "environment.radiation",
        "environment.toxicity",
    ];
    assert_eq!(RecordType::Body.field_paths("auth:/a/b/c"), body);
    let site = ["name", "kind", "position", "leads_to"];
    assert_eq!(RecordType::Site.field_paths("auth:/a/b"), site);
    let ship = ["name", "site", "position", "mass", "bays", "modules"];
    assert_eq!(RecordType::Ship.field_paths("auth:/a/b"), ship);
    let module_kind = [
        "name",
        "role",
        "mass",
        "price",
        "size",
        "joins",
        "thrust",
        "fuel_capacity",
        "jump_range",
    ];
    assert_eq!(RecordType::ModuleKind.field_paths("a"), module_kind);
    let player = ["body", "position", "money"];
    assert_eq!(RecordType::Player.field_paths("auth:/a/b"), player);
    let line = [
        "name",
        "kind",
        "stops",
        "minutes",
        "vehicles",
        "capacity",
        "fare",
        "supplied_by",
    ];
    assert_eq!(RecordType::Line.field_paths("auth:/a/b/c"), line);
    let species = [
        "body_plan",
        "size",
        "diet",
        "behaviour",
        "speed",
        "density",
        "biomes",
        "proportions",
        "colour",
    ];
    assert_eq!(RecordType::Species.field_paths("auth:/a/b/c/d"), species);
    let terrain = ["params.amplitude", "params.wavelength", "params.octaves"];
    let params = RecordType::GeneratorParams;
    assert_eq!(params.field_paths("species"), ["params.species"]);
    assert_eq!(params.field_paths("port"), ["params.ports"]);
    assert_eq!(params.field_paths("line"), ["params.seats", "params.fare"]);
    assert_eq!(params.field_paths("terrain"), terrain);
    assert!(params.field_paths("weather").is_empty());
    let item_kind = [
        "name", "feeds", "waters", "heals", "protects", "damage", "reach", "ranged",
    ];
    assert_eq!(RecordType::ItemKind.field_paths("a"), item_kind);
    let market = [&["good"][..], &MARKET_NUMBERS].concat();
    assert_eq!(RecordType::Market.field_paths("auth:/a/b"), market);
    let prompt = [
        "system",
        "request",
        "fallback_more",
        "fallback_less",
        "fallback_same",
    ];
    assert_eq!(
        RecordType::NarratorPrompt.field_paths("market-news"),
        prompt
    );

    let setting = demo();
    let report = setting.conflict_report();
    assert!(!report.is_empty());
    for source in report {
        let paths = source.record_type.field_paths(source.id);
        assert!(paths.contains(&source.field), "{source:?}");
    }
}

/// A setting with a record of every type and every field that there is. A field that is
/// marked `together` may be left out, but not alone: what else is there needs it.
const WHOLE: &str = "
[[realm]]
id = 'auth:/rim'
name = 'Rim' # required
system_grid = 10 # optional
[[system]]
id = 'auth:/rim/lode'
name = 'Lode' # required
position = [1.0e16, 2.0e16, -3.0e15] # required
[[body]]
id = 'auth:/rim/lode/anvil'
name = 'Anvil' # required
kind = 'planet' # required
radius = 3_000_000.0 # required
region_grid = 1000
environment.pressure = 1.0e5 # together
environment.oxygen = 0.2 # together
environment.temperature = 290.0 # together
environment.radiation = 0.001 # together
environment.toxicity = 0.0 # together
[[body]]
id = 'auth:/rim/lode/pebble'
name = 'Pebble' # required
kind = 'moon' # required
radius = 1_000_000.0 # required
parent = 'auth:/rim/lode/anvil' # optional
region_grid = 100 # optional
[[body]]
id = 'auth:/rim/lode/centre'
name = 'Centre' # required
kind = 'star' # required
radius = 2_000_000.0 # required
gm = 4.0e13 # together
[[body]]
id = 'auth:/rim/lode/orbiting'
name = 'Orbiting' # required
kind = 'moon' # required
radius = 500_000.0 # required
parent = 'auth:/rim/lode/centre' # together
gm = 1.0e12 # optional
rotation_period = 90_000.0 # together
axial_tilt = 0.1 # together
orbit.semi_major_axis = 3.0e8 # together
orbit.eccentricity = 0.1 # together
orbit.inclination = 0.2 # together
orbit.ascending_node = 0.3 # together
orbit.argument_of_periapsis = 0.4 # together
orbit.mean_anomaly_at_epoch = 0.5 # together
[[site]]
id = 'auth:/rim/lode/anvil/r0-0-0/camp'
name = 'Camp' # required
kind = 'ruin' # required
position = [0.5, 0.5] # required
[[site]]
id = 'auth:/rim/lode/anvil/r0-0-0/anomaly'
name = 'Near' # required
kind = 'anomaly'
position = [0.2, 0.2] # required
leads_to = 'auth:/rim/lode/anvil/r0-0-1/anomaly' # together
[[site]]
id = 'auth:/rim/lode/anvil/r0-0-1/anomaly'
name = 'Far' # required
kind = 'anomaly'
position = [0.2, 0.2] # required
leads_to = 'auth:/rim/lode/anvil/r0-0-0/anomaly' # together
[[building]]
id = 'auth:/rim/lode/anvil/r0-0-0/camp/hut'
kind = 'ruin' # required
position = [0.0, 0.0] # required
footprint = [6.0, 6.0] # required
[[item]]
id = 'auth:/rim/lode/anvil/r0-0-0/camp/hut/coil'
kind = 'wire' # required
position = [0.0, 0.0] # required
[[item]]
id = 'auth:/rim/lode/anvil/r0-0-0/camp/coil'
kind = 'wire' # required
position = [0.0, 0.0] # required
[[market]]
id = 'auth:/rim/lode/anvil/r0-0-0/camp/market'
good = 'wire' # required
stock = 400 # required
target_stock = 500 # required
capacity = 1000 # required
production_per_tick = 5 # required
consumption_per_tick = 7 # required
base_price = 90 # required
min_price = 30 # required
max_price = 800 # required
[[player]]
id = 'auth:/rim/player'
body = 'auth:/rim/lode/anvil' # required
position = [3_000_000.0, 0.0, 0.0] # required
money = 500 # optional
[[item_kind]]
id = 'wire'
name = 'Wire' # required
feeds = true # optional
waters = true # optional
heals = 1 # optional
protects = ['oxygen'] # optional
[[generator_params]]
id = 'galaxy'
params.cell_size = 1.0e16 # optional
[[generator_params]]
id = 'port'
params.ports = 2 # optional
[[generator_params]]
id = 'region'
params.settlement = 0.1 # optional
params.ruin = 0.1 # optional
params.cave = 0.1 # optional
params.wild = 0.1 # optional
[[generator_params]]
id = 'resident'
params.residents = 5 # optional
[[generator_params]]
id = 'site'
params.building_chance = 0.5 # optional
params.container_chance = 0.5 # optional
params.item_chance = 0.5 # optional
[[generator_params]]
id = 'terrain'
params.amplitude = 500.0 # optional
params.wavelength = 90_000.0 # optional
params.octaves = 6 # optional
[[narrator_prompt]]
id = 'market-news'
system = 'Be brief.' # required
request = 'What is new?' # required
fallback_more = 'More.' # required
fallback_less = 'Less.' # required
fallback_same = 'The same.' # required
[[ship]]
id = 'auth:/rim/skiff'
name = 'Skiff' # required
site = 'auth:/rim/lode/anvil/r0-0-0/camp' # required
position = [20.0, 0.0] # required
mass = 8000.0 # required
bays = 2 # required
modules = ['pusher', 'pusher'] # required
[[module_kind]]
id = 'pusher'
name = 'Pusher' # required
role = 'engine' # required
mass = 3000.0 # required
price = 900 # required
size = [1, 2, 1] # required
joins = ['front'] # required
thrust = 600_000.0 # optional
fuel_capacity = 60
jump_range = 100.0 # optional
[[line]]
id = 'auth:/rim/lode/tram'
name = 'Tram' # required
kind = 'tram' # required
stops = ['auth:/rim/lode/anvil/r0-0-0/camp', 'auth:/rim/lode/anvil/r0-0-1/anomaly'] # required
minutes = 5 # required
vehicles = 2 # required
capacity = 40 # required
fare = 3 # required
[[species]]
id = 'auth:/rim/lode/anvil/strider'
body_plan = 'hexapod' # required
size = 2.0 # required
diet = 'plants' # required
behaviour = 'herd' # required
speed = 4.0 # required
density = 7.5 # required
biomes = ['equatorial-lowland'] # required
proportions = [0.5, 0.5, 0.5] # required
colour = 0 # required
";

#[test]
fn a_setting_needs_every_required_field_and_no_other() {
    let dir = scratch("whole");
    let load = |text: &str| {
        fs::write(dir.join("pack/records/a.toml"), text).unwrap();
        Setting::load(&dir.join("setting.toml"))
    };
    load(WHOLE).unwrap();
    let lines: Vec<_> = WHOLE.lines().collect();
    for (k, line) in lines.iter().enumerate() {
        if !line.contains('#') {
            continue;
        }
        let without = [&lines[..k], &lines[k + 1..]].concat().join("\n");
        let loaded = load(&without);
        if line.ends_with("# optional") {
            assert!(loaded.is_ok(), "{line}: {loaded:?}");
            continue;
        }
        let Err(Problems(problems)) = loaded else {
            panic!("it loads without {line}");
        };
        assert_eq!(problems.len(), 1, "{line}: {problems:?}");
        let field = line.split(' ').next();
        assert_eq!(problems[0].field.as_deref(), field, "{line}");
        assert!(problems[0].message.starts_with("is missing"), "{line}");
    }
}

#[test]
fn an_environment_value_out_of_range_is_reported_with_its_place() {
    let dir = scratch("environment");
    for field in ["pressure", "oxygen", "temperature", "radiation", "toxicity"] {
        let field = format!("environment.{field}");
        // What was there is then a comment.
        let text = WHOLE.replace(&format!("{field} = "), &format!("{field} = -1.0 # "));
        let (place, message) = only_problem(load_records(&dir, &text));
        let record = r#"body "auth:/rim/lode/anvil""#;
        assert_eq!(place, ["pack", "records/a.toml", record, &field]);
        assert!(
            message.starts_with("must be a float from 0.0 to "),
            "{message}"
        );
    }
}

/// Two bodies with all that their motion needs.
const ORBIT: &str = "
[[realm]]
id = 'auth:/rim'
name = 'Rim'
[[system]]
id = 'auth:/rim/lode'
name = 'Lode'
[[body]]
id = 'auth:/rim/lode/centre'
name = 'Centre'
kind = 'star'
radius = 2_000_000.0
gm = 4.0e13
[[body]]
id = 'auth:/rim/lode/orbiting'
name = 'Orbiting'
kind = 'moon'
radius = 500_000.0
parent = 'auth:/rim/lode/centre'
rotation_period = 90_000.0
axial_tilt = 0.1
orbit.semi_major_axis = 3.0e8
orbit.eccentricity = 0.1
orbit.inclination = 0.2
orbit.ascending_node = 0.3
orbit.argument_of_periapsis = 0.4
orbit.mean_anomaly_at_epoch = 0.5
";

/// `text` without the one line that sets `field`.
fn without(text: &str, field: &str) -> String {
    let start = format!("{field} = ");
    let (gone, kept): (Vec<_>, Vec<_>) = text.lines().partition(|line| line.starts_with(&start));
    assert_eq!(gone.len(), 1, "{field}");
    kept.join("\n")
}

/// What the loader says of one pack with these records.
fn load_records(dir: &Path, records: &str) -> Result<Setting, Problems> {
    fs::write(dir.join("pack/records/a.toml"), records).unwrap();
    Setting::load(&dir.join("setting.toml"))
}

#[test]
fn a_realm_says_how_many_cells_of_systems_it_has_and_packs_set_their_size() {
    assert_eq!(
        RecordType::Realm.field_paths("auth:/a"),
        ["name", "system_grid"]
    );
    assert_eq!(
        RecordType::System.field_paths("auth:/a/b"),
        ["name", "position"]
    );
    let dir = scratch("galaxy");
    let realms = "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\nsystem_grid = 12\n\
                  [[realm]]\nid = 'auth:/bare'\nname = 'Bare'\n";
    let setting = load_records(&dir, realms).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(setting.system_grid("auth:/rim"), 12.try_into().ok());
    assert_eq!(setting.system_grid("auth:/bare"), None);
    assert_eq!(setting.system_grid("auth:/nowhere"), None);
    assert_eq!(setting.generator_params().galaxy.cell_size, 5.0e16);

    let params = |size: &str| {
        format!("{realms}[[generator_params]]\nid = 'galaxy'\nparams.cell_size = {size}\n")
    };
    let setting = load_records(&dir, &params("2.5e15")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(setting.generator_params().galaxy.cell_size, 2.5e15);
    // Of the right kind, and outside what the generator takes.
    for size in ["0.0", "-1.0", "1.1e18"] {
        let (place, message) = only_problem(load_records(&dir, &params(size)));
        let record = r#"generator_params "galaxy""#;
        assert_eq!(place, ["pack", "records/a.toml", record, "params"]);
        assert!(message.contains("a cell of a realm"), "{size}: {message}");
    }
}

#[test]
fn packs_set_the_chances_of_the_system_generator() {
    let dir = scratch("system");
    let load = |params: &str| {
        let records = format!("[[generator_params]]\nid = 'system'\n{params}\n");
        load_records(&dir, &records)
    };
    let setting = load("").unwrap_or_else(|e| panic!("{e}"));
    let defaults = setting.generator_params().system.clone();
    assert_eq!([defaults.planet_chance, defaults.moon_chance], [0.6, 0.5]);
    let chances = |setting: Result<Setting, Problems>| {
        let setting = setting.unwrap_or_else(|e| panic!("{e}"));
        let params = &setting.generator_params().system;
        [params.planet_chance, params.moon_chance]
    };
    let both = "params.planet_chance = 0.25\nparams.moon_chance = 1.0";
    assert_eq!(chances(load(both)), [0.25, 1.0]);
    // One alone leaves the other at its default, and so does no record at all.
    assert_eq!(chances(load("params.planet_chance = 0.25")), [0.25, 0.5]);
    assert_eq!(chances(load("params.moon_chance = 1.0")), [0.6, 1.0]);
    assert_eq!(chances(load_records(&dir, "")), [0.6, 0.5]);
    // Of the right kind, and outside what the generator takes, also with no realm that has
    // generated systems.
    for wrong in ["params.planet_chance = 1.5", "params.moon_chance = -0.5"] {
        let (place, message) = only_problem(load(wrong));
        let record = r#"generator_params "system""#;
        assert_eq!(place, ["pack", "records/a.toml", record, "params"]);
        assert!(
            message.contains("a chance is from 0 to 1"),
            "{wrong}: {message}"
        );
    }
}

/// A4 of #282. A generated body is in no record, so the loader tries the terrain at the two
/// ends of what `system` makes.
#[test]
fn a_terrain_that_cannot_stand_on_a_generated_body_is_refused_at_load() {
    let dir = scratch("generated-terrain");
    let load = |realm: &str, params: &str| {
        let records = format!(
            "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n{realm}\n\
             [[generator_params]]\nid = 'terrain'\n{params}\n"
        );
        load_records(&dir, &records)
    };
    let galaxy = "system_grid = 4";
    for (fits, fails, radius) in [
        // No higher than the radius of the smallest moon.
        (
            "params.amplitude = 200000.0",
            "params.amplitude = 200001.0",
            "200000",
        ),
        // At most 2^20 wavelengths in the radius of the largest planet.
        (
            "params.wavelength = 7.7",
            "params.wavelength = 7.6",
            "8000000",
        ),
    ] {
        load(galaxy, fits).unwrap_or_else(|e| panic!("{fits}: {e}"));
        let (place, message) = only_problem(load(galaxy, fails));
        let record = r#"generator_params "terrain""#;
        assert_eq!(place, ["pack", "records/a.toml", record, "params"]);
        let why = format!("on a body of radius {radius}");
        assert!(message.ends_with(&why), "{fails}: {message}");
        // Whichever realm has them, not only the first.
        let second = "system_grid = 4\n[[realm]]\nid = 'auth:/aft'\nname = 'Aft'";
        only_problem(load(second, fails));
        // Without generated systems there is no such body.
        load("", fails).unwrap_or_else(|e| panic!("{fails}: {e}"));
    }
    // With no record for the terrain, its defaults fit both.
    let realm = "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\nsystem_grid = 4\n";
    load_records(&dir, realm).unwrap_or_else(|e| panic!("{e}"));
}

/// A7 of #297: an authored system at a cell of the system grid stays in that cell.
#[test]
fn a_position_that_the_cell_of_a_system_cannot_have_is_refused_at_load() {
    let dir = scratch("system-places");
    let load = |system: &str, position: Option<[f64; 3]>, params: &str| {
        let position = position.map_or(String::new(), |at| format!("position = {at:?}\n"));
        let records = format!(
            "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\nsystem_grid = 4\n\
             [[realm]]\nid = 'auth:/bare'\nname = 'Bare'\n\
             [[system]]\nid = 'auth:/{system}'\nname = 'Own'\n{position}{params}"
        );
        load_records(&dir, &records)
    };
    // The cell s1-2 with cells of this size: along x, along y and above the plane, in metres.
    let bounds = |size: f64| {
        let across = |index: f64| [(index + 0.2) * size, (index + 0.2 + 0.6) * size];
        [across(1.0), across(2.0), [-0.1 * size, 0.1 * size]]
    };
    let small = "[[generator_params]]\nid = 'galaxy'\nparams.cell_size = 1.0e12\n";
    for (params, size) in [("", 5.0e16), (small, 1.0e12)] {
        let bounds = bounds(size);
        let middle = bounds.map(|[least, most]| (least + most) / 2.0);
        let refused = |at: [f64; 3]| {
            let (place, message) = only_problem(load("rim/s1-2", Some(at), params));
            let record = r#"system "auth:/rim/s1-2""#;
            assert_eq!(
                place,
                ["pack", "records/a.toml", record, "position"],
                "{at:?}"
            );
            assert!(message.contains("the cell s1-2"), "{message}");
            for [least, most] in bounds {
                let said = format!("from {least:?} to {most:?}");
                assert!(message.contains(&said), "{said}: {message}");
            }
        };
        for at in [None, Some(middle)] {
            load("rim/s1-2", at, params).unwrap_or_else(|e| panic!("{at:?}: {e}"));
        }
        // Far away, in the next cell, in its own cell outside the middle and too high.
        refused([9.0e30, middle[1], 0.0]);
        refused([middle[0] + size, middle[1], 0.0]);
        refused([1.1 * size, middle[1], 0.0]);
        refused([middle[0], middle[1], 0.2 * size]);
        for (axis, [least, most]) in bounds.into_iter().enumerate() {
            for (inside, outside) in [(least, least.next_down()), (most, most.next_up())] {
                let mut at = middle;
                at[axis] = inside;
                load("rim/s1-2", Some(at), params).unwrap_or_else(|e| panic!("{at:?}: {e}"));
                at[axis] = outside;
                refused(at);
            }
        }
    }
    // A size of a cell that the generator refuses is reported alone.
    let wrong = "[[generator_params]]\nid = 'galaxy'\nparams.cell_size = -1.0\n";
    let (place, _) = only_problem(load("rim/s1-2", Some([0.0; 3]), wrong));
    assert_eq!(place[2], r#"generator_params "galaxy""#);
    // At a path that is no cell of a grid it may be anywhere.
    for system in ["rim/lode", "rim/s4-0", "rim/s0-4", "rim/s01-2", "bare/s1-2"] {
        load(system, Some([9.0e30; 3]), "").unwrap_or_else(|e| panic!("{system}: {e}"));
    }
}

#[test]
fn a_part_of_an_orbit_or_of_a_rotation_is_not_enough() {
    let dir = scratch("groups");
    load_records(&dir, ORBIT).unwrap_or_else(|e| panic!("{e}"));
    let (centre, orbiting) = ("auth:/rim/lode/centre", "auth:/rim/lode/orbiting");
    for (body, field) in [
        (orbiting, "orbit.semi_major_axis"),
        (orbiting, "orbit.eccentricity"),
        (orbiting, "orbit.inclination"),
        (orbiting, "orbit.ascending_node"),
        (orbiting, "orbit.argument_of_periapsis"),
        (orbiting, "orbit.mean_anomaly_at_epoch"),
        (orbiting, "parent"),
        (centre, "gm"),
        (orbiting, "rotation_period"),
        (orbiting, "axial_tilt"),
    ] {
        let loaded = load_records(&dir, &without(ORBIT, field));
        let (place, message) = only_problem(loaded);
        let record = format!("body {body:?}");
        assert_eq!(place, ["pack", "records/a.toml", &record, field]);
        assert!(message.starts_with("is missing"), "{field}: {message}");
    }
}

/// Each value is in its range, and so would the period be a number: about 2e173 seconds. The
/// axis divided by the `gm` is none, and the period is worked out from that.
#[test]
fn an_axis_that_divided_by_the_gm_is_no_number_is_reported() {
    let dir = scratch("no-period");
    let text = ORBIT.replace("4.0e13", "1e-291");
    load_records(&dir, &text).unwrap_or_else(|e| panic!("{e}"));
    let text = text.replace(
        "orbit.semi_major_axis = 3.0e8",
        "orbit.semi_major_axis = 1.0e18",
    );
    let (place, message) = only_problem(load_records(&dir, &text));
    let record = r#"body "auth:/rim/lode/orbiting""#;
    let field = "orbit.semi_major_axis";
    assert_eq!(place, ["pack", "records/a.toml", record, field]);
    let expected = "divided by the `gm` of its parent, 1e-291, is too large for a number";
    assert_eq!(message, expected);
}

#[test]
fn a_later_pack_can_give_the_missing_part_of_an_orbit() {
    let dir = two_packs("later-part");
    let whole = ORBIT.to_owned() + "[[item_kind]]\nid = 'wire'\nname = 'Wire'\n";
    fs::write(dir.join("mods/addon/records/changes.toml"), "").unwrap();
    for field in ["orbit.eccentricity", "parent", "rotation_period"] {
        let line = whole.lines().find(|line| line.starts_with(field)).unwrap();
        assert!(load_records(&dir, &without(&whole, field)).is_err());
        let later = format!("[[body]]\nid = 'auth:/rim/lode/orbiting'\n{line}\n");
        fs::write(dir.join("mods/addon/records/changes.toml"), later).unwrap();
        let setting = Setting::load(&dir.join("setting.toml")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(load_order(&setting), ["pack", "addon"]);
        fs::write(dir.join("mods/addon/records/changes.toml"), "").unwrap();
    }
}

#[test]
fn a_body_needs_no_motion() {
    let dir = scratch("no-motion");
    let mut text = ORBIT.to_owned();
    // A rotation without an orbit, then neither, and `gm` last: what needs it is gone.
    for part in [&["orbit."][..], &["rotation_period", "axial_tilt"], &["gm"]] {
        let is_part = |line: &&str| part.iter().any(|start| line.starts_with(start));
        let kept: Vec<_> = text.lines().filter(|line| !is_part(line)).collect();
        assert!(kept.len() < text.lines().count());
        text = kept.join("\n");
        let setting = load_records(&dir, &text).unwrap_or_else(|e| panic!("{part:?}: {e}"));
        let record = setting.record(RecordType::Body, "auth:/rim/lode/orbiting");
        assert!(record.unwrap().get("parent").is_some());
    }
}

/// Records of bodies directly under systems, each with its parent if it has one.
fn with_parents<'a>(bodies: impl IntoIterator<Item = (String, Option<&'a str>)>) -> String {
    let mut text = "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n".to_owned();
    for system in ["lode", "other"] {
        text += &format!("[[system]]\nid = 'auth:/rim/{system}'\nname = 'x'\n");
    }
    for (id, parent) in bodies {
        text +=
            &format!("[[body]]\nid = 'auth:/rim/{id}'\nname = 'x'\nkind = 'moon'\nradius = 1.0\n");
        if let Some(parent) = parent {
            text += &format!("parent = 'auth:/rim/{parent}'\n");
        }
    }
    text
}

/// Checks that the one problem is this one, on the `parent` of this body.
#[track_caller]
fn assert_parent_refused(loaded: Result<Setting, Problems>, body: &str, message: &str) {
    let (place, found) = only_problem(loaded);
    let record = format!("body {:?}", format!("auth:/rim/{body}"));
    assert_eq!(place, ["pack", "records/a.toml", &record, "parent"]);
    assert_eq!(found, message);
}

#[test]
fn a_body_is_not_its_own_parent() {
    let dir = scratch("own-parent");
    let text = with_parents([("lode/a".to_owned(), Some("lode/a"))]);
    assert_parent_refused(load_records(&dir, &text), "lode/a", "must be another body");
}

#[test]
fn a_cycle_of_parents_is_reported_once_with_its_bodies() {
    let dir = scratch("parent-cycle");
    // The first and the last body lead into the cycle, and are not in it.
    let bodies = ["a c", "b d", "c b", "d c", "e a"].map(|pair| {
        let (body, parent) = pair.split_once(' ').unwrap();
        (format!("lode/{body}"), format!("lode/{parent}"))
    });
    let bodies = bodies
        .iter()
        .map(|(id, parent)| (id.clone(), Some(parent.as_str())));
    let message = "a cycle of parents: auth:/rim/lode/b, auth:/rim/lode/d, \
                   auth:/rim/lode/c, auth:/rim/lode/b";
    let loaded = load_records(&dir, &with_parents(bodies));
    assert_parent_refused(loaded, "lode/b", message);
}

/// The walk along the parents ends after eight steps. By then it has met every body of a cycle of
/// nine, and not of a longer one.
#[test]
fn a_cycle_of_more_than_nine_bodies_is_reported_by_the_limit_on_steps() {
    let dir = scratch("parent-long-cycle");
    let cycle = |length: usize| {
        let name = |k: usize| format!("lode/b{}", k % length);
        let parents: Vec<_> = (0..length).map(|k| name(k + 1)).collect();
        let bodies = (0..length).map(|k| (name(k), Some(parents[k].as_str())));
        load_records(&dir, &with_parents(bodies))
    };
    let ids: Vec<_> = (0..10)
        .map(|k| format!("auth:/rim/lode/b{}", k % 9))
        .collect();
    let message = format!("a cycle of parents: {}", ids.join(", "));
    assert_parent_refused(cycle(9), "lode/b0", &message);

    let Err(Problems(problems)) = cycle(10) else {
        panic!("it loads");
    };
    let found: Vec<_> = problems
        .iter()
        .map(|p| (p.record.clone().unwrap(), p.field.as_deref(), &*p.message))
        .collect();
    let message = "is more than 8 steps of `parent` from a body without one";
    let expected: Vec<_> = (0..10)
        .map(|k| {
            (
                format!("body \"auth:/rim/lode/b{k}\""),
                Some("parent"),
                message,
            )
        })
        .collect();
    assert_eq!(found, expected);
}

#[test]
fn a_parent_is_in_the_same_system() {
    let dir = scratch("parent-outside");
    let bodies = [
        ("other/a".to_owned(), None),
        ("lode/b".to_owned(), Some("other/a")),
        // Its own parent is where it should be.
        ("lode/c".to_owned(), Some("lode/b")),
    ];
    let message = "must be directly under auth:/rim/lode, as this body is, not auth:/rim/other/a";
    assert_parent_refused(load_records(&dir, &with_parents(bodies)), "lode/b", message);
}

#[test]
fn a_body_is_at_most_eight_steps_from_one_without_a_parent() {
    let dir = scratch("parent-steps");
    let names: Vec<_> = (0..5_000).map(|k| format!("lode/b{k}")).collect();
    let chain = |length: usize| {
        let parents = [None]
            .into_iter()
            .chain(names.iter().map(|name| Some(name.as_str())));
        names[..length].iter().cloned().zip(parents)
    };
    let message = "is more than 8 steps of `parent` from a body without one";
    // From the last body to the first there is a step less than there are bodies.
    load_records(&dir, &with_parents(chain(9))).unwrap_or_else(|e| panic!("{e}"));
    let loaded = load_records(&dir, &with_parents(chain(10)));
    assert_parent_refused(loaded, "lode/b9", message);

    // Thousands of steps, and thousands that lead back to the start.
    let long = with_parents(chain(5_000));
    let round = with_parents(chain(5_000).map(|(id, parent)| (id, parent.or(Some("lode/b4999")))));
    for text in [long, round] {
        let Err(Problems(problems)) = load_records(&dir, &text) else {
            panic!("it loads");
        };
        assert_eq!(problems.len(), Problems::MOST);
        assert!(problems.iter().all(|problem| problem.message == message));
    }
}

#[test]
fn a_player_that_cannot_start_is_reported() {
    let dir = scratch("player");
    let start = "body = 'auth:/rim/lode/anvil' # required\nposition = [3_000_000.0, 0.0, 0.0]";
    let other = format!("[[player]]\nid = 'auth:/rim/again'\n{start}\n[[item_kind]]");
    let system = "[[system]]\nid = 'auth:/rim/player'\nname = 'x'\n[[item_kind]]";
    let (player, body) = ("auth:/rim/player", "auth:/rim/lode/anvil");
    for (from, to, id, field, message) in [
        (
            "[[player]]\nid = 'auth:/rim/player'",
            "[[player]]\nid = 'auth:/rim/lode/player'",
            "auth:/rim/lode/player",
            "id",
            "must be directly under a realm that a pack has",
        ),
        (
            "[[item_kind]]",
            system,
            player,
            "id",
            "a system has this ID",
        ),
        (
            "[[item_kind]]",
            &other,
            player,
            "id",
            "a setting has one player, and auth:/rim/again is one too",
        ),
        (
            start,
            "body = 'auth:/rim/lode/gone'\nposition = [1.0, 0.0, 0.0]",
            player,
            "body",
            "no body has the ID auth:/rim/lode/gone",
        ),
        (
            "region_grid = 1000\n",
            "",
            player,
            "body",
            "must be a body with a region_grid, not auth:/rim/lode/anvil",
        ),
        (
            start,
            "body = 'auth:/rim/lode/anvil'\nposition = [0.0, -0.0, 0.0]",
            player,
            "position",
            "must not be the centre of the body",
        ),
    ] {
        assert_eq!(WHOLE.matches(from).count(), 1, "{from}");
        // Without a grid the body has no sites and no species either, and that is not the test
        // here. The species is the last record.
        let whole = match from {
            "region_grid = 1000\n" => {
                let (rest, _) = WHOLE.split_once("[[species]]").unwrap();
                rest.replace(&format!("{body}/r0"), "auth:/rim/lode/pebble/r0")
            }
            _ => WHOLE.to_owned(),
        };
        fs::write(dir.join("pack/records/a.toml"), whole.replace(from, to)).unwrap();
        let problems = problems_of(&dir);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let place = [&problems[0].record, &problems[0].field].map(|part| part.as_deref());
        assert_eq!(place, [Some(&*format!("player {id:?}")), Some(field)]);
        assert_eq!(problems[0].message, message);
    }
}

/// P8 of issue 32. What a tick cannot work with is refused before a game starts, after the merge.
#[test]
fn a_market_that_cannot_be_is_reported() {
    let dir = scratch("market");
    let camp = "auth:/rim/lode/anvil/r0-0-0/camp";
    let under_a_site = "must be directly under a site that a pack has";
    let whole = |from: &str, to: &str| {
        assert_eq!(WHOLE.matches(from).count(), 1, "{from}");
        WHOLE.replace(from, to)
    };
    let with_id = |id: &str| whole(&format!("id = '{camp}/market'"), &format!("id = '{id}'"));
    for (records, id, field, message) in [
        (
            whole("min_price = 30 ", "min_price = 801 "),
            format!("{camp}/market"),
            "min_price",
            "must not be above the max_price, 800",
        ),
        (
            whole("stock = 400 ", "stock = 1001 "),
            format!("{camp}/market"),
            "stock",
            "must not be above the capacity, 1000",
        ),
        (
            with_id(&format!("{camp}/hut/market")),
            format!("{camp}/hut/market"),
            "id",
            under_a_site,
        ),
        (
            with_id("auth:/rim/lode/anvil/r0-0-0/gone/market"),
            "auth:/rim/lode/anvil/r0-0-0/gone/market".to_owned(),
            "id",
            under_a_site,
        ),
        (
            with_id(&format!("{camp}/hut")),
            format!("{camp}/hut"),
            "id",
            "a building has this ID",
        ),
        (
            with_id(&format!("{camp}/coil")),
            format!("{camp}/coil"),
            "id",
            "an item has this ID",
        ),
    ] {
        fs::write(dir.join("pack/records/a.toml"), records).unwrap();
        let problems = problems_of(&dir);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let place = [&problems[0].record, &problems[0].field].map(|part| part.as_deref());
        assert_eq!(place, [Some(&*format!("market {id:?}")), Some(field)]);
        assert_eq!(problems[0].message, message);
    }
    // At the bound itself both load.
    for (from, to) in [
        ("min_price = 30 ", "min_price = 800 "),
        ("stock = 400 ", "stock = 1000 "),
    ] {
        fs::write(dir.join("pack/records/a.toml"), whole(from, to)).unwrap();
        Setting::load(&dir.join("setting.toml")).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// Point 6 of the comment on issue 34 of 2026-12-24, 19:43.
#[test]
fn an_anomaly_that_leads_nowhere_is_reported() {
    let dir = scratch("anomaly");
    let [camp, near, far, gone] = [
        "r0-0-0/camp",
        "r0-0-0/anomaly",
        "r0-0-1/anomaly",
        "r0-0-2/gone",
    ]
    .map(|site| format!("auth:/rim/lode/anvil/{site}"));
    let line = |to: &str| format!("leads_to = '{to}' # together\n");
    let of_the_camp = "name = 'Camp' # required\n";
    for (from, to, site, message) in [
        (
            &*line(&far),
            String::new(),
            &near,
            "is missing, and an anomaly needs it".to_owned(),
        ),
        (
            of_the_camp,
            of_the_camp.to_owned() + &line(&near),
            &camp,
            "only a site of the kind anomaly has it".to_owned(),
        ),
        (
            &line(&far),
            line(&near),
            &near,
            "must be another anomaly".to_owned(),
        ),
        (
            &line(&far),
            line(&gone),
            &near,
            format!("no anomaly has the ID {gone}"),
        ),
        // A site, but of another kind.
        (
            &line(&far),
            line(&camp),
            &near,
            format!("no anomaly has the ID {camp}"),
        ),
    ] {
        assert_eq!(WHOLE.matches(from).count(), 1, "{from}");
        let (place, found) = only_problem(load_records(&dir, &WHOLE.replace(from, &to)));
        let record = format!("site {site:?}");
        assert_eq!(place, ["pack", "records/a.toml", &record, "leads_to"]);
        assert_eq!(found, message);
    }
}

/// The way back is another record's, and a pack can leave it out.
#[test]
fn an_anomaly_can_lead_one_way() {
    let dir = scratch("one-way");
    let beyond = "[[site]]\nid = 'auth:/rim/lode/anvil/r0-0-2/anomaly'\nname = 'Beyond'\n\
                  kind = 'anomaly'\nposition = [0.5, 0.5]\n\
                  leads_to = 'auth:/rim/lode/anvil/r0-0-1/anomaly'\n";
    load_records(&dir, &format!("{WHOLE}{beyond}")).unwrap_or_else(|e| panic!("{e}"));
}

/// What an anomaly needs is asked for after the merge.
#[test]
fn a_later_pack_can_say_where_an_anomaly_leads() {
    let dir = two_packs("later-leads-to");
    let line = "leads_to = 'auth:/rim/lode/anvil/r0-0-1/anomaly' # together\n";
    fs::write(dir.join("mods/addon/records/changes.toml"), "").unwrap();
    assert!(load_records(&dir, &WHOLE.replace(line, "")).is_err());
    let later = format!("[[site]]\nid = 'auth:/rim/lode/anvil/r0-0-0/anomaly'\n{line}");
    fs::write(dir.join("mods/addon/records/changes.toml"), later).unwrap();
    Setting::load(&dir.join("setting.toml")).unwrap_or_else(|e| panic!("{e}"));

    // It can also lead elsewhere than the first pack says.
    let near = "auth:/rim/lode/anvil/r0-0-0/anomaly";
    let beyond = "auth:/rim/lode/anvil/r0-0-2/anomaly";
    let later = format!(
        "[[site]]\nid = '{near}'\nleads_to = '{beyond}'\n\
         [[site]]\nid = '{beyond}'\nname = 'Beyond'\nkind = 'anomaly'\n\
         position = [0.5, 0.5]\nleads_to = '{near}'\n"
    );
    fs::write(dir.join("mods/addon/records/changes.toml"), later).unwrap();
    let setting = load_records(&dir, WHOLE).unwrap_or_else(|e| panic!("{e}"));
    let leads_to = setting.record(RecordType::Site, near).unwrap();
    let leads_to = leads_to.get("leads_to").and_then(Value::as_str);
    assert_eq!(leads_to, Some(beyond));
}

/// The merge has no way to take `leads_to` out.
#[test]
fn a_later_pack_cannot_make_an_anomaly_another_kind_of_site() {
    let dir = two_packs("later-kind");
    let near = "auth:/rim/lode/anvil/r0-0-0/anomaly";
    let later = format!("[[site]]\nid = '{near}'\nkind = 'wild'\n");
    fs::write(dir.join("mods/addon/records/changes.toml"), later).unwrap();
    let mut problems = problems_of(&dir);
    let site = format!("site {near:?}");
    problems.retain(|problem| problem.record.as_ref() == Some(&site));
    let (place, message) = only_problem(Err(Problems(problems)));
    assert_eq!(place, ["addon", "records/changes.toml", &site, "kind"]);
    assert_eq!(
        message,
        "must be anomaly, because the site has the field leads_to"
    );
}

#[test]
fn of_three_packs_the_one_that_broke_the_anomaly_is_reported() {
    let dir = two_packs("three-kinds");
    fs::create_dir_all(dir.join("third/records")).unwrap();
    let third =
        "id = 'third'\nversion = '1.0.0'\n[[dependencies]]\nid = 'addon'\nversion = '1.0.0'";
    fs::write(dir.join("third/pack.toml"), third).unwrap();
    let packs = "id = 'scratch'\npacks = ['third', 'mods/addon', 'pack']";
    fs::write(dir.join("setting.toml"), packs).unwrap();

    let [camp, near] = ["camp", "anomaly"].map(|s| format!("auth:/rim/lode/anvil/r0-0-0/{s}"));
    let line = "leads_to = 'auth:/rim/lode/anvil/r0-0-1/anomaly' # together\n";
    let without = WHOLE.replace(line, "");
    let addon = "mods/addon/records/changes.toml";
    let (wild, cave) = ("kind = 'wild'\n", "kind = 'cave'\n");
    for (whole, site, second, third, expected) in [
        // It never was an anomaly.
        (WHOLE, &camp, line, cave, ["addon", "leads_to"]),
        // Nor since it has the field.
        (&*without, &near, wild, line, ["third", "leads_to"]),
        (WHOLE, &near, wild, line, ["addon", "kind"]),
        (&without, &near, line, wild, ["third", "kind"]),
    ] {
        fs::write(dir.join("pack/records/a.toml"), whole).unwrap();
        for (file, fields) in [(addon, second), ("third/records/a.toml", third)] {
            let text = format!("[[site]]\nid = '{site}'\n{fields}");
            fs::write(dir.join(file), text).unwrap();
        }
        let mut problems = problems_of(&dir);
        let record = format!("site {site:?}");
        problems.retain(|problem| problem.record.as_ref() == Some(&record));
        let ([pack, _, _, field], _) = only_problem(Err(Problems(problems)));
        assert_eq!([&*pack, &*field], expected, "{second}{third}");
    }
}

#[test]
fn a_refused_terrain_is_reported_where_a_pack_set_it() {
    let dir = scratch("terrain");
    let small = WHOLE.replace("1_000_000.0", "100.0");
    fs::write(dir.join("pack/records/a.toml"), small).unwrap();
    let problems = problems_of(&dir);
    assert_eq!(problems.len(), 1, "{problems:?}");
    let place = [&problems[0].record, &problems[0].field].map(|part| part.as_deref());
    assert_eq!(
        place,
        [Some(r#"generator_params "terrain""#), Some("params")]
    );
    assert!(problems[0].message.contains("on a body of radius 100"));
}

// -- packs that are not to be trusted -----------------------------------------

/// `WHOLE` with an item whose ID has 255 bytes and an item kind whose ID has 64.
fn longest() -> String {
    let lengths = [
        ("rim", 64),
        ("lode", 64),
        ("anvil", 64),
        ("camp", 38),
        ("wire", 64),
    ];
    lengths
        .iter()
        .fold(WHOLE.to_owned(), |text, (name, length)| {
            text.replace(name, &name[..1].repeat(*length))
        })
}

#[test]
fn the_longest_ids_and_names_load() {
    let dir = scratch("longest");
    let id = "p".repeat(64);
    let manifest = format!("id = '{id}'\nversion = '1.0.0'");
    fs::write(dir.join("pack/pack.toml"), manifest).unwrap();
    fs::write(dir.join("pack/records/a.toml"), longest()).unwrap();
    let setting = Setting::load(&dir.join("setting.toml")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(load_order(&setting), [id]);
    let most = |record_type| setting.records(record_type).map(|(id, _)| id.len()).max();
    assert_eq!(most(RecordType::Item), Some(255));
    assert_eq!(most(RecordType::ItemKind), Some(64));
}

#[test]
fn an_id_or_a_name_that_is_too_long_is_reported_with_the_maximum() {
    const PLAIN: &str = "a plain name of at most 64 bytes, such as hand-lamp";
    const AUTHORED: &str = "a path ID in the auth layer, such as auth:/realm/system, \
                            of at most 255 bytes with at most 64 in a segment";
    let dir = scratch("too-long");
    let load = |pack: &str, records: &str| {
        let manifest = format!("id = '{pack}'\nversion = '1.0.0'");
        fs::write(dir.join("pack/pack.toml"), manifest).unwrap();
        fs::write(dir.join("pack/records/a.toml"), records).unwrap();
        problems_of(&dir)
    };
    let check = |problems: &[Problem], place: [Option<&str>; 4], what: &str, text: &str| {
        assert_eq!(problems.len(), 1, "{problems:?}");
        let Problem {
            pack,
            file,
            record,
            field,
            message,
        } = &problems[0];
        let found = [pack, file, record, field].map(Option::as_deref);
        assert_eq!(found, place);
        assert_eq!(*message, format!("must be {what}, not \"{text}\""));
    };

    let whole = longest();
    let [r, l, a, w] = ["r", "l", "a", "w"].map(|letter| letter.repeat(64));
    let body = format!("auth:/{r}/{l}/{a}");
    let moon = format!("auth:/{r}/{l}/pebble");
    let coil = format!("{body}/r0-0-0/{}/hut/coil", "c".repeat(38));
    let long_id = format!("{coil}s");
    let long_parent = format!("{body}/{}", "x".repeat(255 - body.len()));
    assert_eq!([long_id.len(), long_parent.len()], [256, 256]);
    let long_name = format!("{w}w");
    let long_segment = format!("auth:/{r}r");
    // One field of the pack that loads, made too long.
    for (from, to, record, field, what, text) in [
        (
            format!("id = '{coil}'"),
            format!("id = '{long_id}'"),
            format!("item {long_id:?}"),
            "id",
            AUTHORED,
            &long_id,
        ),
        (
            format!("parent = '{body}'"),
            format!("parent = '{long_parent}'"),
            format!("body {moon:?}"),
            "parent",
            AUTHORED,
            &long_parent,
        ),
        (
            format!("[[realm]]\nid = 'auth:/{r}'"),
            format!("[[realm]]\nid = '{long_segment}'"),
            format!("realm {long_segment:?}"),
            "id",
            AUTHORED,
            &long_segment,
        ),
        (
            format!("[[item_kind]]\nid = '{w}'"),
            format!("[[item_kind]]\nid = '{long_name}'"),
            format!("item_kind {long_name:?}"),
            "id",
            PLAIN,
            &long_name,
        ),
        (
            format!("id = '{coil}'\nkind = '{w}'"),
            format!("id = '{coil}'\nkind = '{long_name}'"),
            format!("item {coil:?}"),
            "kind",
            PLAIN,
            &long_name,
        ),
    ] {
        assert!(whole.contains(&from), "{from}");
        let problems = load("pack", &whole.replace(&from, &to));
        let place = ["pack", "records/a.toml", &record, field].map(Some);
        check(&problems, place, what, text);
    }
    let long_pack = "p".repeat(65);
    // The ID is refused, so the pack goes by its directory.
    let place = [Some("pack"), Some("pack.toml"), None, Some("id")];
    check(&load(&long_pack, &whole), place, PLAIN, &long_pack);
}

/// D1 of issue 250.
#[test]
fn a_name_that_is_too_long_or_has_a_refused_character_is_reported() {
    let dir = scratch("names");
    let load = |name: &str| load_records(&dir, &WHOLE.replace("'Camp'", name));
    let [longest, too_long] = [64, 65].map(|length| format!("'{}'", "\u{e9}".repeat(length)));
    for name in ["''", &longest] {
        load(name).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    for name in [&too_long, "\"a\\nb\"", "\"a\\u202Eb\""] {
        let (place, message) = only_problem(load(name));
        let camp = r#"site "auth:/rim/lode/anvil/r0-0-0/camp""#;
        assert_eq!(place, ["pack", "records/a.toml", camp, "name"]);
        let what = "must be a string of at most 64 characters, with no control character";
        assert!(message.starts_with(what), "{message}");
    }
}

/// A directory of one test in one process, removed at the end of the test.
struct Scratch(PathBuf);

impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

/// A new directory with `setting.toml` and one empty pack, `pack`. It is for files
/// that the repository cannot hold. Runs of this binary can overlap, so the name holds
/// the process ID. A process that aborts or is killed leaves its directories in
/// `CARGO_TARGET_TMPDIR`, for `cargo clean` to remove.
fn scratch(name: &str) -> Scratch {
    let name = format!("packs-{name}-{}", process::id());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    fs::write(dir.join("setting.toml"), "id = 'scratch'\npacks = ['pack']").unwrap();
    fs::write(dir.join("pack/pack.toml"), "id = 'pack'\nversion = '1.0.0'").unwrap();
    Scratch(dir)
}

fn problems_of(dir: &Path) -> Vec<Problem> {
    Setting::load(&dir.join("setting.toml")).unwrap_err().0
}

#[test]
fn an_absolute_pack_path_is_reported() {
    let dir = scratch("absolute");
    assert!(Setting::load(&dir.join("setting.toml")).is_ok());
    let pack = dir.join("pack");
    let setting = format!("id = 'scratch'\npacks = [{:?}]", pack.to_str().unwrap());
    fs::write(dir.join("setting.toml"), setting).unwrap();
    let problems = problems_of(&dir);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].field.as_deref(), Some("packs"));
    assert!(
        problems[0].message.contains("must be relative"),
        "{problems:?}"
    );
    assert!(problems[0].message.contains(pack.to_str().unwrap()));
}

#[test]
fn a_record_file_whose_name_is_not_utf_8_is_reported() {
    let dir = scratch("not-utf-8");
    for (name, id) in [(b"a\xfe.toml", "one"), (b"a\xff.toml", "two")] {
        let path = dir.join("pack/records").join(OsStr::from_bytes(name));
        fs::write(path, format!("[[item_kind]]\nid = '{id}'\nname = 'x'")).unwrap();
    }
    // No pack file, so its name does not matter.
    fs::write(
        dir.join("pack/records")
            .join(OsStr::from_bytes(b"\xff.txt")),
        "",
    )
    .unwrap();
    let problems = problems_of(&dir);
    assert_eq!(problems.len(), 2, "{problems:?}");
    for problem in problems {
        assert_eq!(problem.file.as_deref(), Some("records/a\u{fffd}.toml"));
        assert!(problem.message.contains("not UTF-8"), "{problem}");
    }
}

#[test]
fn a_pack_file_that_is_not_a_regular_file_is_not_opened() {
    let refused = |dir: &Path, file: &str| {
        let problems = problems_of(dir);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].file.as_deref(), Some(file));
        let shown = problems[0].to_string();
        assert!(shown.contains("links are not followed"), "{shown}");
        assert!(!shown.contains("secret"), "{shown}");
    };
    let outside = |dir: &Path| {
        fs::create_dir(dir.join("outside")).unwrap();
        fs::write(dir.join("outside/notes.toml"), "a secret line").unwrap();
    };

    let dir = scratch("linked-record");
    outside(&dir);
    symlink("../../outside/notes.toml", dir.join("pack/records/a.toml")).unwrap();
    refused(&dir, "records/a.toml");

    let dir = scratch("linked-manifest");
    outside(&dir);
    fs::remove_file(dir.join("pack/pack.toml")).unwrap();
    symlink("../outside/notes.toml", dir.join("pack/pack.toml")).unwrap();
    refused(&dir, "pack.toml");

    let dir = scratch("linked-records");
    outside(&dir);
    fs::remove_dir(dir.join("pack/records")).unwrap();
    symlink("../outside", dir.join("pack/records")).unwrap();
    refused(&dir, "records");

    // Opening a FIFO waits for a writer that never comes.
    let dir = scratch("fifo");
    let fifo = dir.join("pack/records/a.toml");
    assert!(Command::new("mkfifo").arg(fifo).status().unwrap().success());
    refused(&dir, "records/a.toml");
}

#[test]
fn a_setting_file_that_is_a_fifo_is_refused_and_so_is_a_link_to_one() {
    let dir = scratch("setting-fifo");
    let (fifo, link) = (dir.join("fifo.toml"), dir.join("link.toml"));
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    symlink("fifo.toml", &link).unwrap();
    for path in [fifo, link] {
        // Nobody opens the FIFO to write, so opening it to read would wait: hence the bound.
        let (sender, receiver) = mpsc::channel();
        let loaded = path.clone();
        thread::spawn(move || _ = sender.send(Setting::load(&loaded)));
        let loaded = receiver.recv_timeout(Duration::from_secs(10));
        let Problems(problems) = loaded.expect("the load gave no answer").unwrap_err();
        let shown: Vec<_> = problems.iter().map(ToString::to_string).collect();
        let refused = format!("file `{}`: is not a regular file", path.display());
        assert_eq!(shown, [refused]);
    }
}

#[test]
fn a_link_to_a_setting_file_loads() {
    let dir = scratch("setting-link");
    symlink("setting.toml", dir.join("link.toml")).unwrap();
    let setting = Setting::load(&dir.join("link.toml")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(setting.id(), "scratch");
}

/// Inline tables in each other, each under a key with as many parts as `toml` allows. It
/// allows 80 of them, or 79 in an array.
fn nested(tables: usize) -> String {
    let open = format!("{{{} = ", ["a"; 80].join("."));
    format!("{}1{}", open.repeat(tables), "}".repeat(tables))
}

/// As deep as `toml` reads with 80 tables: the header and the key before the value also
/// have as many parts as it allows. The header starts with `root`.
fn deepest(root: &str, tables: usize) -> String {
    let more = ".a".repeat(79);
    format!("[{root}{more}]\na{more} = {}", nested(tables))
}

#[test]
fn the_deepest_file_gives_a_report_and_does_not_overflow_the_stack() {
    // An overflow ends the process, so no assertion shows it. This is the stack that
    // Rust gives a thread, whatever RUST_MIN_STACK says.
    let thread = thread::Builder::new().stack_size(2 << 20);
    let check = || {
        let report = |file: &str, text: String| {
            let mut files = BTreeMap::from([(
                "pack.toml".to_owned(),
                "id = 'pack'\nversion = '1.0.0'".to_owned(),
            )]);
            files.insert(file.to_owned(), text);
            let Problems(problems) = Pack::parse("pack", &files).unwrap_err();
            assert_eq!(problems.len(), 1);
            problems[0].message.clone()
        };
        let record = "records/a.toml";
        let realm = "[[realm]]\nid = 'auth:/a'\n";
        // `toml` reads these, so the loader has to deal with what they hold.
        let message = report(record, format!("{realm}{}", deepest("realm", 80)));
        assert_eq!(message, "a realm has no such field");
        let message = report(record, format!("{realm}name = [{}]", nested(79)));
        assert!(message.starts_with("must be a string"));
        // One more is too deep for `toml`.
        let message = report(record, format!("{realm}{}", deepest("realm", 81)));
        assert!(message.contains("recursion"), "{message}");

        let message = report("pack.toml", deepest("a", 80));
        assert!(message.contains("unknown field `a`"), "{message}");

        let dir = scratch("deepest");
        fs::write(dir.join("setting.toml"), deepest("a", 80)).unwrap();
        let problems = problems_of(&dir);
        assert_eq!(problems.len(), 1);
        let message = &problems[0].message;
        assert!(message.contains("unknown field `a`"), "{message}");
    };
    thread.spawn(check).unwrap().join().unwrap();
}

#[test]
fn a_table_that_does_not_belong_is_reported_once() {
    let problem = |field: &str| {
        let Problems(problems) = parse_field("realm", "auth:/a", field).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:?}");
        (
            problems[0].field.clone().unwrap(),
            problems[0].message.clone(),
        )
    };
    let (field, message) = problem("colour = { r = 1, g = { b = 2, c = 3 } }");
    assert_eq!(field, "colour");
    assert_eq!(message, "a realm has no such field");
    let (field, message) = problem("name = { a = 1, b = 2 }");
    assert_eq!(field, "name");
    assert!(message.starts_with("must be a string"), "{message}");

    // A key with a dot in it is no path, also in a table that does belong.
    let quoted = parse_field("generator_params", "site", "params.'a.b' = 1");
    let Problems(problems) = quoted.unwrap_err();
    assert_eq!(problems[0].field.as_deref(), Some(r#"params."a.b""#));
}

#[test]
fn a_report_has_at_most_100_problems() {
    let dir = scratch("many-problems");
    let reported = |text: String| {
        fs::write(dir.join("pack/records/a.toml"), text).unwrap();
        problems_of(&dir).len()
    };
    let fields = |n: u32| -> String { (0..n).map(|k| format!("x{k} = 1\n")).collect() };
    let record = "[[realm]]\nid = 'auth:/a'\n";
    assert_eq!(reported(format!("{record}{}", fields(99))), 99);
    assert_eq!(reported(format!("{record}{}", fields(101))), 100);
    // After the merge: none of these has a name.
    let realms = (0..101).map(|k| format!("[[realm]]\nid = 'auth:/a{k}'\n"));
    assert_eq!(reported(realms.collect()), 100);
    // Over all packs.
    let twice = "id = 'scratch'\npacks = ['pack', 'pack']";
    fs::write(dir.join("setting.toml"), twice).unwrap();
    assert_eq!(reported(format!("{record}{}", fields(60))), 100);
}

#[test]
fn a_pack_or_a_setting_with_too_much_text_is_refused() {
    const MOST: usize = 1 << 20;
    let dir = scratch("too-large");
    let (setting, manifest) = (dir.join("setting.toml"), dir.join("pack/pack.toml"));
    let comment = |length: usize| "#".repeat(length);
    let used = fs::read(&manifest).unwrap().len();
    let write = |file: &str, length| {
        fs::write(dir.join("pack/records").join(file), comment(length)).unwrap();
    };
    // All files of a pack count together.
    write("a.toml", MOST / 2);
    write("b.toml", MOST / 2 - used);
    assert!(Setting::load(&setting).is_ok());
    write("b.toml", MOST / 2 - used + 1);
    let problems = problems_of(&dir);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].file.as_deref(), Some("records/b.toml"));
    assert!(problems[0].message.contains("more than 1 MiB"));

    write("b.toml", 0);
    let text = fs::read_to_string(&setting).unwrap() + "\n";
    let fill = MOST - text.len();
    fs::write(&setting, format!("{text}{}", comment(fill))).unwrap();
    assert!(Setting::load(&setting).is_ok());
    fs::write(&setting, format!("{text}{}", comment(fill + 1))).unwrap();
    let problems = problems_of(&dir);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].message.contains("more than 1 MiB"));
}

#[test]
fn a_pack_cannot_forge_a_line_of_the_report() {
    let lines = |file: &str, text: &str| {
        let files = BTreeMap::from([
            (
                "pack.toml".to_owned(),
                "id = 'mod'\nversion = '1.0.0'".to_owned(),
            ),
            (file.to_owned(), text.to_owned()),
        ]);
        let shown = Pack::parse("mod", &files).unwrap_err().to_string();
        let control = |c: char| c.is_control() && c != '\n';
        assert!(!shown.contains(control), "{shown:?}");
        // Each problem starts a line, and the rest of it is indented.
        let starts: Vec<_> = shown
            .lines()
            .filter(|line| !line.starts_with(' '))
            .collect();
        assert_eq!(starts.len(), 1, "{shown}");
        assert!(starts[0].starts_with("pack `mod`: "), "{shown}");
        shown
    };
    let forged = r"\u001b[2J\npack `other`: broken";
    let record = "records/a.toml";
    // A type name, a field, a value, and a key that `toml` reports itself.
    lines(record, &format!("[[\"{forged}\"]]\nid = 'a'"));
    lines(
        record,
        &format!("[[realm]]\nid = 'auth:/a'\n\"{forged}\" = 1"),
    );
    lines(
        record,
        &format!("[[body]]\nid = 'auth:/a/b/c'\nkind = \"{forged}\""),
    );
    lines(
        "pack.toml",
        &format!("id = 'mod'\nversion = '1.0.0'\n\"{forged}\" = 1"),
    );
    // `toml` shows the line that it cannot read, over several lines.
    let shown = lines(record, "[[realm]]\nid = \u{1b}[2J");
    assert!(shown.lines().count() > 3, "{shown}");
}

const MARKER: &str = "not-for-an-error";

/// What a person reads of a setting that has this text. Neither that nor a field of the
/// problem has `MARKER`.
fn shown_without_marker(name: &str, text: &str) -> String {
    let dir = scratch(name);
    fs::write(dir.join("setting.toml"), text).unwrap();
    let problems = problems_of(&dir);
    assert_eq!(problems.len(), 1);
    let shown = problems[0].to_string();
    let quoted = shown.contains(MARKER) || format!("{problems:?}").contains(MARKER);
    assert!(!quoted, "{:.200}", shown.replace(MARKER, "<MARKER>"));
    assert!(shown.contains("setting.toml`: "), "{shown}");
    shown
}

/// The path is the caller's choice, so the file can be any file.
#[test]
fn a_setting_that_is_no_toml_is_reported_without_its_text() {
    let line = format!("KEY=/{}", MARKER.repeat(1000));
    let shown = shown_without_marker("no-toml", &line);
    assert!(shown.contains("line 1, column 5"), "{shown}");
    assert!(shown.contains("string values must be quoted"), "{shown}");
    // A column is a character, not a byte.
    let line = format!("# one\n'\u{e9}\u{e9}' = {MARKER}");
    let shown = shown_without_marker("no-toml", &line);
    assert!(shown.contains("line 2, column 8"), "{shown}");
}

#[test]
fn a_value_of_the_wrong_type_in_a_setting_is_not_quoted() {
    let text = format!("id = 'a'\npacks = '{MARKER}, expected {MARKER}'");
    let shown = shown_without_marker("wrong-type", &text);
    assert!(shown.contains("line 2, column 9"), "{shown}");
    assert!(shown.ends_with("expected a sequence"), "{shown}");
}

#[test]
fn an_unknown_field_of_a_setting_is_named_without_its_value() {
    let text = format!("id = 'a'\nkey = '{MARKER}'");
    let shown = shown_without_marker("unknown-field", &text);
    assert!(shown.contains("line 2, column 1"), "{shown}");
    assert!(shown.contains("unknown field `key`"), "{shown}");
}

/// All that the error of a setting with this text has: as a person reads it, and its fields.
/// The directory of the test is left out.
fn error_of(name: &str, text: &str) -> String {
    let dir = scratch(name);
    fs::write(dir.join("setting.toml"), text).unwrap();
    let problems = Setting::load(&dir.join("setting.toml")).unwrap_err();
    format!("{problems}{problems:?}").replace(dir.to_str().unwrap(), "")
}

/// Such as a file of credentials, whose lines can be TOML.
#[test]
fn a_file_of_names_and_values_gives_one_name_and_no_value() {
    let lines = [
        ("QUARRY_LOGIN", "\"mossy-lantern\"", "mossy-lantern"),
        ("QUARRY_PHRASE", "'seven wet kettles'", "seven wet kettles"),
        ("QUARRY_PORT", "918273645", "918273645"),
        ("QUARRY_VERBOSE", "true", "true"),
    ];
    let text: String = lines
        .iter()
        .map(|(name, value, _)| format!("{name} = {value}\n"))
        .collect();
    let error = error_of("names-and-values", &text);
    let has = |part: &&str| error.contains(*part);
    let values: Vec<_> = lines.iter().map(|line| line.2).filter(has).collect();
    let names: Vec<_> = lines.iter().map(|line| line.0).filter(has).collect();
    assert!(values.is_empty(), "values {values:?}, names {names:?}");
    assert_eq!(names.len(), 1, "names {names:?}");
}

#[test]
fn no_value_of_a_wrong_type_in_a_setting_is_quoted() {
    let quoted: Vec<_> = [
        ("id = 918273645\npacks = []", "918273645"),
        ("id = 6.18273\npacks = []", "6.18273"),
        ("id = true\npacks = []", "true"),
        ("id = { key = 'mossy' }\npacks = []", "mossy"),
        ("id = ['mossy']\npacks = []", "mossy"),
        ("id = 'a'\npacks = [918273645]", "918273645"),
    ]
    .into_iter()
    .filter(|(text, value)| {
        let error = error_of("wrong-types", text);
        assert!(error.contains("expected a string"), "{error}");
        error.contains(value)
    })
    .collect();
    assert!(quoted.is_empty(), "{quoted:?}");
}

/// The end of a text that is not shown whole.
const CUT: &str = "... [cut]";

/// The most bytes that a problem shows of a line of its message.
const MOST_SHOWN: usize = 1024;

/// The one problem of a pack with this record file.
fn problem_in(records: &str) -> Problem {
    let manifest = "id = 'pack'\nversion = '1.0.0'".to_owned();
    let files = BTreeMap::from([
        ("pack.toml".to_owned(), manifest),
        ("records/a.toml".to_owned(), records.to_owned()),
    ]);
    let Problems(mut problems) = Pack::parse("pack", &files).unwrap_err();
    assert_eq!(problems.len(), 1);
    problems.remove(0)
}

#[test]
fn a_long_value_is_shown_up_to_the_bound() {
    let long = "\u{e9}".repeat(5000);
    let problem = problem_in(&format!("[[realm]]\nid = 'auth:/a'\nname = ['{long}']"));
    let shown = problem.to_string();
    assert!(shown.ends_with(CUT), "{} bytes", shown.len());
    let start = shown.find("must be a string of at most").unwrap();
    let line = &shown[start..];
    assert!(line.len() <= MOST_SHOWN, "{} bytes", line.len());
    // A program that reads the fields has all of it.
    assert!(problem.message.contains(&long));
}

#[test]
fn a_long_line_that_is_no_toml_is_shown_up_to_the_bound() {
    let long = "x".repeat(5000);
    let shown = problem_in(&format!("[[realm]]\nid = '{long}' {long}")).to_string();
    let lines: Vec<_> = shown.lines().map(str::trim_start).collect();
    let longest = lines.iter().map(|line| line.len()).max();
    assert!(longest <= Some(MOST_SHOWN), "{longest:?} bytes");
    // The author still has where it is, the start of the line, and the reason.
    assert!(lines[0].ends_with("line 2, column 5009"), "{shown}");
    let source = lines[2];
    assert!(
        source.starts_with("2 | id = 'xxx") && source.ends_with(CUT),
        "{shown}"
    );
    assert!(lines[4].starts_with("unexpected"), "{shown}");
}

#[test]
fn a_text_is_cut_only_past_the_bound_and_between_characters() {
    let shown = |message: String| {
        let problem = Problem {
            message,
            ..Problem::default()
        };
        problem.to_string()
    };
    let most = "x".repeat(MOST_SHOWN);
    assert_eq!(shown(most.clone()), most);
    let cut = format!("{}{CUT}", &most[CUT.len()..]);
    assert_eq!(shown(format!("{most}x")), cut);
    // Of 3 bytes, and escaped of 6.
    for (c, escaped) in [("\u{20ac}", "\u{20ac}"), ("\u{1b}", r"\u{1b}")] {
        let whole = (MOST_SHOWN - CUT.len()) / escaped.len();
        let expected = format!("{}{CUT}", escaped.repeat(whole));
        assert_eq!(shown(c.repeat(MOST_SHOWN)), expected);
    }
}

/// The characters that rule 4 of D3 in ADR 0011 lists by number, each range by its ends. U+200C and
/// U+200D are not in that rule, so they are shown as they are.
#[test]
fn an_error_escapes_what_can_turn_break_or_hide_its_line() {
    let forged = "\u{61c}\u{200b}\u{200e}\u{200f}\u{2028}\u{202e}\u{2060}\u{206f}\u{feff}\
                  \u{e0000}\u{e007f}\u{200c}\u{200d}";
    let escaped = concat!(
        r"\u{61c}\u{200b}\u{200e}\u{200f}\u{2028}\u{202e}\u{2060}\u{206f}\u{feff}",
        r"\u{e0000}\u{e007f}",
        "\u{200c}\u{200d}",
    );
    let problem = problem_in(&format!("[[body]]\nid = 'auth:/a/b/c'\nkind = '{forged}'"));
    let shown = problem.to_string();
    assert!(shown.ends_with(&format!("not \"{escaped}\"")), "{shown:?}");
    // A program that reads the fields has the text as it is.
    assert!(problem.message.contains(forged), "{problem:?}");
    // A save can be from anyone too.
    let error = LoadError::Line {
        line: 3,
        message: forged.to_owned(),
    };
    assert_eq!(error.to_string(), format!("line 3: {escaped}"));
    let error = LoadError::Differs {
        saved: "a\u{202e}".to_owned(),
        here: "b\u{2028}".to_owned(),
    };
    let expected = r"the save has the setting a\u{202e}, and here it is b\u{2028}";
    assert_eq!(error.to_string(), expected);
    // The names of the place of a problem are from the author too.
    let name = Some("\u{202e}".to_owned());
    let problem = Problem {
        pack: name.clone(),
        file: name.clone(),
        record: name.clone(),
        field: name,
        message: String::new(),
    };
    let expected = r"pack `\u{202e}`: file `\u{202e}`: record `\u{202e}`: field `\u{202e}`: ";
    assert_eq!(problem.to_string(), expected);
}

/// A pack chooses the names, the messages, and how many lines a message has.
#[test]
fn a_report_is_bounded_as_a_whole() {
    let long = "\u{1}".repeat(5000);
    let name = Some(long.clone());
    let problem = Problem {
        pack: name.clone(),
        file: name.clone(),
        record: name.clone(),
        field: name,
        message: [long.as_str(); 20].join("\n"),
    };
    let shown = Problems(vec![problem; Problems::MOST]).to_string();
    assert!(shown.len() <= 1_240_000, "{} bytes", shown.len());
}

#[test]
fn a_message_of_many_lines_is_shown_up_to_a_bound() {
    let value = format!("\"{}\"", r"\n".repeat(5000));
    let problem = problem_in(&format!("[[realm]]\nid = 'auth:/a'\nname = [{value}]"));
    let shown = problem.to_string();
    // Eight, and the mark.
    assert_eq!(shown.lines().count(), 9);
    assert!(shown.ends_with(CUT), "{shown}");
}

// -- a record file with another text -------------------------------------------

const ADDON: &str = "
[[body]]
id = 'auth:/rim/lode/anvil'
name = 'Renamed planet'
radius = 4_000_000.0
[[item_kind]]
id = 'rope'
name = 'Rope'
";

/// `pack` with the records of `WHOLE`, and `addon`, which changes one of them.
fn two_packs(name: &str) -> Scratch {
    let dir = scratch(name);
    fs::create_dir_all(dir.join("mods/addon/records")).unwrap();
    for (file, text) in [
        (
            "setting.toml",
            "id = 'scratch'\npacks = ['mods/addon', 'pack']",
        ),
        (
            "mods/addon/pack.toml",
            "id = 'addon'\nversion = '1.0.0'\n[[dependencies]]\nid = 'pack'\nversion = '1.0.0'",
        ),
        ("mods/addon/records/changes.toml", ADDON),
        ("pack/records/a.toml", WHOLE),
    ] {
        fs::write(dir.join(file), text).unwrap();
    }
    dir
}

/// Every file under `dir` and what is in it.
fn contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(contents(&path));
        } else {
            files.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    files
}

/// What the loader gives with `text` in place of a pack's file. It changes no file.
fn with_text(dir: &Path, pack: &str, file: &str, text: &str) -> Result<Setting, Problems> {
    let before = contents(dir);
    let checked = Setting::load_with_text(&dir.join("setting.toml"), pack, file, text);
    assert!(contents(dir) == before, "a file changed");
    checked
}

/// The same, and then the file gets the text: loading the setting gives the same.
fn checked(dir: &Path, pack: &str, file: &str, text: &str) -> Result<Setting, Problems> {
    let checked = with_text(dir, pack, file, text);
    let pack = if pack == "addon" { "mods/addon" } else { pack };
    fs::write(dir.join(pack).join(file), text).unwrap();
    assert_eq!(checked, Setting::load(&dir.join("setting.toml")));
    checked
}

/// The one problem of a setting that does not load: its pack, file, record and field,
/// and the message.
fn only_problem(loaded: Result<Setting, Problems>) -> ([String; 4], String) {
    let Problems(mut problems) = loaded.unwrap_err();
    assert_eq!(problems.len(), 1, "{problems:?}");
    let problem = problems.remove(0);
    let place = [problem.pack, problem.file, problem.record, problem.field];
    (place.map(Option::unwrap_or_default), problem.message)
}

#[test]
fn a_text_that_is_not_in_its_file_yet_gives_what_the_loader_gives() {
    const FILE: &str = "records/changes.toml";
    let anvil = "auth:/rim/lode/anvil";
    let dir = two_packs("new-text");
    let value = |setting: &Setting, field| {
        let record = setting.record(RecordType::Body, anvil).unwrap();
        record.get(field).unwrap().clone()
    };

    // A changed value.
    let text = ADDON.replace("Renamed planet", "Planet renamed again");
    let setting = checked(&dir, "addon", FILE, &text).unwrap();
    assert_eq!(value(&setting, "name"), Value::from("Planet renamed again"));
    let source = |setting: &Setting| {
        let report = setting.conflict_report();
        let mut sources = report
            .iter()
            .filter(|source| (source.id, source.field) == (anvil, "name"));
        sources.next().unwrap().pack.to_owned()
    };
    assert_eq!(source(&setting), "addon");

    // A field that the later pack no longer sets.
    let text = ADDON.replace("name = 'Renamed planet'\n", "");
    let setting = checked(&dir, "addon", FILE, &text).unwrap();
    assert_eq!(value(&setting, "name"), Value::from("Anvil"));
    assert_eq!(source(&setting), "pack");
    assert_eq!(value(&setting, "radius"), Value::from(4_000_000.0));

    // Mistakes. Each time the file still has the mistake before.
    let body = format!("body {anvil:?}");
    for (text, place, message) in [
        (
            ADDON.replace("4_000_000.0", "4_000_000"),
            ["addon", FILE, &body, "radius"],
            "must be a finite float above 0 and not below 2.2250738585072014e-308, such as 1.0, not 4000000",
        ),
        (
            ADDON.replace("name = 'Rope'\n", ""),
            ["addon", FILE, r#"item_kind "rope""#, "name"],
            "is missing, and no pack sets it",
        ),
        (
            "[[item]\n".to_owned(),
            ["addon", FILE, "", ""],
            "TOML parse error at line 1",
        ),
        (
            format!(
                "{ADDON}[[item]]\nid = '{anvil}/r0-0-0/camp/reel'\nkind = 'cord'\nposition = [1.0, 1.0]"
            ),
            [
                "addon",
                FILE,
                r#"item "auth:/rim/lode/anvil/r0-0-0/camp/reel""#,
                "kind",
            ],
            "no item_kind has the ID cord",
        ),
    ] {
        let (found, shown) = only_problem(checked(&dir, "addon", FILE, &text));
        assert_eq!(found, place, "{shown}");
        assert!(shown.starts_with(message), "{shown}");
    }

    // The other pack. What is in its file does not matter, and could not be read.
    checked(&dir, "addon", FILE, ADDON).unwrap();
    fs::write(dir.join("pack/records/a.toml"), b"\xff").unwrap();
    let text = WHOLE.replace("'Rim'", "'Edge'");
    let setting = checked(&dir, "pack", "records/a.toml", &text).unwrap();
    let realm = setting.record(RecordType::Realm, "auth:/rim").unwrap();
    assert_eq!(realm.get("name"), Some(&Value::from("Edge")));
}

#[test]
fn a_new_text_counts_towards_the_limit_of_its_pack() {
    const MOST: usize = 1 << 20;
    const FILE: &str = "records/changes.toml";
    let dir = two_packs("new-text-too-large");
    // A file of the pack that is read after the changed one.
    let other = dir.join("mods/addon/records/other.toml");
    fs::write(&other, "#".repeat(1000)).unwrap();
    let manifest = fs::read(dir.join("mods/addon/pack.toml")).unwrap().len();
    let fill = |more: usize| "#".repeat(MOST - 1000 - manifest - ADDON.len() + more);

    // The old text does not count, however long it is.
    fs::write(dir.join("mods/addon").join(FILE), "#".repeat(2 * MOST)).unwrap();
    checked(&dir, "addon", FILE, &format!("{ADDON}{}", fill(0))).unwrap();
    let ([pack, file, ..], message) =
        only_problem(checked(&dir, "addon", FILE, &format!("{ADDON}{}", fill(1))));
    assert_eq!([&*pack, &*file], ["mods/addon", "records/other.toml"]);
    assert!(message.contains("more than 1 MiB"), "{message}");

    // Alone in its pack, the text itself is too long.
    fs::remove_file(other).unwrap();
    checked(&dir, "addon", FILE, &format!("{ADDON}{}", fill(1000))).unwrap();
    let ([pack, file, ..], message) = only_problem(checked(
        &dir,
        "addon",
        FILE,
        &format!("{ADDON}{}", fill(1001)),
    ));
    assert_eq!([&*pack, &*file], ["mods/addon", FILE]);
    assert!(message.contains("more than 1 MiB"), "{message}");
}

#[test]
fn the_deepest_new_text_gives_a_report_and_does_not_overflow_the_stack() {
    // As in `the_deepest_file_gives_a_report_and_does_not_overflow_the_stack`.
    let thread = thread::Builder::new().stack_size(2 << 20);
    let check = || {
        let dir = two_packs("new-text-deepest");
        let text = format!("[[realm]]\nid = 'auth:/a'\n{}", deepest("realm", 80));
        let new = checked(&dir, "addon", "records/changes.toml", &text);
        assert_eq!(only_problem(new).1, "a realm has no such field");

        // The check reads the manifests itself, to find the pack.
        fs::write(dir.join("pack/pack.toml"), deepest("a", 80)).unwrap();
        let new = with_text(&dir, "addon", "records/changes.toml", ADDON);
        assert!(only_problem(new).1.contains("unknown field `a`"));
    };
    thread.spawn(check).unwrap().join().unwrap();
}

#[test]
fn only_a_record_file_that_the_setting_has_can_get_another_text() {
    let dir = two_packs("new-text-refused");
    fs::write(dir.join("mods/addon/records/notes.txt"), "").unwrap();
    for (pack, file) in [
        ("gone", "records/a.toml"),
        // Its directory, not its ID.
        ("mods/addon", "records/changes.toml"),
        ("addon", "records/none.toml"),
        // The other pack has it.
        ("addon", "records/a.toml"),
        ("addon", "pack.toml"),
        ("addon", "records/../pack.toml"),
        ("addon", "records/./changes.toml"),
        ("addon", "records/notes.txt"),
    ] {
        let (place, shown) = only_problem(with_text(&dir, pack, file, ADDON));
        assert_eq!(place, [pack, file, "", ""]);
        let message = "the setting has no such pack, or the pack no such record file";
        assert_eq!(shown, message);
    }

    // What was asked for comes first in the report, also in a full one.
    let many: String = (0..100).map(|k| format!("x{k} = 1\n")).collect();
    let many = format!("[[realm]]\nid = 'auth:/a'\n{many}");
    fs::write(dir.join("pack/records/a.toml"), many).unwrap();
    assert_eq!(problems_of(&dir).len(), 100);
    let refused = with_text(&dir, "addon", "records/none.toml", ADDON);
    let Problems(problems) = refused.unwrap_err();
    assert_eq!(problems.len(), 100);
    assert_eq!(problems[0].file.as_deref(), Some("records/none.toml"));
    assert_eq!(problems[1].pack.as_deref(), Some("pack"));

    // A pack without an ID is not found, and the report says why it has none.
    fs::write(dir.join("pack/records/a.toml"), WHOLE).unwrap();
    fs::write(dir.join("mods/addon/pack.toml"), "id = 1").unwrap();
    let without_id = with_text(&dir, "addon", "records/changes.toml", ADDON);
    let Problems(mut problems) = without_id.unwrap_err();
    assert_eq!(problems.remove(0).pack.as_deref(), Some("addon"));
    assert_eq!(problems, problems_of(&dir));

    fs::write(dir.join("setting.toml"), "id = 1").unwrap();
    let without_packs = with_text(&dir, "addon", "records/changes.toml", ADDON);
    assert_eq!(without_packs.unwrap_err().0, problems_of(&dir));
}

#[test]
fn a_file_that_the_loader_refuses_is_refused_with_another_text_too() {
    const FILE: &str = "records/changes.toml";
    let dir = two_packs("new-text-linked");
    let file = dir.join("mods/addon").join(FILE);
    fs::remove_file(&file).unwrap();
    fs::write(dir.join("outside.toml"), "").unwrap();
    symlink("../../../outside.toml", &file).unwrap();
    let (place, message) = only_problem(checked(&dir, "addon", FILE, ADDON));
    assert_eq!(place, ["mods/addon", FILE, "", ""]);
    assert!(message.contains("links are not followed"), "{message}");

    // A file that nobody may read, unless they are root: then both load.
    let dir = two_packs("new-text-unreadable");
    let file = dir.join("mods/addon").join(FILE);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o200)).unwrap();
    let setting = dir.join("setting.toml");
    let new = Setting::load_with_text(&setting, "addon", FILE, ADDON);
    assert_eq!(new, Setting::load(&setting));
}

#[test]
fn a_new_text_is_in_each_directory_that_has_the_id_of_the_pack() {
    let dir = scratch("new-text-twice");
    let file = "records/a.toml";
    fs::write(dir.join("pack").join(file), "no TOML").unwrap();
    fs::create_dir(dir.join("copy")).unwrap();
    fs::copy(dir.join("pack/pack.toml"), dir.join("copy/pack.toml")).unwrap();
    // The second one has no such file.
    for packs in ["['pack', 'pack']", "['pack', 'copy']"] {
        let setting = format!("id = 'scratch'\npacks = {packs}");
        fs::write(dir.join("setting.toml"), setting).unwrap();
        fs::write(dir.join("pack").join(file), "no TOML").unwrap();
        let (_, message) = only_problem(checked(&dir, "pack", file, WHOLE));
        assert_eq!(message, "the setting has this pack twice");
    }
}

// -- generators ---------------------------------------------------------------

const REGION: Region = Region {
    face: 2,
    i: 30,
    j: 40,
};

fn sites(setting: &Setting, seed: u64, region: Region) -> Vec<Site> {
    let set = GeneratorSet::standard();
    let made = setting.sites(&set, seed, &id("auth:/rim/lode/anvil"), region);
    made.unwrap().unwrap()
}

#[test]
fn an_authored_site_replaces_the_generated_one_at_its_path() {
    let generated = load("site/generated.toml").unwrap();
    let authored = load("site/authored.toml").unwrap();
    for seed in [0, 7, u64::MAX] {
        let before = sites(&generated, seed, REGION);
        let after = sites(&authored, seed, REGION);
        let ids = |sites: &[Site]| -> Vec<String> {
            sites.iter().map(|site| site.id.to_string()).collect()
        };
        let region = "/rim/lode/anvil/r2-30-40";
        let slots = [0, 1, 2, 3].map(|k| format!("gen:{region}/site-{k}"));
        assert_eq!(ids(&before), slots);
        let [zero, _, two, three] = slots;
        let one = format!("auth:{region}/site-1");
        // A site beside the generated slots is added.
        let mast = format!("auth:{region}/old-mast");
        assert_eq!(ids(&after), [mast, zero, one, two, three]);

        assert_eq!(after[2].kind, SiteKind::Cave);
        let grid = 1000.try_into().unwrap();
        assert_eq!(after[2].direction, REGION.direction(grid, [0.5, 0.25]));
        for unchanged in [0, 2, 3] {
            assert_eq!(after[unchanged + 1], before[unchanged]);
        }
        // Another region is as it was, also one whose slot starts the same.
        for j in [41, 4] {
            let other = Region { j, ..REGION };
            assert_eq!(
                sites(&authored, seed, other),
                sites(&generated, seed, other)
            );
        }
    }
}

#[test]
fn only_a_body_with_regions_has_sites() {
    let set = GeneratorSet::standard();
    let setting = demo();
    let of = |body: &str, region| setting.sites(&set, 7, &id(body), region);
    let system = "auth:/corrowan/dassery";
    assert!(of(&format!("{system}/tannerow"), REGION).unwrap().is_some());
    for body in ["dassery-prime", "nowhere"] {
        assert_eq!(of(&format!("{system}/{body}"), REGION), Ok(None));
    }
    // The packs made the planet, so no generated body has its ID.
    assert_eq!(of("gen:/corrowan/dassery/tannerow", REGION), Ok(None));
    let beyond = Region { i: 512, ..REGION };
    assert!(of(&format!("{system}/pellerby"), beyond).is_err());
}

#[test]
fn the_parameters_of_the_packs_reach_the_generators() {
    let setting = load("site/generated.toml").unwrap();
    let params = setting.generator_params();
    let region = RegionParams {
        settlement: 0.1,
        ruin: 0.2,
        cave: 0.3,
        wild: 0.4,
    };
    assert_eq!(params.region, region);
    assert_eq!(params.resident.residents, 3);
    let terrain = TerrainParams {
        amplitude: 500.0,
        wavelength: 90_000.0,
        octaves: 6,
    };
    assert_eq!(params.terrain, terrain);
    let site = SiteParams {
        item_kinds: vec!["hand-lamp".into(), "rope".into()],
        building_chance: 1.0,
        container_chance: 0.25,
        item_chance: 0.75,
    };
    assert_eq!(params.site, site);

    // A generator takes them as they are. With these chances all 12 building slots
    // of a settlement are full.
    let set = GeneratorSet::standard();
    let settlement = Params::Site {
        kind: SiteKind::Settlement,
        params: params.site.clone(),
    };
    let made = set.generate(7, &id("gen:/rim/lode/anvil/r2-30-40/site-0"), &settlement);
    let Ok(Content::Site(buildings)) = made else {
        panic!("{made:?}");
    };
    assert_eq!(buildings.len(), 12);

    // What no pack sets keeps its default.
    let plain = load("order/no-dependencies.toml").unwrap();
    assert_eq!(*plain.generator_params(), GeneratorParams::default());
}

// -- species ------------------------------------------------------------------

fn wildlife(setting: &str, seed: u64) -> Vec<Species> {
    let setting = load(setting).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new_game(setting, seed).unwrap();
    core.species(&id("auth:/rim/lode/anvil")).unwrap()
}

/// The species that the pack `creatures` gives at this name under the body.
fn creature(slot: &str, body_plan: BodyPlan, size: f64) -> Species {
    Species {
        id: id(&format!("auth:/rim/lode/anvil/{slot}")),
        body_plan,
        size,
        diet: Diet::Both,
        behaviour: Behaviour::Herd,
        speed: 4.0,
        density: 7.5,
        // Each once, in the order of the kinds.
        biomes: vec![BiomeKind::EquatorialLowland, BiomeKind::PolarHighland],
        proportions: [0.5, 0.25, 0.75],
        colour: 0x336699,
    }
}

/// A3 of #294.
#[test]
fn an_authored_species_replaces_the_generated_one_at_its_path() {
    for seed in [0, 7, u64::MAX] {
        let generated = wildlife("species/generated.toml", seed);
        let ids: Vec<_> = generated.iter().map(|one| one.id.to_string()).collect();
        let slots = [1, 2, 3].map(|k| format!("gen:/rim/lode/anvil/species-{k}"));
        assert_eq!(ids, slots);
        // In the order of the paths: an authored name, the first slot and three authored ones.
        let expected = [
            creature("bounder", BodyPlan::Winged, 0.5),
            generated[0].clone(),
            creature("species-2", BodyPlan::Hexapod, 2.5),
            creature("species-3", BodyPlan::Biped, 1.5),
            creature("species-4", BodyPlan::Quadruped, 3.5),
        ];
        assert_eq!(wildlife("species/authored.toml", seed), expected);
    }
}

/// A3 of #294.
#[test]
fn a_later_pack_changes_one_field_of_a_species() {
    let before = wildlife("species/authored.toml", 7);
    let mut expected = before.clone();
    // The one at the second slot.
    expected[2].speed = 9.0;
    assert_ne!(expected, before);
    assert_eq!(wildlife("species/changed.toml", 7), expected);
}

/// A realm, a system, a body with these lines and one species with this ID.
fn with_species(body: &str, id: &str, biomes: &str) -> String {
    format!(
        "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n\
         [[system]]\nid = 'auth:/rim/lode'\nname = 'Lode'\n\
         [[body]]\nid = 'auth:/rim/lode/anvil'\nname = 'Anvil'\nkind = 'planet'\n\
         radius = 3_000_000.0\n{body}\n\
         [[species]]\nid = '{id}'\nbody_plan = 'biped'\nsize = 1.0\ndiet = 'meat'\n\
         behaviour = 'grazer'\nspeed = 1.0\ndensity = 1.0\nbiomes = {biomes}\n\
         proportions = [1.0, 1.0, 1.0]\ncolour = 0\n"
    )
}

/// A generated line is at `line-<k>` for a port slot `k` above the lowest one (ADR 0021, D2).
#[test]
fn a_species_with_the_path_of_a_generated_line_is_reported() {
    let dir = scratch("species-line");
    let body = "region_grid = 10\nenvironment = { pressure = 0.0, oxygen = 0.0, \
                temperature = 0.0, radiation = 0.0, toxicity = 0.0 }";
    let load = |slot: &str| {
        let id = format!("auth:/rim/lode/anvil/{slot}");
        let text = with_species(body, &id, "['polar-lowland']");
        load_records(&dir, &text)
    };
    for slot in ["line-2", "line-31"] {
        let (place, message) = only_problem(load(slot));
        let record = format!(r#"species "auth:/rim/lode/anvil/{slot}""#);
        assert_eq!(place, ["pack", "records/a.toml", record.as_str(), "id"]);
        assert_eq!(message, "a generated line can have this path");
    }
    for slot in ["line-1", "line-32", "line-02", "line"] {
        load(slot).unwrap_or_else(|e| panic!("{slot}: {e}"));
    }
}

#[test]
fn a_species_is_under_a_body_that_can_have_wildlife() {
    let dir = scratch("species-body");
    let regions = "region_grid = 10";
    let air = "environment = { pressure = 0.0, oxygen = 0.0, temperature = 0.0, \
               radiation = 0.0, toxicity = 0.0 }";
    let both = format!("{regions}\n{air}");
    let homes = "['polar-lowland']";
    let strider = "auth:/rim/lode/anvil/strider";
    // The environment need not be one that anything is generated in.
    load_records(&dir, &with_species(&both, strider, homes)).unwrap_or_else(|e| panic!("{e}"));
    let refused = |text: &str, id: &str, field: &str, message: &str| {
        let (place, found) = only_problem(load_records(&dir, text));
        let record = format!("species \"{id}\"");
        assert_eq!(place, ["pack", "records/a.toml", &record, field], "{found}");
        assert!(found.contains(message), "{found}");
    };
    let why = "must be under a body with an environment and a region_grid";
    for body in ["", regions, air] {
        refused(&with_species(body, strider, homes), strider, "id", why);
    }
    for id in ["auth:/rim/lode/strider", "auth:/rim/lode/nowhere/strider"] {
        let why = "must be directly under a body that a pack has";
        refused(&with_species(&both, id, homes), id, "id", why);
    }
    let none = with_species(&both, strider, "[]");
    refused(&none, strider, "biomes", "must name one biome or more");
    let unknown = with_species(&both, strider, "['polar-lowland', 'sea']");
    refused(&unknown, strider, "biomes", "one of equatorial-lowland");
    // A line can be directly under a body, as a species is.
    let line = "[[line]]\nid = 'auth:/rim/lode/anvil/strider'\nname = 'x'\nkind = 'tram'\n\
                stops = ['auth:/rim/lode/anvil/r0-0-0/camp', \
                'auth:/rim/lode/anvil/r0-0-1/anomaly']\n\
                minutes = 1\nvehicles = 1\ncapacity = 1\nfare = 0\n";
    let text = [WHOLE, line].concat();
    refused(&text, strider, "id", "a line has this ID");
    // The path of a region is refused too: here the last one of this grid. One past it is none.
    let region = "auth:/rim/lode/anvil/r5-9-9";
    let text = with_species(&both, region, homes);
    refused(&text, region, "id", "a region of its body has this path");
    let past = with_species(&both, "auth:/rim/lode/anvil/r5-10-9", homes);
    load_records(&dir, &past).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_count_of_species_slots_that_the_generator_refuses_does_not_load() {
    let dir = scratch("species-count");
    let load = |count: u32| {
        let records = format!("[[generator_params]]\nid = 'species'\nparams.species = {count}\n");
        load_records(&dir, &records)
    };
    for count in [0, 32] {
        let setting = load(count).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(setting.generator_params().species.species, count);
    }
    let (place, message) = only_problem(load(33));
    let record = r#"generator_params "species""#;
    assert_eq!(place, ["pack", "records/a.toml", record, "params"]);
    assert_eq!(message, "a body has at most 32 species slots, not 33");
}

// -- ports --------------------------------------------------------------------

#[test]
fn a_count_of_port_slots_that_the_generator_refuses_does_not_load() {
    let dir = scratch("port-count");
    let load = |count: u32| {
        let records = format!("[[generator_params]]\nid = 'port'\nparams.ports = {count}\n");
        load_records(&dir, &records)
    };
    for count in [0, 31] {
        let setting = load(count).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(setting.generator_params().port.ports, count);
    }
    let (place, message) = only_problem(load(32));
    let record = r#"generator_params "port""#;
    assert_eq!(place, ["pack", "records/a.toml", record, "params"]);
    assert_eq!(message, "a body has at most 31 port slots, not 32");
}

// -- lines that are generated ---------------------------------------------------

#[test]
fn the_seats_and_the_fare_of_generated_lines_are_not_below_zero() {
    let dir = scratch("line-params");
    for field in ["seats", "fare"] {
        let records = format!("[[generator_params]]\nid = 'line'\nparams.{field} = -1\n");
        let (place, message) = only_problem(load_records(&dir, &records));
        let record = r#"generator_params "line""#;
        let at = format!("params.{field}");
        assert_eq!(place, ["pack", "records/a.toml", record, at.as_str()]);
        assert_eq!(message, "must be an integer from 0 to 4294967295, not -1");
    }
}

// -- ships --------------------------------------------------------------------

/// Loads [`WHOLE`] with `to` in place of `from`, and gives the one problem of it.
fn ship_problem(test: &str, from: &str, to: &str) -> ([String; 4], String) {
    assert_eq!(WHOLE.matches(from).count(), 1, "{from}");
    only_problem(load_records(&scratch(test), &WHOLE.replace(from, to)))
}

fn in_the_record(record: &str, field: &str) -> [String; 4] {
    ["pack", "records/a.toml", record, field].map(str::to_owned)
}

const SKIFF: &str = r#"ship "auth:/rim/skiff""#;

#[test]
fn a_module_kind_that_no_pack_has_is_reported() {
    let (place, message) = ship_problem("ship-kind", "'pusher', 'pusher'", "'pusher', 'sail'");
    assert_eq!(place, in_the_record(SKIFF, "modules"));
    assert_eq!(message, "no module_kind has the ID sail");
}

#[test]
fn more_modules_than_bays_are_reported() {
    let (place, message) = ship_problem("ship-bays", "bays = 2", "bays = 1");
    assert_eq!(place, in_the_record(SKIFF, "modules"));
    assert_eq!(message, "has 2 modules, more than the 1 of `bays`");
}

#[test]
fn a_ship_with_the_id_of_the_player_is_reported() {
    let from = "id = 'auth:/rim/skiff'";
    let (place, message) = ship_problem("ship-player", from, "id = 'auth:/rim/player'");
    assert_eq!(place, in_the_record(r#"ship "auth:/rim/player""#, "id"));
    assert_eq!(message, "the player has this ID");
}

#[test]
fn a_ship_with_the_id_of_a_system_is_reported() {
    let from = "id = 'auth:/rim/skiff'";
    let (place, message) = ship_problem("ship-system", from, "id = 'auth:/rim/lode'");
    assert_eq!(place, in_the_record(r#"ship "auth:/rim/lode""#, "id"));
    assert_eq!(message, "a system has this ID");
}

#[test]
fn a_ship_that_is_not_directly_under_a_realm_is_reported() {
    let from = "id = 'auth:/rim/skiff'";
    let (place, message) = ship_problem("ship-realm", from, "id = 'auth:/rim/lode/skiff'");
    assert_eq!(place, in_the_record(r#"ship "auth:/rim/lode/skiff""#, "id"));
    assert_eq!(message, "must be directly under a realm that a pack has");
}

#[test]
fn a_ship_at_what_is_not_a_site_is_reported() {
    let from = "site = 'auth:/rim/lode/anvil/r0-0-0/camp'";
    let to = "site = 'auth:/rim/lode/anvil/r0-0-0/camp/hut'";
    let (place, message) = ship_problem("ship-site", from, to);
    assert_eq!(place, in_the_record(SKIFF, "site"));
    let expected = "no site has the ID auth:/rim/lode/anvil/r0-0-0/camp/hut";
    assert_eq!(message, expected);
}

#[test]
fn a_second_ship_is_reported() {
    let yawl = "[[ship]]
id = 'auth:/rim/yawl'
name = 'Yawl'
site = 'auth:/rim/lode/anvil/r0-0-0/camp'
position = [40.0, 0.0]
mass = 8000.0
bays = 1
modules = []
[[module_kind]]";
    let (place, message) = ship_problem("ship-second", "[[module_kind]]", yawl);
    assert_eq!(place, in_the_record(r#"ship "auth:/rim/yawl""#, "id"));
    assert_eq!(
        message,
        "a setting has one ship, and auth:/rim/skiff is one too"
    );
}

#[test]
fn a_setting_gives_the_ship_and_its_module_kinds() {
    let setting = load_records(&scratch("ship-given"), WHOLE).unwrap();
    let ship = AuthoredShip {
        id: id("auth:/rim/skiff"),
        name: "Skiff".into(),
        site: id("auth:/rim/lode/anvil/r0-0-0/camp"),
        position: [20.0, 0.0],
        mass: 8000.0,
        bays: 2,
        modules: vec!["pusher".into(), "pusher".into()],
    };
    assert_eq!(setting.ship(), Some(ship));
    let pusher = ModuleKind {
        name: "Pusher".into(),
        role: "engine".into(),
        mass: 3000.0,
        price: 900,
        size: [1, 2, 1],
        joins: vec!["front".into()],
        thrust: Some(600_000.0),
        fuel_capacity: Some(60),
        jump_range: Some(100.0),
    };
    assert_eq!(setting.module_kind("pusher"), Some(pusher));
    assert_eq!(setting.module_kind("sail"), None);
}

#[test]
fn a_later_pack_changes_single_fields_of_a_ship_and_of_a_module_kind() {
    let dir = two_packs("ship-merge");
    let changes = "[[ship]]
id = 'auth:/rim/skiff'
modules = ['pusher']
[[module_kind]]
id = 'pusher'
joins = []";
    fs::write(dir.join("mods/addon/records/changes.toml"), changes).unwrap();
    let setting = Setting::load(&dir.join("setting.toml")).unwrap_or_else(|e| panic!("{e}"));
    let ship = setting.ship().expect("a ship");
    assert_eq!((ship.modules, ship.bays), (vec!["pusher".to_owned()], 2));
    let pusher = setting.module_kind("pusher").expect("a module kind");
    assert_eq!((pusher.joins, pusher.price), (vec![], 900));
    let changed: Vec<_> = setting
        .conflict_report()
        .into_iter()
        .filter(|source| source.pack == "addon")
        .map(|source| (source.record_type, source.field, source.overrode.to_vec()))
        .collect();
    let expected = [
        (RecordType::Ship, "modules", vec!["pack".into()]),
        (RecordType::ModuleKind, "joins", vec!["pack".into()]),
    ];
    assert_eq!(changed, expected);
}

/// 100 itself loads: [`WHOLE`] has it.
#[test]
fn a_jump_range_above_100_is_reported() {
    let from = "jump_range = 100.0";
    let to = "jump_range = 100.00000000000001";
    let (place, message) = ship_problem("ship-jump", from, to);
    let pusher = r#"module_kind "pusher""#;
    assert_eq!(place, in_the_record(pusher, "jump_range"));
    assert_eq!(message, "must not be above 100 light years");
}

// -- lines of the transport network (ADR 0021) --------------------------------

const TRAM: &str = r#"line "auth:/rim/lode/tram""#;
const CAMP: &str = "'auth:/rim/lode/anvil/r0-0-0/camp', ";
const STOPS: &str =
    "stops = ['auth:/rim/lode/anvil/r0-0-0/camp', 'auth:/rim/lode/anvil/r0-0-1/anomaly']";

#[test]
fn a_line_with_fewer_than_two_stops_is_reported() {
    for (stops, count) in [
        ("stops = []", 0),
        ("stops = ['auth:/rim/lode/anvil/r0-0-0/camp']", 1),
    ] {
        let (place, message) = ship_problem("line-stops", STOPS, stops);
        assert_eq!(place, in_the_record(TRAM, "stops"));
        assert_eq!(
            message,
            format!("a line needs two stops or more, not {count}")
        );
    }
}

#[test]
fn a_stop_that_is_no_site_is_reported() {
    let hut = "'auth:/rim/lode/anvil/r0-0-0/camp/hut', ";
    let from = format!("stops = [{CAMP}");
    let (place, message) = ship_problem("line-site", &from, &format!("stops = [{hut}"));
    assert_eq!(place, in_the_record(TRAM, "stops"));
    let expected = "no site has the ID auth:/rim/lode/anvil/r0-0-0/camp/hut";
    assert_eq!(message, expected);
}

#[test]
fn a_line_that_no_market_of_the_setting_supplies_is_reported() {
    let from = "vehicles = 2 # required";
    let supplied = |market: &str| format!("{from}\nsupplied_by = '{market}'");
    let market = "auth:/rim/lode/anvil/r0-0-0/camp/market";
    let text = WHOLE.replace(from, &supplied(market));
    load_records(&scratch("line-supplied"), &text).unwrap_or_else(|e| panic!("{e}"));
    // A site is no market.
    let camp = "auth:/rim/lode/anvil/r0-0-0/camp";
    let (place, message) = ship_problem("line-supply", from, &supplied(camp));
    assert_eq!(place, in_the_record(TRAM, "supplied_by"));
    assert_eq!(message, format!("no market has the ID {camp}"));
}

#[test]
fn a_line_without_a_vehicle_is_reported() {
    let from = "vehicles = 2 # required";
    let (place, message) = ship_problem("line-vehicles", from, "vehicles = 0");
    assert_eq!(place, in_the_record(TRAM, "vehicles"));
    assert_eq!(message, "must be an integer from 1 to 4294967295, not 0");
}

#[test]
fn a_line_with_more_than_1000_vehicles_is_reported() {
    let from = "vehicles = 2 # required";
    let most = WHOLE.replace(from, "vehicles = 1000");
    load_records(&scratch("line-most"), &most).unwrap_or_else(|e| panic!("{e}"));
    let (place, message) = ship_problem("line-many", from, "vehicles = 1001");
    assert_eq!(place, in_the_record(TRAM, "vehicles"));
    assert_eq!(message, "must not be above 1000 vehicles");
}

#[test]
fn a_line_with_the_id_of_a_body_is_reported() {
    let from = "id = 'auth:/rim/lode/tram'";
    let (place, message) = ship_problem("line-body", from, "id = 'auth:/rim/lode/anvil'");
    let line = r#"line "auth:/rim/lode/anvil""#;
    assert_eq!(place, in_the_record(line, "id"));
    assert_eq!(message, "a body has this ID");
}

#[test]
fn a_line_with_the_path_of_a_region_is_reported() {
    let from = "id = 'auth:/rim/lode/tram'";
    let under_the_body = |slot: &str| format!("id = 'auth:/rim/lode/anvil/{slot}'");
    // The first and the last region of a grid of 1000.
    for slot in ["r0-0-0", "r5-999-999"] {
        let (place, message) = ship_problem("line-region", from, &under_the_body(slot));
        let line = format!(r#"line "auth:/rim/lode/anvil/{slot}""#);
        assert_eq!(place, in_the_record(&line, "id"));
        assert_eq!(message, "a region of its body has this path");
    }
    // Outside the grid or written otherwise, so no region. A port slot and a generated species
    // are directly under the body too, and are not refused.
    for slot in [
        "r6-0-0",
        "r0-1000-0",
        "r0-0-1000",
        "r00-0-0",
        "port-1",
        "species-1",
    ] {
        let text = WHOLE.replace(from, &under_the_body(slot));
        load_records(&scratch("line-no-region"), &text).unwrap_or_else(|e| panic!("{slot}: {e}"));
    }
}

#[test]
fn a_line_is_directly_under_a_system_or_a_body() {
    // `WHOLE` has its line under the system.
    let from = "id = 'auth:/rim/lode/tram'";
    let under_the_body = WHOLE.replace(from, "id = 'auth:/rim/lode/anvil/tram'");
    load_records(&scratch("line-under-body"), &under_the_body).unwrap_or_else(|e| panic!("{e}"));
    let (place, message) = ship_problem("line-realm", from, "id = 'auth:/rim/tram'");
    assert_eq!(place, in_the_record(r#"line "auth:/rim/tram""#, "id"));
    let expected = "must be directly under a system or a body that a pack has";
    assert_eq!(message, expected);
}

#[test]
fn a_stop_outside_what_the_line_is_under_is_reported() {
    let from = "id = 'auth:/rim/lode/tram'";
    let text = WHOLE.replace(from, "id = 'auth:/rim/lode/pebble/tram'");
    let Err(Problems(problems)) = load_records(&scratch("line-outside"), &text) else {
        panic!("it loads");
    };
    let messages: Vec<_> = problems.iter().map(|p| p.message.as_str()).collect();
    let expected = ["r0-0-0/camp", "r0-0-1/anomaly"].map(|stop| {
        format!("must be under auth:/rim/lode/pebble, as the line is: auth:/rim/lode/anvil/{stop}")
    });
    assert_eq!(messages, expected);
    assert!(problems.iter().all(|p| p.field.as_deref() == Some("stops")));
}

/// D4 of ADR 0021: between systems travel is by jump drive.
#[test]
fn a_stop_in_another_system_is_reported() {
    let other = "[[system]]
id = 'auth:/rim/far'
name = 'Far'
[[body]]
id = 'auth:/rim/far/rock'
name = 'Rock'
kind = 'moon'
radius = 1_000_000.0
region_grid = 100
[[site]]
id = 'auth:/rim/far/rock/r0-0-0/camp'
name = 'Camp'
kind = 'wild'
position = [0.5, 0.5]
";
    let there = "'auth:/rim/far/rock/r0-0-0/camp', ";
    let text = WHOLE.replace(&format!("stops = [{CAMP}"), &format!("stops = [{there}"));
    let (place, message) = only_problem(load_records(
        &scratch("line-far"),
        &format!("{text}{other}"),
    ));
    assert_eq!(place, in_the_record(TRAM, "stops"));
    let expected = "must be under auth:/rim/lode, as the line is: auth:/rim/far/rock/r0-0-0/camp";
    assert_eq!(message, expected);
}

// -- the demo -----------------------------------------------------------------

/// Fills the bays after `filled` with each module kind in turn, as far as they join, and gives
/// the game to `visit` in every arrangement that this makes, the one given included.
fn every_arrangement(core: &mut Core, filled: u32, kinds: &[String], visit: &mut dyn FnMut(&Core)) {
    visit(core);
    for module in kinds {
        let command = |module: &str| Order::Refit {
            bay: filled,
            module: module.to_owned(),
        };
        match core.command(command(module)) {
            Ok(_) => {
                every_arrangement(core, filled + 1, kinds, visit);
                core.command(command("")).unwrap();
            }
            Err(CommandError::NoJoint { .. } | CommandError::NoSuchBay(_)) => {}
            Err(error) => panic!("{module}: {error}"),
        }
    }
}

/// How far the ship reaches from its place on the ground, whatever way it faces.
fn reach(ship: &ShipState) -> f64 {
    let corner = |place: &ModulePlace| {
        let out = |k: usize| place.offset[k].abs() + 1.5 * f64::from(place.size[k]);
        out(0).hypot(out(1))
    };
    ship.layout.iter().map(corner).fold(0.0, f64::max)
}

/// The demo's ship without a module, with the player beside it, and every module kind.
fn bare_demo_ship() -> (Core, Vec<String>) {
    let setting = demo();
    let kinds = setting.records(RecordType::ModuleKind);
    let kinds: Vec<_> = kinds.map(|(kind, _)| kind.to_owned()).collect();
    let mut core = Core::new_game(setting, 7).unwrap();
    let ship = core.ship().unwrap().expect("a ship");
    let to = ship.position;
    core.command(Order::Teleport { to }).unwrap();
    for bay in (0..ship.modules.len() as u32).rev() {
        let module = String::new();
        core.command(Order::Refit { bay, module }).unwrap();
    }
    (core, kinds)
}

/// A5 of Issue 299 too: no ship that the demo's joints and bays allow touches a building, at
/// Gantry Nine or where it lands at a generated settlement.
#[test]
fn the_demo_has_one_ship_at_gantry_nine_clear_of_its_buildings() {
    let setting = demo();
    let ship = setting.ship().expect("a ship");
    let gantry_nine = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
    assert_eq!(ship.site, id(gantry_nine));
    assert!(ship.modules.len() <= ship.bays as usize);
    let kinds: Vec<_> = ship
        .modules
        .iter()
        .map(|kind| setting.module_kind(kind).expect("a module kind"))
        .collect();
    let roles: BTreeSet<_> = kinds.iter().map(|kind| kind.role.as_str()).collect();
    let needed = [
        "cockpit",
        "engine",
        "fuel-tank",
        "jump-drive",
        "landing-gear",
    ];
    assert_eq!(roles, BTreeSet::from(needed));

    // One stronger engine that is not fitted.
    let thrust = |role: &str| kinds.iter().find(|k| k.role == role).and_then(|k| k.thrust);
    let fitted = thrust("engine").expect("thrust");
    let stronger = setting
        .records(RecordType::ModuleKind)
        .filter(|(id, _)| !ship.modules.iter().any(|kind| kind == id))
        .filter_map(|(id, _)| setting.module_kind(id))
        .any(|kind| kind.role == "engine" && kind.thrust > Some(fitted));
    assert!(stronger);

    let (mut core, kinds) = bare_demo_ship();
    let (mut arrangements, mut furthest) = (0, 0.0_f64);
    every_arrangement(&mut core, 0, &kinds, &mut |core| {
        arrangements += 1;
        furthest = furthest.max(reach(&core.ship().unwrap().unwrap()));
    });
    assert_eq!(arrangements, 2_427);
    // The longest has 5 modules and the heavy engine last: 7 cells of 3 m, and one cell wide.
    assert_eq!(furthest, 10.5_f64.hypot(1.5));

    // At the start the buildings are those of the packs.
    let under = format!("{gantry_nine}/");
    let buildings: Vec<_> = setting
        .records(RecordType::Building)
        .filter(|(id, _)| id.starts_with(&under))
        .collect();
    assert!(!buildings.is_empty());
    for (id, building) in buildings {
        let pair = |field: &str| {
            let list = building.get(field).and_then(Value::as_array).unwrap();
            [0, 1].map(|k| list[k].as_float().unwrap())
        };
        let (at, footprint) = (pair("position"), pair("footprint"));
        let gap = |k: usize| ((ship.position[k] - at[k]).abs() - footprint[k] / 2.0).max(0.0);
        let distance = gap(0).hypot(gap(1));
        assert!(
            distance > furthest,
            "{id}: {distance} m, and the ship reaches {furthest} m"
        );
    }

    // At a generated settlement they are what the generator makes there.
    let set = GeneratorSet::standard();
    let planet = id("auth:/corrowan/dassery/tannerow");
    let site = (0..50)
        .flat_map(|i| {
            let region = Region {
                face: 2,
                i: 1100 + i,
                j: 960,
            };
            setting.sites(&set, 7, &planet, region).unwrap().unwrap()
        })
        .find(|site| site.id.layer() == Layer::Gen && site.kind == SiteKind::Settlement)
        .expect("a generated settlement");
    let params = Params::Site {
        kind: site.kind,
        params: setting.generator_params().site.clone(),
    };
    let Ok(Content::Site(buildings)) = set.generate(7, &site.id, &params) else {
        panic!("no buildings at {}", site.id);
    };
    assert!(!buildings.is_empty());
    // Where the ship comes down does not depend on its modules: it flies there as it starts.
    let mut core = Core::new_game(demo(), 7).unwrap();
    let to = core.ship().unwrap().unwrap().position;
    core.command(Order::Teleport { to }).unwrap();
    core.command(Order::TakeOff).unwrap();
    core.command(Order::Land { site: site.id }).unwrap();
    let ship = core.ship().unwrap().unwrap().position.coordinates;
    let length = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let up = ship.map(|x| x / length(ship));
    for building in buildings {
        let found = core.entity(&building.id).unwrap().expect("a building");
        let apart = [0, 1, 2].map(|k| found.position.coordinates[k] - ship[k]);
        // Over the ground, and not with what one stands higher than the other.
        let rise: f64 = (0..3).map(|k| apart[k] * up[k]).sum();
        let apart = [0, 1, 2].map(|k| apart[k] - rise * up[k]);
        let half = building.footprint[0].hypot(building.footprint[1]) / 2.0;
        let distance = length(apart) - half;
        assert!(
            distance > furthest,
            "{}: {distance} m, and the ship reaches {furthest} m",
            building.id
        );
    }
}

/// R3 of issue 277.
#[test]
fn the_demo_has_one_line_from_gantry_nine_to_the_margin() {
    let setting = demo();
    let lines: Vec<_> = setting
        .records(RecordType::Line)
        .map(|(id, _)| id)
        .collect();
    let line = "auth:/corrowan/dassery/tannerow/margin-line";
    assert_eq!(lines, [line]);
    let core = Core::new_game(setting, 7).unwrap();
    let stops = [
        "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0",
        "auth:/corrowan/dassery/tannerow/r2-1088-951/anomaly",
    ];
    assert_eq!(core.line(&id(line)).unwrap().stops, stops.map(id));
}

/// B15 in the demo: the market of the settlement at the line's first stop supplies the line.
#[test]
fn the_market_of_gantry_nine_supplies_the_line_of_the_demo() {
    let setting = demo();
    let line = "auth:/corrowan/dassery/tannerow/margin-line";
    let record = setting.record(RecordType::Line, line).unwrap();
    let market = record.get("supplied_by").and_then(|value| value.as_str());
    let expected = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0/market";
    assert_eq!(market, Some(expected));
}

#[test]
fn the_demo_setting_loads() {
    let setting = demo();
    assert_eq!(setting.id(), "demo");
    assert_eq!(load_order(&setting), ["demo", "demo-addon"]);
    let count = |record_type| setting.records(record_type).count();
    assert_eq!(count(RecordType::Realm), 2);
    assert_eq!(count(RecordType::System), 2);
    assert_eq!(count(RecordType::Body), 5);
    assert_eq!(count(RecordType::Site), 3);
    assert_eq!(count(RecordType::Player), 1);
    assert_eq!(count(RecordType::NarratorPrompt), 1);
    let body = setting.body("auth:/corrowan/dassery/tannerow");
    let expected = Body {
        radius: 3_900_000.0,
        region_grid: 2048.try_into().unwrap(),
    };
    assert_eq!(body, Some(expected));

    // The addon changes the name of the site and nothing else, and adds a record.
    let addon: Vec<_> = setting
        .conflict_report()
        .into_iter()
        .filter(|source| source.pack == "demo-addon")
        .map(|source| (source.record_type, source.field, source.overrode.to_vec()))
        .collect();
    let expected = [
        (RecordType::Site, "name", vec!["demo".into()]),
        (RecordType::ItemKind, "name", vec![]),
    ];
    assert_eq!(addon, expected);
    let items = &setting.generator_params().site.item_kinds;
    assert!(items.contains(&"seal-gauge".to_owned()), "{items:?}");
}

/// E7 of ADR 0022: `site` picks from the kinds that protect against nothing.
#[test]
fn a_kind_that_protects_is_in_no_generated_site() {
    let dir = scratch("protects");
    let kinds = [
        ("cape", "protects = []"),
        ("mask", "protects = ['oxygen']"),
        ("rope", ""),
        (
            "suit",
            "protects = ['oxygen', 'temperature', 'radiation', 'toxins']",
        ),
    ];
    let records =
        kinds.map(|(id, more)| format!("[[item_kind]]\nid = '{id}'\nname = 'x'\n{more}\n"));
    let setting = load_records(&dir, &records.concat()).unwrap_or_else(|e| panic!("{e}"));
    let params = &setting.generator_params().site;
    assert_eq!(params.item_kinds, ["cape", "rope"]);
}

/// C2 of ADR 0022: a kind with `damage` is a weapon, and `site` picks none.
#[test]
fn a_weapon_is_in_no_generated_site() {
    let dir = scratch("weapons");
    let kinds = [
        ("cape", "reach = 2.0\nranged = true"),
        ("club", "damage = 1"),
        ("rope", ""),
    ];
    let records =
        kinds.map(|(id, more)| format!("[[item_kind]]\nid = '{id}'\nname = 'x'\n{more}\n"));
    let setting = load_records(&dir, &records.concat()).unwrap_or_else(|e| panic!("{e}"));
    let params = &setting.generator_params().site;
    assert_eq!(params.item_kinds, ["cape", "rope"]);
}

/// The ration pack feeds, the water flask waters and the patch kit heals, and the other kinds
/// give nothing (ADR 0022). `site` picks from all of them but the pressure suit, which protects,
/// and the two weapons.
#[test]
fn the_items_of_the_demo_give_what_their_names_say() {
    let setting = demo();
    let gives: Vec<_> = setting
        .records(RecordType::ItemKind)
        .map(|(id, record)| {
            let of = |field| record.get(field).cloned();
            (id, of("feeds"), of("waters"), of("heals"))
        })
        .collect();
    let yes = Some(Value::from(true));
    let expected = [
        ("breaker-bar", None, None, None),
        ("cable-spool", None, None, None),
        ("hand-lamp", None, None, None),
        ("patch-kit", None, None, Some(Value::from(40))),
        ("pressure-suit", None, None, None),
        ("ration-pack", yes.clone(), None, None),
        ("rivet-driver", None, None, None),
        ("seal-gauge", None, None, None),
        ("water-flask", None, yes, None),
    ];
    assert_eq!(gives, expected);

    let protects = |id| setting.record(RecordType::ItemKind, id)?.get("protects");
    let all = Value::from(vec!["oxygen", "temperature", "radiation", "toxins"]);
    assert_eq!(protects("pressure-suit"), Some(&all));
    let picked = &setting.generator_params().site.item_kinds;
    let others: Vec<_> = expected.iter().map(|kind| kind.0).collect();
    let kept = ["breaker-bar", "pressure-suit", "rivet-driver"];
    let others: Vec<_> = others.iter().filter(|id| !kept.contains(id)).collect();
    assert!(picked.iter().eq(others), "{picked:?}");
}

/// R3 of Issue 310: one weapon used close up and one at range, each lying at Gantry Nine, where
/// the player starts, farther than the reach of a take from there and from every other item.
#[test]
fn the_demo_has_a_weapon_of_each_kind_out_of_reach_of_the_start() {
    let setting = demo();
    let weapons: Vec<_> = setting
        .records(RecordType::ItemKind)
        .filter(|(_, record)| record.get("damage").is_some())
        .map(|(id, record)| (id, record.get("ranged").and_then(Value::as_bool)))
        .collect();
    assert_eq!(
        weapons,
        [("breaker-bar", None), ("rivet-driver", Some(true))]
    );

    let at = |record: &palimpsest_core::setting::Record| {
        let position = record.get("position").and_then(Value::as_array).unwrap();
        [0, 1].map(|k| position[k].as_float().unwrap())
    };
    let items: Vec<_> = setting.records(RecordType::Item).collect();
    for (kind, _) in weapons {
        let of_the_kind = |record: &palimpsest_core::setting::Record| {
            record.get("kind").and_then(Value::as_str) == Some(kind)
        };
        let [(id, record)] = items
            .iter()
            .filter(|(_, record)| of_the_kind(record))
            .collect::<Vec<_>>()[..]
        else {
            panic!("not one {kind}");
        };
        assert!(id.contains("/r2-1100-960/site-0/"), "{id}");
        let here = at(record);
        // The start is at the centre of the site.
        let others = items.iter().filter(|(other, _)| other != id);
        for there in others.map(|(_, record)| at(record)).chain([[0.0; 2]]) {
            let far = (here[0] - there[0]).hypot(here[1] - there[1]);
            assert!(far > 3.0, "{id}: {far} m from {there:?}");
        }
    }
}

/// D5 of ADR 0012: the poles are in the middle of the faces 4 and 5.
#[test]
fn every_site_of_the_demo_is_on_a_face_without_a_pole() {
    for (id, _) in demo().records(RecordType::Site) {
        let region = id.split('/').nth(4).unwrap();
        let face = region.split('-').next().unwrap();
        assert!(["r0", "r1", "r2", "r3"].contains(&face), "{id}");
    }
}

#[test]
fn a_setting_gives_the_directory_that_each_pack_came_from() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let settings = root.join("settings/demo");
    let setting = demo();
    // The entries of `packs` in the setting's file.
    let packs = [
        ("demo", "../../packs/demo"),
        ("demo-addon", "../../packs/demo-addon"),
    ];
    assert_eq!(load_order(&setting), packs.map(|(id, _)| id));
    for (pack, (id, entry)) in setting.packs().iter().zip(packs) {
        let dir = setting.directory(id).unwrap();
        assert_eq!(dir, settings.join(entry));
        assert!(!pack.records.is_empty());
        for record in pack.records.values() {
            let file = dir.join(&record.file);
            assert!(file.is_file(), "{}", file.display());
        }
    }
    assert_eq!(setting.directory("gone"), None);
    assert_eq!(setting.directory("../../packs/demo"), None);

    // The same files by another path are another setting.
    let other = Setting::load(&settings.join("../demo/setting.toml")).unwrap();
    assert_eq!(other.packs(), setting.packs());
    assert_ne!(other, setting);
}

// -- round trip ---------------------------------------------------------------

const SEGMENT: &str = "[a-z0-9]{1,3}(-[a-z0-9]{1,3})?";
const AUTHORED: &str = "auth:(/[a-z0-9]{1,3}){1,5}";

fn finite() -> impl Strategy<Value = f64> {
    any::<f64>().prop_filter("a float in a pack is finite", |x| x.is_finite())
}

fn positive() -> impl Strategy<Value = f64> {
    any::<f64>()
        .prop_map(f64::abs)
        .prop_filter("above 0", |x| *x >= f64::MIN_POSITIVE && x.is_finite())
}

/// Of up to 32 characters. `String` makes no other character that a name may not have.
fn any_name() -> impl Strategy<Value = String> {
    any::<String>().prop_map(|name| name.replace(['\u{2028}', '\u{2029}'], ""))
}

/// A field that may be left out.
fn field<T: Into<Value>>(
    name: &'static str,
    value: impl Strategy<Value = T>,
) -> impl Strategy<Value = Option<(String, Value)>> {
    option::of(value.prop_map(move |value| (name.to_owned(), value.into())))
}

/// One record: its type, its ID and any of its fields, as a table of a pack file.
fn any_record() -> impl Strategy<Value = (&'static str, Table)> {
    let table = |fields: Vec<Option<(String, Value)>>| fields.into_iter().flatten().collect();
    let orbit = (
        field("semi_major_axis", 1.0..=1.0e18),
        field("eccentricity", 0.0..1.0),
        field("inclination", 0.0..=PI),
        field("ascending_node", finite()),
        field("argument_of_periapsis", finite()),
        field("mean_anomaly_at_epoch", finite()),
    )
        .prop_map(move |(a, b, c, d, e, f)| -> Table { table(vec![a, b, c, d, e, f]) });
    let body = (
        AUTHORED,
        field("name", any_name()),
        field("radius", positive()),
        field("region_grid", 1..=u32::MAX),
        field("parent", AUTHORED),
        field("gm", positive()),
        field("rotation_period", 1.0e-3..=1.0e18),
        field("axial_tilt", 0.0..=PI),
        option::of(orbit),
    )
        .prop_map(move |(id, a, b, c, d, e, f, g, orbit)| {
            let orbit = orbit.map(|orbit| ("orbit".to_owned(), orbit.into()));
            let id = Some(("id".into(), id.into()));
            ("body", table(vec![id, a, b, c, d, e, f, g, orbit]))
        });
    let building = (
        AUTHORED,
        field("position", [finite(), finite()].prop_map(Vec::from)),
        field("footprint", [positive(), positive()].prop_map(Vec::from)),
    )
        .prop_map(move |(id, a, b)| {
            (
                "building",
                table(vec![Some(("id".into(), id.into())), a, b]),
            )
        });
    let market = (
        AUTHORED,
        field("good", SEGMENT),
        field("stock", 0..=u32::MAX),
        field("min_price", 0..=u32::MAX),
        field("max_price", 0..=u32::MAX),
    )
        .prop_map(move |(id, a, b, c, d)| {
            let id = Some(("id".into(), id.into()));
            ("market", table(vec![id, a, b, c, d]))
        });
    let ship = (
        AUTHORED,
        field("site", AUTHORED),
        field("position", [finite(), finite()].prop_map(Vec::from)),
        field("mass", positive()),
        field("bays", 1..=u32::MAX),
        field("modules", vec(SEGMENT, 0..4)),
    )
        .prop_map(move |(id, a, b, c, d, e)| {
            let id = Some(("id".into(), id.into()));
            ("ship", table(vec![id, a, b, c, d, e]))
        });
    let sides = vec!["front", "back", "left", "right", "top", "bottom"];
    let module_kind = (
        SEGMENT,
        field("role", SEGMENT),
        field("price", 0..=u32::MAX),
        field(
            "size",
            [1..=u32::MAX, 1..=u32::MAX, 1..=u32::MAX].prop_map(Vec::from),
        ),
        field("joins", vec(select(sides), 0..4)),
        field("thrust", positive()),
        field("jump_range", positive()),
    )
        .prop_map(move |(id, a, b, c, d, e, f)| {
            let id = Some(("id".into(), id.into()));
            ("module_kind", table(vec![id, a, b, c, d, e, f]))
        });
    let item_kind = (
        SEGMENT,
        field("name", any_name()),
        field("feeds", any::<bool>()),
        field("waters", any::<bool>()),
        field("heals", 0..=u32::MAX),
        field(
            "protects",
            vec(
                select(vec!["oxygen", "temperature", "radiation", "toxins"]),
                0..3,
            ),
        ),
    )
        .prop_map(move |(id, a, b, c, d, e)| {
            let id = Some(("id".into(), id.into()));
            ("item_kind", table(vec![id, a, b, c, d, e]))
        });
    let prompt = (
        field("system", any::<String>()),
        // A text that a shift can have: with a letter, and no line end of Unicode's own.
        field("fallback_same", "[a-z][^\\pC\\x{2028}\\x{2029}]{0,279}"),
    )
        .prop_map(move |(a, b)| {
            let id = Some(("id".to_owned(), "market-news".into()));
            ("narrator_prompt", table(vec![id, a, b]))
        });
    let terrain = (
        field("amplitude", finite()),
        field("wavelength", finite()),
        field("octaves", 0..=u32::MAX),
    )
        .prop_map(move |(a, b, c)| {
            let params: Table = table(vec![a, b, c]);
            let id = ("id".to_owned(), "terrain".into());
            (
                "generator_params",
                table(vec![Some(id), Some(("params".into(), params.into()))]),
            )
        });
    let species = (
        AUTHORED,
        field("size", 0.01..100.0),
        field("behaviour", Just("flier")),
        field("biomes", vec(Just("polar-lowland"), 0..3)),
        field("colour", 0..=0xFF_FFFFu32),
    )
        .prop_map(move |(id, a, b, c, d)| {
            let id = Some(("id".into(), id.into()));
            ("species", table(vec![id, a, b, c, d]))
        });
    prop_oneof![
        species,
        body,
        building,
        market,
        item_kind,
        prompt,
        terrain,
        ship,
        module_kind
    ]
}

proptest! {
    #[test]
    fn a_pack_parses_writes_and_parses_equal(
        pack_id in SEGMENT,
        version: [u16; 3],
        dependencies in vec((SEGMENT, any::<[u16; 3]>()), 0..3),
        records in vec((0..3, any_record()), 0..12),
    ) {
        let text = |[a, b, c]: [u16; 3]| format!("{a}.{b}.{c}");
        let mut manifest = format!("id = '{pack_id}'\nversion = '{}'\n", text(version));
        for (id, least) in &dependencies {
            manifest += &format!("[[dependencies]]\nid = '{id}'\nversion = '{}'\n", text(*least));
        }
        let mut files = BTreeMap::from([("pack.toml".to_owned(), manifest)]);
        let mut seen = BTreeSet::new();
        for (file, (record_type, record)) in records {
            if seen.insert((record_type, record["id"].to_string())) {
                let text = files.entry(format!("records/{file}.toml")).or_default();
                let list = Value::Array(vec![record.into()]);
                *text += &Table::from_iter([(record_type.to_owned(), list)]).to_string();
            }
        }
        let pack = Pack::parse("pack", &files).unwrap();
        prop_assert_eq!(pack.records.len(), seen.len());
        prop_assert_eq!(&Pack::parse("pack", &pack.write()).unwrap(), &pack);
    }

    #[test]
    fn any_new_text_gives_what_the_loader_gives(records in vec(any_record(), 0..4), whole: bool) {
        let dir = two_packs("any-new-text");
        // After the whole of the pack, records can load. Alone, most lack a parent.
        let mut text = if whole { WHOLE.to_owned() } else { String::new() };
        for (record_type, record) in records {
            let list = Value::Array(vec![record.into()]);
            text += &Table::from_iter([(record_type.to_owned(), list)]).to_string();
        }
        _ = checked(&dir, "pack", "records/a.toml", &text);
    }
}

// -- generated lines --------------------------------------------------------------

/// A body with one region on each face.
const KNOT: &str = "auth:/corrowan/dassery/knot";

/// A game of the demo with [`KNOT`], three authored settlements on it, 31 port slots, no
/// generated site, and these records.
fn knot(records: &str) -> Core {
    let mut text = format!(
        "[[body]]\nid = '{KNOT}'\nname = 'Knot'\nkind = 'moon'\nradius = 500_000.0\n\
         region_grid = 1\n\
         [[generator_params]]\nid = 'region'\nparams.settlement = 0.0\nparams.ruin = 0.0\n\
         params.cave = 0.0\nparams.wild = 0.0\n\
         [[generator_params]]\nid = 'port'\nparams.ports = 31\n"
    );
    for site in ["r0-0-0/camp", "r1-0-0/yard", "r2-0-0/dock"] {
        text += &format!(
            "[[site]]\nid = '{KNOT}/{site}'\nname = 'Camp'\nkind = 'settlement'\n\
             position = [0.5, 0.5]\n"
        );
    }
    text += records;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("settings/demo/setting.toml");
    let setting = Setting::load_with_text(&path, "demo", "records/generators.toml", &text);
    Core::new_game(setting.unwrap_or_else(|e| panic!("{e}")), 7).unwrap()
}

/// The path of each generated line of [`KNOT`], in the order of the port slots.
fn knot_lines(core: &Core) -> Vec<PathId> {
    let slot = |k| id(KNOT).child(&format!("line-{k}")).unwrap();
    let lines = (1..=31).map(slot);
    lines.filter(|line| core.line(line).is_some()).collect()
}

/// A4 of #295. The ports of the game are the three settlements, so it has two generated lines.
#[test]
fn an_authored_line_replaces_the_generated_one_at_its_path() {
    let before = knot("");
    let generated = knot_lines(&before);
    let [replaced, other] = &generated[..] else {
        panic!("{generated:?}");
    };
    let at = format!("auth:/{}", replaced.path());
    let stops = before.line(replaced).unwrap().stops;
    let core = knot(&format!(
        "[[line]]\nid = '{at}'\nname = 'Ours'\nkind = 'ferry'\nstops = ['{}', '{}']\n\
         minutes = 1\nvehicles = 1\ncapacity = 1\nfare = 1\n",
        stops[0], stops[1]
    ));

    assert_eq!(core.line(replaced), None);
    assert_eq!(core.line(&id(&at)).unwrap().name, "Ours");
    assert_eq!(core.line(other), before.line(other));

    let lines_at = |core: &Core| -> BTreeSet<PathId> {
        let departures = core.departures(&stops[0], 1_000);
        departures.into_iter().map(|d| d.line).collect()
    };
    assert_eq!(
        lines_at(&before),
        BTreeSet::from([replaced.clone(), other.clone()])
    );
    assert_eq!(lines_at(&core), BTreeSet::from([id(&at), other.clone()]));

    // Its vehicle is the one at the path.
    let vehicle = replaced.child("vehicle-0").unwrap();
    assert_eq!(core.entity(&vehicle).unwrap().unwrap().parent, id(&at));
    assert_eq!(core.contents(replaced).unwrap(), []);
}

#[test]
fn the_packs_set_the_seats_and_the_fare_of_generated_lines() {
    let mut records =
        "[[generator_params]]\nid = 'line'\nparams.seats = 3\nparams.fare = 0\n".to_owned();
    for site in ["r0-0-0/camp", "r1-0-0/yard", "r2-0-0/dock"] {
        records += &format!(
            "[[building]]\nid = '{KNOT}/{site}/hut'\nkind = 'house'\nposition = [0.0, 30.0]\n\
             footprint = [1.0, 1.0]\n"
        );
    }
    let core = knot(&records);
    let generated = knot_lines(&core);
    assert_eq!(generated.len(), 2);
    for line in generated {
        let line = core.line(&line).unwrap();
        // Three seats for each of the two huts of a line.
        assert_eq!((line.capacity, line.fare), (6, 0), "{}", line.id);
    }
}

// The first jump (Issue 308, R3 as replaced, and A5).

/// What the first jump of a ship is checked against: its system, its drive and tank, the realm,
/// and what else there is.
struct Start<'a> {
    /// The system of the ship, and the `position` that its record has.
    home: &'a str,
    position: Option<[f64; 3]>,
    range: Option<f64>,
    tank: u32,
    grid: Option<u32>,
    cell_size: f64,
    more: &'a str,
}

const CELL_SIZE: f64 = 5.0e16;

impl Default for Start<'_> {
    fn default() -> Self {
        Self {
            home: "home",
            // A corner of four cells in the middle of the lattice.
            position: Some([8.0 * CELL_SIZE, 8.0 * CELL_SIZE, 0.0]),
            range: Some(20.0),
            tank: 40,
            grid: Some(16),
            cell_size: CELL_SIZE,
            more: "",
        }
    }
}

impl Start<'_> {
    fn records(&self) -> String {
        let Self {
            home,
            position,
            range,
            tank,
            grid,
            cell_size,
            more,
        } = self;
        let grid = grid.map_or(String::new(), |grid| format!("system_grid = {grid}\n"));
        let position = position.map_or(String::new(), |at| format!("position = {at:?}\n"));
        let range = range.map_or(String::new(), |range| format!("jump_range = {range:?}\n"));
        format!(
            "[[realm]]\nid = 'auth:/rim'\nname = 'Rim'\n{grid}\
             [[system]]\nid = 'auth:/rim/{home}'\nname = 'Home'\n{position}\
             [[body]]\nid = 'auth:/rim/{home}/rock'\nname = 'Rock'\nkind = 'moon'\n\
             radius = 500_000.0\nregion_grid = 5\ngm = 2.25e6\n\
             [[site]]\nid = 'auth:/rim/{home}/rock/r0-3-3/camp'\nname = 'Camp'\nkind = 'ruin'\n\
             position = [0.5, 0.5]\n\
             [[ship]]\nid = 'auth:/rim/tern'\nname = 'Tern'\n\
             site = 'auth:/rim/{home}/rock/r0-3-3/camp'\nposition = [-20.0, 0.0]\n\
             mass = 1_000.0\nbays = 2\nmodules = ['tank', 'drive']\n\
             [[module_kind]]\nid = 'tank'\nname = 'Tank'\nrole = 'fuel-tank'\nmass = 500.0\n\
             price = 1\nsize = [1, 1, 1]\njoins = ['back']\nfuel_capacity = {tank}\n\
             [[module_kind]]\nid = 'drive'\nname = 'Drive'\nrole = 'jump-drive'\nmass = 500.0\n\
             price = 1\nsize = [1, 1, 1]\njoins = ['front']\n{range}\
             [[generator_params]]\nid = 'galaxy'\nparams.cell_size = {cell_size:?}\n{more}"
        )
    }

    fn loads(&self, dir: &Path) {
        let records = self.records();
        load_records(dir, &records).unwrap_or_else(|e| panic!("{e}\n{records}"));
    }

    /// Checks that the loader has this one thing to say, of this field, and says this.
    fn refused(&self, dir: &Path, field: &str, says: &str) {
        let records = self.records();
        let record = match field {
            "modules" => r#"ship "auth:/rim/tern""#.to_owned(),
            _ => format!(r#"system "auth:/rim/{}""#, self.home),
        };
        let (place, message) = only_problem(load_records(dir, &records));
        assert_eq!(
            place,
            ["pack", "records/a.toml", &record, field],
            "{records}"
        );
        assert!(message.contains(says), "{message}\n{records}");
    }
}

/// A system of a pack at this place, with these bodies.
fn neighbour(name: &str, position: Option<[f64; 3]>, bodies: &str) -> String {
    let position = position.map_or(String::new(), |at| format!("position = {at:?}\n"));
    format!("[[system]]\nid = 'auth:/rim/{name}'\nname = 'Near'\n{position}{bodies}")
}

fn moon(system: &str, gm: &str) -> String {
    format!(
        "[[body]]\nid = 'auth:/rim/{system}/rock'\nname = 'Rock'\nkind = 'moon'\n\
         radius = 500_000.0\n{gm}"
    )
}

const SHORT: &str = "and the first jump needs 12.05";
const OFF_THE_MAP: &str = "is missing, so that the starting system is not on the map";
const NOTHING: &str = "no other system is within 20 light years of the start for every seed";

#[test]
fn a_ship_whose_reach_is_below_the_distance_of_neighbouring_cells_is_refused_at_load() {
    let dir = scratch("first-jump-reach");
    Start::default().loads(&dir);
    // A tank too small, and a range: 2.28 cells are 12.0498 light years.
    for tank in [0, 12] {
        let small = Start {
            tank,
            ..Start::default()
        };
        small.refused(&dir, "modules", SHORT);
    }
    Start {
        tank: 13,
        ..Start::default()
    }
    .loads(&dir);
    let short = |range| Start {
        range: Some(range),
        ..Start::default()
    };
    short(12.04).refused(&dir, "modules", SHORT);
    short(12.05).loads(&dir);
    // Cells too large for 20 light years: 2.28 of 8.3e16 m are more.
    let cells = |cell_size: f64| Start {
        cell_size,
        position: Some([8.0 * cell_size, 8.0 * cell_size, 0.0]),
        ..Start::default()
    };
    cells(8.2e16).loads(&dir);
    cells(8.4e16).refused(&dir, "modules", "the first jump needs 20.");
}

#[test]
fn a_starting_system_that_is_not_on_the_map_is_refused_at_load() {
    let dir = scratch("first-jump-map");
    Start {
        position: None,
        ..Start::default()
    }
    .refused(&dir, "position", OFF_THE_MAP);
    // At a slot it has the place of its cell.
    Start {
        home: "s8-8",
        position: None,
        ..Start::default()
    }
    .loads(&dir);
}

/// The reach counts to the farthest place that the generator can give a system of a cell.
#[test]
fn a_start_from_which_some_seed_has_no_other_system_in_reach_is_refused_at_load() {
    let dir = scratch("first-jump-outside");
    // `cells` outside the lattice, level with the middle of a cell of its first column. The
    // farthest place in that cell is 0.8 cells further along x, 0.3 along y and 0.1 up.
    let outside = |cells: f64| Start {
        position: Some([-cells * CELL_SIZE, 8.5 * CELL_SIZE, 0.0]),
        ..Start::default()
    };
    // 20 light years are 3.7843 cells: sqrt((2.97 + 0.8)^2 + 0.3^2 + 0.1^2) is 3.7832.
    outside(2.97).loads(&dir);
    outside(2.98).refused(&dir, "position", NOTHING);
    outside(4.0).refused(&dir, "position", NOTHING);
    // The same from above, and from past the last column.
    for (at, loads) in [
        ([8.5, 8.5, 3.6], true),
        ([8.5, 8.5, 3.7], false),
        ([18.97, 8.5, 0.0], true),
        ([18.98, 8.5, 0.0], false),
        ([8.5, -2.97, 0.0], true),
        ([8.5, -2.98, 0.0], false),
    ] {
        let start = Start {
            position: Some(at.map(|x: f64| x * CELL_SIZE)),
            ..Start::default()
        };
        if loads {
            start.loads(&dir);
        } else {
            start.refused(&dir, "position", NOTHING);
        }
    }
    // A start at a slot counts at the place in its cell that is farthest from the others.
    Start {
        home: "s8-8",
        position: None,
        ..Start::default()
    }
    .loads(&dir);
}

/// An authored system counts at its place, and only with a body that a ship can jump to.
#[test]
fn a_start_whose_only_neighbours_have_no_body_to_jump_to_is_refused_at_load() {
    let dir = scratch("first-jump-neighbours");
    const GM: &str = "gm = 1.0\n";
    // The one cell of the lattice is that of the start, so only packs give neighbours.
    let alone = |more: &str| {
        Start {
            home: "s0-0",
            position: None,
            grid: Some(1),
            more: "",
            ..Start::default()
        }
        .records()
            + more
    };
    let found = |more: String| load_records(&dir, &alone(&more)).map(drop);
    let refused = |more: String| {
        let (place, message) = only_problem(load_records(&dir, &alone(&more)));
        let record = r#"system "auth:/rim/s0-0""#;
        assert_eq!(
            place,
            ["pack", "records/a.toml", record, "position"],
            "{more}"
        );
        assert!(message.contains(NOTHING), "{message}");
    };
    let near = Some([CELL_SIZE, CELL_SIZE, 0.0]);
    refused(String::new());
    refused(neighbour("near", near, ""));
    // Without `gm` no ship can jump to it.
    refused(neighbour("near", near, &moon("near", "")));
    found(neighbour("near", near, &moon("near", GM))).unwrap_or_else(|e| panic!("{e}"));
    // Out of reach, without a place, and in another realm.
    let far = Some([10.0 * CELL_SIZE, 0.0, 0.0]);
    refused(neighbour("near", far, &moon("near", GM)));
    refused(neighbour("near", None, &moon("near", GM)));
    let other = "[[realm]]\nid = 'auth:/other'\nname = 'Other'\n\
                 [[system]]\nid = 'auth:/other/near'\nname = 'Near'\nposition = [1.0, 1.0, 0.0]\n\
                 [[body]]\nid = 'auth:/other/near/rock'\nname = 'Rock'\nkind = 'moon'\n\
                 radius = 500_000.0\ngm = 1.0\n";
    refused(other.to_owned());

    // All other cells replaced by systems without a body, which one with a body at a slot changes:
    // without a position it counts in its cell.
    let replaced = |bodies: &str| {
        let more = neighbour("s1-0", None, bodies)
            + &neighbour("s0-1", None, "")
            + &neighbour("s1-1", None, "");
        let start = Start {
            home: "s0-0",
            position: None,
            grid: Some(2),
            ..Start::default()
        };
        load_records(&dir, &(start.records() + &more))
    };
    let (place, message) = only_problem(replaced(""));
    assert_eq!(place[3], "position");
    assert!(message.contains(NOTHING), "{message}");
    replaced(&moon("s1-0", GM)).unwrap_or_else(|e| panic!("{e}"));
}

/// A ship without a jump drive, and a realm without generated systems, are not checked.
#[test]
fn a_ship_without_a_drive_or_in_a_realm_without_generated_systems_is_not_checked() {
    let dir = scratch("first-jump-unchecked");
    let hopeless = Start {
        position: None,
        tank: 0,
        ..Start::default()
    };
    Start {
        range: None,
        ..hopeless
    }
    .loads(&dir);
    Start {
        grid: None,
        position: None,
        tank: 0,
        ..Start::default()
    }
    .loads(&dir);
}
