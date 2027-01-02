//! The condition of the player, the use of items, sleep, exposure to the environment and death,
//! through the core's public API. The rules are in `docs/adr/0022-life-wildlife-and-combat.md`.

use std::{fs, path::Path, process, sync::LazyLock};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, CommandError, Core, Event, MOST_WAIT, ReplayError},
    determinism::ContentHasher,
    fact::{Cause, Fact, FactKind, PlayerFact, Position},
    flight::Input,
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

/// The setting of these fixtures' packs, in their order, and of one more with these records.
fn packs_and(name: &str, packs: &[&str], records: &str) -> Setting {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("life-{name}-{}", process::id()));
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    let manifest = "id = 'more'\nversion = '1.0.0'";
    fs::write(dir.join("pack/pack.toml"), manifest).unwrap();
    fs::write(dir.join("pack/records/more.toml"), records).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    // Copies: a setting has its packs relative to its file.
    for from in packs {
        let (from, to) = (fixtures.join(from).join("pack"), dir.join(from));
        fs::create_dir_all(to.join("records")).unwrap();
        fs::copy(from.join("pack.toml"), to.join("pack.toml")).unwrap();
        for file in fs::read_dir(from.join("records")).unwrap() {
            let file = file.unwrap();
            fs::copy(file.path(), to.join("records").join(file.file_name())).unwrap();
        }
    }
    let list: Vec<_> = packs.iter().chain(&["pack"]).collect();
    let text = format!("id = 'sample'\npacks = {list:?}");
    fs::write(dir.join("setting.toml"), text).unwrap();
    let setting = Setting::load(&dir.join("setting.toml"));
    fs::remove_dir_all(&dir).unwrap();
    setting.unwrap_or_else(|e| panic!("{e}"))
}

