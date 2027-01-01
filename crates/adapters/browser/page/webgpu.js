// Draws the quads of a frame, and the meshes of `Scene` under them, with WebGPU.
// The shaders are those of `crates/adapters/vulkan/shaders/`, which say what they
// do, with the places upside down: y goes up here.
import { MESH_RUN_WORDS, PART_BYTES, QUAD_BYTES, RUN_WORDS, VERTEX_BYTES } from "./layout.js";

const LONGEST_MS = 3000;
const DEPTH = "depth24plus";

const quadShader = `
struct Quad {
    @location(0) top: vec4f,
    @location(1) bottom: vec4f,
    @location(2) detail: vec4f,
    @location(3) color: vec4f,
}
struct Seen {
    @builtin(position) @invariant place: vec4f,
    @location(0) color: vec4f,
    @location(1) at: vec2f,
    @location(2) @interpolate(flat) detail: vec4f,
}
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var nearest: sampler;

fn corner_of(vertex: u32) -> u32 {
    var corners = array<u32, 6>(0, 1, 2, 0, 2, 3);
    return corners[vertex % 6];
}

fn place_of(quad: Quad, corner: u32) -> vec2f {
    let pair = select(quad.bottom, quad.top, corner < 2);
    return select(pair.zw, pair.xy, corner == 0 || corner == 2);
}

fn side_of(corner: u32) -> vec2f {
    return vec2f(vec2(corner == 1 || corner == 2, corner >= 2));
}

@vertex fn whole(quad: Quad, @builtin(vertex_index) vertex: u32) -> Seen {
    let corner = corner_of(vertex);
    let side = side_of(corner);
    let place = place_of(quad, corner);
    let at = select(mix(quad.detail.xy, quad.detail.zw, side),
                    (2.0 * side - 1.0) * (quad.detail.xy + 0.5), quad.detail.w < 0.0);
    return Seen(vec4f(place.x, -place.y, 0.0, 1.0), quad.color, at, quad.detail);
}

@vertex fn large(quad: Quad, @builtin(vertex_index) vertex: u32) -> Seen {
    var corner = corner_of(vertex);
    let part = vertex / 6;
    var inner = part == 1;
    if (part > 1) {
        inner = corner >= 2;
        corner = (part - 2 + u32(corner == 1 || corner == 2)) % 4;
    }
    var place = place_of(quad, corner);
    let side = 2.0 * side_of(corner) - 1.0;
    let edge = quad.detail.xy + 0.5;
    var at = side * edge;
    if (inner) {
        at = side * (quad.detail.xy - 0.2929 * quad.detail.z - 1.0);
        let inside = at / edge;
        place = 0.5 * (quad.top.xy + quad.bottom.xy + inside.x * (quad.top.zw - quad.top.xy)
                                                    + inside.y * (quad.bottom.zw - quad.top.xy));
    }
    return Seen(vec4f(place.x, -place.y, 0.0, 1.0), quad.color, at, quad.detail);
}

fn coverage(at: vec2f, side: vec2f, radius: f32) -> f32 {
    let past = abs(at) - side + radius;
    let edge = radius - length(max(past, vec2f())) - min(max(past.x, past.y), 0.0);
    return clamp(min(edge + 0.5, 2.0 * min(side.x, side.y)), 0.0, 1.0);
}

@fragment fn painted(seen: Seen) -> @location(0) vec4f {
    var color = seen.color;
    if (seen.detail.w >= 0.0) {
        color *= textureSampleLevel(tex, nearest, seen.at, 0.0);
    } else if (seen.detail.z > 0.0) {
        color.a *= coverage(seen.at, seen.detail.xy, seen.detail.z);
    }
    return color;
}

@fragment fn plain(@location(0) color: vec4f) -> @location(0) vec4f {
    return color;
}`;

const meshShader = `
struct View {
    view: mat4x4f,
    to_sun: vec4f,
    sun: vec4f,
    ambient: vec4f,
}
struct Corner {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec4f,
    @location(3) row_x: vec4f,
    @location(4) row_y: vec4f,
    @location(5) row_z: vec4f,
    @location(6) tint: vec4f,
}
struct Seen {
    @builtin(position) place: vec4f,
    @location(0) color: vec3f,
}
@group(0) @binding(0) var<uniform> scene: View;

@vertex fn placed(part: Corner) -> Seen {
    let at = vec4f(part.position, 1.0);
    let world = vec3f(dot(part.row_x, at), dot(part.row_y, at), dot(part.row_z, at));
    let facing = normalize(vec3f(
        dot(part.row_x.xyz, part.normal), dot(part.row_y.xyz, part.normal),
        dot(part.row_z.xyz, part.normal)));
    let light = scene.ambient.rgb + scene.sun.rgb * max(dot(facing, scene.to_sun.xyz), 0.0);
    let place = scene.view * vec4f(world, 1.0);
    return Seen(vec4f(place.x, -place.y, place.zw),
                part.color.rgb * part.tint.rgb * min(light, vec3f(1.0)));
}

@fragment fn solid(@location(0) color: vec3f) -> @location(0) vec4f {
    return vec4f(color, 1.0);
}`;

