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
layout(binding = 3) uniform texture2D tree_tex;
layout(binding = 4) uniform sampler tree_tex_sampler;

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

	// Shadow is cast away from the sun.
	float tree_h = float(tree_height) / SCALE;
	float shadow_len = tree_h * (sun_h / max(sun_v, 0.001)) * (float(shadow_length_scale) / SCALE);
	float cw_world = float(canopy_width) / SCALE;
	float max_len = max(cw_world, tree_h) * 4.0;
	shadow_len = clamp(shadow_len, 0.0, max_len);

	vec2 tree_c = vec2(float(tree_x), float(tree_z)) / SCALE;
	vec2 shadow_dir = -sun_xz_n;
	vec2 shadow_center_rel = shadow_dir * (shadow_len * 0.5);

	// Vector from tree to this pixel, in shadow-aligned coordinates.
	vec2 d = vec2(world_x, world_z) - tree_c;
	float rx = d.x * sun_xz_n.x + d.y * sun_xz_n.y;
	float rz = -d.x * sun_xz_n.y + d.y * sun_xz_n.x;

	// Texture UV centered at shadow position (texture up = world +Z).
	// Map shadow pixel back to texture coordinates by subtracting
	// the shadow center offset.
	float texture_rx = rx - shadow_center_rel.x;
	float texture_rz = rz - shadow_center_rel.y;
	float u = 0.5 + texture_rx / (cw_world + 0.0001);
	float v = 0.5 + texture_rz / (cw_world + 0.0001);

	// Reject UVs outside texture bounds (no edge stretching).
	if (u < 0.0 || u > 1.0 || v < 0.0 || v > 1.0) {
		imageStore(shadow_out, pixel, vec4(0.0));
		return;
	}

	// Sample tree texture alpha.
	vec4 tex = texture(sampler2D(tree_tex, tree_tex_sampler), vec2(u, v));
	float alpha = tex.a;

	// Alpha threshold matches the tree billboard shader (0.5).
	if (alpha <= 0.5) {
		imageStore(shadow_out, pixel, vec4(0.0));
		return;
	}

	// Shadow ellipse centered at shadow offset from tree.
	// Shadow starts near tree base and extends away from sun.
	float a = cw_world * 0.5 + shadow_len * 0.5;
	float b = cw_world * 0.5;
	float ellipse = ((rx - shadow_center_rel.x) * (rx - shadow_center_rel.x)) / (a * a + 0.0001) +
	                ((rz - shadow_center_rel.y) * (rz - shadow_center_rel.y)) / (b * b + 0.0001);

	if (ellipse <= 1.0) {
		shadow_val = clamp(float(shadow_strength) / SCALE, 0.0, 1.0);
	}

	imageStore(shadow_out, pixel, vec4(shadow_val, shadow_val, shadow_val, 1.0));
}
