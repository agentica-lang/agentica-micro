#version 450
layout(push_constant) uniform View {
    mat4 view;
    vec4 to_sun;
    vec4 sun;
    vec4 ambient;
};
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec4 color;
layout(location = 3) in vec4 row_x;
layout(location = 4) in vec4 row_y;
layout(location = 5) in vec4 row_z;
layout(location = 6) in vec4 tint;
layout(location = 0) out vec3 v_color;
void main() {
    vec4 at = vec4(position, 1.0);
    vec3 world = vec3(dot(row_x, at), dot(row_y, at), dot(row_z, at));
    vec3 facing = normalize(vec3(
        dot(row_x.xyz, normal), dot(row_y.xyz, normal), dot(row_z.xyz, normal)));
    vec3 light = ambient.rgb + sun.rgb * max(dot(facing, to_sun.xyz), 0.0);
    v_color = color.rgb * tint.rgb * min(light, vec3(1.0));
    gl_Position = view * vec4(world, 1.0);
}
