#![allow(clippy::too_many_arguments)]

use godot::classes::{Engine, IMeshInstance3D, Material, MeshInstance3D};
use godot::prelude::*;
mod terrain;
use terrain::biomes::{biome_resource::GiloTerrainConfig, biome_settings::TerrainSettings};
#[allow(unused_imports)]
use terrain::gpu::GpuTerrainTest;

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
    #[export]
    #[var(set = set_config)]
    config: Option<Gd<GiloTerrainConfig>>,
    #[export]
    #[var(set = set_generate_in_editor)]
    generate_in_editor: bool,
    #[export]
    editor_only: bool,
    fallback_material: Option<Gd<Material>>,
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
        let mesh_data = terrain::mesh::build_mesh_data(&data, 0.0);
        if self.fallback_material.is_none() {
            self.fallback_material = Some(terrain::mesh::create_fallback_material().upcast());
        }
        let arrays = terrain::mesh::pack_mesh_arrays(&mesh_data);
        let generated_mesh =
            terrain::mesh::create_array_mesh(&arrays, self.fallback_material.as_ref());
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
        self.config
            .as_ref()
            .map(|config| config.bind().snapshot())
            .unwrap_or_default()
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
    pub fn set_config(&mut self, config: Option<Gd<GiloTerrainConfig>>) {
        self.config = config;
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
            config: None,
            generate_in_editor: false,
            editor_only: false,
            fallback_material: None,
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
