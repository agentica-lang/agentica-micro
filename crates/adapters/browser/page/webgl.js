// Draws the quads of a frame with WebGL2. The shaders are those of
// `crates/adapters/vulkan/shaders/`, which say what they do, with the places
// upside down: the first row of a picture is the last one of WebGL.
import { meshes } from "./meshes.js";

const QUAD_BYTES = 52;
const RUN_WORDS = 6;

const attributes = `#version 300 es
precision highp float;
layout(location = 0) in vec4 top;
layout(location = 1) in vec4 bottom;
layout(location = 2) in vec4 detail;
layout(location = 3) in vec4 color;
out vec4 v_color;
out vec2 v_at;
flat out vec4 v_detail;
const int corners[6] = int[](0, 1, 2, 0, 2, 3);
`;

const canvasVertex = `${attributes}
void main() {
    int corner = corners[gl_VertexID];
    vec4 pair = corner < 2 ? top : bottom;
    bool first = corner == 0 || corner == 2;
    vec2 side = vec2(corner == 1 || corner == 2, corner >= 2);
    v_color = color;
    v_at = detail.w < 0.0 ? (2.0 * side - 1.0) * (detail.xy + 0.5)
                          : mix(detail.xy, detail.zw, side);
    v_detail = detail;
    vec2 place = first ? pair.xy : pair.zw;
    gl_Position = vec4(place.x, -place.y, 0.0, 1.0);
}`;

const largeVertex = `${attributes}
invariant gl_Position;

void main() {
    int corner = corners[gl_VertexID % 6];
    int part = gl_VertexID / 6;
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
        v_at = side * (detail.xy - 0.2929 * detail.z - 1.0);
        vec2 from = v_at / edge;
        place = 0.5 * (top.xy + bottom.xy + from.x * (top.zw - top.xy)
                                          + from.y * (bottom.zw - top.xy));
    }
    v_color = color;
    v_detail = detail;
    gl_Position = vec4(place.x, -place.y, 0.0, 1.0);
}`;

const canvasFragment = `#version 300 es
precision highp float;
uniform sampler2D tex;
in vec4 v_color;
in vec2 v_at;
flat in vec4 v_detail;
out vec4 o_color;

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
}`;

const plainFragment = `#version 300 es
precision highp float;
in vec4 v_color;
out vec4 o_color;
void main() {
    o_color = v_color;
}`;

export function webgl(view) {
  const gl = view.getContext("webgl2", {
    alpha: false,
    antialias: false,
    powerPreference: "high-performance",
  });
  if (!gl) throw new Error("this browser has no WebGL2, which Canvas needs");

  function program(vertex, fragment) {
    const made = gl.createProgram();
    for (const [kind, source] of [
      [gl.VERTEX_SHADER, vertex],
      [gl.FRAGMENT_SHADER, fragment],
    ]) {
      const shader = gl.createShader(kind);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(made, shader);
    }
    gl.linkProgram(made);
    // With the GPU lost again nothing links: the page gets one more, and calls.
    if (!gl.getProgramParameter(made, gl.LINK_STATUS) && !gl.isContextLost()) {
      const logs = gl.getAttachedShaders(made).map((shader) => gl.getShaderInfoLog(shader));
      throw new Error(`WebGL2: ${gl.getProgramInfoLog(made)} ${logs.join(" ")}`);
    }
    return made;
  }

  // The order is that of `Run::program` in `src/painter.rs`.
  const programs = [
    program(canvasVertex, canvasFragment),
    program(largeVertex, plainFragment),
    program(largeVertex, canvasFragment),
  ];
  const textures = new Map();
  const texture = (number) => gl.bindTexture(gl.TEXTURE_2D, textures.get(number));
  const places = gl.createBuffer();
  for (let place = 0; place < 4; place++) {
    gl.enableVertexAttribArray(place);
    gl.vertexAttribDivisor(place, 1);
  }
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);

  function keep(number, width, height) {
    textures.set(number, gl.createTexture());
    texture(number);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, width, height);
    for (const [name, value] of [
      [gl.TEXTURE_MIN_FILTER, gl.NEAREST],
      [gl.TEXTURE_MAG_FILTER, gl.NEAREST],
      [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
    ]) {
      gl.texParameteri(gl.TEXTURE_2D, name, value);
    }
  }

  function copy(number, x, y, width, height, pixels) {
    texture(number);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, x, y, width, height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  }
  // What a run with no image has.
  keep(0, 1, 1);

  function forget(number) {
    gl.deleteTexture(textures.get(number));
    textures.delete(number);
  }

  function clear(red, green, blue) {
    gl.viewport(0, 0, view.width, view.height);
    gl.clearColor(red, green, blue, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
  }

  function draw(quads, runs) {
    gl.bindBuffer(gl.ARRAY_BUFFER, places);
    gl.bufferData(gl.ARRAY_BUFFER, quads, gl.STREAM_DRAW);
    for (let at = 0; at < runs.length; at += RUN_WORDS) {
      const [first, count, number, program, vertex, vertices] = runs.subarray(at, at + RUN_WORDS);
      gl.useProgram(programs[program]);
      texture(number);
      const start = first * QUAD_BYTES;
      for (let place = 0; place < 3; place++) {
        gl.vertexAttribPointer(place, 4, gl.FLOAT, false, QUAD_BYTES, start + 16 * place);
      }
      gl.vertexAttribPointer(3, 4, gl.UNSIGNED_BYTE, true, QUAD_BYTES, start + 48);
      gl.drawArraysInstanced(gl.TRIANGLES, vertex, vertices, count);
    }
  }

  // From the first mesh on, so a program with none pays nothing.
  let solid;
  const scene = () => (solid ??= meshes(gl, program));

  return { keep, copy, forget, clear, draw, scene, QUAD_BYTES, RUN_WORDS };
}