/// The setting of `v1-use` with one pack more, with these records.
fn with_records(name: &str, records: &str) -> Setting {
    packs_and(name, &["v1", "v1-use"], records)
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

// -- exposure, protection and death -----------------------------------------------------

/// The setting of the sample save `golden/saves/v1-endured.jsonl`: both moons harm.
static ENDURED: LazyLock<Setting> = LazyLock::new(|| fixture("v1-endured"));

const PEBBLE: &str = "auth:/rim/lode/pebble";
const SUIT: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/suit";
const MASK: &str = "auth:/rim/lode/pebble/r0-3-3/site-1/hut/mask";

/// What each harm takes on `pebble`, in points per hour, and on `pebble-2`.
const ON_PEBBLE: [u32; 4] = [60, 30, 2, 25];
const ON_PEBBLE_2: [u32; 4] = [120, 30, 0, 0];
const NONE: [u32; 4] = [0; 4];

/// How long a player lives who starts on `pebble` and stays there unprotected: 100 points at
/// 117 per hour, long before a need lowers the ceiling to what is left.
const LIFE: u64 = (100 * HOUR).div_ceil(117);

/// [`ENDURED`] with one pack more.
fn endured_with(name: &str, records: &str) -> Setting {
    packs_and(name, &["v1", "v1-ship", "v1-endured"], records)
}

/// The records of an environment of this body.
fn environment(
    body: &str,
    [pressure, oxygen, temperature, radiation, toxicity]: [f64; 5],
) -> String {
    format!(
        "[[body]]\nid = '{body}'\nenvironment.pressure = {pressure:?}\n\
         environment.oxygen = {oxygen:?}\nenvironment.temperature = {temperature:?}\n\
         environment.radiation = {radiation:?}\nenvironment.toxicity = {toxicity:?}\n"
    )
}

fn new_game(setting: &Setting) -> Core {
    Core::new_game(setting.clone(), 7).unwrap()
}

/// What each harm takes now.
fn harms(core: &Core) -> [u32; 4] {
    let c = core.condition();
    [c.oxygen, c.temperature, c.radiation, c.toxins]
}

fn health(core: &Core) -> u32 {
    core.condition().health
}

/// Where the lamp lies: outside the hut.
fn outside(core: &Core) -> Position {
    place_of(core, &id(LAMP))
}

/// Where the coil lies: in the hut.
fn inside(core: &Core) -> Position {
    place_of(core, &id(COIL))
}

fn go_outside(core: &mut Core) {
    let to = outside(core);
    go(core, to);
}

fn go_inside(core: &mut Core) {
    let to = inside(core);
    go(core, to);
}

/// Goes to where the item lies and takes it.
fn fetch(core: &mut Core, item: &str) {
    let to = place_of(core, &id(item));
    go(core, to);
    take(core, &id(item));
}

fn drop_of(core: &mut Core, item: &str) {
    core.command(Command::Drop { item: id(item) }).unwrap();
}

fn kinds(core: &Core) -> Vec<PlayerFact> {
    let kind = |fact: &Fact| match fact.kind() {
        FactKind::Player(kind) => Some(kind.clone()),
        _ => None,
    };
    core.facts().iter().filter_map(kind).collect()
}

fn endured(health: u64, [oxygen, temperature, radiation, toxins]: [u32; 4]) -> PlayerFact {
    PlayerFact::Endured {
        health,
        oxygen,
        temperature,
        radiation,
        toxins,
    }
}

fn loaded_in(setting: &Setting, save: &[u8]) -> Core {
    let loaded = Core::load(setting.clone(), save);
    loaded.unwrap_or_else(|e| panic!("{e}")).0
}

/// A provider that gives no answer, so that a consult stays open.
fn silent() -> Box<FakeProvider> {
    let transcript = r#"[{"reply": "never"}]"#;
    Box::new(FakeProvider::from_transcript(transcript).unwrap())
}

/// E1 of ADR 0022: the table of thresholds and rates.
#[test]
fn each_harm_starts_past_its_threshold_and_not_at_it() {
    // 20,000 Pa of a half is 10,000 Pa of oxygen.
    let safe = [20_000.0, 0.5, 230.0, 1.0e-5, 0.5];
    let with = |k: usize, value: f64| {
        let mut environment = safe;
        environment[k] = value;
        environment
    };
    let cases = [
        (safe, NONE),
        (with(2, 320.0), NONE),
        (with(1, 0.5f64.next_down()), [1, 0, 0, 0]),
        (with(2, 230.0f64.next_down()), [0, 1, 0, 0]),
        (with(2, 320.0f64.next_up()), [0, 1, 0, 0]),
        (with(3, 1.0e-5f64.next_up()), [0, 0, 1, 0]),
        (with(4, 0.5f64.next_up()), [0, 0, 0, 1]),
        (with(1, 0.0), [120, 0, 0, 0]),
        (with(1, 0.25), [60, 0, 0, 0]),
        (with(2, 200.0), [0, 30, 0, 0]),
        (with(2, 441.5), [0, 122, 0, 0]),
        (with(3, 3.0e-5), [0, 0, 2, 0]),
        (with(3, 1.05e-4), [0, 0, 10, 0]),
        (with(4, 0.625), [0, 0, 0, 25]),
        (with(4, 1.0), [0, 0, 0, 100]),
        // The most that each range of an environment gives. Such a game saves and loads.
        (
            [0.0, 0.0, 1.0e5, 1.0e3, 1.0],
            [120, 99_680, 99_999_999, 100],
        ),
        ([0.0, 0.0, 0.0, 0.0, 0.0], [120, 230, 0, 0]),
    ];
    for (k, (values, expected)) in cases.into_iter().enumerate() {
        let setting = endured_with(&format!("case-{k}"), &environment(PEBBLE, values));
        let core = new_game(&setting);
        assert_eq!(harms(&core), expected, "{values:?}");
        let again = loaded_in(&setting, &core.save().unwrap());
        assert_eq!(harms(&again), expected, "{values:?}");
        assert_eq!(
            core.facts().len(),
            usize::from(expected != NONE),
            "{values:?}"
        );
    }
}

/// What the acceptance test of B18 relies on: no animal lives on either of its moons (W3).
#[test]
fn no_animal_lives_on_a_moon_of_the_exposure_tests() {
    let core = new_game(&ENDURED);
    for moon in [PEBBLE, "auth:/rim/lode/pebble-2"] {
        assert_eq!(core.species(&id(moon)), Ok(vec![]), "{moon}");
    }
    // As the first moon but warmer, there are animals.
    let warm = environment(PEBBLE, [101_325.0, 0.05, 250.0, 3.0e-5, 0.625]);
    let core = new_game(&endured_with("warm", &warm));
    assert_ne!(core.species(&id(PEBBLE)), Ok(vec![]));
}

/// E1: a body without an environment, and one within the thresholds.
#[test]
fn a_visit_to_a_body_that_harms_nobody_writes_no_fact() {
    let mild = environment(PEBBLE, [101_325.0, 0.21, 288.0, 0.0, 0.0]);
    for setting in [fixture("v1-ship"), endured_with("mild", &mild)] {
        let mut core = new_game(&setting);
        go_outside(&mut core);
        wait(&mut core, 30 * DAY);
        for _ in 0..10 {
            core.step().unwrap();
        }
        core.save().unwrap();
        let seen = kinds(&core);
        assert!(
            !seen
                .iter()
                .any(|kind| matches!(kind, PlayerFact::Endured { .. })),
            "{seen:?}"
        );
        assert_eq!(harms(&core), NONE);
        assert!(!core.condition().dead);
    }
}

/// E3: a game that starts in a harm says so in its first fact.
#[test]
fn a_new_game_on_a_harmful_body_starts_in_the_harm() {
    let core = new_game(&ENDURED);
    let expected = Fact::by_player(0, GameTime(0), endured(100 * HOUR, ON_PEBBLE));
    assert_eq!(core.facts(), [expected]);
    let c = core.condition();
    assert_eq!((c.health, harms(&core), c.dead), (100, ON_PEBBLE, false));
}

/// E2: each of the four alone.
#[test]
fn an_item_protects_against_what_its_kind_names_and_nothing_else() {
    let names = ["oxygen", "temperature", "radiation", "toxins"];
    let records = names.map(|name| {
        format!(
            "[[item_kind]]\nid = 'no-{name}'\nname = 'x'\nprotects = ['{name}']\n\
             [[item]]\nid = '{CAMP}/no-{name}'\nkind = 'no-{name}'\nposition = [1.0, 1.0]\n"
        )
    });
    let setting = endured_with("singles", &records.concat());
    for (k, name) in names.into_iter().enumerate() {
        let mut core = new_game(&setting);
        fetch(&mut core, &format!("{CAMP}/no-{name}"));
        let mut expected = ON_PEBBLE;
        expected[k] = 0;
        assert_eq!(harms(&core), expected, "{name}");
    }

    let mut core = new_game(&ENDURED);
    fetch(&mut core, MASK);
    go_outside(&mut core);
    assert_eq!(harms(&core), [0, 30, 2, 25]);
    // Two items add up: with all four named, nothing harms, however long.
    fetch(&mut core, SUIT);
    go_outside(&mut core);
    assert_eq!(harms(&core), NONE);
    wait(&mut core, HOUR);
    assert_eq!(health(&core), core.condition().ceiling);
}

/// E2: nothing is worn, so an item protects while the player carries it, and not while it is in
/// the air.
#[test]
fn a_suit_protects_only_while_it_is_with_the_player() {
    let mut core = new_game(&ENDURED);
    fetch(&mut core, SUIT);
    go_outside(&mut core);
    assert_eq!(harms(&core), NONE);
    drop_of(&mut core, SUIT);
    assert_eq!(harms(&core), ON_PEBBLE);
    take(&mut core, &id(SUIT));
    assert_eq!(harms(&core), NONE);

    // In the air from the throw on: the next step writes the harm.
    core.throw(id(SUIT), 1.0, 1.0).unwrap();
    assert_eq!(core.step(), Ok(vec![]));
    assert_eq!(harms(&core), ON_PEBBLE);
    let save = core.save().unwrap();
    // The save has it carried, and the harm: the first command or step after a load puts the
    // protection back.
    let mut again = loaded_in(&ENDURED, &save);
    assert_eq!(harms(&again), ON_PEBBLE);
    again.step().unwrap();
    assert_eq!(harms(&again), NONE);
}

/// E2: a wait right after a throw has no step before it, and is unprotected all the same. A
/// refused command and a wait past the end of time write nothing.
#[test]
fn a_wait_writes_a_changed_harm_first() {
    let mut core = new_game(&ENDURED);
    fetch(&mut core, SUIT);
    go_outside(&mut core);
    wait(&mut core, 1);
    core.throw(id(SUIT), 1.0, 1.0).unwrap();
    let facts = core.facts().to_vec();
    let take_it = Command::Take { item: id(SUIT) };
    assert_eq!(core.command(take_it), Err(CommandError::InTheAir(id(SUIT))));
    let end = core.command(duration(u64::MAX));
    assert_eq!(end, Err(CommandError::EndOfTime));
    assert_eq!(core.facts(), facts);
    wait(&mut core, HOUR / 10);
    // 100 - 11.7, rounded up.
    assert_eq!((health(&core), harms(&core)), (89, ON_PEBBLE));
}

/// E2: in a building is over or under its footprint.
#[test]
fn a_building_protects_over_and_under_its_footprint() {
    let mut core = new_game(&ENDURED);
    go_inside(&mut core);
    assert_eq!(harms(&core), NONE);
    for factor in [0.99, 1.01, 3.0] {
        let at = inside(&core);
        let coordinates = at.coordinates.map(|x| x * factor);
        go(&mut core, Position { coordinates, ..at });
        assert_eq!(harms(&core), NONE, "{factor}");
    }
    go_outside(&mut core);
    assert_eq!(harms(&core), ON_PEBBLE);
}

/// E2: where a site reaches more regions than a query reads, the lookup cannot tell which
/// building a place is in, and the player is in none.
#[test]
fn where_the_lookup_cannot_tell_the_player_is_in_no_building() {
    let fine = "auth:/rim/lode/fine";
    let body = format!(
        "[[body]]\nid = '{fine}'\nname = 'Fine'\nkind = 'moon'\nradius = 1_500.0\n\
         region_grid = 5_000\ngm = 2.25e6\nenvironment.pressure = 0.0\nenvironment.oxygen = 0.0\n\
         environment.temperature = 250.0\nenvironment.radiation = 0.0\n\
         environment.toxicity = 0.0\n"
    );
    let mut core = new_game(&endured_with("fine", &body));
    let at = Position {
        body: id(fine),
        coordinates: [0.0, 0.0, 1_500.0],
    };
    go(&mut core, at);
    assert_eq!(harms(&core), [120, 0, 0, 0]);
}

/// E8 and E9: the owner's two decisions about the ship.
#[test]
fn beside_the_ship_and_during_a_take_off_the_ship_does_not_protect() {
    let mut core = new_game(&ENDURED);
    let ship = core.ship().unwrap().unwrap().position;
    go(&mut core, ship);
    assert_eq!(harms(&core), ON_PEBBLE);
    core.command(Command::TakeOff).unwrap();
    // Half an hour at 117 points per hour, unprotected, and nothing more aboard.
    assert_eq!((health(&core), harms(&core)), (42, NONE));
    wait(&mut core, DAY / 4);
    assert_eq!(health(&core), 42);

    let to = Position {
        body: id("auth:/rim/lode/pebble-2"),
        coordinates: [0.0, 0.0, 2_000.0],
    };
    go(&mut core, to);
    let site = id("auth:/rim/lode/pebble-2/r0-3-3/yard");
    core.command(Command::Land { site }).unwrap();
    // The landing took no health; beside the ship the vacuum harms.
    assert_eq!((health(&core), harms(&core)), (42, ON_PEBBLE_2));
}

/// E8: a suit protects during a take-off as before it.
#[test]
fn a_suit_protects_during_a_take_off() {
    let mut core = new_game(&ENDURED);
    fetch(&mut core, SUIT);
    let ship = core.ship().unwrap().unwrap().position;
    go(&mut core, ship);
    let before = health(&core);
    core.command(Command::TakeOff).unwrap();
    assert_eq!(health(&core), before);
}

/// E3: a live step that changes the harm writes it behind the steps so far.
#[test]
fn a_live_step_that_changes_the_harm_writes_it() {
    let mut core = new_game(&ENDURED);
    go_inside(&mut core);
    let start = core.time();
    core.set_move_input([0.0, 1.0], 0.0);
    let steps = (0..600).take_while(|_| {
        core.step().unwrap();
        harms(&core) == NONE
    });
    let steps = steps.count() as u64 + 1;
    assert!(steps < 600, "the walk leaves the hut");
    assert_eq!(harms(&core), ON_PEBBLE);
    let [.., waited, moved, last] = core.facts() else {
        panic!("{:?}", core.facts());
    };
    let walked = PlayerFact::Waited {
        duration: GameTime(steps * 24),
    };
    assert_eq!(*waited.kind(), FactKind::Player(walked));
    let to = core.player().position.clone();
    assert_eq!(*moved.kind(), FactKind::Player(PlayerFact::Moved { to }));
    let FactKind::Player(PlayerFact::Endured { .. }) = last.kind() else {
        panic!("{last:?}");
    };
    assert_eq!(last.time(), GameTime(start.0 + steps * 24));
    // And back in.
    core.set_move_input([0.0, -1.0], 0.0);
    for _ in 0..steps {
        core.step().unwrap();
    }
    assert_eq!(harms(&core), NONE);
}

/// A3 of Issue 286.
#[test]
fn however_often_the_player_crosses_the_tail_holds_one_endured() {
    let crossed = |times| {
        let mut core = new_game(&ENDURED);
        for _ in 0..times {
            go_inside(&mut core);
            go_outside(&mut core);
        }
        core
    };
    assert_eq!(crossed(100).save().unwrap(), crossed(1).save().unwrap());

    // With time between the crossings the tail still holds one `endured`.
    let mut core = new_game(&ENDURED);
    for _ in 0..100 {
        go_inside(&mut core);
        wait(&mut core, 1);
        go_outside(&mut core);
        wait(&mut core, 1);
    }
    assert!(core.facts().len() <= 5, "{:?}", core.facts());
    let endured = |kind: &&PlayerFact| matches!(kind, PlayerFact::Endured { .. });
    assert_eq!(kinds(&core).iter().filter(endured).count(), 1);

    // And by live steps.
    let mut core = new_game(&ENDURED);
    go_inside(&mut core);
    for _ in 0..10 {
        for forward in [1.0, -1.0] {
            core.set_move_input([0.0, forward], 0.0);
            for _ in 0..240 {
                core.step().unwrap();
            }
        }
    }
    core.command(duration(0)).unwrap();
    assert!(core.facts().len() <= 5, "{:?}", core.facts());
    assert_eq!(kinds(&core).iter().filter(endured).count(), 1);
}

/// D13 of ADR 0005: a tail of five facts, the most that it holds, loads and replays as it is.
#[test]
fn the_tail_can_hold_five_facts() {
    let mut core = new_game(&ENDURED);
    // A take ends the tail.
    fetch(&mut core, COIL);
    let before = kinds(&core).len();
    wait(&mut core, HOUR / 10);
    go_outside(&mut core);
    wait(&mut core, HOUR / 10);
    // Another place in the same harm.
    let mut to = outside(&core);
    to.coordinates = to.coordinates.map(|x| x * 1.01);
    go(&mut core, to);
    wait(&mut core, HOUR / 10);
    assert_eq!(harms(&core), ON_PEBBLE);

    let tail = &kinds(&core)[before..];
    assert!(
        matches!(
            tail,
            [
                PlayerFact::Waited { .. },
                PlayerFact::Endured { .. },
                PlayerFact::Waited { .. },
                PlayerFact::Moved { .. },
                PlayerFact::Waited { .. },
            ]
        ),
        "{tail:#?}"
    );
    let again = loaded_in(&ENDURED, &core.save().unwrap());
    let replayed = Core::replay(ENDURED.clone(), 7, core.facts()).unwrap();
    for game in [again, replayed] {
        assert_eq!(game.facts(), core.facts());
        assert_eq!(game.condition(), core.condition());
    }
}

/// E4: needs that lower the ceiling and a harm that takes from the health.
#[test]
fn harm_takes_from_health_that_the_needs_hold_down() {
    let mut core = new_game(&ENDURED);
    go_inside(&mut core);
    wait(&mut core, DAY);
    assert_eq!((health(&core), core.condition().ceiling), (55, 55));
    go_outside(&mut core);
    wait(&mut core, HOUR / 10);
    // 55 - 11.7, rounded up.
    assert_eq!(health(&core), 44);
}

/// D8 and E4: what is mended above the ceiling is lost, and takes no harm in its place.
#[test]
fn health_mended_above_the_ceiling_is_not_kept_from_the_harm() {
    let kit = format!(
        "[[item_kind]]\nid = 'kit'\nname = 'x'\nheals = 30\n\
         [[item]]\nid = '{CAMP}/hut/kit'\nkind = 'kit'\nposition = [3.0, -1.0]\n"
    );
    let setting = endured_with("mended", &kit);
    let mut core = new_game(&setting);
    fetch(&mut core, &format!("{CAMP}/hut/kit"));
    // A day in the hut, which the needs leave a ceiling of 55 after, and then the use outside, in
    // the harm.
    wait(&mut core, DAY);
    go_outside(&mut core);
    core.command(Command::Use {
        item: item("hut/kit"),
    })
    .unwrap();
    assert_eq!(health(&core), 55);
    wait(&mut core, HOUR / 10);
    // 55 - 11.7, rounded up: nothing of the 30 above the ceiling is there to take.
    assert_eq!(health(&core), 44);
}

/// E5: a wait ends at the unit in which the health is gone.
#[test]
fn a_wait_is_cut_where_the_player_dies() {
    let mut core = new_game(&ENDURED);
    wait(&mut core, 0);
    wait(&mut core, LIFE - 1);
    let c = core.condition();
    assert_eq!(
        (c.health, c.dead, core.time()),
        (1, false, GameTime(LIFE - 1))
    );
    wait(&mut core, 1);
    let c = core.condition();
    assert_eq!((c.health, c.dead, core.time()), (0, true, GameTime(LIFE)));

    for longer in [LIFE, LIFE + 1, MOST_WAIT.0] {
        let mut core = new_game(&ENDURED);
        let now = GameTime(LIFE);
        assert_eq!(
            core.command(duration(longer)),
            Ok(vec![Event::TimePassed { now }])
        );
        assert!(core.condition().dead);
        let waited = PlayerFact::Waited {
            duration: GameTime(LIFE),
        };
        assert_eq!(kinds(&core)[1], waited);
    }
    // Longer than the longest wait is refused as before.
    let mut core = new_game(&ENDURED);
    let refused = core.command(duration(MOST_WAIT.0 + 1));
    assert_eq!(refused, Err(CommandError::WaitTooLong));
}

/// E5.
#[test]
fn a_dead_player_can_only_load() {
    let mut core = new_game(&ENDURED);
    fetch(&mut core, MASK);
    go_outside(&mut core);
    let before = core.save().unwrap();
    wait(&mut core, DAY);
    assert!(core.condition().dead);
    let dead = core.save().unwrap();

    let site = id("auth:/rim/lode/pebble-2/r0-3-3/yard");
    let market = id(&format!("{CAMP}/market"));
    let commands = [
        Command::Teleport { to: inside(&core) },
        duration(0),
        sleep(LEAST_SLEEP.0),
        Command::Take { item: id(LAMP) },
        Command::Drop { item: id(MASK) },
        Command::Use { item: id(MASK) },
        Command::ConsultNarrator { market },
        Command::UseAnomaly,
        Command::TakeOff,
        Command::Land { site },
    ];
    for command in commands {
        assert_eq!(
            core.command(command.clone()),
            Err(CommandError::Dead),
            "{command:?}"
        );
    }
    assert_eq!(core.throw(id(MASK), 0.0, 0.0), Err(CommandError::Dead));
    core.set_move_input([0.0, 1.0], 0.0);
    core.jump();
    core.set_flight_input(Input {
        thrust: [1.0; 3],
        turn: [0.0; 3],
        assistance: true,
    });
    assert_eq!(core.step(), Err(CommandError::Dead));
    assert_eq!(core.save().unwrap(), dead);
    assert_eq!(CommandError::Dead.to_string(), "the player is dead");

    // A load of the dead game is dead, and of the save before it is not.
    let mut again = loaded_in(&ENDURED, &dead);
    assert!(again.condition().dead);
    assert_eq!(again.step(), Err(CommandError::Dead));
    let mut earlier = loaded_in(&ENDURED, &before);
    assert!(!earlier.condition().dead);
    wait(&mut earlier, 1);
}

/// E5: what comes behind the wait of a sleep or of a take-off does not come.
#[test]
fn a_sleep_and_a_take_off_that_death_cuts_write_no_more() {
    let mut core = new_game(&ENDURED);
    let events = core.command(sleep(LEAST_SLEEP.0));
    assert_eq!(
        events,
        Ok(vec![Event::TimePassed {
            now: GameTime(LIFE)
        }])
    );
    assert_eq!(kinds(&core).len(), 2, "{:?}", kinds(&core));

    // Too little health left for the half hour of a take-off.
    let mut core = new_game(&ENDURED);
    let ship = core.ship().unwrap().unwrap().position;
    go(&mut core, ship);
    wait(&mut core, LIFE - HOUR / 4);
    let events = core.command(Command::TakeOff);
    assert_eq!(
        events,
        Ok(vec![Event::TimePassed {
            now: GameTime(LIFE)
        }])
    );
    assert!(core.condition().dead);
    let took_off = |kind: &PlayerFact| matches!(kind, PlayerFact::TookOff { .. });
    assert!(!kinds(&core).iter().any(took_off));
    assert!(core.ship().unwrap().unwrap().site.is_some());
    loaded_in(&ENDURED, &core.save().unwrap());
}

/// E5: death in a live step.
#[test]
fn the_step_in_which_the_player_dies_is_in_the_log() {
    let mut core = new_game(&ENDURED);
    wait(&mut core, LIFE - 100);
    let steps = 100u64.div_ceil(24);
    for _ in 0..steps {
        assert_eq!(core.step(), Ok(vec![]));
    }
    assert!(core.condition().dead);
    assert_eq!(core.step(), Err(CommandError::Dead));
    let [.., waited, moved] = core.facts() else {
        panic!("{:?}", core.facts());
    };
    let whole = PlayerFact::Waited {
        duration: GameTime(LIFE - 100 + steps * 24),
    };
    assert_eq!(*waited.kind(), FactKind::Player(whole));
    assert!(matches!(
        moved.kind(),
        FactKind::Player(PlayerFact::Moved { .. })
    ));
    let again = loaded_in(&ENDURED, &core.save().unwrap());
    assert!(again.condition().dead);
}

/// E5: an item in the air when the player dies stays there, and one that lands in that step
/// lands.
#[test]
fn a_throw_at_the_moment_of_death() {
    // How many steps the lamp flies.
    let thrown = |wait_for: u64| {
        let mut core = new_game(&ENDURED);
        go_outside(&mut core);
        take(&mut core, &id(LAMP));
        wait(&mut core, wait_for);
        core.throw(id(LAMP), 1.0, 0.7).unwrap();
        core
    };
    let mut probe = thrown(0);
    let flight = (1..1_000u64).find(|_| !probe.step().unwrap().is_empty());
    let flight = flight.expect("it lands");

    // It lands in the step in which the player dies.
    let mut core = thrown(LIFE - 24 * flight);
    for _ in 1..flight {
        assert_eq!(core.step(), Ok(vec![]));
    }
    assert!(!core.condition().dead);
    assert_eq!(core.step(), Ok(vec![Event::ItemLanded { item: id(LAMP) }]));
    assert!(core.condition().dead);
    let again = loaded_in(&ENDURED, &core.save().unwrap());
    assert!(!again.player().carried.contains(&id(LAMP)));
    let replayed = Core::replay(ENDURED.clone(), 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());

    // It is still in the air: no step takes it further, and the save has it carried.
    let mut core = thrown(LIFE - 24);
    assert_eq!(core.step(), Ok(vec![]));
    assert_eq!(core.step(), Err(CommandError::Dead));
    let again = loaded_in(&ENDURED, &core.save().unwrap());
    assert!(again.condition().dead);
    assert!(again.player().carried.contains(&id(LAMP)));

    // The mask is in the air in the step in which the player dies: the harm changes in that step,
    // and no `endured` is written for it.
    let masked = || {
        let mut core = new_game(&ENDURED);
        fetch(&mut core, MASK);
        go_outside(&mut core);
        core
    };
    let mut probe = masked();
    wait(&mut probe, DAY);
    let death = probe.time().0;
    let mut core = masked();
    wait(&mut core, death - 24);
    core.throw(id(MASK), 1.0, 0.7).unwrap();
    assert_eq!(core.step(), Ok(vec![]));
    let [_, temperature, radiation, toxins] = ON_PEBBLE;
    let with_the_mask = [0, temperature, radiation, toxins];
    assert_eq!((core.condition().dead, harms(&core)), (true, with_the_mask));
    loaded_in(&ENDURED, &core.save().unwrap());
}

/// E5: a consult that is open at the death can still get its answer, which changes a market, and
/// a new one is refused. An anomaly leads into a harm, and no dead player uses it.
#[test]
fn a_consult_and_an_anomaly_at_the_moment_of_death() {
    let gates = ["pebble", "pebble-2"].map(|body| format!("auth:/rim/lode/{body}/r0-1-1/gate"));
    let [here, there] = &gates;
    let records = [(here, there), (there, here)].map(|(from, to)| {
        format!(
            "[[site]]\nid = '{from}'\nname = 'Gate'\nkind = 'anomaly'\nposition = [0.5, 0.5]\n\
             leads_to = '{to}'\n"
        )
    });
    let setting = packs_and(
        "consult",
        &["v1", "v1-narrator", "v1-ship", "v1-endured"],
        &records.concat(),
    );
    let mut core = new_game(&setting);
    let gate = place_of(&core, &id(here));
    go(&mut core, gate);
    core.command(Command::UseAnomaly).unwrap();
    assert_eq!(harms(&core), ON_PEBBLE_2);
    core.command(Command::UseAnomaly).unwrap();
    assert_eq!(harms(&core), ON_PEBBLE);

    let market = id(&format!("{CAMP}/market"));
    go_outside(&mut core);
    let failing = r#"[{"reply": {"error": "no"}}]"#;
    let failing = FakeProvider::from_transcript(failing).unwrap();
    core.set_provider(Some(Box::new(failing)));
    let consult = Command::ConsultNarrator {
        market: market.clone(),
    };
    // A minute before the death: a consult is open for ten.
    let now = core.time().0;
    wait(&mut core, LIFE - now - HOUR / 60);
    core.command(consult.clone()).unwrap();
    wait(&mut core, DAY);
    assert!(core.condition().dead);
    assert_eq!(core.command(consult), Err(CommandError::Dead));
    assert_eq!(core.command(Command::UseAnomaly), Err(CommandError::Dead));
    let events = core.pump();
    assert!(
        matches!(events[..], [Event::DemandShifted { .. }]),
        "{events:?}"
    );
    let last = core.facts().last().unwrap();
    assert!(matches!(last.kind(), FactKind::Macro(_)), "{last:?}");
    assert!(core.condition().dead);
    loaded_in(&setting, &core.save().unwrap());
    let replayed = Core::replay(setting, 7, core.facts()).unwrap();
    assert_eq!(replayed.state_hash(), core.state_hash());
}

/// The save and the facts of this game, in which the `endured` with this number, from 0, leaves
/// one part of health and every harm of `pebble`: so any time after it kills.
fn doomed(core: &Core, nth: usize) -> (String, Vec<Fact>) {
    let is_endured = |kind: &str| kind.starts_with(r#"{"endured""#);
    let [oxygen, temperature, radiation, toxins] = ON_PEBBLE;
    let kind = format!(
        r#"{{"endured":{{"health":1,"oxygen":{oxygen},"temperature":{temperature},"radiation":{radiation},"toxins":{toxins}}}}}"#
    );
    let save = text(core);
    let mut facts = facts_of(&save);
    let found = facts
        .iter_mut()
        .filter(|(_, kind)| is_endured(kind))
        .nth(nth);
    found.expect("that many").1 = kind;
    let save = forged(&save, core.time().0, &facts);
    let mut seen = 0;
    let facts = core.facts().iter().map(|fact| {
        if let FactKind::Player(PlayerFact::Endured { .. }) = fact.kind() {
            seen += 1;
            if seen == nth + 1 {
                return Fact::by_player(fact.seq(), fact.time(), endured(1, ON_PEBBLE));
            }
        }
        fact.clone()
    });
    (save, facts.collect())
}

/// E5: what a load and a replay refuse of a dead player. Each game is as played, but for the
/// `endured` before the action, which leaves so little health that the time until the action
/// kills.
#[test]
fn a_load_and_a_replay_refuse_what_a_dead_player_does() {
    let extra = format!(
        "[[item_kind]]\nid = 'ration'\nname = 'x'\nfeeds = true\n\
         [[item]]\nid = '{CAMP}/ration'\nkind = 'ration'\nposition = [1.0, 1.0]\n"
    );
    // The ship's pack after the narrator's: of the two it gives the gravity that the ship can
    // lift off from.
    let packs = ["v1", "v1-narrator", "v1-ship", "v1-endured"];
    let setting = packs_and("refused", &packs, &extra);
    let ration = format!("{CAMP}/ration");
    let market = id(&format!("{CAMP}/market"));
    // Outside, with these items, and a unit of time later than the last `endured`.
    let start = |first: &[&str]| {
        let mut core = new_game(&setting);
        go_outside(&mut core);
        for item in first {
            fetch(&mut core, item);
        }
        wait(&mut core, 1);
        core
    };
    // Without a market, whose ticks an hour of waits would put into the log.
    let aboard = || {
        let mut core = new_game(&ENDURED);
        let ship = core.ship().unwrap().unwrap().position;
        go(&mut core, ship);
        core.command(Command::TakeOff).unwrap();
        core
    };

    let mut taken = start(&[]);
    take(&mut taken, &id(LAMP));
    let mut dropped = start(&[LAMP]);
    drop_of(&mut dropped, LAMP);
    let mut consulted = start(&[]);
    consulted.set_provider(Some(silent()));
    let consult = Command::ConsultNarrator {
        market: market.clone(),
    };
    consulted.command(consult).unwrap();
    let mut used = start(&[&ration]);
    used.command(Command::Use { item: id(&ration) }).unwrap();
    // Asleep in the hut, where nothing harms.
    let mut slept = new_game(&ENDURED);
    go_inside(&mut slept);
    slept.command(sleep(LEAST_SLEEP.0)).unwrap();
    let mut took_off = start(&[]);
    let ship = took_off.ship().unwrap().unwrap().position;
    go(&mut took_off, ship);
    took_off.command(Command::TakeOff).unwrap();
    let mut set_down = aboard();
    let site = id("auth:/rim/lode/pebble/r0-3-3/site-1");
    set_down.command(Command::Land { site }).unwrap();

    for (name, setting, core, nth) in [
        ("take", &setting, taken, 0),
        ("drop", &setting, dropped, 0),
        ("consult", &setting, consulted, 0),
        ("use", &setting, used, 0),
        // Its one `endured` before the sleep is that of the way into the hut, which took the
        // place of the first.
        ("sleep", &*ENDURED, slept, 0),
        ("take-off", &setting, took_off, 0),
        ("landing", &*ENDURED, set_down, 1),
    ] {
        let (save, facts) = doomed(&core, nth);
        let error = Core::load(setting.clone(), save.as_bytes()).err();
        let dead = CommandError::Dead.to_string();
        assert!(
            matches!(&error, Some(LoadError::Line { message, .. }) if *message == dead),
            "{name}: {error:?}"
        );
        let error = Core::replay(setting.clone(), 7, &facts).err();
        assert!(
            matches!(error, Some(ReplayError::Fact { .. })),
            "{name}: {error:?}"
        );
    }
}

/// E3: a load and a replay check what an `endured` says.
#[test]
fn a_load_and_a_replay_refuse_a_harm_that_no_world_has() {
    let save = text(&new_game(&ENDURED));
    let kind = |health: u64, [oxygen, temperature, radiation, toxins]: [u32; 4]| {
        format!(
            r#"{{"endured":{{"health":{health},"oxygen":{oxygen},"temperature":{temperature},"radiation":{radiation},"toxins":{toxins}}}}}"#
        )
    };
    let load = |time: u64, facts: &[(u64, String)]| {
        Core::load(ENDURED.clone(), forged(&save, time, facts).as_bytes()).map(drop)
    };
    let most = [120, 99_680, 99_999_999, 100];
    let full = 100 * HOUR;
    assert_eq!(load(0, &[(0, kind(1, most))]), Ok(()));
    assert_eq!(load(0, &[(0, kind(full, NONE))]), Ok(()));

    let mut refused = vec![(0, kind(full + 1, NONE), 0)];
    for k in 0..4 {
        let mut harm = most;
        harm[k] += 1;
        refused.push((0, kind(1, harm), 0));
    }
    // More than the needs leave after a day.
    refused.push((DAY, kind(56 * HOUR, NONE), 1));
    for (time, kind, seq) in refused {
        let mut facts = vec![(time, kind.clone())];
        if seq == 1 {
            facts.insert(0, (0, r#"{"waited":{"duration":5184000}}"#.to_owned()));
        }
        let message = CommandError::BadCondition.to_string();
        let found = load(time, &facts);
        assert!(
            matches!(&found, Err(LoadError::Line { message: found, .. }) if *found == message),
            "{kind}: {found:?}"
        );
    }
    let at_most = [
        (0, r#"{"waited":{"duration":5184000}}"#.to_owned()),
        (DAY, kind(55 * HOUR, NONE)),
    ];
    assert_eq!(load(DAY, &at_most), Ok(()));

    let replayed = |health, harm| {
        let fact = Fact::by_player(0, GameTime(0), endured(health, harm));
        Core::replay(ENDURED.clone(), 7, &[fact]).map(drop)
    };
    assert_eq!(replayed(1, most), Ok(()));
    assert_eq!(
        CommandError::BadCondition.to_string(),
        "no game has a condition like this"
    );
}

/// N6: an `endured` with no health left, which a death by a bite has, is taken by a load and a
/// replay, also where nothing harms the player, and leaves them dead.
#[test]
fn an_endured_with_no_health_left_loads_and_replays_and_leaves_the_player_dead() {
    let none = r#"{"endured":{"health":0,"oxygen":0,"temperature":0,"radiation":0,"toxins":0}}"#;
    let save = forged(&text(&new_game(&ENDURED)), 0, &[(0, none.to_owned())]);
    let (loaded, _) = Core::load(ENDURED.clone(), save.as_bytes()).unwrap();
    assert_eq!(text(&loaded), save);
    let replayed = Core::replay(ENDURED.clone(), 7, loaded.facts()).unwrap();
    for mut core in [loaded, replayed] {
        assert_eq!((health(&core), core.condition().dead), (0, true));
        assert_eq!(harms(&core), NONE);
        assert_eq!(core.step(), Err(CommandError::Dead));
        assert_eq!(core.command(duration(1)), Err(CommandError::Dead));
    }
}

/// E3: the values of an `endured` are taken from the log, not from the world of today.
#[test]
fn a_replay_takes_the_harm_from_the_log() {
    let mut core = new_game(&ENDURED);
    wait(&mut core, HOUR / 10);
    let setting = endured_with("milder", &environment(PEBBLE, [0.0, 0.0, 250.0, 0.0, 0.0]));
    let (mut again, _) = Core::load(setting.clone(), &core.save().unwrap()).unwrap();
    let replayed = Core::replay(setting, 7, core.facts()).unwrap();
    for game in [&again, &replayed] {
        assert_eq!(harms(game), ON_PEBBLE);
        assert_eq!(health(game), 89);
        assert_eq!(game.facts(), core.facts());
    }
    // The first wait in that setting writes its harm before the time passes.
    wait(&mut again, HOUR / 10);
    assert_eq!((harms(&again), health(&again)), ([120, 0, 0, 0], 77));
}

/// E5: a load and a replay take a move and a wait of a dead player, as the log before the last
/// `endured` need not have the harm that there was.
#[test]
fn a_load_takes_the_waits_before_the_last_endured_as_they_are() {
    let mut core = new_game(&ENDURED);
    // A take, behind which the first `endured` stays.
    let out = outside(&core);
    go(&mut core, out.clone());
    take(&mut core, &id(LAMP));
    go_inside(&mut core);
    wait(&mut core, DAY);
    go(&mut core, out);
    // In the log the day passes in the harm of the first `endured`, longer than the player would
    // live in it, and the move and the last `endured` come behind it.
    let endured = |kind: &&PlayerFact| matches!(kind, PlayerFact::Endured { .. });
    assert_eq!(kinds(&core).iter().filter(endured).count(), 2);
    let again = loaded_in(&ENDURED, &core.save().unwrap());
    assert_eq!((health(&again), harms(&again)), (55, ON_PEBBLE));
    let replayed = Core::replay(ENDURED.clone(), 7, core.facts()).unwrap();
    assert_eq!(replayed.facts(), core.facts());

    // A wait that starts after the death, in the save of a game that only moved.
    let mut walked = new_game(&ENDURED);
    go_inside(&mut walked);
    let save = text(&walked);
    let moved = facts_of(&save)
        .into_iter()
        .find(|(_, kind)| kind.starts_with(r#"{"moved""#));
    let [oxygen, temperature, radiation, toxins] = ON_PEBBLE;
    let doomed = format!(
        r#"{{"endured":{{"health":1,"oxygen":{oxygen},"temperature":{temperature},"radiation":{radiation},"toxins":{toxins}}}}}"#
    );
    let waited = r#"{"waited":{"duration":10}}"#.to_owned();
    let facts = [
        (0, doomed),
        (0, waited.clone()),
        (10, moved.expect("a move").1),
        (10, waited),
    ];
    let dead = loaded_in(&ENDURED, forged(&save, 20, &facts).as_bytes());
    assert!(dead.condition().dead);
}

/// E3: a save from before there were harms has no `endured`. The harm starts with the first step
/// or wait.
#[test]
fn a_save_without_an_endured_starts_in_the_harm_at_the_first_step_or_wait() {
    let save = text(&new_game(&ENDURED));
    let old = forged(&save, 0, &[]);
    let mut core = loaded_in(&ENDURED, old.as_bytes());
    assert_eq!((harms(&core), health(&core)), (NONE, 100));
    wait(&mut core, HOUR / 10);
    assert_eq!((harms(&core), health(&core)), (ON_PEBBLE, 89));

    let mut core = loaded_in(&ENDURED, old.as_bytes());
    core.step().unwrap();
    assert_eq!(harms(&core), ON_PEBBLE);
}

/// E3: an `endured` does not hold hunger, thirst or fatigue. A use and a sleep give them, and each
/// of these ends the tail that collapses.
#[test]
fn a_load_and_a_replay_give_the_needs_over_joined_waits() {
    let records = "[[item_kind]]\nid = 'ration'\nname = 'x'\nfeeds = true\n\
                 [[item_kind]]\nid = 'flask'\nname = 'x'\nwaters = true\n";
    let things = [
        ("ration", "ration-a"),
        ("ration", "ration-b"),
        ("flask", "flask-a"),
        ("flask", "flask-b"),
    ];
    let items = (1..).zip(things).map(|(x, (kind, name))| {
        format!("[[item]]\nid = '{CAMP}/hut/{name}'\nkind = '{kind}'\nposition = [{x}.0, -1.0]\n")
    });
    let setting = endured_with("needs", &(records.to_owned() + &items.collect::<String>()));
    let consume = |core: &mut Core, name: &str| {
        let item = item(&format!("hut/{name}"));
        core.command(Command::Use { item }).unwrap();
    };
    // In the hut: a wait, a sleep, a meal and a drink.
    let meet = |core: &mut Core, ration: &str, flask: &str| {
        wait(core, HOUR);
        core.command(sleep(LEAST_SLEEP.0)).unwrap();
        wait(core, HOUR);
        consume(core, ration);
        wait(core, 6 * HOUR);
        consume(core, flask);
        wait(core, 3 * HOUR);
    };
    let play = || {
        let mut core = new_game(&setting);
        for (_, name) in things {
            fetch(&mut core, &format!("{CAMP}/hut/{name}"));
        }
        meet(&mut core, "ration-a", "flask-a");
        for _ in 0..3 {
            go_outside(&mut core);
            wait(&mut core, HOUR / 10);
            go_inside(&mut core);
            wait(&mut core, HOUR);
        }
        meet(&mut core, "ration-b", "flask-b");
        core
    };
    let mut kept = play();
    // The crossings left one `endured` between the first drink and the second sleep.
    let seen = kinds(&kept);
    let at = |is: fn(&PlayerFact) -> bool| {
        let found = seen.iter().enumerate().filter(move |(_, kind)| is(kind));
        found.map(|(k, _)| k).collect::<Vec<_>>()
    };
    let used = at(|kind| matches!(kind, PlayerFact::Used { .. }));
    let slept = at(|kind| matches!(kind, PlayerFact::Slept));
    let endured = at(|kind| matches!(kind, PlayerFact::Endured { .. }));
    let between = endured.iter().filter(|&&k| used[1] < k && k < slept[1]);
    assert_eq!(between.count(), 1, "{seen:?}");
    let c = kept.condition();
    assert_eq!([c.hunger, c.thirst, c.fatigue], [12, 6, 41]);

    let mut again = loaded_in(&setting, &play().save().unwrap());
    let mut replayed = Core::replay(setting.clone(), 7, kept.facts()).unwrap();
    assert_eq!(again.condition(), kept.condition());
    assert_eq!(replayed.condition(), kept.condition());
    for core in [&mut kept, &mut again, &mut replayed] {
        wait(core, HOUR);
    }
    assert_eq!(again.condition(), kept.condition());
    assert_eq!(replayed.condition(), kept.condition());
}

/// The numbers of E1 written out again, for an environment whose values are drawn: what each harm
/// takes.
fn table([pressure, oxygen, temperature, radiation, toxicity]: [f64; 5]) -> [u32; 4] {
    let past = |x: f64| if x > 0.0 { x.ceil() as u32 } else { 0 };
    [
        past((10_000.0 - pressure * oxygen) * 120.0 / 10_000.0),
        past(230.0 - temperature) + past(temperature - 320.0),
        past(radiation * 1.0e5 - 1.0),
        past((toxicity - 0.5) * 200.0),
    ]
}

/// What a step of a history of exposure does.
#[derive(Clone, Copy, Debug)]
enum Exposed {
    /// Seconds.
    Wait(u64),
    /// Seconds, of 6 hours or more.
    Sleep(u64),
    Outside,
    Inside,
    /// Takes the item with this number, or drops it if the player carries it.
    Item(usize),
    /// Uses it, if the player carries it.
    Use(usize),
}

/// The things of a history, two that protect and three to use, each with what its use feeds,
/// waters and heals.
const THINGS: [(&str, bool, bool, u64); 5] = [
    (SUIT, false, false, 0),
    (MASK, false, false, 0),
    (
        "auth:/rim/lode/pebble/r0-3-3/site-1/hut/ration",
        true,
        false,
        0,
    ),
    (
        "auth:/rim/lode/pebble/r0-3-3/site-1/hut/flask",
        false,
        true,
        0,
    ),
    (
        "auth:/rim/lode/pebble/r0-3-3/site-1/hut/kit",
        false,
        false,
        30,
    ),
];

/// A test-only reference of E4 that steps through the time a second at a time: each second the
/// harm takes from the health, which is then held under the ceiling of D6. The second in which the
/// health runs out lasts only until it does (E5).
struct Reference {
    needs: Stepped,
    /// In 216,000ths of a point.
    left: u64,
    /// What `pebble` takes outside, unprotected.
    harm: [u32; 4],
    inside: bool,
    carried: [bool; 5],
    used: [bool; 5],
}

impl Reference {
    fn harms(&self) -> [u32; 4] {
        if self.inside || self.carried[0] {
            return NONE;
        }
        let mut harm = self.harm;
        if self.carried[1] {
            harm[0] = 0;
        }
        harm
    }

    /// Lets the seconds pass, or what of them the player lives.
    fn pass(&mut self, seconds: u64) {
        let rate: u64 = self.harms().iter().map(|&harm| u64::from(harm)).sum();
        for _ in 0..seconds {
            if self.left == 0 {
                return;
            }
            let units = if rate * 60 < self.left {
                60
            } else {
                self.left.div_ceil(rate)
            };
            self.needs.since = self.needs.since.map(|since| since + units);
            let ceiling = self.needs.ceiling() * HOUR;
            self.left = self.left.saturating_sub(rate * units).min(ceiling);
        }
    }

    fn mend(&mut self, which: [bool; 3], points: u64) {
        for k in 0..3 {
            if which[k] {
                self.needs.since[k] = 0;
            }
        }
        self.left = (self.left + points * HOUR).min(self.needs.ceiling() * HOUR);
    }

    fn act(&mut self, core: &mut Core, action: Exposed) {
        match action {
            Exposed::Wait(seconds) => {
                wait(core, seconds * 60);
                self.pass(seconds);
            }
            Exposed::Sleep(seconds) => {
                core.command(sleep(seconds * 60)).unwrap();
                self.pass(seconds);
                if self.left > 0 {
                    self.mend([false, false, true], 25);
                }
            }
            Exposed::Outside => {
                go_outside(core);
                self.inside = false;
            }
            Exposed::Inside => {
                go_inside(core);
                self.inside = true;
            }
            Exposed::Item(k) if !self.used[k] => {
                let (thing, ..) = THINGS[k];
                if self.carried[k] {
                    // Dropped in the hut, where the next take finds it.
                    go_inside(core);
                    drop_of(core, thing);
                } else {
                    fetch(core, thing);
                }
                self.carried[k] = !self.carried[k];
                self.inside = true;
            }
            Exposed::Use(k) if k >= 2 && self.carried[k] => {
                let (thing, feeds, waters, heals) = THINGS[k];
                core.command(Command::Use { item: id(thing) }).unwrap();
                self.mend([feeds, waters, false], heals);
                self.carried[k] = false;
                self.used[k] = true;
            }
            Exposed::Item(_) | Exposed::Use(_) => {}
        }
    }
}

fn any_exposed() -> impl Strategy<Value = Exposed> {
    prop_oneof![
        // Short waits, waits of hours and waits of days.
        3 => prop_oneof![0..=120u64, 0..=7_200u64, 0..=4 * 86_400u64].prop_map(Exposed::Wait),
        1 => (21_600..=86_400u64).prop_map(Exposed::Sleep),
        2 => Just(Exposed::Outside),
        2 => Just(Exposed::Inside),
        2 => (0..THINGS.len()).prop_map(Exposed::Item),
        1 => (2..THINGS.len()).prop_map(Exposed::Use),
    ]
}

/// Values of an environment of `pebble`: mild ones, harsh ones and any that there can be.
fn any_environment() -> impl Strategy<Value = [f64; 5]> {
    let mild = (
        0.0..=2.0e5,
        0.0..=1.0,
        225.0..=325.0,
        0.0..=4.0e-5,
        0.45..=0.52,
    );
    let any = (0.0..=1.0e9, 0.0..=1.0, 0.0..=1.0e5, 0.0..=1.0e3, 0.0..=1.0);
    prop_oneof![3 => mild, 1 => any].prop_map(|(a, b, c, d, e)| [a, b, c, d, e])
}

/// E4: a harm so slow that the ceiling falls faster than it takes for a day, and slower after
/// that. It then takes from what the first day left, not from full health.
#[test]
fn a_slow_harm_takes_from_what_the_needs_left() {
    // 1 point per hour.
    let slow = environment(PEBBLE, [101_325.0, 0.21, 288.0, 0.0, 0.501]);
    let mut core = new_game(&endured_with("slow", &slow));
    assert_eq!(harms(&core), [0, 0, 0, 1]);
    let mut reference = Reference {
        needs: Stepped {
            since: [0; 3],
            health: 100,
        },
        left: 100 * HOUR,
        harm: [0, 0, 0, 1],
        inside: false,
        carried: [false; 5],
        used: [false; 5],
    };
    reference.act(&mut core, Exposed::Wait(3 * 86_400));
    // Far less than the 28 that the harm alone would have left, and than the ceiling of 25.
    let left = u32::try_from(reference.left.div_ceil(HOUR)).unwrap();
    assert!(left < 10, "{left}");
    assert_eq!((health(&core), core.condition().ceiling), (left, 25));
    // Death comes within the hours that are left, and the wait ends there.
    wait(&mut core, DAY);
    let after = core.time().0 - 3 * DAY;
    assert!(core.condition().dead);
    assert!(after <= u64::from(left) * HOUR, "{after}");
    assert!(after > u64::from(left - 1) * HOUR, "{after}");
}

proptest! {
    /// A2 of Issue 286.
    #[test]
    fn the_condition_equals_that_of_a_reference_that_steps(
        values in any_environment(),
        history in vec(any_exposed(), 0..24),
    ) {
        let things = format!(
            "[[item_kind]]\nid = 'ration'\nname = 'x'\nfeeds = true\n\
             [[item_kind]]\nid = 'flask'\nname = 'x'\nwaters = true\n\
             [[item_kind]]\nid = 'kit'\nname = 'x'\nheals = 30\n\
             [[item]]\nid = '{CAMP}/hut/ration'\nkind = 'ration'\nposition = [3.0, -1.0]\n\
             [[item]]\nid = '{CAMP}/hut/flask'\nkind = 'flask'\nposition = [2.0, -2.0]\n\
             [[item]]\nid = '{CAMP}/hut/kit'\nkind = 'kit'\nposition = [3.0, -3.0]\n"
        );
        let setting = endured_with("reference", &(environment(PEBBLE, values) + &things));
        let mut core = new_game(&setting);
        let mut reference = Reference {
            needs: Stepped { since: [0; 3], health: 100 },
            left: 100 * HOUR,
            harm: table(values),
            inside: false,
            carried: [false; 5],
            used: [false; 5],
        };
        for action in history {
            if reference.left == 0 {
                break;
            }
            reference.act(&mut core, action);
            let c = core.condition();
            prop_assert_eq!(u64::from(c.health), reference.left.div_ceil(HOUR), "{:?}", action);
            prop_assert_eq!(c.dead, reference.left == 0, "{:?}", action);
            let ceiling = reference.needs.ceiling();
            prop_assert_eq!(u64::from(c.ceiling), ceiling, "{:?}", action);
            prop_assert_eq!(harms(&core), reference.harms(), "{:?}", action);
        }
        // Whatever happened, the save and the log give the same game again.
        let save = core.save().unwrap();
        let again = loaded_in(&setting, &save);
        prop_assert_eq!(again.condition(), core.condition());
        prop_assert_eq!(again.save().unwrap(), save);
        let replayed = Core::replay(setting, 7, core.facts()).unwrap();
        prop_assert_eq!(replayed.condition(), core.condition());
        prop_assert_eq!(replayed.facts(), core.facts());
    }

    /// One long wait and many short ones end the same, to the unit, and the log has one wait.
    #[test]
    fn many_waits_harm_as_much_as_one(
        values in any_environment(),
        waits in vec(prop_oneof![0..=60u64, 0..=HOUR, 0..=DAY], 1..12),
    ) {
        let setting = endured_with("split", &environment(PEBBLE, values));
        let (mut split, mut whole) = (new_game(&setting), new_game(&setting));
        let total: u64 = waits.iter().sum();
        for units in waits {
            if !split.condition().dead {
                wait(&mut split, units);
            }
        }
        wait(&mut whole, total);
        prop_assert_eq!(split.condition(), whole.condition());
        prop_assert_eq!(split.time(), whole.time());
        prop_assert_eq!(split.facts(), whole.facts());
        prop_assert!(whole.facts().len() <= 2);
    }
}
