use godot::{classes::Resource, prelude::*};

use super::{
    biome_settings::{BiomeAppearance, BiomeSettings},
    flat_meadow::settings::GiloFlatMeadowSettings,
};

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloBiomeResource {
    base: Base<Resource>,
    #[export]
    pub enabled: bool,
    #[export]
    pub identifier: GString,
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
    #[export]
    pub flat_meadow_settings: Option<Gd<GiloFlatMeadowSettings>>,
}

#[godot_api]
impl IResource for GiloBiomeResource {
    fn init(base: Base<Resource>) -> Self {
        Self {
            base,
            enabled: true,
            identifier: "flat_meadow".into(),
            threshold_min: 0.0,
            threshold_max: 1.0,
            blend_width: 0.1,
            height_influence: 1.0,
            surface_variation_influence: 1.0,
            base_color: Color::WHITE,
            secondary_color: Color::WHITE,
            highlight_color: Color::WHITE,
            shadow_color: Color::WHITE,
            flat_meadow_settings: None,
        }
    }
}

impl GiloBiomeResource {
    pub fn snapshot(&self) -> BiomeSettings {
        let meadow = self
            .flat_meadow_settings
            .as_ref()
            .map(|settings| settings.bind().snapshot())
            .unwrap_or_default();
        BiomeSettings {
            enabled: self.enabled,
            identifier: self.identifier.to_string(),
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
            flat_meadow: meadow,
        }
        .sanitized()
    }
}

pub fn snapshot_biomes(biomes: &Array<Gd<GiloBiomeResource>>) -> Vec<BiomeSettings> {
    let snapshots: Vec<_> = biomes
        .iter_shared()
        .map(|biome| biome.bind().snapshot())
        .collect();
    if snapshots.is_empty() {
        vec![BiomeSettings::default()]
    } else {
        snapshots
    }
}

fn color_array(color: Color) -> [f32; 4] {
    [color.r, color.g, color.b, color.a]
}

pub fn default_biomes() -> Array<Gd<GiloBiomeResource>> {
    let mut biome = GiloBiomeResource::new_gd();
    biome.bind_mut().flat_meadow_settings = Some(GiloFlatMeadowSettings::new_gd());
    let mut biomes = Array::new();
    biomes.push(&biome);
    biomes
}
