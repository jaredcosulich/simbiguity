// Zero-dependency Rust symbol demangler (v0 RFC 2603 + legacy _ZN...E) and
// crate / category / generic-stem classifier for WASM function names.

const BASIC_V0_TYPES = {
  a: "i8",
  b: "bool",
  c: "char",
  d: "f64",
  e: "str",
  f: "f32",
  h: "u8",
  i: "isize",
  j: "usize",
  l: "i32",
  m: "u32",
  n: "i128",
  o: "u128",
  s: "i16",
  t: "u16",
  u: "()",
  v: "...",
  x: "i64",
  y: "u64",
  z: "!",
  p: "_",
};

const LEGACY_ESCAPES = [
  [/\$SP\$/g, "@"],
  [/\$BP\$/g, "*"],
  [/\$RF\$/g, "&"],
  [/\$LT\$/g, "<"],
  [/\$GT\$/g, ">"],
  [/\$LP\$/g, "("],
  [/\$RP\$/g, ")"],
  [/\$C\$/g, ","],
  [/\$u20\$/g, " "],
  [/\$u27\$/g, "'"],
  [/\$u3b\$/g, ";"],
  [/\$u5b\$/g, "["],
  [/\$u5d\$/g, "]"],
  [/\$u7b\$/g, "{"],
  [/\$u7d\$/g, "}"],
  [/\$u7e\$/g, "~"],
];

function decodeBase62(str, pos) {
  let cursor = pos;
  if (str[cursor] === "_") {
    return [0, cursor + 1];
  }
  let val = 0;
  while (cursor < str.length && str[cursor] !== "_") {
    const ch = str.charCodeAt(cursor++);
    let digit;
    if (ch >= 48 && ch <= 57) digit = ch - 48;
    else if (ch >= 97 && ch <= 122) digit = ch - 97 + 10;
    else if (ch >= 65 && ch <= 90) digit = ch - 65 + 36;
    else throw new Error(`Invalid base62 char at ${cursor - 1}`);
    val = val * 62 + digit;
  }
  if (str[cursor] !== "_") throw new Error(`Unterminated base62 at ${pos}`);
  return [val + 1, cursor + 1];
}

function decodeDecimal(str, pos) {
  let cursor = pos;
  if (str[cursor] === "0") return [0, cursor + 1];
  let val = 0;
  while (cursor < str.length) {
    const ch = str.charCodeAt(cursor);
    if (ch < 48 || ch > 57) break;
    val = val * 10 + (ch - 48);
    cursor++;
  }
  if (cursor === pos) throw new Error(`Expected decimal at ${pos}`);
  return [val, cursor];
}

