// Self-contained WebAssembly 1.0 binary encoding the exact same deterministic
// latency-bound reference loop as `simbiguity_core::timing::reference_work_loop`:
//
//   state = 0x9e3779b97f4a7c15
//   acc = 1.0
//   for _ in 0..iterations:
//     state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407)
//     x = ((state >> 11) as f64) * (1.0 / (1 << 53))
//     acc = acc * 0.999999 + x * (1.0 - x) + 1e-6
//
// Compiles in < 0.1 ms with zero network fetch and runs natively inside every
// demo page for machine-independent ratio gating without bloating any bridge WASM.

const LCG_SEED = 0x9e3779b97f4a7c15n;
const LCG_MUL = 6364136223846793005n;
const LCG_ADD = 1442695040888963407n;
const UNIT_SCALE = 1 / 2 ** 53;

/** Encodes a non-negative integer as unsigned LEB128 bytes. */
export function encodeUleb128(value) {
  let n = value >>> 0;
  const out = [];
  do {
    let byte = n & 0x7f;
    n >>>= 7;
    if (n !== 0) byte |= 0x80;
    out.push(byte);
  } while (n !== 0);
  return out;
}

/** Encodes a signed 64-bit BigInt as signed LEB128 bytes (for `i64.const`). */
export function encodeSleb128I64(unsignedValue) {
  let n = BigInt.asIntN(64, unsignedValue);
  const out = [];
  let more = true;
  while (more) {
    let byte = Number(n & 0x7fn);
    n >>= 7n;
    const signBit = (byte & 0x40) !== 0;
    if ((n === 0n && !signBit) || (n === -1n && signBit)) {
      more = false;
    } else {
      byte |= 0x80;
    }
    out.push(byte);
  }
  return out;
}

/** Encodes an IEEE-754 f64 as 8 little-endian bytes (for `f64.const`). */
export function encodeF64Le(value) {
  const buf = new ArrayBuffer(8);
  new DataView(buf).setFloat64(0, value, true);
  return [...new Uint8Array(buf)];
}

function wasmSection(id, payload) {
  return [id, ...encodeUleb128(payload.length), ...payload];
}

function encodeUtf8Name(name) {
  const bytes = [...new TextEncoder().encode(name)];
  return [...encodeUleb128(bytes.length), ...bytes];
}

/**
 * Builds the ~140-byte WebAssembly module exporting `reference_work_loop(u32) -> f64`,
 * bit-identical to `simbiguity_core::timing::reference_work_loop`.
 */
export function buildReferenceWasmBytes() {
  const typeSection = wasmSection(1, [
    0x01, // 1 type
    0x60, 0x01, 0x7f, 0x01, 0x7c, // (i32) -> (f64)
  ]);
  const funcSection = wasmSection(3, [
    0x01, // 1 function
    0x00, // type index 0
  ]);
  const exportSection = wasmSection(7, [
    0x01, // 1 export
    ...encodeUtf8Name("reference_work_loop"),
    0x00, 0x00, // func 0
  ]);

  // Locals: 0=iterations(i32), 1=state(i64), 2=acc(f64), 3=x(f64)
  const body = [
    0x02, // 2 local groups
    0x01, 0x7e, // 1 x i64
    0x02, 0x7c, // 2 x f64
    0x42, ...encodeSleb128I64(LCG_SEED), // i64.const LCG_SEED
    0x21, 0x01, // local.set 1 (state)
    0x44, ...encodeF64Le(1.0), // f64.const 1.0
    0x21, 0x02, // local.set 2 (acc)
    0x02, 0x40, // block
    0x03, 0x40, //   loop
    0x20, 0x00, //     local.get 0 (iterations)
    0x45, //           i32.eqz
    0x0d, 0x01, //     br_if 1 (break block)
    0x20, 0x01, //     local.get 1 (state)
    0x42, ...encodeSleb128I64(LCG_MUL), // i64.const LCG_MUL
    0x7e, //           i64.mul
    0x42, ...encodeSleb128I64(LCG_ADD), // i64.const LCG_ADD
    0x7c, //           i64.add
    0x22, 0x01, //     local.tee 1 (state)
    0x42, 0x0b, //     i64.const 11
    0x88, //           i64.shr_u
    0xba, //           f64.convert_i64_u
    0x44, ...encodeF64Le(UNIT_SCALE), // f64.const 2^-53
    0xa2, //           f64.mul
    0x21, 0x03, //     local.set 3 (x)
    0x20, 0x02, //     local.get 2 (acc)
    0x44, ...encodeF64Le(0.999999), // f64.const 0.999999
    0xa2, //           f64.mul
    0x20, 0x03, //     local.get 3 (x)
    0x44, ...encodeF64Le(1.0), // f64.const 1.0
    0x20, 0x03, //     local.get 3 (x)
    0xa1, //           f64.sub
    0xa2, //           f64.mul
    0xa0, //           f64.add
    0x44, ...encodeF64Le(1e-6), // f64.const 1e-6
    0xa0, //           f64.add
    0x21, 0x02, //     local.set 2 (acc)
    0x20, 0x00, //     local.get 0 (iterations)
    0x41, 0x01, //     i32.const 1
    0x6b, //           i32.sub
    0x22, 0x00, //     local.tee 0
    0x0d, 0x00, //     br_if 0 (continue loop)
    0x0b, //         end loop
    0x0b, //       end block
    0x20, 0x02, // local.get 2 (acc)
    0x0b, //       end func
  ];

  const codeSection = wasmSection(10, [
    0x01, // 1 body
    ...encodeUleb128(body.length),
    ...body,
  ]);

  return new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, // magic
    0x01, 0x00, 0x00, 0x00, // version 1
    ...typeSection,
    ...funcSection,
    ...exportSection,
    ...codeSection,
  ]);
}

/** Instantiates the in-process reference WebAssembly module and returns `reference_work_loop`. */
export async function instantiateReferenceLoop() {
  const { instance } = await WebAssembly.instantiate(buildReferenceWasmBytes(), {});
  return instance.exports.reference_work_loop;
}
