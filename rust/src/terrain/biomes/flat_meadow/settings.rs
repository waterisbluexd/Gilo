use std::hash::{Hash, Hasher};

use godot::{classes::Resource, prelude::*};

#[derive(Clone, Copy, Debug)]
pub struct FlatMeadowSettings {
    /// Neutral local baseline; values above or below 5 shift the biome profile.
    pub base_height: f64,
    pub height_variation: f64,
    pub noise_scale: f64,
    pub flatness: f64,
    pub rolling_intensity: f64,
    pub surface_detail_intensity: f64,
    pub hill_size: f64,
    pub soft_ledges: f64,
    pub bump_height: f64,
}

impl Default for FlatMeadowSettings {
    fn default() -> Self {
        Self {
            base_height: 5.0,
            height_variation: 1.0,
            noise_scale: 1.0,
            flatness: 0.30,
            rolling_intensity: 1.0,
            surface_detail_intensity: 1.0,
            hill_size: 6.2,
            soft_ledges: 0.40,
            bump_height: 1.50,
        }
    }
}

impl FlatMeadowSettings {
    pub fn sanitized(self) -> Self {
        Self {
            base_height: self.base_height.clamp(-20.0, 40.0),
            height_variation: self.height_variation.clamp(0.0, 4.0),
            noise_scale: self.noise_scale.clamp(0.1, 8.0),
            flatness: self.flatness.clamp(0.0, 0.8),
            rolling_intensity: self.rolling_intensity.clamp(0.0, 3.0),
            surface_detail_intensity: self.surface_detail_intensity.clamp(0.0, 4.0),
            hill_size: self.hill_size.clamp(3.4, 11.0),
            soft_ledges: self.soft_ledges.clamp(0.0, 1.0),
            bump_height: self.bump_height.clamp(0.5, 3.0),
        }
    }

    pub fn hash<H: Hasher>(self, state: &mut H) {
        let value = self.sanitized();
        value.base_height.to_bits().hash(state);
        value.height_variation.to_bits().hash(state);
        value.noise_scale.to_bits().hash(state);
        value.flatness.to_bits().hash(state);
        value.rolling_intensity.to_bits().hash(state);
        value.surface_detail_intensity.to_bits().hash(state);
        value.hill_size.to_bits().hash(state);
        value.soft_ledges.to_bits().hash(state);
        value.bump_height.to_bits().hash(state);
    }
}

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloFlatMeadowSettings {
    base: Base<Resource>,
    #[export(range = (-20.0, 40.0, 0.1))]
    pub base_height: f64,
    #[export(range = (0.0, 4.0, 0.01))]
    pub height_variation: f64,
    #[export(range = (0.1, 8.0, 0.01))]
    pub noise_scale: f64,
    #[export(range = (0.0, 0.8, 0.01))]
    pub flatness: f64,
    #[export(range = (0.0, 3.0, 0.01))]
    pub rolling_intensity: f64,
    #[export(range = (0.0, 4.0, 0.01))]
    pub surface_detail_intensity: f64,
    #[export(range = (3.4, 11.0, 0.1))]
    pub hill_size: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub soft_ledges: f64,
    #[export(range = (0.5, 3.0, 0.01))]
    pub bump_height: f64,
}

#[godot_api]
impl IResource for GiloFlatMeadowSettings {
    fn init(base: Base<Resource>) -> Self {
        let defaults = FlatMeadowSettings::default();
        Self {
            base,
            base_height: defaults.base_height,
            height_variation: defaults.height_variation,
            noise_scale: defaults.noise_scale,
            flatness: defaults.flatness,
            rolling_intensity: defaults.rolling_intensity,
            surface_detail_intensity: defaults.surface_detail_intensity,
            hill_size: defaults.hill_size,
            soft_ledges: defaults.soft_ledges,
            bump_height: defaults.bump_height,
        }
    }
}

impl GiloFlatMeadowSettings {
    pub fn snapshot(&self) -> FlatMeadowSettings {
        FlatMeadowSettings {
            base_height: self.base_height,
            height_variation: self.height_variation,
            noise_scale: self.noise_scale,
            flatness: self.flatness,
            rolling_intensity: self.rolling_intensity,
            surface_detail_intensity: self.surface_detail_intensity,
            hill_size: self.hill_size,
            soft_ledges: self.soft_ledges,
            bump_height: self.bump_height,
        }
        .sanitized()
    }
}