function createV0Parser(sym) {
  const s = sym.startsWith("_R") ? sym.slice(2) : sym.slice(1);
  let depth = 0;

  function guard(fn) {
    if (++depth > 96) throw new Error("v0 recursion limit");
    try {
      return fn();
    } finally {
      depth--;
    }
  }

  function parseDisambiguator(pos) {
    if (s[pos] === "s") {
      const [val, next] = decodeBase62(s, pos + 1);
      return [val + 1, next];
    }
    return [0, pos];
  }

  function parseIdent(pos) {
    let cursor = pos;
    let isPunycode = false;
    if (s[cursor] === "u") {
      isPunycode = true;
      cursor++;
    }
    let len;
    [len, cursor] = decodeDecimal(s, cursor);
    if (s[cursor] === "_") cursor++;
    const raw = s.slice(cursor, cursor + len);
    cursor += len;
    return [isPunycode ? raw : raw, cursor];
  }

  function parsePath(pos) {
    return guard(() => {
      const tag = s[pos];
      if (tag === "C") {
        let cursor = pos + 1;
        [, cursor] = parseDisambiguator(cursor);
        const [ident, next] = parseIdent(cursor);
        return [ident, next];
      }
      if (tag === "M") {
        let cursor = pos + 1;
        [, cursor] = parseDisambiguator(cursor);
        [, cursor] = parsePath(cursor); // impl-path (ignored in display)
        const [ty, next] = parseType(cursor);
        return [`<${ty}>`, next];
      }
      if (tag === "X") {
        let cursor = pos + 1;
        [, cursor] = parseDisambiguator(cursor);
        [, cursor] = parsePath(cursor); // impl-path
        let ty;
        [ty, cursor] = parseType(cursor);
        let tr;
        [tr, cursor] = parsePath(cursor);
        return [`<${ty} as ${tr}>`, cursor];
      }
      if (tag === "Y") {
        let cursor = pos + 1;
        let ty;
        [ty, cursor] = parseType(cursor);
        let tr;
        [tr, cursor] = parsePath(cursor);
        return [`<${ty} as ${tr}>`, cursor];
      }
      if (tag === "N") {
        const ns = s[pos + 1];
        let cursor = pos + 2;
        let parent;
        [parent, cursor] = parsePath(cursor);
        let dis;
        [dis, cursor] = parseDisambiguator(cursor);
        let ident;
        [ident, cursor] = parseIdent(cursor);
        if (ns === "C") {
          const suffix = ident ? `{closure:${ident}#${dis}}` : `{closure#${dis}}`;
          return [`${parent}::${suffix}`, cursor];
        }
        if (ns === "S") {
          return [`${parent}::{shim:${ident || "vtable"}#${dis}}`, cursor];
        }
        if (!ident) return [parent, cursor];
        return [`${parent}::${ident}`, cursor];
      }
      if (tag === "I") {
        let cursor = pos + 1;
        let base;
        [base, cursor] = parsePath(cursor);
        const args = [];
        while (cursor < s.length && s[cursor] !== "E") {
          let arg;
          [arg, cursor] = parseGenericArg(cursor);
          if (arg !== null) args.push(arg);
        }
        if (s[cursor] === "E") cursor++;
        return [args.length > 0 ? `${base}<${args.join(", ")}>` : base, cursor];
      }
      if (tag === "B") {
        const [backPos, next] = decodeBase62(s, pos + 1);
        const [resolved] = parsePath(backPos);
        return [resolved, next];
      }
      throw new Error(`Unexpected v0 path tag '${tag}' at ${pos}`);
    });
  }

  function parseGenericArg(pos) {
    if (s[pos] === "L") {
      const [, next] = decodeBase62(s, pos + 1);
      return [null, next]; // lifetime
    }
    if (s[pos] === "K") {
      return parseConst(pos + 1);
    }
    return parseType(pos);
  }

  function parseConst(pos) {
    const tag = s[pos];
    if (tag === "p") return ["_", pos + 1];
    if (tag === "B") {
      const [backPos, next] = decodeBase62(s, pos + 1);
      const [resolved] = parseConst(backPos);
      return [resolved, next];
    }
    let cursor = pos;
    let ty;
    [ty, cursor] = parseType(cursor);
    if (s[cursor] === "n") cursor++;
    let hex = "";
    while (cursor < s.length && s[cursor] !== "_") {
      hex += s[cursor++];
    }
    if (s[cursor] === "_") cursor++;
    const num = hex ? parseInt(hex, 16) : 0;
    return [Number.isFinite(num) ? `${num}` : `const:${ty}`, cursor];
  }

  function parseType(pos) {
    return guard(() => {
      const tag = s[pos];
      if (Object.prototype.hasOwnProperty.call(BASIC_V0_TYPES, tag)) {
        return [BASIC_V0_TYPES[tag], pos + 1];
      }
      if (tag === "A") {
        let cursor = pos + 1;
        let ty;
        [ty, cursor] = parseType(cursor);
        let len;
        [len, cursor] = parseConst(cursor);
        return [`[${ty}; ${len}]`, cursor];
      }
      if (tag === "S") {
        const [ty, next] = parseType(pos + 1);
        return [`[${ty}]`, next];
      }
      if (tag === "T") {
        let cursor = pos + 1;
        const elems = [];
        while (cursor < s.length && s[cursor] !== "E") {
          let elem;
          [elem, cursor] = parseType(cursor);
          elems.push(elem);
        }
        if (s[cursor] === "E") cursor++;
        return [`(${elems.join(", ")})`, cursor];
      }
      if (tag === "R" || tag === "Q") {
        let cursor = pos + 1;
        if (s[cursor] === "L") {
          [, cursor] = decodeBase62(s, cursor + 1);
        }
        const [ty, next] = parseType(cursor);
        return [tag === "Q" ? `&mut ${ty}` : `&${ty}`, next];
      }
      if (tag === "P" || tag === "O") {
        const [ty, next] = parseType(pos + 1);
        return [tag === "O" ? `*mut ${ty}` : `*const ${ty}`, next];
      }
      if (tag === "F") {
        let cursor = pos + 1;
        if (s[cursor] === "G") {
          [, cursor] = decodeBase62(s, cursor + 1);
        }
        if (s[cursor] === "U") cursor++;
        if (s[cursor] === "K") {
          cursor++;
          if (s[cursor] === "C") cursor++;
          else [, cursor] = parseIdent(cursor);
        }
        const params = [];
        while (cursor < s.length && s[cursor] !== "E") {
          let p;
          [p, cursor] = parseType(cursor);
          params.push(p);
        }
        if (s[cursor] === "E") cursor++;
        const [ret, next] = parseType(cursor);
        return [`fn(${params.join(", ")}) -> ${ret}`, next];
      }
      if (tag === "D") {
        let cursor = pos + 1;
        if (s[cursor] === "G") {
          [, cursor] = decodeBase62(s, cursor + 1);
        }
        const bounds = [];
        while (cursor < s.length && s[cursor] !== "E") {
          let tr;
          [tr, cursor] = parsePath(cursor);
          while (s[cursor] === "p") {
            let assoc;
            [assoc, cursor] = parseIdent(cursor + 1);
            let aty;
            [aty, cursor] = parseType(cursor);
            tr = `${tr}<${assoc}=${aty}>`;
          }
          bounds.push(tr);
        }
        if (s[cursor] === "E") cursor++;
        if (s[cursor] === "L") {
          [, cursor] = decodeBase62(s, cursor + 1);
        }
        return [`dyn ${bounds.join(" + ")}`, cursor];
      }
      if (tag === "B") {
        const [backPos, next] = decodeBase62(s, pos + 1);
        const [resolved] = parseType(backPos);
        return [resolved, next];
      }
      return parsePath(pos);
    });
  }

  return () => {
    const [name] = parsePath(0);
    return name;
  };
}

