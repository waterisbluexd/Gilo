
#ifndef SUNLIGHT_INCLUDE
#define SUNLIGHT_INCLUDE

// Direction points from the terrain toward the sun.
uniform vec3 sun_dir = vec3(-0.45, 0.62, -0.55);

uniform vec3 sun_color = vec3(
    1.0,
    0.8823529412,
    0.6392156863
);

uniform float sun_energy = 1.0;

// Stylized sunlight tint controls.
uniform vec3 shade_tint = vec3(0.68, 0.76, 0.82);
uniform vec3 lit_tint = vec3(1.08, 1.05, 0.95);

uniform float shade_threshold : hint_range(0.0, 1.0, 0.01) = 0.15;
uniform float lit_threshold : hint_range(0.0, 1.0, 0.01) = 0.15;

void sunlight_tint(vec3 normal, inout vec3 color) {
    vec3 light_dir = normalize(sun_dir);
    vec3 n = normalize(normal);

    // Positive values face the sun.
    // Negative values face away from the sun.
    float s = dot(n, light_dir);

    float edge = max(fwidth(s), 0.001);

    // Away-facing surfaces receive cool shade.
    float shade_zone = 1.0 - smoothstep(
        -shade_threshold - edge,
        -shade_threshold + edge,
        s
    );

    // Sun-facing surfaces receive warm light.
    float lit_zone = smoothstep(
        lit_threshold - edge,
        lit_threshold + edge,
        s
    );

    float energy = clamp(sun_energy, 0.0, 1.0);

    vec3 shaded_color = color * shade_tint;
    vec3 lit_color = color * lit_tint * sun_color;

    color = mix(
        color,
        shaded_color,
        shade_zone * energy
    );

    color = mix(
        color,
        lit_color,
        lit_zone * energy
    );
}

#endif
