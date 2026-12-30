use godot::{
    classes::{Material, Resource},
    prelude::*,
};

use super::{
    biome_settings::{BiomeAppearance, BiomeProfile, BiomeSettings, WaterSettings},
    flat_meadow::settings::GiloFlatMeadowSettings,
    rolling_hills::settings::GiloRollingHillSettings,
};

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GrassPalette {
    base: Base<Resource>,
    #[export]
    pub deep: Color,
    #[export]
    pub shade: Color,
    #[export]
    pub olive: Color,
    #[export]
    pub base_tone: Color,
    #[export]
    pub light: Color,
    #[export]
    pub sun: Color,
    #[export]
    pub flower: Color,
}

#[godot_api]
impl IResource for GrassPalette {
    fn init(base: Base<Resource>) -> Self {
        Self {
            base,
            deep: Color::from_rgba(0.427, 0.459, 0.192, 1.0),
            shade: Color::from_rgba(0.502, 0.561, 0.200, 1.0),
            olive: Color::from_rgba(0.565, 0.596, 0.137, 1.0),
            base_tone: Color::from_rgba(0.647, 0.639, 0.110, 1.0),
            light: Color::from_rgba(0.745, 0.698, 0.188, 1.0),
            sun: Color::from_rgba(0.827, 0.773, 0.267, 1.0),
            flower: Color::from_rgba(0.914, 0.890, 0.690, 1.0),
        }
    }
}

impl GrassPalette {
    fn to_rust(&self) -> super::biome_settings::GrassPalette {
        super::biome_settings::GrassPalette {
            deep: [self.deep.r, self.deep.g, self.deep.b],
            shade: [self.shade.r, self.shade.g, self.shade.b],
            olive: [self.olive.r, self.olive.g, self.olive.b],
            base: [self.base_tone.r, self.base_tone.g, self.base_tone.b],
            light: [self.light.r, self.light.g, self.light.b],
            sun: [self.sun.r, self.sun.g, self.sun.b],
            flower: [self.flower.r, self.flower.g, self.flower.b],
        }
    }
}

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
    #[export(range = (0.0, 1.0, 0.01))]
    pub tree_density: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub tree_oak_ratio: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub ground_strength: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub grass_variation_strength: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub sunlit_strength: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub shade_strength: f64,
    #[export(range = (0.001, 1.0, 0.001))]
    pub color_band_scale: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub color_influence: f64,
    #[export]
    pub deep_color: Color,
    #[export]
    pub shade_color: Color,
    #[export]
    pub olive_color: Color,
    #[export]
    pub base_tone_color: Color,
    #[export]
    pub light_color: Color,
    #[export]
    pub sun_color: Color,
    #[export]
    pub flower_color: Color,
    #[export]
    pub grass_palette: Option<Gd<GrassPalette>>,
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
            tree_density: 0.0,
            tree_oak_ratio: 0.6,
            ground_strength: 1.0,
            grass_variation_strength: 1.0,
            sunlit_strength: 0.0,
            shade_strength: 1.0,
            color_band_scale: 0.05,
            color_influence: 0.0,
            deep_color: Color::from_rgba(0.427, 0.459, 0.192, 1.0),
            shade_color: Color::from_rgba(0.502, 0.561, 0.200, 1.0),
            olive_color: Color::from_rgba(0.565, 0.596, 0.137, 1.0),
            base_tone_color: Color::from_rgba(0.647, 0.639, 0.110, 1.0),
            light_color: Color::from_rgba(0.745, 0.698, 0.188, 1.0),
            sun_color: Color::from_rgba(0.827, 0.773, 0.267, 1.0),
            flower_color: Color::from_rgba(0.914, 0.890, 0.690, 1.0),
            grass_palette: None,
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
            tree_density: self.tree_density,
            tree_oak_ratio: self.tree_oak_ratio,
            appearance: BiomeAppearance {
                ground_strength: self.ground_strength as f32,
                grass_variation_strength: self.grass_variation_strength as f32,
                sunlit_strength: self.sunlit_strength as f32,
                shade_strength: self.shade_strength as f32,
                color_band_scale: self.color_band_scale as f32,
                color_contrast: 1.5,
            },
            grass_palette: Some(super::biome_settings::GrassPalette {
                deep: [self.deep_color.r, self.deep_color.g, self.deep_color.b],
                shade: [self.shade_color.r, self.shade_color.g, self.shade_color.b],
                olive: [self.olive_color.r, self.olive_color.g, self.olive_color.b],
                base: [
                    self.base_tone_color.r,
                    self.base_tone_color.g,
                    self.base_tone_color.b,
                ],
                light: [self.light_color.r, self.light_color.g, self.light_color.b],
                sun: [self.sun_color.r, self.sun_color.g, self.sun_color.b],
                flower: [
                    self.flower_color.r,
                    self.flower_color.g,
                    self.flower_color.b,
                ],
            }),
            color_influence: self.color_influence,
            color_band_scale: self.color_band_scale,
            color_contrast: 1.5,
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
                .unwrap_or_default(),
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
pub struct GiloRollingHillBiome {
    base: Base<Resource>,
    #[export]
    pub biome_settings: Option<Gd<GiloBiomeSettings>>,
    #[export]
    pub rolling_hill_settings: Option<Gd<GiloRollingHillSettings>>,
}

