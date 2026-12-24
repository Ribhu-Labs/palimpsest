//! A6: after a wait, a resident is where their schedule puts them, and the core did not step
//! through the hours in between. Where the schedule puts them is worked out here from what the
//! generators give and from where the star is. How they get from home to work is not looked at:
//! nobody is checked within an hour of the start or the end of their shift.

use std::path::Path;

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::{Cause, FactKind, PlayerFact},
    generators::{Building, Content, GeneratorSet, Params, Resident, Site, SiteKind},
    lookup::Entity,
    path_id::{Layer, PathId},
    region::Region,
    setting::Setting,
    sky,
};

const SEED: u64 = 7;

/// 7 days and 3 hours. Not a time that is noon or midnight at the settlement: a star that goes
/// the wrong way round would give the same hour there.
const WAIT: GameTime = GameTime(7 * GameTime::DAY.0 + 3 * 3_600 * GameTime::SECOND.0);

struct Settlement {
    site: Site,
    buildings: Vec<Building>,
    residents: Vec<Resident>,
}

/// The generated settlements of a body. One region of each face after the other, because those
/// of one row can all have the same local hour.
fn settlements(setting: &Setting, body: &PathId) -> impl Iterator<Item = Settlement> {
    let grid = setting.body(body.as_str()).unwrap().region_grid.get();
    let regions = (0..grid).flat_map(move |i| {
        let of_each_face = move |j| (0..6).map(move |face| Region { face, i, j });
        (0..grid).flat_map(of_each_face)
    });
    regions.flat_map(move |region| {
        let set = GeneratorSet::standard();
        let sites = setting.sites(&set, SEED, body, region).unwrap().unwrap();
        let settled = |s: &Site| s.id.layer() == Layer::Gen && s.kind == SiteKind::Settlement;
        let sites = sites.into_iter().filter(settled);
        sites.map(|site| of_site(setting, site)).collect::<Vec<_>>()
    })
}

/// What the generators put in a settlement, and who lives there.
fn of_site(setting: &Setting, site: Site) -> Settlement {
    let (set, params) = (GeneratorSet::standard(), setting.generator_params());
    let of_site = Params::Site {
        kind: site.kind,
        params: params.site.clone(),
    };
    let made = set.generate(SEED, &site.id, &of_site).unwrap();
    let Content::Site(buildings) = made else {
        panic!("{made:?}");
    };
    let of_resident = Params::Resident {
        buildings: buildings.iter().map(|b| (b.id.clone(), b.kind)).collect(),
        params: params.resident.clone(),
    };
    let made = set.generate(SEED, &site.id, &of_resident).unwrap();
    let Content::Resident(residents) = made else {
        panic!("{made:?}");
    };
    Settlement {
        site,
        buildings,
        residents,
    }
}

/// The hour of the day at a place on `body`, from 0 to 24: 12 when it is on the same meridian
/// as the star. `up` is the direction of the place from the centre of the body.
fn local_hour(setting: &Setting, body: &PathId, up: [f64; 3], time: GameTime) -> f64 {
    // The star is where the frame of the system starts.
    let from_star = sky::position(setting, body, time).unwrap().position;
    let axes = sky::orientation(setting, body, time).unwrap();
    let to_star = axes.map(|axis| -(0..3).map(|k| axis[k] * from_star[k]).sum::<f64>());
    let longitude = |way: [f64; 3]| way[1].atan2(way[0]).to_degrees();
    (12.0 + (longitude(up) - longitude(to_star)) / 15.0).rem_euclid(24.0)
}

/// The building that the schedule of a resident has them in at a local hour. `None` within an
/// hour of the start or the end of their shift.
fn scheduled(resident: &Resident, hour: f64) -> Option<&PathId> {
    let since_start = (hour - f64::from(resident.shift_start)).rem_euclid(24.0);
    let length = f64::from(resident.shift_length);
    if (1.0..=length - 1.0).contains(&since_start) {
        Some(&resident.work)
    } else if (length + 1.0..=23.0).contains(&since_start) {
        Some(&resident.home)
    } else {
        None
    }
}

