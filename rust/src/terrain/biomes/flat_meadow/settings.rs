use std::hash::{Hash, Hasher};

use godot::{classes::Resource, prelude::*};

#[derive(Clone, Copy, Debug)]
pub struct FlatMeadowSettings {
    /// Neutral local baseline; values above or below 5 shift the biome profile.
    pub base_height: f64,
    pub broad_variation_strength: f64,
    pub medium_variation_strength: f64,
    pub fine_variation_strength: f64,
    pub plateau_influence: f64,
    pub plateau_softness: f64,
    pub terrain_height_scale: f64,
    pub noise_scale: f64,
    pub golden_coverage: f64,
    pub rock_base_color: [f32; 4],
    pub rock_secondary_color: [f32; 4],
}

impl Default for FlatMeadowSettings {
    fn default() -> Self {
        Self {
            base_height: 5.0,
            broad_variation_strength: 0.48,
            medium_variation_strength: 0.10,
            fine_variation_strength: 0.025,
            plateau_influence: 0.06,
            plateau_softness: 0.48,
            terrain_height_scale: 1.0,
            noise_scale: 1.0,
            golden_coverage: 1.0,
            rock_base_color: [0.5843, 0.5725, 0.5686, 1.0],
            rock_secondary_color: [0.6196, 0.5569, 0.4824, 1.0],
        }
    }
}

impl FlatMeadowSettings {
    pub fn sanitized(self) -> Self {
        Self {
            base_height: self.base_height.clamp(-20.0, 40.0),
            broad_variation_strength: self.broad_variation_strength.clamp(0.0, 1.5),
            medium_variation_strength: self.medium_variation_strength.clamp(0.0, 0.4),
            fine_variation_strength: self.fine_variation_strength.clamp(0.0, 0.15),
            plateau_influence: self.plateau_influence.clamp(0.0, 0.35),
            plateau_softness: self.plateau_softness.clamp(0.08, 0.9),
            terrain_height_scale: self.terrain_height_scale.clamp(0.0, 3.0),
            noise_scale: self.noise_scale.clamp(0.1, 8.0),
            golden_coverage: self.golden_coverage.clamp(0.0, 1.0),
            rock_base_color: sanitize_color(self.rock_base_color),
            rock_secondary_color: sanitize_color(self.rock_secondary_color),
        }
    }

    pub fn hash<H: Hasher>(self, state: &mut H) {
        let value = self.sanitized();
        value.base_height.to_bits().hash(state);
        value.broad_variation_strength.to_bits().hash(state);
        value.medium_variation_strength.to_bits().hash(state);
        value.fine_variation_strength.to_bits().hash(state);
        value.plateau_influence.to_bits().hash(state);
        value.plateau_softness.to_bits().hash(state);
        value.terrain_height_scale.to_bits().hash(state);
        value.noise_scale.to_bits().hash(state);
        value.golden_coverage.to_bits().hash(state);
        for color in [value.rock_base_color, value.rock_secondary_color] {
            for channel in color {
                channel.to_bits().hash(state);
            }
        }
    }
}

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloFlatMeadowSettings {
    base: Base<Resource>,
    #[export(range = (-20.0, 40.0, 0.1))]
    pub base_height: f64,
    #[export(range = (0.0, 1.5, 0.01))]
    pub broad_variation_strength: f64,
    #[export(range = (0.0, 0.4, 0.01))]
    pub medium_variation_strength: f64,
    #[export(range = (0.0, 0.15, 0.001))]
    pub fine_variation_strength: f64,
    #[export(range = (0.0, 0.35, 0.01))]
    pub plateau_influence: f64,
    #[export(range = (0.08, 0.9, 0.01))]
    pub plateau_softness: f64,
    #[export(range = (0.0, 3.0, 0.01))]
    pub terrain_height_scale: f64,
    #[export(range = (0.1, 8.0, 0.01))]
    pub noise_scale: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub golden_coverage: f64,
    #[export]
    pub rock_base_color: Color,
    #[export]
    pub rock_secondary_color: Color,
}

#[godot_api]
impl IResource for GiloFlatMeadowSettings {
    fn init(base: Base<Resource>) -> Self {
        let defaults = FlatMeadowSettings::default();
        Self {
            base,
            base_height: defaults.base_height,
            broad_variation_strength: defaults.broad_variation_strength,
            medium_variation_strength: defaults.medium_variation_strength,
            fine_variation_strength: defaults.fine_variation_strength,
            plateau_influence: defaults.plateau_influence,
            plateau_softness: defaults.plateau_softness,
            terrain_height_scale: defaults.terrain_height_scale,
            noise_scale: defaults.noise_scale,
            golden_coverage: defaults.golden_coverage,
            rock_base_color: Color::from_rgba(0.5843, 0.5725, 0.5686, 1.0),
            rock_secondary_color: Color::from_rgba(0.6196, 0.5569, 0.4824, 1.0),
        }
    }
}

impl GiloFlatMeadowSettings {
    pub fn snapshot(&self) -> FlatMeadowSettings {
        FlatMeadowSettings {
            base_height: self.base_height,
            broad_variation_strength: self.broad_variation_strength,
            medium_variation_strength: self.medium_variation_strength,
            fine_variation_strength: self.fine_variation_strength,
            plateau_influence: self.plateau_influence,
            plateau_softness: self.plateau_softness,
            terrain_height_scale: self.terrain_height_scale,
            noise_scale: self.noise_scale,
            golden_coverage: self.golden_coverage,
            rock_base_color: color_array(self.rock_base_color),
            rock_secondary_color: color_array(self.rock_secondary_color),
        }
        .sanitized()
    }
}

fn color_array(color: Color) -> [f32; 4] {
    [color.r, color.g, color.b, color.a]
}

fn sanitize_color(color: [f32; 4]) -> [f32; 4] {
    color.map(|channel| channel.clamp(0.0, 1.0))
}
