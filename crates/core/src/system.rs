//! Every body of a game through one view, whoever made it, and the queries about the bodies
//! (`docs/adr/0005-core-api-facts-and-state.md`, D12).

use std::{cell::RefCell, num::NonZeroU32, rc::Rc};

use toml::Value;

use crate::{
    celestial::{Orbit, Rotation},
    command::Core,
    environment::Environment,
    galaxy_map::designation,
    generators::{
        self, BodyKind, Cell, Content, GenerateError, GeneratorSet, Params, RegionParams,
        SystemBody,
    },
    life::harm_of,
    lookup::{LookupError, World},
    path_id::{InvalidPathId, Layer, PathId},
    record::RecordType,
    setting::{Record, Setting},
    sky::{self, InSky, SkyError},
};

/// What the core needs of a body. A field is `None` if the body has no value of use for it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Body {
    pub id: PathId,
    /// That of its record, or the catalogue designation of a generated one.
    pub name: String,
    pub kind: BodyKind,
    /// The reference radius.
    pub radius: Option<f64>,
    /// Each of the six faces has this many regions along each side.
    pub region_grid: Option<NonZeroU32>,
    /// The gravitational parameter, in m^3/s^2.
    pub gm: Option<f64>,
    pub rotation: Option<Rotation>,
    /// The orbit around the parent, and the `gm` of that.
    pub orbit: Option<(Orbit, f64)>,
    /// The body that this one goes round.
    pub parent: Option<PathId>,
}

/// The parent and the orbit of a body, as [`Body`] has them.
pub(crate) type Course = (Option<PathId>, Option<(Orbit, f64)>);

/// The bodies of one game: those of the packs, and those of the generated systems of its realms
/// (`docs/adr/0019-generated-systems.md`, D16).
#[derive(Clone, Copy)]
pub(crate) struct Bodies<'a> {
    setting: &'a Setting,
    /// The game that makes the generated ones. Without it there are only those of the packs.
    world: Option<&'a World<'a>>,
}

/// The bodies of the generated system that was made last. A [`World`] keeps them until it makes
/// another system or is gone: nothing is stored. A call that builds a second `World` makes them
/// again.
#[derive(Default)]
pub(crate) struct Made(RefCell<Option<(PathId, Rc<[SystemBody]>)>>);

/// The bodies of a generated system, and which of them one is.
type AmongMade = (Rc<[SystemBody]>, usize);

impl<'a> Bodies<'a> {
    /// The bodies of the packs alone.
    pub fn authored(setting: &'a Setting) -> Self {
        Self {
            setting,
            world: None,
        }
    }

    /// The body with this ID. An error of a generator is not the lack of one.
    pub fn find(self, id: &PathId) -> Result<Option<Body>, GenerateError> {
        if let Some(record) = self.setting.record(RecordType::Body, id.as_str()) {
            return Ok(Some(self.of_record(id.clone(), record)));
        }
        let found = self.generated(id)?;
        Ok(found.map(|(bodies, at)| of_made(&bodies, &bodies[at])))
    }

    /// [`Bodies::find`] for those who ask for no error: a generator that fails gives no body.
    pub fn get(self, id: &PathId) -> Option<Body> {
        self.find(id).ok().flatten()
    }

    /// What the generators need of a body, if it has regions. Of a body of a pack, this and
    /// [`Bodies::gm`] read no more than that: a live step asks for them several times.
    pub fn try_shape(self, id: &PathId) -> Result<Option<generators::Body>, GenerateError> {
        if let Some(shape) = self.setting.body(id.as_str()) {
            return Ok(Some(shape));
        }
        let found = self.generated(id)?;
        Ok(found.and_then(|(bodies, at)| {
            Some(generators::Body {
                radius: bodies[at].radius,
                region_grid: bodies[at].region_grid?,
            })
        }))
    }

    /// The radius of a body, with or without regions, and `None` if there is no such body. Of a
    /// body with regions it reads no more than [`Bodies::try_shape`].
    pub fn radius(self, id: &PathId) -> Result<Option<f64>, GenerateError> {
        if let Some(shape) = self.try_shape(id)? {
            return Ok(Some(shape.radius));
        }
        Ok(self.find(id)?.and_then(|body| body.radius))
    }