fn entity(core: &Core, id: &PathId) -> Entity {
    core.entity(id).unwrap().unwrap_or_else(|| panic!("{id}"))
}

/// Checks that a resident is in this building.
fn assert_in(core: &Core, settlement: &Settlement, resident: &Resident, building: &PathId) {
    let found = entity(core, &resident.id);
    assert_eq!(found.parent, *building, "{}", resident.id);
    let middle = entity(core, building).position;
    assert_eq!(found.position.body, middle.body);
    let [x, y, z] = [0, 1, 2].map(|k| found.position.coordinates[k] - middle.coordinates[k]);
    let mut buildings = settlement.buildings.iter();
    let [width, depth] = buildings.find(|b| b.id == *building).unwrap().footprint;
    let off = (x * x + y * y + z * z).sqrt();
    let corner = width.hypot(depth) / 2.0;
    assert!(off <= corner, "{} is {off} m from its middle", resident.id);
}

#[test]
fn after_a_wait_a_resident_is_where_the_schedule_says_and_no_hour_was_stepped() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let setting = Setting::load(&root.join("settings/demo/setting.toml"));
    let setting = setting.unwrap_or_else(|e| panic!("{e}"));
    let mut core = Core::new_game(setting.clone(), SEED).unwrap_or_else(|e| panic!("{e}"));
    let body = core.player().position.body.clone();
    let (before, after) = (core.time(), GameTime(core.time().0 + WAIT.0));

    // One where the schedules have somebody at work after the wait, somebody at home, and
    // somebody in another building than before it.
    let at = |settlement: &Settlement, time| -> Vec<Option<PathId>> {
        let hour = local_hour(&setting, &body, settlement.site.direction, time);
        let residents = settlement.residents.iter();
        residents.map(|r| scheduled(r, hour).cloned()).collect()
    };
    let (settlement, was, is) = settlements(&setting, &body)
        .take(1_000)
        .map(|settlement| {
            let [was, is] = [before, after].map(|time| at(&settlement, time));
            (settlement, was, is)
        })
        .find(|(settlement, was, is)| {
            let residents = || settlement.residents.iter().zip(is);
            let moves =
                |(was, is): (&Option<_>, &Option<_>)| was.is_some() && is.is_some() && was != is;
            residents().any(|(r, is)| is.as_ref() == Some(&r.work))
                && residents().any(|(r, is)| is.as_ref() == Some(&r.home))
                && was.iter().zip(is).any(moves)
        })
        .expect("one of the first 1,000 settlements has all three");

    for (resident, building) in settlement.residents.iter().zip(&was) {
        if let Some(building) = building {
            assert_in(&core, &settlement, resident, building);
        }
    }
    let facts = core.facts().len();
    let evaluations = core.schedule_evaluations();
    core.command(Command::Wait { duration: WAIT }).unwrap();
    assert_eq!(core.schedule_evaluations(), evaluations);
    assert_eq!(core.time(), after);

    for (resident, building) in settlement.residents.iter().zip(&is) {
        if let Some(building) = building {
            assert_in(&core, &settlement, resident, building);
        }
    }
    assert!(core.schedule_evaluations() > evaluations);

    // Macro state can add facts of its own in a wait. The player has one, and nobody who
    // lives there is in any.
    let added = &core.facts()[facts..];
    let of_player = added.iter().filter(|fact| *fact.cause() == Cause::Player);
    let of_player: Vec<_> = of_player.map(|fact| fact.kind()).collect();
    let waited = FactKind::Player(PlayerFact::Waited { duration: WAIT });
    assert_eq!(of_player, [&waited]);
    for resident in &settlement.residents {
        let named = |fact| format!("{fact:?}").contains(resident.id.as_str());
        assert!(!added.iter().any(named), "{}", resident.id);
    }
}
