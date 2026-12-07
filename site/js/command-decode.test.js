import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CommandBufferError, LIGHT_STRIDE, MAGIC, MAX_LIGHTS, VERSION, VERTEX_STRIDE, decodeCommands,
} from "./command-decode.js";

const head = (op, len) => op | (len << 8);
const f = (x) => new Uint32Array(Float32Array.of(x).buffer)[0];
const words = (...cmds) => Uint32Array.from([MAGIC, VERSION, ...cmds.flat()]);

/** A SetLights command (opcode 13) carrying `n` lights whose first float is its index. */
const lights = (n) => {
  const payload = [];
  for (let i = 0; i < n; i++) payload.push(f(i), ...Array(LIGHT_STRIDE - 1).fill(0));
  return [head(13, n * LIGHT_STRIDE), ...payload];
};

describe("decodeCommands lights", () => {
  // One light decodes to a lights command with count 1 and its sixteen floats, as Rust packed them.
  it("decodes one light", () => {
    const [c] = decodeCommands(words(lights(1)));
    assert.equal(c.op, "lights");
    assert.equal(c.count, 1);
    assert.equal(c.value.length, LIGHT_STRIDE);
  });

  // Eight lights, the most the PBR shader holds, decode in order.
  it("decodes eight lights", () => {
    const [c] = decodeCommands(words(lights(MAX_LIGHTS)));
    assert.equal(c.count, 8);
    assert.equal(c.value[7 * LIGHT_STRIDE], 7);
  });

  // An empty light array is valid: a PBR frame lit only by ambient light.
  it("decodes zero lights", () => {
    assert.deepEqual(decodeCommands(words(lights(0))).map((c) => c.count), [0]);
  });

  // A ninth light is refused rather than silently dropped on the GPU, matching the Rust decoder.
  it("rejects a ninth light", () => {
    assert.throws(
      () => decodeCommands(words(lights(9))),
      (e) => e instanceof CommandBufferError && /9 lights at word 2; at most 8/.test(e.message),
    );
  });

  // A payload that is not a whole number of lights is refused as a bad length.
  it("rejects a partial light", () => {
    assert.throws(() => decodeCommands(words([head(13, 5), 0, 0, 0, 0, 0])), /bad length 5 for opcode 13/);
  });
});

describe("decodeCommands updateMesh", () => {
  // Opcode 21 carries a mesh id then whole vertices of six floats
  // (position and normal), decoded bit for bit as Rust wrote them.
  it("decodes a mesh id and its vertices", () => {
    const v = [0.5, -1.25, 2, 0, 1, 0];
    const [c] = decodeCommands(words([head(21, 1 + VERTEX_STRIDE), 4, ...v.map(f)]));
    assert.equal(c.op, "updateMesh");
    assert.equal(c.id, 4);
    assert.deepEqual(Array.from(c.vertices), v);
  });

  // Seven floats is not a whole vertex, and a missing mesh id is no
  // update at all: both are length errors, matching the Rust decoder.
  it("rejects partial vertices and a missing mesh id", () => {
    assert.throws(() => decodeCommands(words([head(21, 8), 4, ...Array(7).fill(0)])), /bad length 8 for opcode 21/);
    assert.throws(() => decodeCommands(words([head(21, 0)])), /bad length 0 for opcode 21/);
  });
});

describe("decodeCommands volume", () => {
  // BindVolume (opcode 22) carries one word, the id of the smoke volume the ray-marching shader samples.
  it("decodes a volume bind", () => {
    assert.deepEqual(decodeCommands(words([head(22, 1), 3])), [{ op: "volume", id: 3 }]);
  });

  // A volume bind without its id is refused, as the Rust decoder refuses it.
  it("rejects a volume bind with no id", () => {
    assert.throws(() => decodeCommands(words([head(22, 0)])), /bad length 0 for opcode 22/);
  });
});

describe("decodeCommands projector", () => {
  // BindProjector (opcode 23) carries one word, the id of the texture a
  // projector light throws, like the garden picture a camera obscura's
  // hole paints on its screen.
  it("decodes a projector bind", () => {
    assert.deepEqual(decodeCommands(words([head(23, 1), 0])), [{ op: "projector", id: 0 }]);
    assert.deepEqual(decodeCommands(words([head(23, 1), 7])), [{ op: "projector", id: 7 }]);
  });

  // A projector bind without its texture id, or with extra words, is
  // refused, as the Rust decoder refuses it.
  it("rejects a projector bind of the wrong length", () => {
    assert.throws(() => decodeCommands(words([head(23, 0)])), /bad length 0 for opcode 23/);
    assert.throws(() => decodeCommands(words([head(23, 2), 1, 2])), /bad length 2 for opcode 23/);
  });
});
