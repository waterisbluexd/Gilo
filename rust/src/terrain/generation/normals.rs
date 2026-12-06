use super::config::WORLD_SCALE;

pub(super) fn normal_and_curvature(
    padded_heights: &[f32],
    padded_side: usize,
    index: usize,
    spacing: f64,
) -> ([f32; 3], f32) {
    let slope_x = (padded_heights[index + 1] - padded_heights[index - 1]) / (2.0 * spacing as f32);
    let slope_z = (padded_heights[index + padded_side] - padded_heights[index - padded_side])
        / (2.0 * spacing as f32);
    let inverse_length = (slope_x * slope_x + 1.0 + slope_z * slope_z).sqrt().recip();
    let normal = [
        -slope_x * inverse_length,
        inverse_length,
        -slope_z * inverse_length,
    ];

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
    let edge_curvature = ((-laplacian * 0.1).clamp(-0.2, 0.2)
        + (-next_laplacian * 0.015).clamp(-0.22, 0.22))
        * WORLD_SCALE as f32;

    (normal, edge_curvature)
}