    /// [`Bodies::try_shape`], as [`Bodies::get`] is [`Bodies::find`].
    pub fn shape(self, id: &PathId) -> Option<generators::Body> {
        self.try_shape(id).ok().flatten()
    }

    pub fn gm(self, id: &PathId) -> Option<f64> {
        match self.setting.record(RecordType::Body, id.as_str()) {
            Some(record) => record.float("gm"),
            None => self.one(id, |_, body| body.gm),
        }
    }

    /// The rotation of a body, which it may not have. `None` if there is no such body. This,
    /// [`Bodies::orbit`] and [`Bodies::members`] are all that [`sky`] asks for besides the
    /// shape: the client asks for the sky in every frame.
    pub fn rotation(self, id: &PathId) -> Option<Option<Rotation>> {
        match self.setting.record(RecordType::Body, id.as_str()) {
            Some(record) => Some(self.setting.rotation(record)),
            None => self.one(id, |_, body| Some(body.rotation)),
        }
    }

    /// `None` if there is no such body.
    pub fn orbit(self, id: &PathId) -> Option<Course> {
        match self.setting.record(RecordType::Body, id.as_str()) {
            Some(record) => Some((parent(record), self.setting.orbit(record))),
            None => self.one(id, course),
        }
    }

    pub fn environment(self, id: &PathId) -> Option<Environment> {
        let authored = self.setting.environment(id.as_str());
        authored.or_else(|| self.one(id, |_, body| body.environment))
    }

    /// The chances of the generator `region` on the body with this ID: on a generated one those
    /// that its environment leaves of the setting's, and on any other those of the setting.
    pub fn region_chances(self, id: &PathId) -> Result<RegionParams, GenerateError> {
        let chances = &self.setting.generator_params().region;
        let found = self.generated(id)?;
        Ok(found.map_or_else(
            || chances.clone(),
            |(bodies, at)| settled(chances, &bodies[at].environment),
        ))
    }

    /// The environment of a body that can have wildlife: one with regions, so that it has
    /// ground, and with an environment. An error of a generator is not the lack of one.
    pub fn habitat(self, id: &PathId) -> Result<Option<Environment>, GenerateError> {
        if self.try_shape(id)?.is_none() {
            return Ok(None);
        }
        // The view keeps the system that it has just made, so no error of a generator is lost here.
        Ok(self.environment(id))
    }

    /// The bodies directly under the system with this ID, in the order of their IDs.
    pub fn of_system(self, system: &PathId) -> Vec<Body> {
        if let Ok(Some(bodies)) = self.made(system) {
            let mut found: Vec<_> = bodies.iter().map(|body| of_made(&bodies, body)).collect();
            found.sort_by(|a, b| a.id.cmp(&b.id));
            return found;
        }
        let own = self.records_of(system);
        own.map(|(id, record)| self.of_record(id, record)).collect()
    }

    /// Of each body of [`Bodies::of_system`]: its ID, whether it has a parent, and its radius.
    pub fn members(self, system: &PathId) -> Vec<(PathId, bool, Option<f64>)> {
        if let Ok(Some(bodies)) = self.made(system) {
            let member =
                |body: &SystemBody| (body.id.clone(), body.parent.is_some(), Some(body.radius));
            let mut found: Vec<_> = bodies.iter().map(member).collect();
            found.sort_by(|a, b| a.0.cmp(&b.0));
            return found;
        }
        let own = self.records_of(system);
        let member = |(id, record): (PathId, &Record)| {
            (id, parent(record).is_some(), record.float("radius"))
        };
        own.map(member).collect()
    }

    fn records_of(self, system: &PathId) -> impl Iterator<Item = (PathId, &'a Record)> {
        let records = self.setting.records(RecordType::Body);
        let ids = records.filter_map(|(id, record)| Some((id.parse::<PathId>().ok()?, record)));
        ids.filter(move |(id, _)| system_of(id).as_ref() == Some(system))
    }

    /// The place of the generated system with this ID in the frame of its realm, in metres, if
    /// the game has one there.
    pub fn position(self, system: &PathId) -> Result<Option<[f64; 3]>, GenerateError> {
        self.cell(system)
            .map_or(Ok(None), |cell| self.place_of(cell))
    }

    /// The place that `galaxy` gives the cell of the path `<realm>/<slot>`, whoever made the
    /// system there.
    pub fn cell_position(self, path: &str) -> Result<Option<[f64; 3]>, GenerateError> {
        self.setting
            .cell_at(path)
            .map_or(Ok(None), |cell| self.place_of(cell))
    }

