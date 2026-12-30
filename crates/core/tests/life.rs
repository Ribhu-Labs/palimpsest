//! The condition of the player, the use of items and sleep, through the core's public API. The
//! rules are in `docs/adr/0022-life-wildlife-and-combat.md`.

use std::{fs, path::Path, process, sync::LazyLock};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event, MOST_WAIT, ReplayError},
    determinism::ContentHasher,
    fact::{Cause, Fact, FactKind, PlayerFact, Position},
    life::LEAST_SLEEP,
    narrator::FakeProvider,
    path_id::PathId,
    record::RecordType,
    save::LoadError,
    setting::Setting,
};
use proptest::{collection::vec, prelude::*};

const HOUR: u64 = GameTime::HOUR.0;
const DAY: u64 = GameTime::DAY.0;

const PLAYER: &str = "auth:/rim/player";
const CAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1";
const LAMP: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/lamp";
const COIL: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/coil";

/// The things to use in the fixture, each with what its kind gives: feeds, waters and heals.
const ITEMS: [(&str, bool, bool, u32); 7] = [
    ("ration-1", true, false, 0),
    ("ration-2", true, false, 0),
    ("flask-1", false, true, 0),
    ("flask-2", false, true, 0),
    ("kit-1", false, false, 30),
    ("kit-2", false, false, 30),
    ("stew", true, true, 5),
];

fn fixture(name: &str) -> Setting {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    let setting = Setting::load(&fixtures.join(name).join("setting.toml"));
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// The setting of the sample save `golden/saves/v1-use.jsonl`.
static SETTING: LazyLock<Setting> = LazyLock::new(|| fixture("v1-use"));

/// That setting with one pack more, with these records.
fn with_records(name: &str, records: &str) -> Setting {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("life-{name}-{}", process::id()));
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    let manifest = "id = 'more'\nversion = '1.0.0'";
    fs::write(dir.join("pack/pack.toml"), manifest).unwrap();
    fs::write(dir.join("pack/records/more.toml"), records).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    let base = fixtures.join("v1/pack");
    let used = fixtures.join("v1-use/pack");
    // Relative to the setting's file, as a setting has its packs.
    for (from, to) in [(base, "base"), (used, "use")] {
        fs::create_dir_all(dir.join(to).join("records")).unwrap();
        fs::copy(from.join("pack.toml"), dir.join(to).join("pack.toml")).unwrap();
        for file in fs::read_dir(from.join("records")).unwrap() {
            let file = file.unwrap();
            fs::copy(
                file.path(),
                dir.join(to).join("records").join(file.file_name()),
            )
            .unwrap();
        }
    }
    let text = "id = 'sample'\npacks = ['base', 'use', 'pack']";
    fs::write(dir.join("setting.toml"), text).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn item(name: &str) -> PathId {
    id(&format!("{CAMP}/{name}"))
}

fn duration(units: u64) -> Command {
    Command::Wait {
        duration: GameTime(units),
    }
}

fn wait(core: &mut Core, units: u64) {
    core.command(duration(units)).unwrap();
}

fn sleep(units: u64) -> Command {
    Command::Sleep {
        duration: GameTime(units),
    }
}

fn use_of(name: &str) -> Command {
    Command::Use { item: item(name) }
}

fn take(core: &mut Core, item: &PathId) {
    core.command(Command::Take { item: item.clone() }).unwrap();
}

fn place_of(core: &Core, id: &PathId) -> Position {
    core.entity(id).unwrap().expect("it is there").position
}

fn go(core: &mut Core, to: Position) {
    core.command(Command::Teleport { to }).unwrap();
}

/// A game of this setting in which the player is in the camp.
fn in_camp(setting: Setting) -> Core {
    let mut core = Core::new_game(setting, 7).unwrap();
    let lamp = place_of(&core, &id(LAMP));
    go(&mut core, lamp);
    core
}

/// The save of a game in which the player carries all the things to use, and no time has passed.
static CARRYING: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let mut core = in_camp(SETTING.clone());
    for (name, ..) in ITEMS {
        take(&mut core, &item(name));
    }
    core.save().unwrap()
});

fn loaded(save: &[u8]) -> Core {
    let loaded = Core::load(SETTING.clone(), save);
    loaded.unwrap_or_else(|e| panic!("{e}")).0
}

fn carrying() -> Core {
    loaded(&CARRYING)
}

/// Health, its ceiling, hunger, thirst and fatigue.
fn condition(core: &Core) -> [u32; 5] {
    let c = core.condition();
    [c.health, c.ceiling, c.hunger, c.thirst, c.fatigue]
}

fn text(core: &Core) -> String {
    String::from_utf8(core.save().unwrap()).unwrap()
}

// -- the needs and the ceiling of health ------------------------------------------------

#[test]
fn a_new_game_is_in_full_condition() {
    let core = Core::new_game(SETTING.clone(), 7).unwrap();
    assert_eq!(condition(&core), [100, 100, 0, 0, 0]);
}

