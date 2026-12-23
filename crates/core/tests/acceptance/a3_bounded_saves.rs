//! A3: a player who visits many regions and touches nothing does not make the save grow,
//! with time passing between the visits and without.

use std::{collections::BTreeSet, path::Path};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::{FactKind, PlayerFact, Position},
    path_id::PathId,
    record::RecordType,
    region::Region,
    setting::Setting,
};

/// A new game of the demo setting in which the player went to `visits` regions, half of
/// them on one body and half on another, and looked at what is near. After each visit
/// `wait` passed, if there is one.
fn after_visits(visits: u32, wait: Option<GameTime>) -> Core {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let bodies = setting.records(RecordType::Body);
    let bodies = bodies.filter_map(|(id, _)| Some((id.to_owned(), setting.body(id)?)));
    let bodies: Vec<_> = bodies.take(2).collect();
    assert_eq!(bodies.len(), 2);

    let mut core = Core::new_game(setting.clone(), 7).unwrap_or_else(|e| panic!("{e}"));
    let mut regions: BTreeSet<PathId> = BTreeSet::new();
    let mut seen = 0;
    // The last visit is always to the same body.
    for visit in (0..visits).rev() {
        let (id, body) = &bodies[visit as usize % 2];
        let grid = body.region_grid;
        let region = Region {
            face: (visit % 6) as u8,
            i: visit * 7 % grid,
            j: visit * 11 % grid,
        };
        let to = Position {
            body: id.parse().unwrap(),
            coordinates: region.direction(grid, [0.5, 0.5]).map(|x| x * body.radius),
        };
        regions.insert(core.region(&to).unwrap());
        core.command(Command::Teleport { to }).unwrap();
        let near = core.nearby(2_000.0).unwrap();
        seen += near.len();
        if let Some(first) = near.first() {
            assert_eq!(core.entity(&first.id).unwrap().as_ref(), Some(first));
        }
        if let Some(duration) = wait {
            core.command(Command::Wait { duration }).unwrap();
        }
    }
    assert_eq!(regions.len(), visits as usize);
    // Not only empty land.
    assert!(visits < 1_000 || seen > 1_000, "{seen}");
    core
}

/// The text with each number that is not in a string replaced by `#`, and the numbers.
fn numbers(text: &str) -> (String, Vec<&str>) {
    let (mut rest, mut numbers) = (String::new(), Vec::new());
    let (mut at, mut in_string) = (0, false);
    while let Some(c) = text[at..].chars().next() {
        let mut length = c.len_utf8();
        if !in_string && (c == '-' || c.is_ascii_digit()) {
            let more = |c: char| c.is_ascii_digit() || "+-.eE".contains(c);
            length = text[at..].find(|c| !more(c)).unwrap_or(text.len() - at);
            numbers.push(&text[at..at + length]);
            rest.push('#');
        } else {
            in_string ^= c == '"';
            assert_ne!(c, '\\', "an escape, which this does not read");
            rest.push(c);
        }
        at += length;
    }
    (rest, numbers)
}

/// The numbers that a visit changes: where the player is, the time, and the times, places
/// and durations of the moves and waits.
fn of_visits(core: &Core) -> Vec<f64> {
    let time = |time: GameTime| time.0 as f64;
    let mut all = core.player().position.coordinates.to_vec();
    all.push(time(core.time()));
    for fact in core.facts() {
        all.push(time(fact.time()));
        match fact.kind() {
            FactKind::Player(PlayerFact::Moved { to }) => all.extend(to.coordinates),
            FactKind::Player(PlayerFact::Waited { duration }) => all.push(time(*duration)),
            other => panic!("nobody did this: {other:?}"),
        }
    }
    all
}

/// Checks that the saves of the two games are the same but for the numbers that a visit
/// changes. So they have the same lines, the same entities, the same number of facts of
/// each kind, and their lengths differ by the digits of those numbers and no more.
fn assert_as_large(few: &Core, many: &Core) {
    let saves = [few, many].map(|core| String::from_utf8(core.save().unwrap()).unwrap());
    let [few_lines, many_lines] = saves.each_ref().map(|save| save.lines().count());
    assert_eq!(few_lines, many_lines);
    let [(few_rest, few_numbers), (many_rest, many_numbers)] =
        saves.each_ref().map(|save| numbers(save));
    assert_eq!(few_rest, many_rest);
    let (of_few, of_many) = (of_visits(few), of_visits(many));
    for (a, b) in few_numbers.iter().zip(&many_numbers) {
        let expected =
            of_few.contains(&a.parse().unwrap()) && of_many.contains(&b.parse().unwrap());
        assert!(a == b || expected, "{a} became {b}");
    }
}

#[test]
fn visiting_a_thousand_regions_does_not_grow_the_save() {
    assert_as_large(&after_visits(1, None), &after_visits(1_000, None));
}

/// The waits are 1,000 time units together, far less than a game hour, so that nothing
/// happens in the universe that would be part of its history.
#[test]
fn visiting_a_thousand_regions_with_waits_does_not_grow_the_save() {
    let wait = Some(GameTime(1));
    assert_as_large(&after_visits(2, wait), &after_visits(1_000, wait));
}