function demangleLegacy(raw) {
  let cursor = raw.startsWith("_ZN") ? 3 : 2;
  const parts = [];
  while (cursor < raw.length && raw[cursor] !== "E") {
    let len = 0;
    const start = cursor;
    while (cursor < raw.length && raw[cursor] >= "0" && raw[cursor] <= "9") {
      len = len * 10 + (raw.charCodeAt(cursor++) - 48);
    }
    if (cursor === start || cursor + len > raw.length) {
      return raw;
    }
    let seg = raw.slice(cursor, cursor + len);
    cursor += len;
    for (const [pattern, replacement] of LEGACY_ESCAPES) {
      seg = seg.replace(pattern, replacement);
    }
    parts.push(seg);
  }
  if (parts.length > 1 && /^h[0-9a-f]{16}$/.test(parts[parts.length - 1])) {
    parts.pop();
  }
  return parts.join("::");
}

/** Demangle a Rust v0 (`_R...`) or legacy (`_ZN...E`) symbol name; pass plain names through. */
export function demangleRustSymbol(rawName) {
  if (!rawName || typeof rawName !== "string") return "";
  if (rawName.startsWith("_R") || rawName.startsWith("R")) {
    if (rawName.startsWith("_R")) {
      try {
        return createV0Parser(rawName)();
      } catch {
        return rawName;
      }
    }
  }
  if (rawName.startsWith("_ZN") || rawName.startsWith("ZN")) {
    return demangleLegacy(rawName);
  }
  return rawName;
}

