use std::hash::{Hash, Hasher};

use godot::{classes::Resource, prelude::*};

#[derive(Clone, Copy, Debug)]
pub struct RollingHillSettings {
    /// Base elevation offset applied before hill variation.
    pub base_height: f64,
    /// Horizontal size of the hills (larger = wider, gentler hills).
    pub base_width: f64,
    /// Amplitude of the broad hill undulations (hills rise/fall by this amount).
    pub hill_height: f64,
    /// Frequency of the broad hills (lower = wider, gentler hills).
    pub hill_frequency: f64,
    /// Controls how smoothly the hills roll (higher = softer, more blended hills).
    pub smoothness: f64,
    /// Secondary fine undulation amplitude for subtle texture on the hills.
    pub fine_variation_strength: f64,
    /// Overall vertical scale multiplier applied to the final height.
    pub terrain_height_scale: f64,
    /// Noise scale for surface data coloring.
    pub noise_scale: f64,
}

impl Default for RollingHillSettings {
    fn default() -> Self {
        Self {
            base_height: 5.0,
            base_width: 1.0,
            hill_height: 4.0,
            hill_frequency: 0.005,
            smoothness: 0.8,
            fine_variation_strength: 0.25,
            terrain_height_scale: 1.2,
            noise_scale: 1.0,
        }
    }
}

impl RollingHillSettings {
    pub fn sanitized(self) -> Self {
        Self {
            base_height: self.base_height.clamp(-20.0, 40.0),
            base_width: self.base_width.clamp(0.1, 10.0),
            hill_height: self.hill_height.clamp(0.0, 15.0),
            hill_frequency: self.hill_frequency.clamp(0.0001, 0.05),
            smoothness: self.smoothness.clamp(0.0, 1.0),
            fine_variation_strength: self.fine_variation_strength.clamp(0.0, 1.0),
            terrain_height_scale: self.terrain_height_scale.clamp(0.0, 4.0),
            noise_scale: self.noise_scale.clamp(0.1, 8.0),
        }
    }

    pub fn hash<H: Hasher>(self, state: &mut H) {
        let value = self.sanitized();
        value.base_height.to_bits().hash(state);
        value.base_width.to_bits().hash(state);
        value.hill_height.to_bits().hash(state);
        value.hill_frequency.to_bits().hash(state);
        value.smoothness.to_bits().hash(state);
        value.fine_variation_strength.to_bits().hash(state);
        value.terrain_height_scale.to_bits().hash(state);
        value.noise_scale.to_bits().hash(state);
    }
}

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloRollingHillSettings {
    base: Base<Resource>,
    #[export(range = (-20.0, 40.0, 0.1))]
    pub base_height: f64,
    #[export(range = (0.1, 10.0, 0.1))]
    pub base_width: f64,
    #[export(range = (0.0, 15.0, 0.1))]
    pub hill_height: f64,
    #[export(range = (0.0001, 0.05, 0.0001))]
    pub hill_frequency: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub smoothness: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub fine_variation_strength: f64,
    #[export(range = (0.0, 4.0, 0.01))]
    pub terrain_height_scale: f64,
    #[export(range = (0.1, 8.0, 0.01))]
    pub noise_scale: f64,
}

#[godot_api]
impl IResource for GiloRollingHillSettings {
    fn init(base: Base<Resource>) -> Self {
        let defaults = RollingHillSettings::default();
        Self {
            base,
            base_height: defaults.base_height,
            base_width: defaults.base_width,
            hill_height: defaults.hill_height,
            hill_frequency: defaults.hill_frequency,
            smoothness: defaults.smoothness,
            fine_variation_strength: defaults.fine_variation_strength,
            terrain_height_scale: defaults.terrain_height_scale,
            noise_scale: defaults.noise_scale,
        }
    }
}

impl GiloRollingHillSettings {
    pub fn snapshot(&self) -> RollingHillSettings {
        RollingHillSettings {
            base_height: self.base_height,
            base_width: self.base_width,
            hill_height: self.hill_height,
            hill_frequency: self.hill_frequency,
            smoothness: self.smoothness,
            fine_variation_strength: self.fine_variation_strength,
            terrain_height_scale: self.terrain_height_scale,
            noise_scale: self.noise_scale,
        }
        .sanitized()
    }
}
