pub mod biome_blending;
pub mod biome_resource;
pub mod biome_settings;
pub mod flat_meadow;

use biome_settings::BiomeSettings;
use flat_meadow::generator::FlatMeadowGenerator;

pub trait BiomeGenerator: Send {
    fn height(&mut self, world_x: f64, world_z: f64) -> f64;
    fn surface_data(&self, world_x: f64, world_z: f64) -> [f32; 4];
}

pub fn create_generator(
    identifier: &str,
    seed: u32,
    settings: &BiomeSettings,
) -> Option<Box<dyn BiomeGenerator>> {
    match identifier {
        "flat_meadow" => Some(Box::new(FlatMeadowGenerator::new(
            seed,
            settings.flat_meadow,
        ))),
        _ => None,
    }
}