/** Extract the owning crate name from a demangled Rust or plain WASM symbol. */
export function classifyCrate(demangledName) {
  if (!demangledName) return "unknown";
  if (demangledName.startsWith("<unknown_")) return "unknown";

  // Trait impl `<Type as Trait>::method` or inherent `<Type>::method`
  if (demangledName.startsWith("<")) {
    // Prefer a simbiguity_* crate if either self-type or trait belongs to one
    const simMatch = demangledName.match(/\b(simbiguity_[a-z0-9_]+)::/);
    if (simMatch) return simMatch[1];
    const firstCrate = demangledName.match(/^<(?:\*(?:const|mut)\s+|&(?:mut\s+)?)?([a-zA-Z_][a-zA-Z0-9_]*)::/);
    if (firstCrate) return firstCrate[1];
    const asTrait = demangledName.match(/\bas\s+([a-zA-Z_][a-zA-Z0-9_]*)::/);
    if (asTrait) return asTrait[1];
  }

  const head = demangledName.match(/^([a-zA-Z_][a-zA-Z0-9_]*)::/);
  if (head) return head[1];

  if (demangledName.startsWith("__")) return "compiler_rt";
  return "<export>";
}

/** Tag a demangled symbol into a high-level diagnostic category. */
export function classifyCategory(demangledName) {
  if (!demangledName) return "other";
  if (
    demangledName.includes("core::fmt::float") ||
    demangledName.includes("flt2dec") ||
    demangledName.includes("dec2flt")
  ) {
    return "float_fmt";
  }
  if (
    demangledName.includes("core::fmt") ||
    demangledName.includes("alloc::fmt") ||
    demangledName.includes("Display::fmt") ||
    demangledName.includes("Debug::fmt")
  ) {
    return "fmt";
  }
  if (
    demangledName.includes("core::panicking") ||
    demangledName.includes("core::slice::index") ||
    demangledName.includes("panic") ||
    demangledName.includes("expect_failed") ||
    demangledName.includes("unwrap_failed")
  ) {
    return "panic";
  }
  if (
    demangledName.includes("dlmalloc") ||
    demangledName.includes("alloc::alloc") ||
    demangledName.includes("alloc::raw_vec") ||
    demangledName.startsWith("__rust_alloc")
  ) {
    return "alloc";
  }
  if (demangledName.includes("simbiguity_materials")) {
    return "materials";
  }
  if (
    demangledName.includes("simbiguity_render") ||
    demangledName.includes("simbiguity_texture") ||
    demangledName.includes("simbiguity_sky")
  ) {
    return "render";
  }
  return "other";
}

/** Collapse balanced `<...>` generic type parameters to `<_>` so monomorphizations group together. */
export function normalizeGenericStem(demangledName) {
  if (!demangledName || !demangledName.includes("<")) return demangledName || "";
  let out = "";
  let depth = 0;
  for (let i = 0; i < demangledName.length; i++) {
    const ch = demangledName[i];
    if (ch === "<") {
      if (depth === 0) out += "<_>";
      depth++;
    } else if (ch === ">") {
      if (depth > 0) depth--;
    } else if (depth === 0) {
      out += ch;
    }
  }
  return out;
}

/** Group functions that share a generic stem and occur 2+ times, sorted by total bytes desc. */
export function groupGenericStems(functions) {
  const groups = new Map();
  for (const fn of functions) {
    if (!fn.name || !fn.name.includes("<") || fn.name.startsWith("<unknown_")) {
      continue;
    }
    const stem = normalizeGenericStem(fn.name);
    let entry = groups.get(stem);
    if (!entry) {
      entry = { stem, count: 0, totalBytes: 0, maxSingleBytes: 0 };
      groups.set(stem, entry);
    }
    entry.count++;
    entry.totalBytes += fn.size;
    if (fn.size > entry.maxSingleBytes) entry.maxSingleBytes = fn.size;
  }

  return Array.from(groups.values())
    .filter((g) => g.count >= 2)
    .map((g) => ({
      stem: g.stem,
      count: g.count,
      totalBytes: g.totalBytes,
      extraBytes: g.totalBytes - g.maxSingleBytes,
    }))
    .sort((a, b) => b.extraBytes - a.extraBytes);
}
