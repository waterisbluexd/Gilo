use godot::classes::{Engine, IMeshInstance3D, MeshInstance3D};
use godot::prelude::*;
mod terrain;
use terrain::biomes::{
    biome_resource::{GiloBiomeResource, default_biomes, snapshot_biomes},
    biome_settings::{BaseTerrainSettings, TerrainSettings},
    flat_meadow::settings::FlatMeadowSettings,
};

struct GiloExtension;

#[gdextension]
unsafe impl ExtensionLibrary for GiloExtension {}

#[derive(GodotClass)]
#[class(tool, base = MeshInstance3D)]
struct GiloTerrain {
    base: Base<MeshInstance3D>,
    #[export]
    #[var(set = set_seed)]
    seed: i64,
    #[export]
    #[var(set = set_chunk_coord)]
    chunk_coord: Vector2i,
    #[export(range = (-100.0, 100.0, 0.1))]
    #[var(set = set_base_elevation)]
    base_elevation: f64,
    #[export(range = (0.0, 100.0, 0.1))]
    #[var(set = set_base_elevation_variation)]
    base_elevation_variation: f64,
    #[export(range = (0.0001, 1.0, 0.0001))]
    #[var(set = set_base_noise_scale)]
    base_noise_scale: f64,
    #[export]
    #[var(set = set_biomes)]
    biomes: Array<Gd<GiloBiomeResource>>,
    #[export(range = (3.4, 11.0, 0.1))]
    #[var(set = set_hill_size)]
    hill_size: f64,
    #[export(range = (0.0, 0.8, 0.01))]
    #[var(set = set_flat_tops)]
    flat_tops: f64,
    #[export(range = (0.0, 1.0, 0.01))]
    #[var(set = set_soft_ledges)]
    soft_ledges: f64,
    #[export(range = (0.5, 3.0, 0.01))]
    #[var(set = set_bump_height)]
    bump_height: f64,
    #[export]
    #[var(set = set_generate_in_editor)]
    generate_in_editor: bool,
    #[export]
    editor_only: bool,
    last_settings_signature: u64,
}

impl GiloTerrain {
    fn regenerate_mesh(&mut self) -> (terrain::generator::TerrainData, u128) {
        let settings = self.terrain_settings();
        self.last_settings_signature = settings.signature();
        let data = terrain::generator::generate(
            self.seed as u32,
            self.chunk_coord.x,
            self.chunk_coord.y,
            &settings,
        );
        let mesh_started = std::time::Instant::now();
        let mesh_data = terrain::mesh::build_mesh_data(&data);
        let generated_mesh = terrain::mesh::build_mesh(&mesh_data);
        let mesh_micros = mesh_started.elapsed().as_micros();
        let current_position = self.base().get_position();
        self.base_mut().set_position(Vector3::new(
            data.chunk_x as f32 * data.size,
            current_position.y,
            data.chunk_z as f32 * data.size,
        ));
        self.base_mut().set_mesh(&generated_mesh);
        (data, mesh_micros)
    }

    fn terrain_settings(&self) -> TerrainSettings {
        let mut biomes = snapshot_biomes(&self.biomes);
        if let Some(first) = biomes.first_mut() {
            let defaults = FlatMeadowSettings::default();
            if first.flat_meadow.hill_size == defaults.hill_size {
                first.flat_meadow.hill_size = self.hill_size;
            }
            if first.flat_meadow.flatness == defaults.flatness {
                first.flat_meadow.flatness = self.flat_tops;
            }
            if first.flat_meadow.soft_ledges == defaults.soft_ledges {
                first.flat_meadow.soft_ledges = self.soft_ledges;
            }
            if first.flat_meadow.bump_height == defaults.bump_height {
                first.flat_meadow.bump_height = self.bump_height;
            }
        }
        TerrainSettings {
            base: BaseTerrainSettings {
                elevation: self.base_elevation,
                elevation_variation: self.base_elevation_variation,
                noise_scale: self.base_noise_scale,
            },
            biomes,
        }
        .sanitized()
    }
}