/// Hunger is full after 3 standard days, thirst after 2 and fatigue after 1, in points from 0 to
/// 100, rounded down. The ceiling of health is 100 less a quarter of what the three have together,
/// with that quarter rounded down.
#[test]
fn the_needs_grow_with_the_time_and_lower_the_ceiling_of_health() {
    let mut core = Core::new_game(SETTING.clone(), 7).unwrap();
    for (time, expected) in [
        // A point of fatigue takes 864 game seconds, one of thirst twice and one of hunger three
        // times that.
        (51_839, [100, 100, 0, 0, 0]),
        (51_840, [100, 100, 0, 0, 1]),
        (103_679, [100, 100, 0, 0, 1]),
        (103_680, [100, 100, 0, 1, 2]),
        // Of 3 points together nothing comes off the ceiling, and of 5 one.
        (155_520, [99, 99, 1, 1, 3]),
        (DAY / 2, [78, 78, 16, 25, 50]),
        (DAY, [55, 55, 33, 50, 100]),
        (2 * DAY - 1, [34, 34, 66, 99, 100]),
        (2 * DAY, [34, 34, 66, 100, 100]),
        (3 * DAY, [25, 25, 100, 100, 100]),
        (30 * DAY, [25, 25, 100, 100, 100]),
    ] {
        let so_far = core.time().0;
        wait(&mut core, time - so_far);
        assert_eq!(condition(&core), expected, "{time}");
    }
}

/// The live steps count like any other time.
#[test]
fn the_condition_counts_the_live_steps() {
    let mut core = in_camp(SETTING.clone());
    wait(&mut core, 51_840 - 24);
    assert_eq!(condition(&core)[4], 0);
    core.step().unwrap();
    assert_eq!(core.time(), GameTime(51_840));
    assert_eq!(condition(&core)[4], 1);
}

// -- use --------------------------------------------------------------------------------

#[test]
fn a_use_sets_only_what_it_gives() {
    let mut core = carrying();
    wait(&mut core, DAY);
    assert_eq!(condition(&core), [55, 55, 33, 50, 100]);
    core.command(use_of("ration-1")).unwrap();
    // Health does not rise with the ceiling.
    assert_eq!(condition(&core), [55, 63, 0, 50, 100]);
    core.command(use_of("flask-1")).unwrap();
    assert_eq!(condition(&core), [55, 75, 0, 0, 100]);
    core.command(use_of("kit-1")).unwrap();
    assert_eq!(condition(&core), [75, 75, 0, 0, 100]);
}

/// Needs weaken health, and medicine and rest mend it, each up to the ceiling.
#[test]
fn medicine_and_sleep_mend_health_up_to_the_ceiling() {
    let mut core = carrying();
    wait(&mut core, 30 * DAY);
    for name in ["ration-1", "flask-1"] {
        core.command(use_of(name)).unwrap();
    }
    assert_eq!(condition(&core), [25, 75, 0, 0, 100]);
    core.command(use_of("kit-1")).unwrap();
    assert_eq!(condition(&core), [55, 75, 0, 0, 100]);
    core.command(use_of("kit-2")).unwrap();
    assert_eq!(condition(&core), [75, 75, 0, 0, 100]);

    let mut core = carrying();
    wait(&mut core, 30 * DAY);
    for name in ["ration-1", "flask-1"] {
        core.command(use_of(name)).unwrap();
    }
    core.command(sleep(LEAST_SLEEP.0)).unwrap();
    // 25 points of health from the sleep, and the hunger and thirst of its 6 hours.
    assert_eq!(condition(&core), [50, 95, 8, 12, 0]);
    core.command(sleep(LEAST_SLEEP.0)).unwrap();
    core.command(sleep(LEAST_SLEEP.0)).unwrap();
    // 100, but the ceiling is 100 less a quarter of 25 and 37.
    assert_eq!(condition(&core), [85, 85, 25, 37, 0]);
}

/// What medicine gives above the ceiling is lost, and does not show when the ceiling rises.
#[test]
fn health_above_the_ceiling_is_not_kept() {
    let mut core = carrying();
    wait(&mut core, 30 * DAY);
    core.command(use_of("kit-1")).unwrap();
    assert_eq!(condition(&core), [25, 25, 100, 100, 100]);
    core.command(use_of("ration-1")).unwrap();
    assert_eq!(condition(&core), [25, 50, 0, 100, 100]);
}

/// What a use gives of health counts from the ceiling that the use leaves.
#[test]
fn a_use_feeds_before_it_heals() {
    let mut core = carrying();
    wait(&mut core, 30 * DAY);
    core.command(use_of("stew")).unwrap();
    assert_eq!(condition(&core), [30, 75, 0, 0, 100]);
}