const places = (formats, first = 0) => {
  let offset = 0;
  return formats.map((format, at) => {
    const place = { shaderLocation: first + at, offset, format };
    offset += { float32x3: 12, float32x4: 16, unorm8x4: 4 }[format];
    return place;
  });
};
const WIDE = ["float32x4", "float32x4", "float32x4", "unorm8x4"];

async function deviceOf(software) {
  const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter) throw new Error("no adapter");
  const slow = adapter.info?.isFallbackAdapter ?? adapter.isFallbackAdapter;
  if (slow && !software) throw new Error("only one of software");
  // The canvas may be larger than what any device has.
  const { maxTextureDimension2D } = adapter.limits;
  return adapter.requestDevice({ requiredLimits: { maxTextureDimension2D } });
}

// A device may be lost when it comes, and its pipelines do not say so.
async function ready(making) {
  const device = await making;
  const lost = device.lost.then(({ message }) => {
    throw new Error(`lost at once, ${message}`);
  });
  const quads = quadPipelines(device);
  const made = quads.of().map((how) => device.createRenderPipelineAsync(how));
  const pipelines = await Promise.race([lost, Promise.all(made)]);
  return { device, quads, pipelines };
}

// The order is that of `Run::program` in `src/painter.rs`.
function quadPipelines(device) {
  const module = device.createShaderModule({ code: quadShader });
  const group = device.createBindGroupLayout({
    entries: [
      { binding: 0, visibility: GPUShaderStage.FRAGMENT, texture: {} },
      { binding: 1, visibility: GPUShaderStage.FRAGMENT, sampler: {} },
    ],
  });
  const layout = device.createPipelineLayout({ bindGroupLayouts: [group] });
  const over = { srcFactor: "src-alpha", dstFactor: "one-minus-src-alpha" };
  const targets = [
    { format: navigator.gpu.getPreferredCanvasFormat(), blend: { color: over, alpha: over } },
  ];
  const buffers = [{ arrayStride: QUAD_BYTES, stepMode: "instance", attributes: places(WIDE) }];
  // With `depthStencil` for a pass that has meshes.
  const of = (depthStencil) =>
    [
      ["whole", "painted"],
      ["large", "plain"],
      ["large", "painted"],
    ].map(([vertex, fragment]) => ({
      layout,
      vertex: { module, entryPoint: vertex, buffers },
      fragment: { module, entryPoint: fragment, targets },
      depthStencil,
    }));
  return { group, of };
}

// It fails, and the canvas is still free for another kind, when the browser has
// no device for it or does not answer in time. Then it keeps no device.
export async function webgpu(view, software) {
  const making = deviceOf(software);
  try {
    const late = new Promise((_, fail) => {
      setTimeout(() => fail(new Error("no answer")), LONGEST_MS);
    });
    const made = await Promise.race([ready(making), late]);
    const context = view.getContext("webgpu");
    if (!context) throw new Error("no context for the canvas");
    return painter(context, made);
  } catch (error) {
    making.then((device) => device.destroy()).catch(() => {});
    throw error;
  }
}