#[godot_api]
impl GiloTerrain {
    #[func]
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = seed;
    }

    #[func]
    pub fn set_chunk_coord(&mut self, chunk_coord: Vector2i) {
        self.chunk_coord = chunk_coord;
    }

    #[func]
    pub fn set_base_elevation(&mut self, value: f64) {
        self.base_elevation = value.clamp(-100.0, 100.0);
    }

    #[func]
    pub fn set_base_elevation_variation(&mut self, value: f64) {
        self.base_elevation_variation = value.clamp(0.0, 100.0);
    }

    #[func]
    pub fn set_base_noise_scale(&mut self, value: f64) {
        self.base_noise_scale = value.clamp(0.0001, 1.0);
    }

    #[func]
    pub fn set_biomes(&mut self, biomes: Array<Gd<GiloBiomeResource>>) {
        self.biomes = biomes;
    }

    #[func]
    pub fn set_hill_size(&mut self, hill_size: f64) {
        self.hill_size = hill_size.clamp(3.4, 11.0);
    }

    #[func]
    pub fn set_flat_tops(&mut self, flat_tops: f64) {
        self.flat_tops = flat_tops.clamp(0.0, 0.8);
    }

    #[func]
    pub fn set_soft_ledges(&mut self, soft_ledges: f64) {
        self.soft_ledges = soft_ledges.clamp(0.0, 1.0);
    }

    #[func]
    pub fn set_bump_height(&mut self, bump_height: f64) {
        self.bump_height = bump_height.clamp(0.5, 3.0);
    }

    #[func]
    pub fn set_generate_in_editor(&mut self, enabled: bool) {
        self.generate_in_editor = enabled;
    }
}

#[godot_api]
impl IMeshInstance3D for GiloTerrain {
    fn init(base: Base<MeshInstance3D>) -> Self {
        Self {
            base,
            seed: 42,
            chunk_coord: Vector2i::ZERO,
            base_elevation: 0.0,
            base_elevation_variation: 0.0,
            base_noise_scale: 0.01,
            biomes: default_biomes(),
            hill_size: FlatMeadowSettings::default().hill_size,
            flat_tops: FlatMeadowSettings::default().flatness,
            soft_ledges: FlatMeadowSettings::default().soft_ledges,
            bump_height: FlatMeadowSettings::default().bump_height,
            generate_in_editor: false,
            editor_only: false,
            last_settings_signature: 0,
        }
    }

    fn ready(&mut self) {
        let is_editor = Engine::singleton().is_editor_hint();
        if is_editor {
            self.base_mut().set_process(true);
        }
        if self.editor_only && !is_editor {
            self.base_mut().set_visible(false);
            return;
        }
        if is_editor && !self.generate_in_editor {
            return;
        }

        let (data, mesh_micros) = self.regenerate_mesh();
        let half_size = data.size * 0.5;
        let bounds_in_view = (!is_editor)
            .then(|| self.base().get_viewport())
            .flatten()
            .and_then(|viewport| {
                viewport.get_camera_3d().map(|camera| {
                    let visible = viewport.get_visible_rect();
                    let mut minimum = Vector2::new(f32::INFINITY, f32::INFINITY);
                    let mut maximum = Vector2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                    let mut all_in_front = true;
                    for x in [-half_size, half_size] {
                        for z in [-half_size, half_size] {
                            for y in [data.min_height - 1.35, data.max_height] {
                                let point = self.base().to_global(Vector3::new(x, y, z));
                                all_in_front &= !camera.is_position_behind(point);
                                let projected = camera.unproject_position(point);
                                minimum.x = minimum.x.min(projected.x);
                                minimum.y = minimum.y.min(projected.y);
                                maximum.x = maximum.x.max(projected.x);
                                maximum.y = maximum.y.max(projected.y);
                            }
                        }
                    }
                    let fits = all_in_front
                        && minimum.x >= visible.position.x
                        && minimum.y >= visible.position.y
                        && maximum.x <= visible.position.x + visible.size.x
                        && maximum.y <= visible.position.y + visible.size.y;
                    (fits, all_in_front, minimum, maximum, visible)
                })
            });
        let bounds_in_view = bounds_in_view.map(|result| result.0).unwrap_or(false);
        if !is_editor {
            godot_print!(
                "Terrain chunk ready: seed={}, chunk=({}, {}), world size={}, subdivisions={}x{}, samples={}x{}, triangles={}, bounds in view={}, height generation={} ms, mesh build={} ms",
                self.seed,
                data.chunk_x,
                data.chunk_z,
                data.size,
                data.resolution,
                data.resolution,
                data.resolution + 1,
                data.resolution + 1,
                data.triangle_count,
                bounds_in_view,
                data.generation_micros as f64 / 1000.0,
                mesh_micros as f64 / 1000.0
            );
        }
    }

    fn process(&mut self, _delta: f64) {
        if self.generate_in_editor
            && Engine::singleton().is_editor_hint()
            && self.base().is_inside_tree()
        {
            let signature = self.terrain_settings().signature();
            if signature != self.last_settings_signature {
                self.regenerate_mesh();
            }
        }
    }
}