#[test]
fn a_used_item_is_gone_and_the_use_is_a_fact_of_the_player() {
    let mut core = carrying();
    let ration = item("ration-1");
    let used = Event::ItemUsed {
        item: ration.clone(),
    };
    let facts = core.facts().len();
    assert_eq!(core.command(use_of("ration-1")), Ok(vec![used]));

    assert_eq!(core.facts().len(), facts + 1);
    let fact = core.facts().last().unwrap();
    assert_eq!(fact.cause(), &Cause::Player);
    let kind = PlayerFact::Used {
        item: ration.clone(),
        feeds: true,
        waters: false,
        heals: 0,
    };
    assert_eq!(fact.kind(), &FactKind::Player(kind));

    assert!(!core.player().carried.contains(&ration));
    assert_eq!(core.entity(&ration).unwrap(), None);
    let listed = |found: Vec<palimpsest_core::lookup::Entity>| {
        found.iter().any(|entity| entity.id == ration)
    };
    assert!(!listed(core.nearby(50.0).unwrap()));
    assert!(!listed(core.contents(&id(CAMP)).unwrap()));
    assert!(!listed(core.contents(&id(PLAYER)).unwrap()));
    // The others are still there.
    assert_eq!(core.contents(&id(PLAYER)).unwrap().len(), ITEMS.len() - 1);
    for (command, error) in [
        (
            Command::Take {
                item: ration.clone(),
            },
            CommandError::NoSuchItem(ration.clone()),
        ),
        (
            Command::Drop {
                item: ration.clone(),
            },
            CommandError::NotCarried(ration.clone()),
        ),
        (use_of("ration-1"), CommandError::NotCarried(ration.clone())),
    ] {
        assert_eq!(core.command(command.clone()), Err(error), "{command:?}");
    }
    // Its line has its kind, and no item line.
    let line = format!(
        r#"{{"entity":{{"id":"{ration}","kind":"used","state":{{"item_kind":"ration"}}}}}}"#
    );
    assert!(text(&core).lines().any(|l| l == line), "{}", text(&core));
}

/// An item of the pack, which lies where it lay until it is used, stays gone after a load.
#[test]
fn a_used_item_stays_gone_after_a_load() {
    let mut core = carrying();
    core.command(use_of("flask-2")).unwrap();
    let core = loaded(&core.save().unwrap());
    assert_eq!(core.entity(&item("flask-2")).unwrap(), None);
}

#[test]
fn a_use_of_what_is_not_carried_or_gives_nothing_is_refused_and_changes_nothing() {
    let mut core = carrying();
    for name in ["lamp", "hut/coil"] {
        take(&mut core, &item(name));
    }
    take(&mut core, &item("husk"));
    core.command(Command::Drop {
        item: item("kit-2"),
    })
    .unwrap();
    let mut fresh = in_camp(SETTING.clone());
    let before = (core.save().unwrap(), fresh.save().unwrap());
    let gone = item("ration-9");
    for (name, error) in [
        // Dropped, and not there at all.
        ("kit-2", CommandError::NotCarried(item("kit-2"))),
        ("ration-9", CommandError::NotCarried(gone)),
        // Carried, of a kind without the fields, and of one whose fields give nothing.
        ("lamp", CommandError::GivesNothing(id(LAMP))),
        ("hut/coil", CommandError::GivesNothing(id(COIL))),
        ("husk", CommandError::GivesNothing(item("husk"))),
    ] {
        assert_eq!(core.command(use_of(name)), Err(error), "{name}");
        assert_eq!(core.save().unwrap(), before.0, "{name}");
    }
    // Never taken.
    let error = CommandError::NotCarried(item("ration-1"));
    assert_eq!(fresh.command(use_of("ration-1")), Err(error));
    assert_eq!(fresh.save().unwrap(), before.1);
}

/// A pack that a setting no longer has can take the fields of a kind that the player carries.
#[test]
fn an_item_of_a_kind_that_no_pack_has_gives_nothing() {
    let (mut core, _) = Core::load(fixture("v1"), &CARRYING).unwrap_or_else(|e| panic!("{e}"));
    let error = CommandError::GivesNothing(item("ration-1"));
    assert_eq!(core.command(use_of("ration-1")), Err(error));
}

#[test]
fn a_refusal_of_a_use_or_a_sleep_says_why() {
    let lamp = CommandError::GivesNothing(id(LAMP));
    assert_eq!(lamp.to_string(), format!("a use of {LAMP} gives nothing"));
    let short = "a sleep is at least 6 standard hours";
    assert_eq!(CommandError::SleepTooShort.to_string(), short);
}

// -- sleep ------------------------------------------------------------------------------