#[godot_api]
impl IResource for GiloRollingHillBiome {
    fn init(base: Base<Resource>) -> Self {
        Self {
            base,
            biome_settings: None,
            rolling_hill_settings: None,
        }
    }
}

impl GiloRollingHillBiome {
    pub fn snapshot(&self) -> BiomeSettings {
        let profile = BiomeProfile::RollingHills(
            self.rolling_hill_settings
                .as_ref()
                .map(|settings| settings.bind().snapshot())
                .unwrap_or_default(),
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
    #[export]
    pub water_settings: Option<Gd<GiloWaterSettings>>,
    #[export]
    pub tree_settings: Option<Gd<GiloTreeSettings>>,
}

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloWaterSettings {
    base: Base<Resource>,
    #[export]
    pub enabled: bool,
    #[export(range = (-100.0, 100.0, 0.01))]
    pub water_level: f64,
    // Pond
    #[export]
    pub pond_enabled: bool,
    #[export(range = (0.0, 100.0, 0.01))]
    pub pond_warp_strength: f64,
    #[export(range = (0.0001, 100.0, 0.0001))]
    pub pond_warp_scale: f64,
    #[export(range = (0.0, 100.0, 0.01))]
    pub pond_depth: f64,
    #[export(range = (1.0, 10000.0, 1.0))]
    pub pond_cell_size: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub pond_radius: f64,
    #[export(range = (0.0, 2.0, 0.01))]
    pub pond_center_jitter: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub pond_density: f64,
}

#[godot_api]
impl IResource for GiloWaterSettings {
    fn init(base: Base<Resource>) -> Self {
        let defaults = WaterSettings::default();
        Self {
            base,
            enabled: defaults.enabled,
            water_level: defaults.water_level,
            pond_enabled: defaults.pond_enabled,
            pond_warp_strength: defaults.pond_warp_strength,
            pond_warp_scale: defaults.pond_warp_scale,
            pond_depth: defaults.pond_depth,
            pond_cell_size: defaults.pond_cell_size,
            pond_radius: defaults.pond_radius,
            pond_center_jitter: defaults.pond_center_jitter,
            pond_density: defaults.pond_density,
        }
    }
}

impl GiloWaterSettings {
    fn snapshot(&self) -> WaterSettings {
        WaterSettings {
            enabled: self.enabled,
            water_level: self.water_level,
            pond_enabled: self.pond_enabled,
            pond_warp_strength: self.pond_warp_strength,
            pond_warp_scale: self.pond_warp_scale,
            pond_depth: self.pond_depth,
            pond_cell_size: self.pond_cell_size,
            pond_radius: self.pond_radius,
            pond_center_jitter: self.pond_center_jitter,
            pond_density: self.pond_density,
        }
        .sanitized()
    }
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
            water_settings: None,
            tree_settings: None,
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
            water: self
                .water_settings
                .as_ref()
                .map(|settings| settings.bind().snapshot())
                .unwrap_or_default(),
            forest: self
                .tree_settings
                .as_ref()
                .map(|settings| settings.bind().snapshot())
                .unwrap_or_default(),
        }
        .sanitized()
    }
}

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloTreeVariant {
    base: Base<Resource>,
    #[export]
    pub material: Option<Gd<Material>>,
    #[export(range = (0.0, 100.0, 0.01))]
    pub spawn_weight: f64,
    #[export(range = (0.1, 10.0, 0.01))]
    pub min_scale: f64,
    #[export(range = (0.1, 10.0, 0.01))]
    pub max_scale: f64,
    #[export]
    pub use_silhouette_mesh: bool,
    #[export]
    pub tree_type_index: u8,
}

#[godot_api]
impl IResource for GiloTreeVariant {
    fn init(base: Base<Resource>) -> Self {
        Self {
            base,
            material: None,
            spawn_weight: 1.0,
            min_scale: 0.8,
            max_scale: 1.2,
            use_silhouette_mesh: false,
            tree_type_index: 0,
        }
    }
}

