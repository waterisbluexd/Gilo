#[compute]
#version 450
layout(local_size_x = 8, local_size_y = 8) in;
struct Tree { vec4 base_dir; vec4 size_layer; };
layout(set=0, binding=0, std430) readonly buffer Trees { Tree trees[]; };
layout(set=0, binding=1) uniform sampler2D tree_alpha;
layout(set=0, binding=2, rgba8) uniform writeonly image2D mask_out;
layout(push_constant, std430) uniform P { vec2 origin; float spacing; uint count; } p;
void main() {
    ivec2 px = ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(px, imageSize(mask_out)))) return;
    vec2 world = p.origin + (vec2(px) + 0.5) * p.spacing;
    ivec2 ts = textureSize(tree_alpha, 0).xy;
    float value = 0.0;
    for (uint i = 0u; i < p.count; i++) {
        Tree t = trees[i];
        vec2 d = world - t.base_dir.xy;
        vec2 dir = t.base_dir.zw;
        float along = dot(d, dir);
        float perp = dot(d, vec2(-dir.y, dir.x));
        float len = t.size_layer.x;
        float width = t.size_layer.y;
        if (along < 0.0 || along > len || abs(perp) > width * 0.5) continue;
        float u = clamp(along / max(len, 0.0001), 0.0, 1.0);
        float v = clamp((perp + width * 0.5) / max(width, 0.0001), 0.0, 1.0);
        ivec2 texel = ivec2(int(v * float(ts.x - 1)), int((1.0 - u) * float(ts.y - 1)));
        int layer = int(t.size_layer.z);
        float alpha = 0.0;
        if (layer == 0) {
            alpha = texelFetch(tree_alpha, texel, 0).a;
        } else if (layer == 1) {
            alpha = texelFetch(tree_alpha, texel, 0).a;
        } else if (layer == 2) {
            alpha = texelFetch(tree_alpha, texel, 0).a;
        }
        if (alpha > 0.5)
            value = max(value, t.size_layer.w);
    }
    imageStore(mask_out, px, vec4(vec3(value), 1.0));
}