    fn place_of(
        self,
        (realm, grid, cell): (PathId, NonZeroU32, Cell),
    ) -> Result<Option<[f64; 3]>, GenerateError> {
        let Some(world) = self.world else {
            return Ok(None);
        };
        let params = Params::Galaxy {
            grid,
            cell,
            params: self.setting.generator_params().galaxy.clone(),
        };
        // The parent is the realm that the pack has: the seed takes its layer too.
        let made = world.generators.generate(world.seed, &realm, &params)?;
        let Content::Galaxy(made) = made else {
            unreachable!("the galaxy generator makes a system");
        };
        Ok(Some(made.position))
    }

    /// The ID of the body at this path: that of a pack if a pack has a body there, or else the ID
    /// that a generated body would have there, whether the game has one or not.
    pub fn id_at(self, path: &str) -> Result<PathId, InvalidPathId> {
        match PathId::new(Layer::Auth, path) {
            Ok(id) if self.setting.record(RecordType::Body, id.as_str()).is_some() => Ok(id),
            _ => PathId::new(Layer::Gen, path),
        }
    }

    fn of_record(self, id: PathId, record: &Record) -> Body {
        let text = |field| record.get(field).and_then(Value::as_str);
        Body {
            id,
            name: text("name")
                .expect("checked when the setting loaded")
                .to_owned(),
            kind: text("kind")
                .and_then(BodyKind::from_name)
                .expect("checked when the setting loaded"),
            radius: record.float("radius"),
            region_grid: record.integer("region_grid").and_then(NonZeroU32::new),
            gm: record.float("gm"),
            rotation: self.setting.rotation(record),
            orbit: self.setting.orbit(record),
            parent: parent(record),
        }
    }

    /// The realm, its grid and the cell of the generated system with this ID, if the game has
    /// one there: the realm has the cell, and no pack has a system at its path.
    fn cell(self, system: &PathId) -> Option<(PathId, NonZeroU32, Cell)> {
        if system.layer() != Layer::Gen {
            return None;
        }
        let (realm, grid, cell) = self.setting.cell_at(system.path())?;
        // An authored system is whole, and takes the place of the generated one.
        let authored = format!("auth:/{}", system.path());
        let replaced = self.setting.record(RecordType::System, &authored);
        replaced.is_none().then_some((realm, grid, cell))
    }

    /// The bodies of the generated system with this ID, or `None` if the game has none there.
    fn made(self, system: &PathId) -> Result<Option<Rc<[SystemBody]>>, GenerateError> {
        let Some(world) = self.world else {
            return Ok(None);
        };
        if let Some((id, bodies)) = &*world.made.0.borrow()
            && id == system
        {
            return Ok(Some(bodies.clone()));
        }
        if self.cell(system).is_none() {
            return Ok(None);
        }
        let params = Params::System {
            params: self.setting.generator_params().system.clone(),
        };
        let made = world.generators.generate(world.seed, system, &params)?;
        let Content::System(bodies) = made else {
            unreachable!("the system generator makes bodies");
        };
        let bodies: Rc<[SystemBody]> = bodies.into();
        world.made.0.replace(Some((system.clone(), bodies.clone())));
        Ok(Some(bodies))
    }

    /// The generated body with this ID, if the game has it.
    fn generated(self, id: &PathId) -> Result<Option<AmongMade>, GenerateError> {
        // The bodies of packs are in the auth layer, so they cost nothing here.
        if id.layer() != Layer::Gen {
            return Ok(None);
        }
        let Some(system) = system_of(id) else {
            return Ok(None);
        };
        let Some(bodies) = self.made(&system)? else {
            return Ok(None);
        };
        let at = bodies.iter().position(|body| body.id == *id);
        Ok(at.map(|at| (bodies, at)))
    }

    /// What `of` takes from the generated body with this ID, if the game has it.
    fn one<T>(self, id: &PathId, of: impl FnOnce(&[SystemBody], &SystemBody) -> T) -> Option<T> {
        let (bodies, at) = self.generated(id).ok().flatten()?;
        Some(of(&bodies, &bodies[at]))
    }
}

/// On a generated body nobody settles where the environment takes this much health in an hour
/// from somebody whom nothing protects.
const UNLIVABLE: u32 = 500;

