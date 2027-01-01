#ifndef SHADOW_INCLUDE
#define SHADOW_INCLUDE

float baked_shadow(
    float shadow_value,
    float bands,
    float darkness,
    float strength,
    bool enabled
) {
    if (!enabled) {
        return 1.0;
    }

    float shadow = clamp(
        shadow_value * strength,
        0.0,
        1.0
    );

    float steps = max(bands - 1.0, 1.0);

    float shadow_level = floor(
        shadow * steps + 0.5
    ) / steps;

    return 1.0 - shadow_level * darkness;
}

#endif