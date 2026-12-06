use godot::{
    classes::{Camera3D, Viewport},
    prelude::*,
};

#[derive(Clone, Copy)]
struct GroundBounds {
    min: Vector2,
    max: Vector2,
}

const FRUSTUM_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 0),
    (4, 5),
    (5, 6),
    (6, 7),
    (7, 4),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

pub(super) fn chunk_ranges(
    camera: &Gd<Camera3D>,
    terrain_min_height: f32,
    terrain_max_height: f32,
    chunk_size: f32,
    margin: i32,
    max_radius: i32,
) -> (i32, i32, i32, i32) {
    let bounds = camera_ground_bounds(camera, terrain_min_height, terrain_max_height);
    let to_chunk = |world: f32| ((world + chunk_size * 0.5) / chunk_size).floor() as i32;
    let view_center = camera_ground_center(camera, (terrain_min_height + terrain_max_height) * 0.5);
    let center_x = to_chunk(view_center.x);
    let center_z = to_chunk(view_center.y);
    let min_x = (to_chunk(bounds.min.x) - margin).max(center_x - max_radius);
    let max_x = (to_chunk(bounds.max.x) + margin).min(center_x + max_radius);
    let min_z = (to_chunk(bounds.min.y) - margin).max(center_z - max_radius);
    let max_z = (to_chunk(bounds.max.y) + margin).min(center_z + max_radius);
    (min_x, max_x, min_z, max_z)
}

pub(super) fn center_chunk(
    camera: &Gd<Camera3D>,
    chunk_size: f32,
    terrain_height: f32,
) -> (i32, i32) {
    let center = camera_ground_center(camera, terrain_height);
    (
        ((center.x + chunk_size * 0.5) / chunk_size).floor() as i32,
        ((center.y + chunk_size * 0.5) / chunk_size).floor() as i32,
    )
}

fn camera_ground_bounds(camera: &Gd<Camera3D>, min_height: f32, max_height: f32) -> GroundBounds {
    let position = camera.get_global_position();
    let basis = camera.get_global_basis();
    let axes = basis.transposed();
    let right = axes.rows[0];
    let up = axes.rows[1];
    let forward = -axes.rows[2];
    let viewport = camera.get_viewport();
    let (half_width, half_height) = viewport
        .map(|viewport| viewport_dimensions(&viewport, camera.get_size()))
        .unwrap_or((camera.get_size() * 8.0 / 9.0, camera.get_size() * 0.5));
    let mut corners = [Vector3::ZERO; 8];
    let near = camera.get_near();
    let far = camera.get_far();
    let screen_corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    for (depth_index, depth) in [near, far].into_iter().enumerate() {
        let center = position + forward * depth;
        for (index, (x, y)) in screen_corners.iter().copied().enumerate() {
            corners[depth_index * 4 + index] =
                center + right * (half_width * x) + up * (half_height * y);
        }
    }

    let fallback = camera_ground_center(camera, (min_height + max_height) * 0.5);
    frustum_ground_bounds(&corners, min_height, max_height, fallback)
}

fn frustum_ground_bounds(
    corners: &[Vector3; 8],
    min_height: f32,
    max_height: f32,
    fallback: Vector2,
) -> GroundBounds {
    let mut min = Vector2::new(f32::INFINITY, f32::INFINITY);
    let mut max = Vector2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for terrain_height in [min_height, max_height] {
        for (start, end) in FRUSTUM_EDGES {
            let first = corners[start];
            let second = corners[end];
            let first_delta = first.y - terrain_height;
            let second_delta = second.y - terrain_height;
            if first_delta == 0.0 {
                include_ground_point(first, &mut min, &mut max);
            }
            if second_delta == 0.0 {
                include_ground_point(second, &mut min, &mut max);
            }
            if (first_delta < 0.0 && second_delta > 0.0)
                || (first_delta > 0.0 && second_delta < 0.0)
            {
                let amount = first_delta / (first_delta - second_delta);
                include_ground_point(first + (second - first) * amount, &mut min, &mut max);
            }
        }
    }
    if !min.x.is_finite() {
        min = fallback;
        max = fallback;
    }
    GroundBounds { min, max }
}

fn include_ground_point(point: Vector3, min: &mut Vector2, max: &mut Vector2) {
    min.x = min.x.min(point.x);
    min.y = min.y.min(point.z);
    max.x = max.x.max(point.x);
    max.y = max.y.max(point.z);
}

fn camera_ground_center(camera: &Gd<Camera3D>, terrain_height: f32) -> Vector2 {
    let position = camera.get_global_position();
    let forward = -camera.get_global_basis().transposed().rows[2];
    let distance = if forward.y.abs() > f32::EPSILON {
        ((terrain_height - position.y) / forward.y).clamp(camera.get_near(), camera.get_far())
    } else {
        camera.get_near()
    };
    let point = position + forward * distance;
    Vector2::new(point.x, point.z)
}

fn viewport_dimensions(viewport: &Viewport, size: f32) -> (f32, f32) {
    let visible = viewport.get_visible_rect();
    let aspect = if visible.size.y > 0.0 {
        visible.size.x / visible.size.y
    } else {
        16.0 / 9.0
    };
    (size * aspect * 0.5, size * 0.5)
}

#[cfg(test)]
mod tests {
    use super::frustum_ground_bounds;
    use godot::prelude::{Vector2, Vector3};

    #[test]
    fn ground_bounds_include_intersections_at_the_far_frustum_face() {
        let corners = [
            Vector3::new(-1.0, 1.0, 1.0),
            Vector3::new(1.0, 1.0, 1.0),
            Vector3::new(1.0, 1.0, 3.0),
            Vector3::new(-1.0, 1.0, 3.0),
            Vector3::new(-3.0, -1.0, 7.0),
            Vector3::new(3.0, -1.0, 7.0),
            Vector3::new(3.0, -1.0, 9.0),
            Vector3::new(-3.0, -1.0, 9.0),
        ];

        let bounds = frustum_ground_bounds(&corners, 0.0, 0.0, Vector2::ZERO);

        assert_eq!(bounds.min, Vector2::new(-2.0, 4.0));
        assert_eq!(bounds.max, Vector2::new(2.0, 6.0));
    }
}