/// The chances of the generator `region` on a generated body with this environment: of `chances`,
/// the settlements lose more the more the environment harms, and what they lose goes to ruins
/// (`docs/adr/0019-generated-systems.md`, D21).
fn settled(chances: &RegionParams, environment: &Environment) -> RegionParams {
    let harm: u32 = harm_of(environment).iter().sum();
    let share = f64::from(UNLIVABLE.saturating_sub(harm)) / f64::from(UNLIVABLE);
    let settlement = chances.settlement * share;
    let ruin = chances.ruin + (chances.settlement - settlement);
    RegionParams {
        settlement,
        // At most 1: the two of the setting can add up to a little more, for rounding.
        ruin: if ruin > 1.0 { 1.0 } else { ruin },
        ..chances.clone()
    }
}

/// The body that this one goes round.
fn parent(record: &Record) -> Option<PathId> {
    record.get("parent").and_then(Value::as_str)?.parse().ok()
}

/// The parent and the orbit of a generated body, whose parent is in the same system.
fn course(bodies: &[SystemBody], body: &SystemBody) -> Course {
    let parent = |id: &PathId| bodies.iter().find(|other| other.id == *id);
    let gm = body
        .parent
        .as_ref()
        .and_then(parent)
        .map(|parent| parent.gm);
    (body.parent.clone(), body.orbit.zip(gm))
}

fn of_made(bodies: &[SystemBody], body: &SystemBody) -> Body {
    let (parent, orbit) = course(bodies, body);
    Body {
        id: body.id.clone(),
        name: designation(&body.id),
        kind: body.kind,
        radius: Some(body.radius),
        region_grid: body.region_grid,
        gm: Some(body.gm),
        rotation: Some(body.rotation),
        orbit,
        parent,
    }
}

/// The ID of the system that the body with this ID is in.
pub(crate) fn system_of(body: &PathId) -> Option<PathId> {
    body.as_str().rsplit_once('/')?.0.parse().ok()
}

impl Setting {
    /// [`Setting::body`] for any body of a game of this seed, a generated one too. The editors'
    /// preview asks this; a game has it in [`Core::body`].
    pub fn body_in_game(
        &self,
        generators: &GeneratorSet,
        world_seed: u64,
        id: &PathId,
    ) -> Result<Option<generators::Body>, GenerateError> {
        World::new(self, generators, world_seed)
            .bodies()
            .try_shape(id)
    }

    /// [`Setting::habitat`] for any body of a game of this seed, a generated one too. The
    /// editors' preview asks this.
    pub fn habitat_in_game(
        &self,
        generators: &GeneratorSet,
        world_seed: u64,
        id: &PathId,
    ) -> Result<Option<Environment>, GenerateError> {
        World::new(self, generators, world_seed)
            .bodies()
            .habitat(id)
    }

    /// The chances with which a game of this seed runs the generator `region` on the body with
    /// this ID. The editors' preview asks this.
    pub fn region_chances_in_game(
        &self,
        generators: &GeneratorSet,
        world_seed: u64,
        id: &PathId,
    ) -> Result<RegionParams, GenerateError> {
        World::new(self, generators, world_seed)
            .bodies()
            .region_chances(id)
    }
}

impl World<'_> {
    pub(crate) fn bodies(&self) -> Bodies<'_> {
        Bodies {
            setting: self.setting,
            world: Some(self),
        }
    }
}

impl Core {
    /// Every other body of the system as the player sees it now. This has the generated bodies
    /// too, which [`sky::sky`] does not know.
    pub fn sky(&self) -> Result<Vec<InSky>, SkyError> {
        let (world, here) = (self.world(), &self.player().position);
        sky::sky_of(world.bodies(), here, self.time(), self.state().aboard())
    }

    /// The body with this ID, if the game has it. `None` too for a generated body where the
    /// generator fails.
    pub fn body(&self, id: &PathId) -> Option<Body> {
        self.world().bodies().get(id)
    }

    /// The bodies of the system with this ID, in the order of their IDs. Empty if the game has
    /// no body there, and for a generated system where the generator fails.
    pub fn system(&self, id: &PathId) -> Vec<Body> {
        self.world().bodies().of_system(id)
    }