function painter(context, { device, quads, pipelines }) {
  const format = navigator.gpu.getPreferredCanvasFormat();
  context.configure({ device, format, alphaMode: "opaque" });

  // Gives the bytes of one frame to the GPU, in a buffer that grows.
  function stream(usage) {
    let buffer;
    return (bytes) => {
      if (!(buffer?.size >= bytes.byteLength)) {
        buffer?.destroy();
        const size = Math.max(4096, 2 * bytes.byteLength);
        buffer = device.createBuffer({ size, usage: usage | GPUBufferUsage.COPY_DST });
      }
      device.queue.writeBuffer(buffer, 0, bytes);
      return buffer;
    };
  }

  const nearest = device.createSampler();
  const textures = new Map();
  const fill = stream(GPUBufferUsage.VERTEX);
  let sky;
  let encoder;
  let pass;
  let depth;

  function keep(number, width, height) {
    const texture = device.createTexture({
      size: [width, height],
      format: "rgba8unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST,
    });
    const entries = [
      { binding: 0, resource: texture.createView() },
      { binding: 1, resource: nearest },
    ];
    textures.set(number, { texture, group: device.createBindGroup({ layout: quads.group, entries }) });
  }

  function copy(number, x, y, width, height, pixels) {
    const { texture } = textures.get(number);
    const layout = { bytesPerRow: 4 * width };
    device.queue.writeTexture({ texture, origin: [x, y] }, pixels, layout, [width, height]);
  }
  // What a run with no image has.
  keep(0, 1, 1);

  function forget(number) {
    textures.get(number).texture.destroy();
    textures.delete(number);
  }

  function clear(red, green, blue) {
    sky = [red, green, blue, 1];
  }

  function depthOf({ width, height }) {
    if (depth?.width !== width || depth.height !== height) {
      depth?.destroy();
      const usage = GPUTextureUsage.RENDER_ATTACHMENT;
      depth = device.createTexture({ size: [width, height], format: DEPTH, usage });
    }
    return {
      view: depth.createView(),
      depthClearValue: 1,
      depthLoadOp: "clear",
      depthStoreOp: "discard",
    };
  }

  // One pass draws the frame: `draw` ends it.
  function begin(solid) {
    const target = context.getCurrentTexture();
    encoder = device.createCommandEncoder();
    pass = encoder.beginRenderPass({
      colorAttachments: [
        { view: target.createView(), clearValue: sky, loadOp: "clear", storeOp: "store" },
      ],
      depthStencilAttachment: solid ? depthOf(target) : undefined,
    });
    return pass;
  }

  function draw(bytes, runs) {
    const programs = pass ? scene().over : pipelines;
    if (!pass) begin(false);
    pass.setVertexBuffer(0, fill(bytes));
    for (let at = 0; at < runs.length; at += RUN_WORDS) {
      const [first, count, number, program, vertex, vertices] = runs.subarray(at, at + RUN_WORDS);
      pass.setPipeline(programs[program]);
      pass.setBindGroup(0, textures.get(number).group);
      pass.draw(vertices, count, vertex, first);
    }
    pass.end();
    device.queue.submit([encoder.finish()]);
    pass = undefined;
  }

  // From the first mesh on, so a program with none pays nothing.
  let solid;
  function scene() {
    if (solid) return solid;
    const depthStencil = { format: DEPTH, depthWriteEnabled: false, depthCompare: "always" };
    const over = quads.of(depthStencil).map((how) => device.createRenderPipeline(how));
    solid = { ...meshes(device, format, stream, begin), over };
    return solid;
  }

  return { keep, copy, forget, clear, draw, scene, lost: device.lost };
}

function meshes(device, format, stream, begin) {
  const module = device.createShaderModule({ code: meshShader });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: {
      module,
      buffers: [
        { arrayStride: VERTEX_BYTES, attributes: places(["float32x3", "float32x3", "unorm8x4"]) },
        { arrayStride: PART_BYTES, stepMode: "instance", attributes: places(WIDE, 3) },
      ],
    },
    fragment: { module, targets: [{ format }] },
    primitive: { cullMode: "back" },
    depthStencil: { format: DEPTH, depthWriteEnabled: true, depthCompare: "less" },
  });
  const layout = pipeline.getBindGroupLayout(0);
  const fillView = stream(GPUBufferUsage.UNIFORM);
  const fillParts = stream(GPUBufferUsage.VERTEX);
  const kept = new Map();
  let group;

  // The indexes, of 16 bits, come after the vertices. What is written has whole
  // words, and their number may be odd.
  function keep(number, data, start) {
    const words = new Uint8Array(Math.ceil(data.length / 4) * 4);
    words.set(data);
    const usage = GPUBufferUsage.VERTEX | GPUBufferUsage.INDEX | GPUBufferUsage.COPY_DST;
    const buffer = device.createBuffer({ size: words.length, usage });
    device.queue.writeBuffer(buffer, 0, words);
    kept.set(number, { buffer, start, count: (data.length - start) / 2 });
  }

  function forget(number) {
    kept.get(number).buffer.destroy();
    kept.delete(number);
  }

  function draw(seen, parts, runs) {
    // It never grows, so the group stays.
    const buffer = fillView(seen);
    group ??= device.createBindGroup({ layout, entries: [{ binding: 0, resource: { buffer } }] });
    const pass = begin(true);
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, group);
    pass.setVertexBuffer(1, fillParts(parts));
    for (let at = 0; at < runs.length; at += MESH_RUN_WORDS) {
      const [number, first, count] = runs.subarray(at, at + MESH_RUN_WORDS);
      const { buffer, start, count: indexes } = kept.get(number);
      pass.setVertexBuffer(0, buffer, 0, start);
      pass.setIndexBuffer(buffer, "uint16", start);
      pass.drawIndexed(indexes, count, 0, 0, first);
    }
  }

  return { keep, forget, draw };
}
