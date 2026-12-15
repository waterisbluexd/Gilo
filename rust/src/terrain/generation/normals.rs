use super::config::WORLD_SCALE;

pub(super) fn edge_curvature_from_grid(
    padded_heights: &[f32],
    padded_side: usize,
    index: usize,
    _spacing: f64,
) -> f32 {
    let height = padded_heights[index];
    let laplacian = padded_heights[index - 1]
        + padded_heights[index + 1]
        + padded_heights[index - padded_side]
        + padded_heights[index + padded_side]
        - 4.0 * height;
    let next_laplacian = padded_heights[index - 2]
        + padded_heights[index + 2]
        + padded_heights[index - 2 * padded_side]
        + padded_heights[index + 2 * padded_side]
        - 4.0 * height;
    ((-laplacian * 0.1).clamp(-0.2, 0.2) + (-next_laplacian * 0.015).clamp(-0.22, 0.22))
        * WORLD_SCALE as f32
}
