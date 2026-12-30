// Baked shadow multiplier
// Declares its own uniforms; takes terrain_aux as arg

uniform bool shadows_enabled = true;
uniform float shadow_darkness : hint_range(0.0, 1.0, 0.01) = 0.45;
uniform float shadow_strength : hint_range(0.0, 3.0, 0.01) = 1.0;
uniform float shadow_bands : hint_range(2.0, 8.0, 1.0) = 4.0;

float shadow_multiplier(vec2 terrain_aux) {
    float shadow_multiplier = 1.0;

    if (shadows_enabled) {
        float shadow = clamp(terrain_aux.x * shadow_strength, 0.0, 1.0);
        float steps = max(shadow_bands - 1.0, 1.0);
        float shadow_level = floor(shadow * steps + 0.5) / steps;
        shadow_multiplier = 1.0 - shadow_level * shadow_darkness;
    }

    return shadow_multiplier;
}