impl GiloTreeVariant {
    pub fn snapshot(&self) -> super::biome_settings::TreeVariant {
        super::biome_settings::TreeVariant {
            spawn_weight: self.spawn_weight,
            min_scale: self.min_scale,
            max_scale: self.max_scale,
            use_silhouette_mesh: self.use_silhouette_mesh,
            tree_type_index: self.tree_type_index,
        }
    }
}

#[derive(GodotClass)]
#[class(tool, base = Resource)]
pub struct GiloTreeSettings {
    base: Base<Resource>,
    #[export]
    pub trees_enabled: bool,
    #[export(range = (0.0, 1.0, 0.01))]
    pub forest_coverage: f64,
    #[export(range = (10.0, 1000.0, 1.0))]
    pub forest_patch_size: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub forest_density: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub forest_edge_softness: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub forest_clearing_frequency: f64,
    #[export(range = (1.0, 64.0, 0.5))]
    pub forest_min_spacing: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub forest_size_variation: f64,
    #[export(range = (1.0, 100000.0, 1.0))]
    pub forest_seed: f64,
    #[export(range = (50.0, 5000.0, 10.0))]
    pub forest_near_render_distance: f64,
    #[export(range = (50.0, 5000.0, 10.0))]
    pub forest_medium_render_distance: f64,
    #[export(range = (50.0, 5000.0, 10.0))]
    pub forest_max_render_distance: f64,
    #[export]
    pub tree_wind_enabled: bool,
    #[export(range = (0.0, 5.0, 0.01))]
    pub tree_wind_strength: f64,
    #[export(range = (0.0, 20.0, 0.01))]
    pub tree_wind_speed: f64,
    #[export(range = (-1.0, 1.0, 0.01))]
    pub tree_wind_direction_x: f64,
    #[export(range = (-1.0, 1.0, 0.01))]
    pub tree_wind_direction_z: f64,
    #[export(range = (0.5, 32.0, 0.5))]
    pub tree_shadow_radius: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    pub tree_shadow_darkness: f64,
    #[export(range = (10.0, 10000.0, 10.0))]
    pub tree_shadow_distance: f64,
    #[export(range = (4.0, 64.0, 1.0))]
    pub vegetation_batch_size: f64,
    #[export]
    pub vegetation_batching_enabled: bool,
    #[export]
    pub vegetation_lod_enabled: bool,
    #[export(range = (10.0, 10000.0, 10.0))]
    pub vegetation_lod0_distance: f64,
    #[export(range = (10.0, 10000.0, 10.0))]
    pub vegetation_lod1_distance: f64,
    #[export(range = (10.0, 10000.0, 10.0))]
    pub vegetation_lod2_distance: f64,
    #[export(range = (0.0, 10000.0, 10.0))]
    pub vegetation_wind_max_distance: f64,
    #[export]
    pub variants: Array<Gd<GiloTreeVariant>>,
}

#[godot_api]
impl IResource for GiloTreeSettings {
    fn init(base: Base<Resource>) -> Self {
        let d = super::biome_settings::ForestSettings::default();
        let mut variants = Array::new();
        for v in &d.variants {
            let mut gv = GiloTreeVariant::new_gd();
            gv.bind_mut().spawn_weight = v.spawn_weight;
            gv.bind_mut().min_scale = v.min_scale;
            gv.bind_mut().max_scale = v.max_scale;
            gv.bind_mut().use_silhouette_mesh = v.use_silhouette_mesh;
            variants.push(&gv);
        }
        Self {
            base,
            trees_enabled: d.trees_enabled,
            forest_coverage: d.coverage,
            forest_patch_size: d.patch_size,
            forest_density: d.density,
            forest_edge_softness: d.edge_softness,
            forest_clearing_frequency: d.clearing_frequency,
            forest_min_spacing: d.min_spacing,
            forest_size_variation: d.size_variation,
            forest_seed: d.forest_seed as f64,
            forest_near_render_distance: d.near_render_distance,
            forest_medium_render_distance: d.medium_render_distance,
            forest_max_render_distance: d.max_render_distance,
            tree_wind_enabled: d.wind_enabled,
            tree_wind_strength: d.wind_strength,
            tree_wind_speed: d.wind_speed,
            tree_wind_direction_x: d.wind_direction_x,
            tree_wind_direction_z: d.wind_direction_z,
            tree_shadow_radius: d.shadow_radius,
            tree_shadow_darkness: d.shadow_darkness,
            tree_shadow_distance: d.shadow_distance,
            vegetation_batch_size: d.vegetation_batch_size,
            vegetation_batching_enabled: d.vegetation_batching_enabled,
            vegetation_lod_enabled: d.vegetation_lod_enabled,
            vegetation_lod0_distance: d.vegetation_lod0_distance,
            vegetation_lod1_distance: d.vegetation_lod1_distance,
            vegetation_lod2_distance: d.vegetation_lod2_distance,
            vegetation_wind_max_distance: d.vegetation_wind_max_distance,
            variants,
        }
    }
}

