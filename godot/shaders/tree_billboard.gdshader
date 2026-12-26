shader_type spatial;
render_mode unshaded, cull_disabled;

uniform sampler2D albedo_tex : filter_nearest, repeat_disable;
uniform float alpha_scissor_threshold : hint_range(0.0, 1.0) = 0.5;

// Foliage color ramp (per tree type, synced from GiloTreeVariant).
uniform bool color_ramp_enabled = true;
uniform vec4 albedo_color : source_color = vec4(1.0, 1.0, 1.0, 1.0);
uniform vec4 shadow_color : source_color = vec4(0.08, 0.14, 0.10, 1.0);
uniform vec4 midtone_color : source_color = vec4(0.30, 0.52, 0.28, 1.0);
uniform vec4 highlight_color : source_color = vec4(0.72, 0.84, 0.44, 1.0);
uniform float shadow_strength : hint_range(0.0, 1.0, 0.01) = 0.40;
uniform float highlight_strength : hint_range(0.0, 1.0, 0.01) = 0.25;

// Subtle directional shading: upper-left brighter, lower-right darker.
uniform float directional_shading_strength : hint_range(0.0, 1.0, 0.01) = 0.15;

// Deterministic per-tree color variation (strength 0 = off).
uniform float color_variation_strength : hint_range(0.0, 1.0, 0.01) = 0.12;

uniform bool tree_wind_enabled = true;
uniform float tree_wind_strength : hint_range(0.0, 1.0) = 0.05;
uniform float tree_wind_speed : hint_range(0.0, 10.0) = 2.0;

uniform bool dithering_enabled = true;
uniform float color_levels : hint_range(2.0, 32.0, 1.0) = 16.0;
uniform float dither_strength : hint_range(0.0, 1.0) = 0.5;

float hash1(vec3 p) {
    p = fract(p * vec3(443.897, 441.423, 437.195));
    p += dot(p, p.yzx + 19.19);
    return fract((p.x + p.y) * p.z);
}

float bayer4(vec2 pos) {
    int x = int(mod(pos.x, 4.0));
    int y = int(mod(pos.y, 4.0));

    float matrix[16] = float[](
         0.0,  8.0,  2.0, 10.0,
        12.0,  4.0, 14.0,  6.0,
         3.0, 11.0,  1.0,  9.0,
        15.0,  7.0, 13.0,  5.0
    );

    return (matrix[y * 4 + x] + 0.5) / 16.0;
}

varying float v_tree_var;

void vertex() {
    vec3 tree_pos = MODEL_MATRIX[3].xyz;

    float phase = hash1(tree_pos) * 6.283185;
    float height_factor = 1.0 - UV.y;
    height_factor *= height_factor;

    // Deterministic per-instance color variation from world position.
    // Stable across frames, camera moves, chunk reloads and LOD changes.
    v_tree_var = hash1(tree_pos + vec3(1000.0, 1317.0, 971.0));

    if (tree_wind_enabled) {
        float sway = sin(TIME * tree_wind_speed + phase)
            * tree_wind_strength
            * height_factor;

        VERTEX.x += sway;
    }

    vec3 up = vec3(0.0, 1.0, 0.0);

    vec3 right = INV_VIEW_MATRIX[0].xyz;
    right.y = 0.0;
    right = normalize(right);

    vec3 forward = normalize(cross(right, up));

    vec3 instance_scale = vec3(
        length(MODEL_MATRIX[0].xyz),
        length(MODEL_MATRIX[1].xyz),
        length(MODEL_MATRIX[2].xyz)
    );

    mat4 billboard = mat4(
        vec4(right * instance_scale.x, 0.0),
        vec4(up * instance_scale.y, 0.0),
        vec4(forward * instance_scale.z, 0.0),
        MODEL_MATRIX[3]
    );

    MODELVIEW_MATRIX = VIEW_MATRIX * billboard;
}

void fragment() {
    vec4 tex = texture(albedo_tex, UV);

    if (tex.a < alpha_scissor_threshold) {
        discard;
    }

    vec3 color = tex.rgb;

    // Tint the whole texture (albedo color). Default white = no change.
    color = color * albedo_color.rgb;

    // Luminance of the sampled texel drives shadow/highlight separation while
    // preserving the original pixel-art detail.
    float luminance = dot(
        tex.rgb,
        vec3(0.2126, 0.7152, 0.0722)
    );

    if (color_ramp_enabled) {
        // Deepen dark foliage toward the cool shadow color.
        float shadow_factor =
            smoothstep(0.35, 0.75, 1.0 - luminance) * shadow_strength;
        color = mix(color, shadow_color.rgb, shadow_factor);

        // Lift bright foliage toward the warm highlight color.
        float highlight_factor =
            smoothstep(0.55, 0.95, luminance) * highlight_strength;
        color = mix(color, highlight_color.rgb, highlight_factor);
    }

    // Subtle directional shading from original UVs (not screen space), so the
    // light direction stays fixed when the camera rotates. Scaled by luminance
    // so already-dark areas are not darkened further.
    float direction = 1.0 - (UV.x + UV.y) * 0.5; // 1.0 top-left, 0.0 bottom-right
    float directional = (direction - 0.5) * 2.0
        * directional_shading_strength
        * luminance;
    color += directional;

    // Deterministic per-tree color variation: slight warmth/coolness and
    // brightness shift, stable per instance.
    if (color_variation_strength > 0.0) {
        float var = v_tree_var;
        vec3 cool = vec3(0.92, 0.96, 1.04);
        vec3 warm = vec3(1.06, 1.00, 0.92);
        vec3 tint = mix(cool, warm, var);
        float brightness = 0.90 + 0.20 * var;
        vec3 varied = color * tint * brightness;
        color = mix(color, varied, color_variation_strength);
    }

    color = clamp(color, vec3(0.0), vec3(1.0));

    if (dithering_enabled) {
        float threshold = bayer4(FRAGCOORD.xy);
        float offset = (threshold - 0.5) * dither_strength;

        color = floor(color * color_levels + offset + 0.5)
            / color_levels;

        color = clamp(color, vec3(0.0), vec3(1.0));
    }

    ALBEDO = color;
}
