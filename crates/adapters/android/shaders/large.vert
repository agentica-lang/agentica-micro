#version 450
// The parts of a large shape, with six vertices each: the whole quad, the
// middle of a box with round corners, and the four sides of the rim around it.
// Apart from `canvas.vert`, whose every instruction counts for small shapes.
layout(location = 0) in vec4 top;
layout(location = 1) in vec4 bottom;
layout(location = 2) in vec4 detail;
layout(location = 3) in vec4 color;
layout(location = 0) out vec4 v_color;
layout(location = 1) out vec2 v_at;
layout(location = 2) flat out vec4 v_detail;
// The middle and the rim share their corners, with no pixel between them.
invariant gl_Position;

void main() {
    const int corners[6] = int[](0, 1, 2, 0, 2, 3);
    int corner = corners[gl_VertexIndex % 6];
    int part = gl_VertexIndex / 6;
    bool inner = part == 1;
    if (part > 1) {
        inner = corner >= 2;
        corner = (part - 2 + int(corner == 1 || corner == 2)) % 4;
    }
    vec4 pair = corner < 2 ? top : bottom;
    vec2 place = corner == 0 || corner == 2 ? pair.xy : pair.zw;
    vec2 side = vec2(corner == 1 || corner == 2 ? 1.0 : -1.0, corner >= 2 ? 1.0 : -1.0);
    vec2 edge = detail.xy + 0.5;
    v_at = side * edge;
    if (inner) {
        // Inside of the round corners, and half a pixel or more from any edge.
        v_at = side * (detail.xy - 0.2929 * detail.z - 1.0);
        vec2 from = v_at / edge;
        place = 0.5 * (top.xy + bottom.xy + from.x * (top.zw - top.xy)
                                          + from.y * (bottom.zw - top.xy));
    }
    v_color = color;
    v_detail = detail;
    gl_Position = vec4(place, 0.0, 1.0);
}
