// Shared WebGPU hardware-adapter gating helper and static guard against
// silent software-fallback budget passes across site/**/*.test.js.

import fs from "node:fs";
import path from "node:path";

export const HARDWARE_ADAPTER_SKIP_REASON = "requires hardware WebGPU adapter";

const NEGATED_FALLBACK_RE =
  /(?:!\s*[^|&]*(?:\bisFallbackAdapter\b|(?:\.|\?\.)\s*software\b)|(?:\bisFallbackAdapter\b|(?:\.|\?\.)\s*software\b)\s*===?\s*false\b)/;
const ASSERT_CALL_RE = /\bassert(?:\.\w+)?\s*\(/;
const SKIP_CALL_RE = /(?:\.\s*skip\s*\(|\brequireHardwareAdapter\s*\()/;

/**
 * Skips the current node:test when running on a software/fallback WebGPU adapter.
 * Returns false after calling t.skip(...) on a fallback adapter, true on hardware.
 */
export function requireHardwareAdapter(t, isFallback) {
  if (isFallback) {
    t.skip(HARDWARE_ADAPTER_SKIP_REASON);
    return false;
  }
  return true;
}

/**
 * Lists every *.test.js file under site/ in deterministic sorted order.
 */
export function listSiteTestFiles(repoRoot) {
  const siteRoot = path.join(repoRoot, "site");
  const out = [];
  if (!fs.existsSync(siteRoot)) return out;
  const walk = (dir) => {
    const entries = fs.readdirSync(dir, { withFileTypes: true });
    entries.sort((a, b) => a.name.localeCompare(b.name));
    for (const entry of entries) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        if (entry.name === "node_modules" || entry.name.startsWith(".")) continue;
        walk(full);
      } else if (entry.isFile() && entry.name.endsWith(".test.js")) {
        out.push(full);
      }
    }
  };
  walk(siteRoot);
  return out;
}

function isRegexStart(source, idx) {
  let j = idx - 1;
  while (j >= 0 && /[ \t\r\n]/.test(source[j])) j -= 1;
  if (j < 0) return true;
  const prev = source[j];
  if ("([{:;,=!?&|+-*~^%".includes(prev)) return true;
  if (/[A-Za-z0-9_$]/.test(prev)) {
    let k = j;
    while (k >= 0 && /[A-Za-z0-9_$]/.test(source[k])) k -= 1;
    const word = source.slice(k + 1, j + 1);
    return word === "return" || word === "case" || word === "throw" || word === "in" || word === "of";
  }
  return false;
}

function skipLineComment(source, startIdx, out) {
  let i = startIdx;
  while (i < source.length && source[i] !== "\n") {
    out.push(" ");
    i += 1;
  }
  return i;
}

function skipBlockComment(source, startIdx, out) {
  out.push(" ", " ");
  let i = startIdx + 2;
  while (i < source.length) {
    if (source[i] === "*" && i + 1 < source.length && source[i + 1] === "/") {
      out.push(" ", " ");
      return i + 2;
    }
    out.push(source[i] === "\n" ? "\n" : " ");
    i += 1;
  }
  return i;
}

function skipDelimitedLiteral(source, startIdx, quote, out) {
  out.push(quote);
  let i = startIdx + 1;
  while (i < source.length) {
    const c = source[i];
    if (c === "\\") {
      out.push(" ");
      i += 1;
      if (i < source.length) {
        out.push(source[i] === "\n" ? "\n" : " ");
        i += 1;
      }
      continue;
    }
    if (c === quote) {
      out.push(c);
      return i + 1;
    }
    out.push(c === "\n" ? "\n" : " ");
    i += 1;
  }
  return i;
}

function skipRegexLiteral(source, startIdx, out) {
  out.push("/");
  let i = startIdx + 1;
  let inClass = false;
  while (i < source.length && source[i] !== "\n") {
    const c = source[i];
    if (c === "\\") {
      out.push(" ");
      i += 1;
      if (i < source.length && source[i] !== "\n") {
        out.push(" ");
        i += 1;
      }
      continue;
    }
    if (c === "[") inClass = true;
    else if (c === "]") inClass = false;
    else if (c === "/" && !inClass) {
      out.push("/");
      return i + 1;
    }
    out.push(" ");
    i += 1;
  }
  return i;
}

function stripCommentsAndStrings(source) {
  const out = [];
  let i = 0;
  const n = source.length;
  while (i < n) {
    const ch = source[i];
    const next = i + 1 < n ? source[i + 1] : "";
    if (ch === "/" && next === "/") {
      i = skipLineComment(source, i, out);
    } else if (ch === "/" && next === "*") {
      i = skipBlockComment(source, i, out);
    } else if (ch === "'" || ch === "\"" || ch === "`") {
      i = skipDelimitedLiteral(source, i, ch, out);
    } else if (ch === "/" && isRegexStart(source, i)) {
      i = skipRegexLiteral(source, i, out);
    } else {
      out.push(ch);
      i += 1;
    }
  }
  return out.join("");
}

function findMatchingDelimiter(text, openIdx, openChar, closeChar) {
  let depth = 0;
  for (let i = openIdx; i < text.length; i += 1) {
    if (text[i] === openChar) depth += 1;
    else if (text[i] === closeChar) {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function lineNumberAt(text, offset) {
  let line = 1;
  for (let i = 0; i < offset; i += 1) {
    if (text[i] === "\n") line += 1;
  }
  return line;
}

function extractStatementSpan(text, startIdx) {
  let pos = startIdx;
  while (pos < text.length && /\s/.test(text[pos])) pos += 1;
  if (pos >= text.length) return null;
  if (text[pos] === "{") {
    const closeIdx = findMatchingDelimiter(text, pos, "{", "}");
    if (closeIdx < 0) return null;
    return { body: text.slice(pos + 1, closeIdx), end: closeIdx + 1 };
  }
  let end = pos;
  while (end < text.length && text[end] !== ";" && text[end] !== "\n") end += 1;
  return { body: text.slice(pos, end), end: end + 1 };
}

function hasElseSkipBranch(stripped, startPos) {
  let pos = startPos;
  while (pos < stripped.length && /\s/.test(stripped[pos])) pos += 1;
  if (!/^else\b/.test(stripped.slice(pos))) return false;
  const elseSpan = extractStatementSpan(stripped, pos + 4);
  return Boolean(elseSpan && SKIP_CALL_RE.test(elseSpan.body));
}

function resolveFileLabel(filePath, repoRoot) {
  if (repoRoot) {
    return path.relative(repoRoot, filePath).replaceAll(path.sep, "/");
  }
  const normalized = filePath.replaceAll(path.sep, "/");
  const siteIdx = normalized.lastIndexOf("/site/");
  return siteIdx >= 0 ? normalized.slice(siteIdx + 1) : filePath;
}

/**
 * Scans a single JS test source string for `if (!<expr>isFallbackAdapter)` or
 * `if (!<expr>.software)` blocks containing `assert` calls without an `else`
 * branch that skips the test.
 */
export function findSilentHardwareGuardsInSource(source, fileLabel) {
  const stripped = stripCommentsAndStrings(source);
  const offenders = [];
  const ifRe = /\bif\s*\(/g;
  let match;
  while ((match = ifRe.exec(stripped)) !== null) {
    if (match.index > 0 && stripped[match.index - 1] === ".") continue;
    const openParen = stripped.indexOf("(", match.index);
    const closeParen = findMatchingDelimiter(stripped, openParen, "(", ")");
    if (closeParen < 0) continue;
    const cond = stripped.slice(openParen + 1, closeParen);
    if (!NEGATED_FALLBACK_RE.test(cond)) continue;

    const thenSpan = extractStatementSpan(stripped, closeParen + 1);
    if (!thenSpan || !ASSERT_CALL_RE.test(thenSpan.body)) continue;

    if (!hasElseSkipBranch(stripped, thenSpan.end)) {
      offenders.push(`${fileLabel}:${lineNumberAt(stripped, match.index)}`);
    }
  }
  return offenders;
}

/**
 * Scans an array of test file paths and returns `<relativePath>:<line>` entries
 * for every silent software-fallback budget guard.
 */
export function findSilentHardwareGuards(files, repoRoot = null) {
  const offenders = [];
  for (const filePath of files) {
    const source = fs.readFileSync(filePath, "utf8");
    offenders.push(...findSilentHardwareGuardsInSource(source, resolveFileLabel(filePath, repoRoot)));
  }
  return offenders;
}