#[test]
fn a_sleep_is_a_wait_with_a_fact_of_its_own() {
    let mut core = in_camp(SETTING.clone());
    let slept = Event::TimePassed {
        now: GameTime(LEAST_SLEEP.0),
    };
    assert_eq!(core.command(sleep(LEAST_SLEEP.0)), Ok(vec![slept]));
    let waited = |seq, time, units| {
        let duration = GameTime(units);
        Fact::by_player(seq, GameTime(time), PlayerFact::Waited { duration })
    };
    let slept = |seq, time| Fact::by_player(seq, GameTime(time), PlayerFact::Slept);
    assert_eq!(
        core.facts()[1..],
        [waited(1, 0, LEAST_SLEEP.0), slept(2, LEAST_SLEEP.0)]
    );

    // A wait right before is one fact with the wait of the sleep, and a wait after it is one.
    wait(&mut core, HOUR);
    core.command(sleep(LEAST_SLEEP.0)).unwrap();
    wait(&mut core, HOUR);
    let start = LEAST_SLEEP.0;
    let end = start + HOUR + LEAST_SLEEP.0;
    assert_eq!(
        core.facts()[3..],
        [
            waited(3, start, HOUR + LEAST_SLEEP.0),
            slept(4, end),
            waited(5, end, HOUR),
        ]
    );
}

/// The live steps before a sleep go into the log first, as before any command.
#[test]
fn a_sleep_logs_the_live_steps_before_it() {
    let mut core = in_camp(SETTING.clone());
    core.step().unwrap();
    core.command(sleep(LEAST_SLEEP.0)).unwrap();
    assert_eq!(core.time(), GameTime(24 + LEAST_SLEEP.0));
    // The wait and the move of the commit, and then the sleep.
    let kinds: Vec<_> = core.facts().iter().map(Fact::kind).collect();
    let [
        FactKind::Player(PlayerFact::Waited { .. }),
        FactKind::Player(PlayerFact::Moved { .. }),
        FactKind::Player(PlayerFact::Waited { .. }),
        FactKind::Player(PlayerFact::Slept),
    ] = kinds[..]
    else {
        panic!("{kinds:?}");
    };
}

