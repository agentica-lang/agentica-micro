#version 450
layout(set = 0, binding = 0) uniform sampler2D tex;
layout(location = 0) in vec4 v_color;
layout(location = 1) in vec2 v_at;
layout(location = 2) flat in vec4 v_detail;
layout(location = 0) out vec4 o_color;

// How much of the pixel at `at` a box with round corners covers. One thinner
// than a pixel never covers all of it.
float coverage(vec2 at, vec2 side, float radius) {
    vec2 past = abs(at) - side + radius;
    float edge = radius - length(max(past, 0.0)) - min(max(past.x, past.y), 0.0);
    return clamp(min(edge + 0.5, 2.0 * min(side.x, side.y)), 0.0, 1.0);
}

void main() {
    o_color = v_color;
    if (v_detail.w >= 0.0) {
        o_color *= textureLod(tex, v_at, 0.0);
    } else if (v_detail.z > 0.0) {
        o_color.a *= coverage(v_at, v_detail.xy, v_detail.z);
    }
}
