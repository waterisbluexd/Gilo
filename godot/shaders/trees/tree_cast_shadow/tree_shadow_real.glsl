#[compute]
#version 450
layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

// Settings are passed as scaled 32-bit ints (x1000) because GDScript cannot
// bitcast floats to bytes.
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
	int tex_width;          // tree texture width in pixels
	int tex_height;         // tree texture height in pixels
	int pad;
};

const float SCALE = 1000.0;

layout(binding = 2, rgba8) writeonly uniform image2D shadow_out;
layout(binding = 3) uniform sampler2D tree_tex;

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
	vec3 sun_dir_raw = vec3(float(sun_x), float(sun_y), float(sun_z)) / SCALE;
	float sun_len = length(sun_dir_raw);

	vec3 sun_dir;
	if (sun_len < 0.001) {
		sun_dir = normalize(vec3(1.0, 1.0, 1.0));
	} else {
		sun_dir = sun_dir_raw / sun_len;
	}

	vec2 sun_xz = vec2(sun_dir.x, sun_dir.z);
	float sun_h = length(sun_xz);
	float sun_v = abs(sun_dir.y);

	vec2 sun_xz_n = sun_h > 0.001 ? sun_xz / sun_h : vec2(1.0, 0.0);
	vec2 shadow_dir = -sun_xz_n; // Shadow extends away from sun

	// Shadow is cast away from the sun.
	float tree_h = float(tree_height) / SCALE;
	float shadow_len = tree_h * (sun_h / max(sun_v, 0.001)) * (float(shadow_length_scale) / SCALE);
	float cw_world = float(canopy_width) / SCALE;
	float max_len = max(cw_world, tree_h) * 4.0;
	shadow_len = clamp(shadow_len, 0.0, max_len);

	vec2 tree_c = vec2(float(tree_x), float(tree_z)) / SCALE;

	// Vector from tree base to this pixel.
	vec2 d = vec2(world_x, world_z) - tree_c;

	// Project onto shadow direction (along) and perpendicular direction (perp).
	float along = dot(d, shadow_dir);         // Distance along shadow direction from tree base
	float perp = dot(d, vec2(-shadow_dir.y, shadow_dir.x)); // Perpendicular distance

	// Reject pixels outside shadow bounds.
	if (along < 0.0 || along > shadow_len) {
		imageStore(shadow_out, pixel, vec4(0.0));
		return;
	}
	if (abs(perp) > cw_world * 0.5) {
		imageStore(shadow_out, pixel, vec4(0.0));
		return;
	}

	// Map to tree texture UV:
	// u = 0 at tree base (shadow start), u = 1 at shadow tip (along shadow direction)
	// v = 0 at one tree edge, v = 1 at other tree edge (perpendicular)
	float u = along / max(shadow_len, 0.0001);
	float v = (perp + cw_world * 0.5) / max(cw_world, 0.0001);

	// Clamp UV to valid range.
	u = clamp(u, 0.0, 1.0);
	v = clamp(v, 0.0, 1.0);

	// Sample tree texture alpha:
	// texture u (horizontal) <- shadow width (perp)
	// texture v (vertical, 0=top/canopy, 1=bottom/trunk) <- shadow length (along)
	vec4 tex = texture(tree_tex, vec2(v, 1.0 - u));
	float alpha = tex.a;

	// Alpha threshold matches the tree billboard shader (0.5).
	if (alpha <= 0.5) {
		imageStore(shadow_out, pixel, vec4(0.0));
		return;
	}

	shadow_val = clamp(float(shadow_strength) / SCALE, 0.0, 1.0);

	imageStore(shadow_out, pixel, vec4(shadow_val, shadow_val, shadow_val, 1.0));
}