impl GiloTreeSettings {
    pub fn snapshot(&self) -> super::biome_settings::ForestSettings {
        let mut variants = Vec::new();
        for v in self.variants.iter_shared() {
            variants.push(v.bind().snapshot());
        }
        if variants.is_empty() {
            variants = super::biome_settings::ForestSettings::default().variants;
        }
        super::biome_settings::ForestSettings {
            trees_enabled: self.trees_enabled,
            coverage: self.forest_coverage,
            patch_size: self.forest_patch_size,
            density: self.forest_density,
            edge_softness: self.forest_edge_softness,
            clearing_frequency: self.forest_clearing_frequency,
            min_spacing: self.forest_min_spacing,
            size_variation: self.forest_size_variation,
            forest_seed: self.forest_seed as u32,
            near_render_distance: self.forest_near_render_distance,
            medium_render_distance: self.forest_medium_render_distance,
            max_render_distance: self.forest_max_render_distance,
            wind_enabled: self.tree_wind_enabled,
            wind_strength: self.tree_wind_strength,
            wind_speed: self.tree_wind_speed,
            wind_direction_x: self.tree_wind_direction_x,
            wind_direction_z: self.tree_wind_direction_z,
            shadow_radius: self.tree_shadow_radius,
            shadow_darkness: self.tree_shadow_darkness,
            shadow_distance: self.tree_shadow_distance,
            vegetation_batch_size: self.vegetation_batch_size,
            vegetation_batching_enabled: self.vegetation_batching_enabled,
            vegetation_lod_enabled: self.vegetation_lod_enabled,
            vegetation_lod0_distance: self.vegetation_lod0_distance,
            vegetation_lod1_distance: self.vegetation_lod1_distance,
            vegetation_lod2_distance: self.vegetation_lod2_distance,
            vegetation_wind_max_distance: self.vegetation_wind_max_distance,
            variants,
        }
        .sanitized()
    }
}

pub fn snapshot_biomes(biomes: &Array<Gd<Resource>>) -> Vec<BiomeSettings> {
    let snapshots: Vec<_> = biomes
        .iter_shared()
        .filter_map(|resource| {
            if let Ok(biome) = resource.clone().try_cast::<GiloFlatMeadowBiome>() {
                Some(biome.bind().snapshot())
            } else if let Ok(biome) = resource.try_cast::<GiloRollingHillBiome>() {
                Some(biome.bind().snapshot())
            } else {
                None
            }
        })
        .collect();
    if snapshots.is_empty() && biomes.is_empty() {
        vec![BiomeSettings::default()]
    } else {
        snapshots
    }
}

pub fn default_biomes() -> Array<Gd<Resource>> {
    let mut biomes = Array::new();

    let mut meadow_settings = GiloBiomeSettings::new_gd();
    meadow_settings.bind_mut().threshold_min = 0.0;
    meadow_settings.bind_mut().threshold_max = 0.5;
    meadow_settings.bind_mut().blend_width = 0.15;
    meadow_settings.bind_mut().tree_density = 0.5;
    meadow_settings.bind_mut().tree_oak_ratio = 0.6;

    let mut meadow = GiloFlatMeadowBiome::new_gd();
    meadow.bind_mut().biome_settings = Some(meadow_settings);
    meadow.bind_mut().flat_meadow_settings = Some(GiloFlatMeadowSettings::new_gd());
    let meadow: Gd<Resource> = meadow.upcast();
    biomes.push(&meadow);

    let mut hills_settings = GiloBiomeSettings::new_gd();
    hills_settings.bind_mut().threshold_min = 0.45;
    hills_settings.bind_mut().threshold_max = 1.0;
    hills_settings.bind_mut().blend_width = 0.15;
    hills_settings.bind_mut().tree_density = 0.25;
    hills_settings.bind_mut().tree_oak_ratio = 0.5;

    let mut hills = GiloRollingHillBiome::new_gd();
    hills.bind_mut().biome_settings = Some(hills_settings);
    hills.bind_mut().rolling_hill_settings = Some(GiloRollingHillSettings::new_gd());
    let hills: Gd<Resource> = hills.upcast();
    biomes.push(&hills);

    biomes
}
