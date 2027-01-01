// Draws the meshes of `Scene` with WebGL2, before the quads of their frame. The
// shaders are those of `crates/adapters/vulkan/shaders/scene.*`, with the place of
// WebGL, where y goes up and the depth goes from -1 to 1.

// As `mesh::VERTEX`, `Instance`, `Uniforms` and `Run` of micro-canvas.
const VERTEX_BYTES = 28;
const PART_BYTES = 52;
export const VIEW_FLOATS = 28;
export const MESH_RUN_WORDS = 3;

const vertex = `#version 300 es
precision highp float;
uniform mat4 view;
uniform vec4 lights[3];
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec4 color;
layout(location = 3) in vec4 row_x;
layout(location = 4) in vec4 row_y;
layout(location = 5) in vec4 row_z;
layout(location = 6) in vec4 tint;
out vec3 v_color;

void main() {
    vec4 at = vec4(position, 1.0);
    vec3 world = vec3(dot(row_x, at), dot(row_y, at), dot(row_z, at));
    vec3 facing = normalize(vec3(
        dot(row_x.xyz, normal), dot(row_y.xyz, normal), dot(row_z.xyz, normal)));
    vec3 to_sun = lights[0].xyz, sun = lights[1].rgb, ambient = lights[2].rgb;
    vec3 light = ambient + sun * max(dot(facing, to_sun), 0.0);
    v_color = color.rgb * tint.rgb * min(light, vec3(1.0));
    vec4 place = view * vec4(world, 1.0);
    gl_Position = vec4(place.x, -place.y, 2.0 * place.z - place.w, place.w);
}`;

const fragment = `#version 300 es
precision highp float;
in vec3 v_color;
out vec4 o_color;
void main() {
    o_color = vec4(v_color, 1.0);
}`;

// `link` makes a program of two shaders.
export function meshes(gl, link) {
  const program = link(vertex, fragment);
  const [view, lights] = ["view", "lights"].map((name) => gl.getUniformLocation(program, name));
  const kept = new Map();
  const places = gl.createBuffer();
  // So that the quads find their own arrays as they left them.
  const arrays = gl.createVertexArray();
  gl.bindVertexArray(arrays);
  for (let place = 0; place < 7; place++) {
    gl.enableVertexAttribArray(place);
    gl.vertexAttribDivisor(place, place < 3 ? 0 : 1);
  }
  gl.bindVertexArray(null);

  function fill(target, bytes) {
    const buffer = gl.createBuffer();
    gl.bindBuffer(target, buffer);
    gl.bufferData(target, bytes, gl.STATIC_DRAW);
    return buffer;
  }

  // The indexes, of 16 bits, come after the vertices.
  function keep(number, data, start) {
    const vertices = fill(gl.ARRAY_BUFFER, data.subarray(0, start));
    const indexes = fill(gl.ELEMENT_ARRAY_BUFFER, data.subarray(start));
    kept.set(number, { vertices, indexes, count: (data.length - start) / 2 });
  }

  function forget(number) {
    const { vertices, indexes } = kept.get(number);
    // A buffer lives on in the arrays that are not bound.
    gl.bindVertexArray(arrays);
    gl.deleteBuffer(vertices);
    gl.deleteBuffer(indexes);
    gl.bindVertexArray(null);
    kept.delete(number);
  }

  function draw(seen, parts, runs) {
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.CULL_FACE);
    gl.disable(gl.BLEND);
    gl.clear(gl.DEPTH_BUFFER_BIT);
    gl.useProgram(program);
    gl.uniformMatrix4fv(view, false, seen.subarray(0, 16));
    gl.uniform4fv(lights, seen.subarray(16));
    gl.bindVertexArray(arrays);
    gl.bindBuffer(gl.ARRAY_BUFFER, places);
    gl.bufferData(gl.ARRAY_BUFFER, parts, gl.STREAM_DRAW);
    for (let at = 0; at < runs.length; at += MESH_RUN_WORDS) {
      const [number, first, count] = runs.subarray(at, at + MESH_RUN_WORDS);
      const mesh = kept.get(number);
      gl.bindBuffer(gl.ARRAY_BUFFER, mesh.vertices);
      gl.vertexAttribPointer(0, 3, gl.FLOAT, false, VERTEX_BYTES, 0);
      gl.vertexAttribPointer(1, 3, gl.FLOAT, false, VERTEX_BYTES, 12);
      gl.vertexAttribPointer(2, 4, gl.UNSIGNED_BYTE, true, VERTEX_BYTES, 24);
      gl.bindBuffer(gl.ARRAY_BUFFER, places);
      const start = first * PART_BYTES;
      for (let row = 0; row < 3; row++) {
        gl.vertexAttribPointer(3 + row, 4, gl.FLOAT, false, PART_BYTES, start + 16 * row);
      }
      gl.vertexAttribPointer(6, 4, gl.UNSIGNED_BYTE, true, PART_BYTES, start + 48);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, mesh.indexes);
      gl.drawElementsInstanced(gl.TRIANGLES, mesh.count, gl.UNSIGNED_SHORT, 0, count);
    }
    gl.bindVertexArray(null);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.CULL_FACE);
    gl.enable(gl.BLEND);
  }

  return { keep, forget, draw };
}
