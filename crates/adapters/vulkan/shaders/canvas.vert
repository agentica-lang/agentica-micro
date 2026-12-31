#version 450
// The corners of the quad, clockwise from the top left one.
layout(location = 0) in vec4 top;
layout(location = 1) in vec4 bottom;
// A sprite: its place in the image, from corner to corner. A shape: half of
// its sides and the radius of its corners, in pixels, then -1. With a radius
// of 0 it fills the quad; else the quad is half a pixel larger on each side.
layout(location = 2) in vec4 detail;
layout(location = 3) in vec4 color;
layout(location = 0) out vec4 v_color;
layout(location = 1) out vec2 v_at;
layout(location = 2) flat out vec4 v_detail;
void main() {
    const int corners[6] = int[](0, 1, 2, 0, 2, 3);
    int corner = corners[gl_VertexIndex];
    vec4 pair = corner < 2 ? top : bottom;
    bool first = corner == 0 || corner == 2;
    vec2 side = vec2(corner == 1 || corner == 2, corner >= 2);
    v_color = color;
    v_at = detail.w < 0.0 ? (2.0 * side - 1.0) * (detail.xy + 0.5)
                          : mix(detail.xy, detail.zw, side);
    v_detail = detail;
    gl_Position = vec4(first ? pair.xy : pair.zw, 0.0, 1.0);
}