    /// The place of the generated system with this ID in the frame of its realm, in metres.
    /// `None` for anything else, a system of a pack too (ADR 0019, D17).
    pub fn system_position(&self, id: &PathId) -> Result<Option<[f64; 3]>, LookupError> {
        Ok(self.world().bodies().position(id)?)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const CHANCES: RegionParams = RegionParams {
        settlement: 0.2,
        ruin: 0.4,
        cave: 0.3,
        wild: 0.1,
    };
    const CALM: Environment = Environment {
        pressure: 100_000.0,
        oxygen: 0.2,
        temperature: 290.0,
        radiation: 0.0,
        toxicity: 0.0,
    };

    /// What each environment takes in an hour is worked out by hand from ADR 0022, E1.
    #[test]
    fn settlements_lose_a_500th_of_their_chance_for_each_point_of_harm_and_ruins_take_it() {
        let hot = |temperature| Environment {
            temperature,
            ..CALM
        };
        let airless = Environment {
            pressure: 0.0,
            ..CALM
        };
        let cases = [
            ("nothing harms", CALM, 0),
            ("no air: 120", airless, 120),
            ("130 K: 100", hot(130.0), 100),
            ("370 K: 50", hot(370.0), 50),
            (
                "radiation: 200",
                Environment {
                    radiation: 2.005e-3,
                    ..CALM
                },
                200,
            ),
            (
                "toxins: 100",
                Environment {
                    toxicity: 1.0,
                    ..CALM
                },
                100,
            ),
            (
                "no air at 370 K: 170",
                Environment {
                    temperature: 370.0,
                    ..airless
                },
                170,
            ),
            ("819 K: 499", hot(819.0), 499),
            ("820 K: 500", hot(820.0), 500),
            ("2000 K: more", hot(2_000.0), 500),
        ];
        for (name, environment, harm) in cases {
            let found = settled(&CHANCES, &environment);
            let settlement = 0.2 * f64::from(500 - harm) / 500.0;
            assert!(
                (found.settlement - settlement).abs() < 1e-12,
                "{name}: {found:?}"
            );
            assert!(
                (found.ruin - (0.6 - settlement)).abs() < 1e-12,
                "{name}: {found:?}"
            );
            assert_eq!((found.cave, found.wild), (0.3, 0.1), "{name}");
        }
        // Exactly, so that no site of such a body is another than with the setting's chances.
        assert_eq!(settled(&CHANCES, &CALM), CHANCES);
    }

    /// The setting's chances can add up to a little more than 1, and `region` takes no chance
    /// above 1.
    #[test]
    fn the_generator_takes_the_chances_of_a_deadly_body_when_those_of_the_setting_are_full() {
        let full = RegionParams {
            settlement: 0.5,
            ruin: 0.5 + 5e-10,
            cave: 0.0,
            wild: 0.0,
        };
        let deadly = Environment {
            temperature: 2_000.0,
            ..CALM
        };
        let params = Params::Region {
            body: generators::Body {
                radius: 1_500.0,
                region_grid: NonZeroU32::MIN,
            },
            params: settled(&full, &deadly),
        };
        let region = "gen:/a/b/c/r0-0-0".parse().unwrap();
        let made = GeneratorSet::standard().generate(7, &region, &params);
        assert!(matches!(made, Ok(Content::Region(_))), "{made:?}");
    }

    /// One view is asked for a body of one system, then of another, then of the first again, and
    /// gives each as a view that was asked nothing before does.
    #[test]
    fn one_view_gives_the_bodies_of_two_generated_systems_in_any_order() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let setting = Setting::load(&root.join("tests/fixtures/saves/v1-generated/setting.toml"));
        let setting = setting.unwrap_or_else(|e| panic!("{e}"));
        let generators = GeneratorSet::standard();
        let fresh = |id: &PathId| World::new(&setting, &generators, 7).bodies().find(id);
        let [a, b]: [PathId; 2] =
            ["gen:/rim/s0-1/planet-1", "gen:/rim/s3-4/planet-2"].map(|id| id.parse().unwrap());
        for order in [[&a, &b, &a], [&b, &a, &b]] {
            let view = World::new(&setting, &generators, 7);
            for id in order {
                let alone = fresh(id);
                assert!(matches!(alone, Ok(Some(_))), "{id}");
                assert_eq!(view.bodies().find(id), alone, "{id}");
            }
        }
    }
}
