pub mod biome_blending;
pub mod biome_resource;
pub mod biome_settings;
pub mod flat_meadow;
pub mod rolling_hills;

use biome_settings::{BiomeProfile, BiomeSettings};
use flat_meadow::generator::FlatMeadowGenerator;
use rolling_hills::generator::RollingHillsGenerator;

pub trait BiomeGenerator: Send {
    fn height(&mut self, world_x: f64, world_z: f64) -> f64;
    fn surface_data(&self, world_x: f64, world_z: f64) -> [f32; 4];
}

pub fn create_generator(seed: u32, settings: &BiomeSettings) -> Box<dyn BiomeGenerator> {
    match settings.profile {
        BiomeProfile::FlatMeadow(profile) => Box::new(FlatMeadowGenerator::new(seed, profile)),
        BiomeProfile::RollingHills(profile) => Box::new(RollingHillsGenerator::new(seed, profile)),
    }
}
