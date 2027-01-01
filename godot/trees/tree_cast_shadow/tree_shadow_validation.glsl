#[compute]
#version 450
layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

// Settings are passed as scaled 32-bit ints (x1000) because GDScript cannot
// bitcast floats to bytes. The shader converts them back with / SCALE.
// std140: each int is 4-byte aligned, contiguous layout is valid.
// Matches the 16-int PackedByteArray built in _pack_settings():
//   origin_x, origin_z, spacing, side, sun_x, sun_y, sun_z,
//   tree_height, shadow_length_scale, shadow_strength,
//   tree_x, tree_z, canopy_width, pad0, pad1, pad2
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
	int shadow_strength;    // shadow intensity (0..1), scaled by SCALE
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
	// Decode raw scaled ints into world units before normalizing so the
	// zero-length check operates on consistent units.
	vec3 sun_dir_raw = vec3(float(sun_x), float(sun_y), float(sun_z)) / SCALE;
	float sun_len = length(sun_dir_raw);

	vec3 sun_dir;
	if (sun_len < 0.001) {
		// Deterministic fallback for zero / near-zero sun direction.
		sun_dir = normalize(vec3(1.0, 1.0, 1.0));
	} else {
		sun_dir = sun_dir_raw / sun_len;
	}

	vec2 sun_xz = vec2(sun_dir.x, sun_dir.z);
	float sun_h = length(sun_xz);
	float sun_v = abs(sun_dir.y);

	// Horizontal shadow direction (away from the sun). Safe for vertical sun
	// (sun_h == 0) because shadow_len goes to zero anyway via sun_v.
	vec2 sun_xz_n = sun_h > 0.001 ? sun_xz / sun_h : vec2(1.0, 0.0);

	// Shadow is cast away from the sun.
	float tree_h = float(tree_height) / SCALE;
	// Projected horizontal displacement = height * (horizontal / vertical) * scale.
	// Near-vertical sun (sun_v large) -> short shadow. Near-horizontal sun -> long shadow.
	float shadow_len = tree_h * (sun_h / max(sun_v, 0.001)) * (float(shadow_length_scale) / SCALE);
	// Cap runaway shadows using world units for both canopy width and tree height.
	float cw_world = float(canopy_width) / SCALE;
	float max_len = max(cw_world, tree_h) * 4.0;
	shadow_len = clamp(shadow_len, 0.0, max_len);

	vec2 tree_c = vec2(float(tree_x), float(tree_z)) / SCALE;
	// Shadow extends in the direction away from the sun. Center the ellipse
	// halfway along the shadow so it starts at the tree base and connects to it.
	vec2 shadow_dir = -sun_xz_n;
	vec2 shadow_center = tree_c + shadow_dir * (shadow_len * 0.5);

	// Crisp elliptical canopy silhouette, elongated along the shadow direction.
	float radius = cw_world * 0.5;
	float a = shadow_len * 0.5 + radius; // semi-major along shadow axis
	float b = radius;                    // semi-minor across shadow axis

	vec2 d = vec2(world_x, world_z) - shadow_center;
	float rx = d.x * sun_xz_n.x + d.y * sun_xz_n.y;
	float rz = -d.x * sun_xz_n.y + d.y * sun_xz_n.x;

	float ellipse = (rx * rx) / (a * a + 0.0001) + (rz * rz) / (b * b + 0.0001);

	if (ellipse <= 1.0) {
		shadow_val = clamp(float(shadow_strength) / SCALE, 0.0, 1.0);
	}

	imageStore(shadow_out, pixel, vec4(shadow_val, shadow_val, shadow_val, 1.0));
}
