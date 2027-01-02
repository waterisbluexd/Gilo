#include "res://shaders/terrain/pixel_common.gdshaderinc"
// Rock color and weight
// Takes terrain_data, terrain_appearance, world_pos; modifies shade inout
// Returns rock_weight and rock_color

void rock_shading(vec4 terrain_data, vec4 terrain_appearance, vec3 world_pos,
                  inout float shade, out float rock_weight, out vec3 rock_color) {
    rock_weight = clamp(terrain_appearance.a, 0.0, 1.0);

    float rock_detail = step(0.72, vn(vec3((world_pos.x + world_pos.z) * 0.9, 2.0, world_pos.y * 0.7)));
    shade += rock_weight * (0.04 - rock_detail * 0.14);
    shade += (step(0.975, terrain_data.g) - step(terrain_data.g, 0.025)) * (1.0 - rock_weight) * 0.10;

    rock_color = vec3(0.58, 0.57, 0.57);
}
