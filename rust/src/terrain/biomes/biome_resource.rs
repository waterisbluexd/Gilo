use godot::{classes::Resource, prelude::*};

use super::{
    biome_settings::{BiomeAppearance, BiomeProfile, BiomeSettings},
    flat_meadow::settings::{FlatMeadowSettings, GiloFlatMeadowSettings},
};

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloBiomeSettings {
    base: Base<Resource>,
    #[export]
    pub enabled: bool,
    #[export(range = (0.0, 1.0, 0.01))]
    pub threshold_min: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub threshold_max: f64,
    #[export(range = (0.0, 0.5, 0.01))]
    pub blend_width: f64,
    #[export(range = (0.0, 4.0, 0.01))]
    pub height_influence: f64,
    #[export(range = (0.0, 4.0, 0.01))]
    pub surface_variation_influence: f64,
    #[export]
    pub base_color: Color,
    #[export]
    pub secondary_color: Color,
    #[export]
    pub highlight_color: Color,
    #[export]
    pub shadow_color: Color,
}

#[godot_api]
impl IResource for GiloBiomeSettings {
    fn init(base: Base<Resource>) -> Self {
        Self {
            base,
            enabled: true,
            threshold_min: 0.0,
            threshold_max: 1.0,
            blend_width: 0.1,
            height_influence: 1.0,
            surface_variation_influence: 1.0,
            base_color: Color::from_rgba(0.3451, 0.6314, 0.1804, 1.0),
            secondary_color: Color::from_rgba(0.8314, 0.7216, 0.2431, 1.0),
            highlight_color: Color::from_rgba(0.9412, 0.8627, 0.4471, 1.0),
            shadow_color: Color::from_rgba(0.0941, 0.2392, 0.1098, 1.0),
        }
    }
}

impl GiloBiomeSettings {
    fn snapshot(&self, profile: BiomeProfile) -> BiomeSettings {
        BiomeSettings {
            enabled: self.enabled,
            threshold_min: self.threshold_min,
            threshold_max: self.threshold_max,
            blend_width: self.blend_width,
            height_influence: self.height_influence,
            surface_variation_influence: self.surface_variation_influence,
            appearance: BiomeAppearance {
                base: color_array(self.base_color),
                secondary: color_array(self.secondary_color),
                highlight: color_array(self.highlight_color),
                shadow: color_array(self.shadow_color),
            },
            profile,
        }
        .sanitized()
    }
}

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloFlatMeadowBiome {
    base: Base<Resource>,
    #[export]
    pub biome_settings: Option<Gd<GiloBiomeSettings>>,
    #[export]
    pub flat_meadow_settings: Option<Gd<GiloFlatMeadowSettings>>,
}

#[godot_api]
impl IResource for GiloFlatMeadowBiome {
    fn init(base: Base<Resource>) -> Self {
        Self {
            base,
            biome_settings: None,
            flat_meadow_settings: None,
        }
    }
}

impl GiloFlatMeadowBiome {
    pub fn snapshot(&self) -> BiomeSettings {
        let profile = BiomeProfile::FlatMeadow(
            self.flat_meadow_settings
                .as_ref()
                .map(|settings| settings.bind().snapshot())
                .unwrap_or_else(FlatMeadowSettings::default),
        );
        self.biome_settings
            .as_ref()
            .map(|settings| settings.bind().snapshot(profile.clone()))
            .unwrap_or(BiomeSettings {
                profile,
                ..BiomeSettings::default()
            })
            .sanitized()
    }
}

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloTerrainConfig {
    base: Base<Resource>,
    #[export(range = (-100.0, 100.0, 0.1))]
    pub base_elevation: f64,
    #[export(range = (0.0, 100.0, 0.1))]
    pub base_elevation_variation: f64,
    #[export(range = (0.0001, 1.0, 0.0001))]
    pub base_noise_scale: f64,
    #[export]
    pub biomes: Array<Gd<Resource>>,
}

#[godot_api]
impl IResource for GiloTerrainConfig {
    fn init(base: Base<Resource>) -> Self {
        Self {
            base,
            base_elevation: 0.75,
            base_elevation_variation: 0.0,
            base_noise_scale: 0.01,
            biomes: default_biomes(),
        }
    }
}

impl GiloTerrainConfig {
    pub fn snapshot(&self) -> super::biome_settings::TerrainSettings {
        super::biome_settings::TerrainSettings {
            base: super::biome_settings::BaseTerrainSettings {
                elevation: self.base_elevation,
                elevation_variation: self.base_elevation_variation,
                noise_scale: self.base_noise_scale,
            },
            biomes: snapshot_biomes(&self.biomes),
        }
        .sanitized()
    }
}

pub fn snapshot_biomes(biomes: &Array<Gd<Resource>>) -> Vec<BiomeSettings> {
    let snapshots: Vec<_> = biomes
        .iter_shared()
        .filter_map(|resource| {
            resource
                .try_cast::<GiloFlatMeadowBiome>()
                .ok()
                .map(|biome| biome.bind().snapshot())
        })
        .collect();
    if snapshots.is_empty() && biomes.len() == 0 {
        vec![BiomeSettings::default()]
    } else {
        snapshots
    }
}

fn color_array(color: Color) -> [f32; 4] {
    [color.r, color.g, color.b, color.a]
}

pub fn default_biomes() -> Array<Gd<Resource>> {
    let mut biome = GiloFlatMeadowBiome::new_gd();
    biome.bind_mut().biome_settings = Some(GiloBiomeSettings::new_gd());
    biome.bind_mut().flat_meadow_settings = Some(GiloFlatMeadowSettings::new_gd());
    let biome: Gd<Resource> = biome.upcast();
    let mut biomes = Array::new();
    biomes.push(&biome);
    biomes
}
