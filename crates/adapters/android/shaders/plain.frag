#version 450
// For the areas that a shape covers whole: many times less work for each pixel
// than `canvas.frag`.
layout(location = 0) in vec4 v_color;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = v_color;
}
