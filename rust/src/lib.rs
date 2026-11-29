use godot::classes::{Engine, IMeshInstance3D, MeshInstance3D};
use godot::prelude::*;
mod terrain;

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
}

impl GiloTerrain {
    fn regenerate_if_editor_enabled(&mut self) {
        if self.generate_in_editor
            && self.base().is_inside_tree()
            && Engine::singleton().is_editor_hint()
        {
            self.regenerate_mesh();
        }
    }

    fn regenerate_mesh(&mut self) -> (terrain::generator::TerrainData, u128) {
        let settings = terrain::generator::TerrainSettings {
            hill_size: self.hill_size,
            flat_tops: self.flat_tops,
            soft_ledges: self.soft_ledges,
            bump_height: self.bump_height,
        };
        let data = terrain::generator::generate(
            self.seed as u32,
            self.chunk_coord.x,
            self.chunk_coord.y,
            settings,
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
}

#[godot_api]
impl GiloTerrain {
    #[func]
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = seed;
        self.regenerate_if_editor_enabled();
    }

    #[func]
    pub fn set_chunk_coord(&mut self, chunk_coord: Vector2i) {
        self.chunk_coord = chunk_coord;
        self.regenerate_if_editor_enabled();
    }

    #[func]
    pub fn set_hill_size(&mut self, hill_size: f64) {
        self.hill_size = hill_size.clamp(3.4, 11.0);
        self.regenerate_if_editor_enabled();
    }

    #[func]
    pub fn set_flat_tops(&mut self, flat_tops: f64) {
        self.flat_tops = flat_tops.clamp(0.0, 0.8);
        self.regenerate_if_editor_enabled();
    }

    #[func]
    pub fn set_soft_ledges(&mut self, soft_ledges: f64) {
        self.soft_ledges = soft_ledges.clamp(0.0, 1.0);
        self.regenerate_if_editor_enabled();
    }

    #[func]
    pub fn set_bump_height(&mut self, bump_height: f64) {
        self.bump_height = bump_height.clamp(0.5, 3.0);
        self.regenerate_if_editor_enabled();
    }

    #[func]
    pub fn set_generate_in_editor(&mut self, enabled: bool) {
        self.generate_in_editor = enabled;
        self.regenerate_if_editor_enabled();
    }
}

#[godot_api]
impl IMeshInstance3D for GiloTerrain {
    fn init(base: Base<MeshInstance3D>) -> Self {
        Self {
            base,
            seed: 42,
            chunk_coord: Vector2i::ZERO,
            hill_size: terrain::generator::DEFAULT_HILL_SIZE,
            flat_tops: terrain::generator::DEFAULT_FLAT_TOPS,
            soft_ledges: terrain::generator::DEFAULT_SOFT_LEDGES,
            bump_height: terrain::generator::DEFAULT_BUMP_HEIGHT,
            generate_in_editor: false,
            editor_only: false,
        }
    }

    fn ready(&mut self) {
        let is_editor = Engine::singleton().is_editor_hint();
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
}
