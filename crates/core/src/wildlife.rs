//! The queries about the wildlife of a body
//! (`docs/adr/0022-life-wildlife-and-combat.md`, "Wildlife").

use crate::{
    command::Core,
    generators::{Biome, BiomeKind, Content, GenerateError, Params, Species},
    lookup::unit,
    path_id::PathId,
};

impl Core {
    /// The species of the body with this ID, in the order of their paths: the generated ones
    /// and the authored ones, an authored one in place of the generated one at its path. Empty
    /// for an ID that is no body of the setting, and for a body without an environment or
    /// without regions. A generated body is none of the setting here, so this is empty for one
    /// too (#379).
    pub fn species(&self, body: &PathId) -> Result<Vec<Species>, GenerateError> {
        let world = self.world();
        let Some(environment) = world.setting.habitat(body.as_str()) else {
            return Ok(Vec::new());
        };
        let params = Params::Species {
            environment,
            params: world.setting.generator_params().species.clone(),
        };
        let Content::Species(wildlife) = world.generators.generate(world.seed, body, &params)?
        else {
            unreachable!("the species generator makes wildlife");
        };
        let mut species = wildlife.species;
        for authored in world.setting.authored_species(body) {
            species.retain(|generated| generated.id.path() != authored.id.path());
            species.push(authored);
        }
        species.sort_by(|a, b| a.id.path().cmp(b.id.path()));
        Ok(species)
    }

    /// The biome of the body where the body-fixed `direction`, of any length, meets its ground.
    /// `None` where [`Core::species`] has no body with wildlife, which is so of every generated
    /// body (#379), and for a direction that is zero or not finite.
    pub fn biome(
        &self,
        body: &PathId,
        direction: [f64; 3],
    ) -> Result<Option<Biome>, GenerateError> {
        let world = self.world();
        let Some(environment) = world.setting.habitat(body.as_str()) else {
            return Ok(None);
        };
        let (Some(shape), Some(ground)) = (world.bodies().shape(body), world.ground(body)?) else {
            return Ok(None);
        };
        let direction = unit(direction);
        let height = ground.radius_at(direction) - shape.radius;
        let kind = BiomeKind::at(direction, height);
        Ok(kind.map(|kind| Biome::new(kind, &environment)))
    }
}
