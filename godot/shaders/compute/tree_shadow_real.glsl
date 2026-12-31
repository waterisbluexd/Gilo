#[compute]
#version 450

layout(local_size_x = 8, local_size_y = 8) in;

struct Tree {
    vec4 base_dir;
    vec4 size_layer;
};

layout(set = 0, binding = 0, std430) readonly buffer Trees {
    Tree trees[];
};

layout(set = 0, binding = 1) uniform sampler2DArray tree_alpha;

layout(set = 0, binding = 2, rgba8) uniform writeonly image2D mask_out;

layout(push_constant, std430) uniform P {
    vec2 origin;
    float spacing;
    uint count;
} p;

void main() {
    ivec2 px = ivec2(gl_GlobalInvocationID.xy);
    ivec2 output_size = imageSize(mask_out);

    if (any(greaterThanEqual(px, output_size))) {
        return;
    }

    vec2 world = p.origin + (vec2(px) + 0.5) * p.spacing;

    ivec3 ts = textureSize(tree_alpha, 0);

    float value = 0.0;

    for (uint i = 0u; i < p.count; i++) {
        Tree t = trees[i];

        vec2 d = world - t.base_dir.xy;
        vec2 dir = t.base_dir.zw;

        float along = dot(d, dir);
        float perp = dot(d, vec2(-dir.y, dir.x));

        float len = t.size_layer.x;
        float width = t.size_layer.y;

        int layer = int(t.size_layer.z);

        if (layer < 0 || layer >= ts.z) {
            continue;
        }

        if (len <= 0.0 || width <= 0.0) {
            continue;
        }

        if (along < 0.0 || along > len) {
            continue;
        }

        if (abs(perp) > width * 0.5) {
            continue;
        }

        float u = clamp(along / len, 0.0, 1.0);
        float v = clamp(
            (perp + width * 0.5) / width,
            0.0,
            1.0
        );

        ivec2 texel = ivec2(
            int(v * float(ts.x - 1)),
            int((1.0 - u) * float(ts.y - 1))
        );

        float alpha = texelFetch(
            tree_alpha,
            ivec3(texel, layer),
            0
        ).a;

        if (alpha > 0.5) {
            value = max(value, t.size_layer.w);
        }
    }

    imageStore(mask_out, px, vec4(vec3(value), 1.0));
}