#[test]
fn a_sleep_is_six_hours_or_more_and_no_longer_than_a_wait() {
    let mut core = in_camp(SETTING.clone());
    let before = core.save().unwrap();
    for (units, error) in [
        (0, CommandError::SleepTooShort),
        (LEAST_SLEEP.0 - 1, CommandError::SleepTooShort),
        (MOST_WAIT.0 + 1, CommandError::WaitTooLong),
    ] {
        assert_eq!(core.command(sleep(units)), Err(error), "{units}");
        assert_eq!(core.save().unwrap(), before, "{units}");
    }
    assert_eq!(LEAST_SLEEP, GameTime(6 * HOUR));
    core.command(sleep(LEAST_SLEEP.0)).unwrap();
    core.command(sleep(MOST_WAIT.0)).unwrap();

    // Near the end of time, which a load can bring the clock to.
    wait(&mut core, 1);
    let save = text(&core);
    let near = u64::MAX - HOUR;
    let time = LEAST_SLEEP.0 + MOST_WAIT.0 + 1;
    let save = save
        .replace(
            &format!(r#""time":{time},"generators""#),
            &format!(r#""time":{near},"generators""#),
        )
        .replace(
            r#""duration":1}"#,
            &format!(r#""duration":{}}}"#, near - (time - 1)),
        );
    let mut core = loaded(save.as_bytes());
    // Worked out from the time alone: nothing steps through the time.
    assert_eq!(condition(&core), [25, 25, 100, 100, 100]);
    assert_eq!(
        core.command(sleep(LEAST_SLEEP.0)),
        Err(CommandError::EndOfTime)
    );
}

/// The macro ticks of a sleep run as those of a wait do, and so does the fallback of a consult
/// whose time for an answer the sleep passes. The outcome comes before the fact of the sleep, and
/// such a log loads and replays.
#[test]
fn a_sleep_runs_what_is_due_as_a_wait_does() {
    let setting = fixture("v1-narrator");
    let mut core = in_camp(setting.clone());
    let silent = FakeProvider::from_transcript(r#"[{"reply": "never"}]"#).unwrap();
    core.set_provider(Some(Box::new(silent)));
    let market = setting.records(RecordType::Market).next().unwrap().0;
    let market = id(market);
    core.command(Command::ConsultNarrator { market }).unwrap();
    let events = core.command(sleep(LEAST_SLEEP.0)).unwrap();
    assert!(
        matches!(
            events[..],
            [Event::DemandShifted { .. }, Event::TimePassed { .. }]
        ),
        "{events:?}"
    );
    assert_eq!(core.macro_ticks(), 6);
    let last = core.facts().last().unwrap();
    assert_eq!(last.kind(), &FactKind::Player(PlayerFact::Slept));
    let ticks = core
        .facts()
        .iter()
        .filter(|fact| fact.cause() != &Cause::Player);
    assert_eq!(ticks.count(), 7, "{:?}", core.facts());

    let save = core.save().unwrap();
    let (loaded, _) = Core::load(setting.clone(), &save).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded.save().unwrap(), save);
    let replayed = Core::replay(setting, 7, core.facts()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(replayed.save().unwrap(), save);
}

// -- the state hash ---------------------------------------------------------------------

/// The hash of a state without a used item is as before there were any, and with one it covers the
/// ID and the kind of each. The condition follows from the facts, and is in no hash.
#[test]
fn the_state_hash_covers_the_used_items() {
    let core = Core::new_game(SETTING.clone(), 7).unwrap();
    let start = core.player().position.clone();
    let hash = |time, position: &Position, items: &[(&str, &str)], used: &[(&str, &str)]| {
        let mut hasher = ContentHasher::default();
        hasher.u64(7);
        hasher.u64(time);
        hasher.str(PLAYER);
        hasher.str(position.body.as_str());
        for x in position.coordinates {
            hasher.f64(x).unwrap();
        }
        hasher.len(items.len());
        for (name, kind) in items {
            hasher.str(item(name).as_str());
            hasher.str(kind);
            hasher.u64(0);
        }
        if !used.is_empty() {
            hasher.str("used");
            hasher.len(used.len());
        }
        for (name, kind) in used {
            hasher.str(item(name).as_str());
            hasher.str(kind);
        }
        hasher.finish()
    };
    assert_eq!(core.state_hash(), hash(0, &start, &[], &[]));

    let mut core = in_camp(SETTING.clone());
    let camp = core.player().position.clone();
    for name in ["ration-1", "flask-1", "kit-1"] {
        take(&mut core, &item(name));
    }
    core.command(use_of("kit-1")).unwrap();
    core.command(use_of("ration-1")).unwrap();
    let used = [("kit-1", "kit"), ("ration-1", "ration")];
    let expected = hash(0, &camp, &[("flask-1", "flask")], &used);
    assert_eq!(core.state_hash(), expected);
}

/// A sleep and a wait as long leave the same stored state.
#[test]
fn what_a_sleep_mends_is_not_stored() {
    let mut slept = in_camp(SETTING.clone());
    let mut waited = in_camp(SETTING.clone());
    wait(&mut slept, DAY);
    slept.command(sleep(LEAST_SLEEP.0)).unwrap();
    wait(&mut waited, DAY + LEAST_SLEEP.0);
    assert_ne!(condition(&slept), condition(&waited));
    assert_eq!(slept.state_hash(), waited.state_hash());
    let entities = |core: &Core| {
        let text = text(core);
        let lines = text.lines().filter(|l| l.starts_with(r#"{"entity""#));
        lines.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(entities(&slept), entities(&waited));
}

// -- milestone 1 goes on ----------------------------------------------------------------

/// A4: after 30 standard days without food or water the player is alive, and every command of
/// milestone 1 still works, in the demo.
#[test]
fn after_thirty_days_without_food_or_water_every_command_of_milestone_1_works() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let gantry = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";
    let anomaly = "auth:/corrowan/dassery/tannerow/r2-1088-951/anomaly";
    let mut core = Core::new_game(setting, 7).unwrap();
    wait(&mut core, MOST_WAIT.0);
    assert_eq!(condition(&core), [25, 25, 100, 100, 100]);

    let kit = id(&format!("{gantry}/dropped-kit"));
    take(&mut core, &kit);
    core.command(Command::Drop { item: kit.clone() }).unwrap();
    take(&mut core, &kit);
    let market = id(&format!("{gantry}/market"));
    core.command(Command::ConsultNarrator { market }).unwrap();
    wait(&mut core, HOUR);
    let start = core.player().position.clone();
    core.set_move_input([0.0, 1.0], 0.0);
    core.jump();
    for _ in 0..60 {
        core.step().unwrap();
    }
    assert_ne!(core.player().position, start);
    go(&mut core, start);
    let to = place_of(&core, &id(anomaly));
    go(&mut core, to);
    let before = core.player().position.clone();
    core.command(Command::UseAnomaly).unwrap();
    assert_ne!(core.player().position, before);
    assert_eq!(condition(&core), [25, 25, 100, 100, 100]);
}

// -- properties -------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Action {
    /// The thing with this number in [`ITEMS`].
    Use(usize),
    Wait(u64),
    Sleep(u64),
}

fn any_wait() -> impl Strategy<Value = u64> {
    prop_oneof![0..=DAY, 0..=4 * DAY, 0..=MOST_WAIT.0]
}

fn any_history() -> impl Strategy<Value = Vec<Action>> {
    let action = prop_oneof![
        (0..ITEMS.len()).prop_map(Action::Use),
        any_wait().prop_map(Action::Wait),
        (LEAST_SLEEP.0..=2 * DAY).prop_map(Action::Sleep),
    ];
    vec(action, 0..16)
}

/// Does the action, and says whether it was done: an item is used once.
fn act(core: &mut Core, action: &Action) -> bool {
    let command = match *action {
        Action::Use(k) => use_of(ITEMS[k].0),
        Action::Wait(units) => duration(units),
        Action::Sleep(units) => sleep(units),
    };
    match core.command(command) {
        Ok(_) => true,
        Err(CommandError::NotCarried(_)) => false,
        Err(error) => panic!("{action:?}: {error}"),
    }
}

/// A test-only reference that steps through the time an hour at a time, with the numbers of
/// ADR 0022 written out again.
struct Stepped {
    /// The time units since the last meal, drink and sleep.
    since: [u64; 3],
    health: u64,
}

impl Stepped {
    fn needs(&self) -> [u64; 3] {
        let full = [3 * DAY, 2 * DAY, DAY];
        [0, 1, 2].map(|k| (self.since[k] * 100 / full[k]).min(100))
    }

    fn ceiling(&self) -> u64 {
        100 - self.needs().iter().sum::<u64>() / 4
    }

    fn pass(&mut self, mut units: u64) {
        while units > 0 {
            let step = units.min(HOUR);
            units -= step;
            self.since = self.since.map(|since| since + step);
            self.health = self.health.min(self.ceiling());
        }
    }

    fn mend(&mut self, which: [bool; 3], heals: u32) {
        for k in 0..3 {
            if which[k] {
                self.since[k] = 0;
            }
        }
        self.health = (self.health + u64::from(heals)).min(self.ceiling());
    }

    fn act(&mut self, action: &Action) {
        match *action {
            Action::Use(k) => {
                let (_, feeds, waters, heals) = ITEMS[k];
                self.mend([feeds, waters, false], heals);
            }
            Action::Wait(units) => self.pass(units),
            Action::Sleep(units) => {
                self.pass(units);
                self.mend([false, false, true], 25);
            }
        }
    }

    fn condition(&self) -> [u64; 5] {
        let [hunger, thirst, fatigue] = self.needs();
        [self.health, self.ceiling(), hunger, thirst, fatigue]
    }
}

proptest! {
    /// A1: after any history and one wait more, the condition is that of the reference.
    #[test]
    fn lazy_equals_stepped(history in any_history(), last in any_wait()) {
        let mut core = carrying();
        let mut stepped = Stepped { since: [0; 3], health: 100 };
        for action in history.iter().chain([&Action::Wait(last)]) {
            if act(&mut core, action) {
                stepped.act(action);
            }
            prop_assert_eq!(condition(&core).map(u64::from), stepped.condition(), "{:?}", action);
        }
    }

    /// A2: waiting `a` and then `b` ends where waiting `a + b` ends.
    #[test]
    fn split_waits(history in any_history(), a in 0..=MOST_WAIT.0 / 2, b in 0..=MOST_WAIT.0 / 2) {
        let (mut split, mut whole) = (carrying(), carrying());
        for action in &history {
            act(&mut split, action);
            act(&mut whole, action);
        }
        wait(&mut split, a);
        wait(&mut split, b);
        wait(&mut whole, a + b);
        prop_assert_eq!(condition(&split), condition(&whole));
        prop_assert_eq!(split.facts(), whole.facts());
        prop_assert_eq!(split.state_hash(), whole.state_hash());
        prop_assert_eq!(split.save().unwrap(), whole.save().unwrap());
    }

    /// A3: after uses and sleeps, save, load and save give the same bytes, and a replay the same
    /// state.
    #[test]
    fn a_save_and_a_replay_give_the_same_game(history in any_history(), more in any_history()) {
        let mut core = carrying();
        for action in &history {
            act(&mut core, action);
        }
        let save = core.save().unwrap();
        let mut again = loaded(&save);
        prop_assert_eq!(again.save().unwrap(), save);
        let mut replayed = Core::replay(SETTING.clone(), 7, core.facts()).unwrap();
        prop_assert_eq!(replayed.state_hash(), core.state_hash());
        prop_assert_eq!(replayed.facts(), core.facts());
        // And they are the same games from then on.
        for action in &more {
            let done = act(&mut core, action);
            prop_assert_eq!(act(&mut again, action), done);
            prop_assert_eq!(act(&mut replayed, action), done);
            prop_assert_eq!(condition(&again), condition(&core));
            prop_assert_eq!(condition(&replayed), condition(&core));
        }
        prop_assert_eq!(again.save().unwrap(), core.save().unwrap());
        prop_assert_eq!(replayed.save().unwrap(), core.save().unwrap());
    }
}

// -- what does not load or replay -------------------------------------------------------

/// The lines of a save with these facts, numbered in their order, and this time in the header.
/// A fact is its time and its kind, as a save has them.
fn forged(save: &str, time: u64, facts: &[(u64, String)]) -> String {
    let mut lines: Vec<String> = save
        .lines()
        .filter(|line| !line.starts_with(r#"{"fact""#))
        .map(str::to_owned)
        .collect();
    let (start, rest) = lines[0].split_once(r#""time":"#).unwrap();
    let (_, rest) = rest.split_once(',').unwrap();
    lines[0] = format!(r#"{start}"time":{time},{rest}"#);
    for (seq, (time, kind)) in facts.iter().enumerate() {
        lines.push(format!(
            r#"{{"fact":{{"seq":{seq},"time":{time},"cause":"player","kind":{kind}}}}}"#
        ));
    }
    lines.join("\n") + "\n"
}

/// The times and kinds of the facts of a save.
fn facts_of(save: &str) -> Vec<(u64, String)> {
    let facts = save.lines().filter(|line| line.starts_with(r#"{"fact""#));
    facts
        .map(|line| {
            let (_, rest) = line.split_once(r#""time":"#).unwrap();
            let (time, rest) = rest.split_once(',').unwrap();
            let (_, kind) = rest.split_once(r#""kind":"#).unwrap();
            (
                time.parse().unwrap(),
                kind.strip_suffix("}}").unwrap().to_owned(),
            )
        })
        .collect()
}

/// The line, counted from 1, and the message with which a save does not load.
fn wrong(save: &str) -> (usize, String) {
    match Core::load(SETTING.clone(), save.as_bytes()).err() {
        Some(LoadError::Line { line, message }) => (line, message),
        other => panic!("{other:?}"),
    }
}

/// Checks that the save does not load because of its fact with this number, with this message.
fn assert_wrong_fact(save: &str, seq: usize, message: &str) {
    let first = save.lines().position(|line| line.starts_with(r#"{"fact""#));
    let (line, found) = wrong(save);
    let expected = first.unwrap() + seq + 1;
    assert!(
        line == expected && found.contains(message),
        "{line}: {found}"
    );
}

/// A game in which the player takes the ration and the lamp, uses the ration, and sleeps.
fn used_and_slept() -> Core {
    let mut core = in_camp(SETTING.clone());
    take(&mut core, &item("ration-1"));
    take(&mut core, &id(LAMP));
    core.command(use_of("ration-1")).unwrap();
    core.command(sleep(LEAST_SLEEP.0)).unwrap();
    core
}

/// R5: a use of an item that the log does not have the player carrying, and a use that no game
/// makes.
#[test]
fn a_log_with_a_use_that_no_game_can_have_does_not_load() {
    let save = text(&used_and_slept());
    let facts = facts_of(&save);
    assert_eq!(forged(&save, LEAST_SLEEP.0, &facts), save);
    let [moved, took, lamp, used, waited, slept] = &facts[..] else {
        panic!("{facts:?}");
    };
    let time = LEAST_SLEEP.0;
    let log = |facts: &[&(u64, String)]| {
        let facts: Vec<_> = facts.iter().map(|fact| (*fact).clone()).collect();
        forged(&save, time, &facts)
    };
    let not_carried = "the player does not carry";

    // Never taken.
    assert_wrong_fact(&log(&[moved, lamp, used, waited, slept]), 2, not_carried);
    // Used twice.
    assert_wrong_fact(
        &log(&[moved, took, lamp, used, used, waited, slept]),
        4,
        not_carried,
    );
    // Dropped before.
    let dropped = {
        let mut core = in_camp(SETTING.clone());
        take(&mut core, &item("ration-1"));
        core.command(Command::Drop {
            item: item("ration-1"),
        })
        .unwrap();
        facts_of(&text(&core)).pop().unwrap()
    };
    assert_wrong_fact(
        &log(&[moved, took, lamp, &dropped, used, waited, slept]),
        4,
        not_carried,
    );
    // Taken again after it was used up.
    assert_wrong_fact(
        &log(&[moved, took, lamp, used, took, waited, slept]),
        4,
        "no item has the ID",
    );
    // One that gives nothing.
    let nothing = (
        used.0,
        used.1.replace(r#""feeds":true"#, r#""feeds":false"#),
    );
    assert_ne!(&nothing, used);
    assert_wrong_fact(
        &log(&[moved, took, lamp, &nothing, waited, slept]),
        3,
        "gives nothing",
    );
}

/// What a use gave is in its fact, so a pack that changes a kind changes no old fact.
#[test]
fn a_load_takes_what_a_use_gave_from_its_fact() {
    let core = used_and_slept();
    let setting = with_records(
        "changed",
        "[[item_kind]]\nid = 'ration'\nfeeds = false\nwaters = true\n",
    );
    let (loaded, _) = Core::load(setting.clone(), &core.save().unwrap()).unwrap();
    assert_eq!(condition(&loaded), condition(&core));
    // A replay is of this setting, in which a ration gives something else.
    let error = Core::replay(setting, 7, core.facts()).err();
    assert_eq!(error, Some(ReplayError::Fact { seq: 3 }));
}

#[test]
fn a_log_with_a_sleep_without_its_wait_does_not_load_or_replay() {
    let save = text(&used_and_slept());
    let facts = facts_of(&save);
    let [moved, took, lamp, used, waited, slept] = &facts[..] else {
        panic!("{facts:?}");
    };
    let short = "a sleep is at least";
    let start = [moved.clone(), took.clone(), lamp.clone(), used.clone()];
    let log = |time, more: &[(u64, String)]| {
        let facts = [&start[..], more].concat();
        forged(&save, time, &facts)
    };
    // No wait at all.
    let at = |time, fact: &(u64, String)| (time, fact.1.clone());
    assert_wrong_fact(&log(0, &[at(0, slept)]), 4, short);
    // A wait that is too short.
    let less = LEAST_SLEEP.0 - 1;
    let too_short = waited
        .1
        .replace(&LEAST_SLEEP.0.to_string(), &less.to_string());
    assert_wrong_fact(&log(less, &[(0, too_short), at(less, slept)]), 5, short);
    // A move between the wait and the sleep.
    let time = LEAST_SLEEP.0;
    let moved = at(time, moved);
    assert_wrong_fact(
        &log(time, &[waited.clone(), moved, slept.clone()]),
        6,
        short,
    );

    let mut facts = used_and_slept().facts().to_vec();
    facts.remove(4);
    facts[4] = Fact::by_player(4, GameTime(0), PlayerFact::Slept);
    let error = Core::replay(SETTING.clone(), 7, &facts).err();
    assert_eq!(error, Some(ReplayError::Fact { seq: 4 }));
}

/// R5, as far as the log shows it: the `waited` before a `slept` has the time of the sleep, and of
/// no less than 6 standard hours.
#[test]
fn a_log_whose_sleep_is_shorter_than_6_hours_does_not_load() {
    let mut core = in_camp(SETTING.clone());
    core.command(sleep(6 * HOUR)).unwrap();
    let save = text(&core);
    loaded(save.as_bytes());

    let facts = facts_of(&save);
    let [moved, waited, slept] = &facts[..] else {
        panic!("{facts:?}");
    };
    let less = 6 * HOUR - 1;
    let too_short = waited.1.replace(&(6 * HOUR).to_string(), &less.to_string());
    let log = [moved.clone(), (0, too_short), (less, slept.1.clone())];
    assert_wrong_fact(&forged(&save, less, &log), 2, "a sleep is at least");
}

/// The line `used` has the kind of the item, which the fact of its take does not name.
#[test]
fn a_used_line_that_does_not_fit_the_facts_does_not_load() {
    let save = text(&used_and_slept());
    let ration = item("ration-1");
    let line = format!(
        r#"{{"entity":{{"id":"{ration}","kind":"used","state":{{"item_kind":"ration"}}}}}}"#
    );
    let lines: Vec<_> = save.lines().collect();
    let at = lines.iter().position(|l| *l == line).expect("a used line");
    let with = |by: &[&str]| {
        let mut lines = lines.clone();
        lines.splice(at..=at, by.iter().copied());
        lines.join("\n") + "\n"
    };
    let facts = |save: String| Core::load(SETTING.clone(), save.as_bytes()).err();

    // Without it the take has no kind.
    let (_, message) = wrong(&with(&[]));
    assert!(message.contains("no item has the ID"), "{message}");
    // Another kind in the line than... the fact does not have one, so it is taken on trust. But a
    // line that no use in the log makes is refused.
    let other = line.replace("ration-1", "ration-2");
    let what = Some(LoadError::Facts { what: "used items" });
    assert_eq!(facts(with(&[&line, &other])), what);
    // An item line and a used line under one ID.
    let carried = line.replace(r#""used""#, r#""item""#).replace(
        r#""item_kind":"ration"}"#,
        r#""item_kind":"ration","place":"carried"}"#,
    );
    let what = Some(LoadError::Facts { what: "items" });
    assert_eq!(facts(with(&[&carried, &line])), what);

    let (at_line, message) = wrong(&with(&[&line.replace(r#""ration"}"#, r#""Ration"}"#)]));
    assert_eq!(at_line, at + 1);
    assert!(
        message.contains(r#""Ration" is no plain name"#),
        "{message}"
    );
    let more = line.replace(r#""state":{"#, r#""state":{"more":1,"#);
    let (at_line, message) = wrong(&with(&[&more]));
    assert_eq!(at_line, at + 1);
    assert!(message.contains("unknown field `more`"), "{message}");
}

/// The line of the player shares its ID with none: its kind comes before `used`, so the order
/// alone would let one follow it.
#[test]
fn a_used_line_with_the_id_of_the_player_does_not_load() {
    let mut core = in_camp(SETTING.clone());
    take(&mut core, &item("ration-1"));
    core.command(use_of("ration-1")).unwrap();
    let save = text(&core).replace(item("ration-1").as_str(), PLAYER);
    let mut lines: Vec<_> = save.lines().collect();
    // The used line comes behind that of the player.
    assert!(lines[1].contains(r#""kind":"used""#) && lines[2].contains(r#""kind":"player""#));
    lines.swap(1, 2);
    let (line, message) = wrong(&(lines.join("\n") + "\n"));
    assert_eq!(line, 3);
    assert!(message.contains("not in the order"), "{message}");
}
