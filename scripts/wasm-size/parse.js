// Zero-dependency WebAssembly binary section & name-section parser.
// Reads section byte sizes, imported function count, defined code body ranges,
// and the custom "name" section's function-name subsection.

const decoder = new TextDecoder("utf-8");

export const WASM_SECTION_NAMES = {
  0: "custom",
  1: "type",
  2: "import",
  3: "function",
  4: "table",
  5: "memory",
  6: "global",
  7: "export",
  8: "start",
  9: "element",
  10: "code",
  11: "data",
  12: "dataCount",
};

/** Decode an unsigned LEB128 integer starting at `pos`. */
export function readLeb128(bytes, pos) {
  let result = 0;
  let shift = 0;
  let cursor = pos;
  while (cursor < bytes.length) {
    const byte = bytes[cursor++];
    result += (byte & 0x7f) * 2 ** shift;
    if ((byte & 0x80) === 0) {
      return [result, cursor];
    }
    shift += 7;
    if (shift > 53) {
      throw new RangeError(`LEB128 integer overflow at byte ${pos}`);
    }
  }
  throw new RangeError(`Truncated LEB128 integer at byte ${pos}`);
}

/** Decode a length-prefixed UTF-8 string starting at `pos`. */
export function readUtf8Name(bytes, pos) {
  const [len, start] = readLeb128(bytes, pos);
  const end = start + len;
  if (end > bytes.length) {
    throw new RangeError(`Truncated UTF-8 name at byte ${pos}`);
  }
  return [decoder.decode(bytes.subarray(start, end)), end];
}

/** Count imported functions (kind === 0) in a WASM import section payload. */
export function countImportedFunctions(bytes, pos) {
  let count;
  let cursor = pos;
  let imported = 0;
  [count, cursor] = readLeb128(bytes, cursor);
  for (let i = 0; i < count; i++) {
    [, cursor] = readUtf8Name(bytes, cursor); // module
    [, cursor] = readUtf8Name(bytes, cursor); // field
    const kind = bytes[cursor++];
    if (kind === 0) {
      [, cursor] = readLeb128(bytes, cursor); // type index
      imported++;
    } else if (kind === 1) {
      cursor += 1; // reftype
      const flags = bytes[cursor++];
      [, cursor] = readLeb128(bytes, cursor);
      if (flags & 1) [, cursor] = readLeb128(bytes, cursor);
    } else if (kind === 2) {
      const flags = bytes[cursor++];
      [, cursor] = readLeb128(bytes, cursor);
      if (flags & 1) [, cursor] = readLeb128(bytes, cursor);
    } else if (kind === 3) {
      cursor += 2; // valtype + mutability
    } else if (kind === 4) {
      cursor += 1; // tag attribute
      [, cursor] = readLeb128(bytes, cursor);
    } else {
      throw new RangeError(`Unknown WASM import kind ${kind} at byte ${cursor - 1}`);
    }
  }
  return imported;
}

/** Read `[start, end]` byte offsets for every defined function body in section 10. */
export function readCodeBodies(bytes, pos) {
  const bodies = [];
  let count;
  let cursor = pos;
  [count, cursor] = readLeb128(bytes, cursor);
  for (let i = 0; i < count; i++) {
    let size;
    [size, cursor] = readLeb128(bytes, cursor);
    if (cursor + size > bytes.length) {
      throw new RangeError(`Truncated function body ${i} at byte ${cursor}`);
    }
    bodies.push([cursor, cursor + size]);
    cursor += size;
  }
  return bodies;
}

/** Parse subsection 1 (function names) of a custom `"name"` section into `names`. */
export function readNameSubsection(bytes, pos, end, names) {
  let cursor = pos;
  while (cursor < end) {
    const subId = bytes[cursor++];
    let subSize;
    [subSize, cursor] = readLeb128(bytes, cursor);
    const subEnd = Math.min(cursor + subSize, end);
    if (subId === 1) {
      let count;
      let p = cursor;
      [count, p] = readLeb128(bytes, p);
      for (let i = 0; i < count && p < subEnd; i++) {
        let index;
        let name;
        [index, p] = readLeb128(bytes, p);
        [name, p] = readUtf8Name(bytes, p);
        names.set(index, name);
      }
    }
    cursor = subEnd;
  }
}

/** Parse a WASM binary into section sizes, import count, function names, and code bodies. */
export function parseWasmSections(bytes) {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  if (
    view.length < 8 ||
    view[0] !== 0x00 ||
    view[1] !== 0x61 ||
    view[2] !== 0x73 ||
    view[3] !== 0x6d
  ) {
    throw new Error("Invalid WebAssembly binary: missing \\0asm magic header");
  }

  const sections = {};
  const names = new Map();
  let bodies = [];
  let importedFunctions = 0;
  let pos = 8;

  while (pos < view.length) {
    const sectionStart = pos;
    const id = view[pos++];
    let size;
    [size, pos] = readLeb128(view, pos);
    const end = pos + size;
    if (end > view.length) {
      throw new RangeError(`Truncated WASM section ${id} at byte ${sectionStart}`);
    }

    const sectionTotalBytes = end - sectionStart;
    if (id === 0) {
      const [customName, payloadPos] = readUtf8Name(view, pos);
      const key = `custom:${customName}`;
      sections[key] = (sections[key] || 0) + sectionTotalBytes;
      sections.custom = (sections.custom || 0) + sectionTotalBytes;
      if (customName === "name") {
        readNameSubsection(view, payloadPos, end, names);
      }
    } else {
      const key = WASM_SECTION_NAMES[id] || `section_${id}`;
      sections[key] = (sections[key] || 0) + sectionTotalBytes;
      if (id === 2) {
        importedFunctions = countImportedFunctions(view, pos);
      } else if (id === 10) {
        bodies = readCodeBodies(view, pos);
      }
    }

    pos = end;
  }

  return {
    totalBytes: view.length,
    sections,
    importedFunctions,
    names,
    bodies,
  };
}
