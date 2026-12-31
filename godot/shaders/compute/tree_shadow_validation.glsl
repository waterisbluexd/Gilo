#[compute]
#version 450
layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

// Settings are passed as scaled 32-bit ints (x1000) because GDScript cannot
// bitcast floats to bytes. The shader converts them back with / SCALE.
// std140: each int is 4-byte aligned, contiguous layout is valid.
layout(std140, binding = 1) uniform ShadowSettings {
	int origin_x;           // world origin x, scaled by SCALE
	int origin_z;           // world origin z, scaled by SCALE
	int spacing;            // world units per pixel, scaled by SCALE
	int side;               // shadow texture resolution, scaled by SCALE
	int sun_x;              // sun direction x (toward the sun), scaled by SCALE
	int sun_y;              // sun direction y, scaled by SCALE
	int sun_z;              // sun direction z, scaled by SCALE
	int tree_height;        // tree height, scaled by SCALE
	int shadow_length_scale;// length scale, scaled by SCALE
	int shadow_strength;    // shadow intensity, scaled by SCALE
	int tree_x;             // tree world x, scaled by SCALE
	int tree_z;             // tree world z, scaled by SCALE
	int canopy_width;       // canopy width, scaled by SCALE
	int pad0;
	int pad1;
	int pad2;
};

const float SCALE = 1000.0;

layout(binding = 2, rgba8) writeonly uniform image2D shadow_out;

void main() {
	ivec2 pixel = ivec2(gl_GlobalInvocationID.xy);
	int s = int(float(side) / SCALE);
	if (pixel.x >= s || pixel.y >= s) {
		return;
	}

	// World coordinates for this pixel (lower-left origin).
	float ox = float(origin_x) / SCALE;
	float oz = float(origin_z) / SCALE;
	float sp = float(spacing) / SCALE;
	float world_x = ox + float(pixel.x) * sp;
	float world_z = oz + float(pixel.y) * sp;

	float shadow_val = 0.0;

	// Sun direction (points from the tree toward the sun).
	vec3 sun_dir = normalize(vec3(float(sun_x), float(sun_y), float(sun_z)) / SCALE);
	vec2 sun_xz = normalize(vec2(sun_dir.x, sun_dir.z));

	// Shadow is cast away from the sun.
	float tree_h = float(tree_height) / SCALE;
	float shadow_len = tree_h * (float(shadow_length_scale) / SCALE);
	vec2 tree_c = vec2(float(tree_x), float(tree_z)) / SCALE;
	vec2 shadow_center = tree_c - sun_xz * shadow_len;

	// Crisp elliptical canopy silhouette, elongated along the shadow direction.
	float cw = float(canopy_width) / SCALE;
	float radius = cw * 0.5;

	vec2 d = vec2(world_x, world_z) - shadow_center;
	float rx = d.x * sun_xz.x + d.y * sun_xz.y;
	float rz = -d.x * sun_xz.y + d.y * sun_xz.x;

	float a = radius + shadow_len * 0.5;
	float b = radius;
	float ellipse = (rx * rx) / (a * a + 0.0001) + (rz * rz) / (b * b + 0.0001);

	if (ellipse <= 1.0) {
		shadow_val = float(shadow_strength) / SCALE;
	}

	imageWrite(shadow_out, pixel, vec4(shadow_val, shadow_val, shadow_val, 1.0));
}
