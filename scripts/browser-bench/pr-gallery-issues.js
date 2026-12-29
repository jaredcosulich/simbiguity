// Pure demo skip, failure, and issue-list classifiers for PR real-GPU health comparison.

/** Returns `true` when a demo health entry was skipped (e.g. no WebGPU adapter). */
export function isDemoSkipped(entry) {
  return Boolean(entry && (entry.status === "skipped" || entry.skipped === true));
}

/** Collects deduplicated human-readable issue messages from a demo health entry. */
export function collectDemoIssues(entry) {
  if (!entry) return [];
  if (isDemoSkipped(entry)) {
    return [entry.skipReason || "skipped: no adapter"];
  }
  const issues = Array.isArray(entry.issues) ? [...entry.issues] : [];
  const hasToken = (re) => issues.some((s) => re.test(s));

  if (entry.ready === false && !hasToken(/ready/i)) {
    issues.push("never signaled document.body.dataset.ready");
  }
  if (entry.error && !issues.includes(entry.error)) {
    issues.push(String(entry.error));
  }
  const pic = entry.picture;
  if (pic) {
    if ((pic.blankFrameCount ?? 0) > 0 && !hasToken(/blank/i)) {
      issues.push(`${pic.blankFrameCount} blank frame(s)`);
    }
    if ((pic.blackFrameCount ?? 0) > 0 && !hasToken(/black/i)) {
      issues.push(`${pic.blackFrameCount} black frame(s)`);
    }
    if ((pic.frozenFrameCount ?? 0) > 0 && !hasToken(/frozen/i)) {
      issues.push(`${pic.frozenFrameCount} frozen frame(s)`);
    }
    if ((pic.uncapturedErrorCount ?? 0) > 0 && !hasToken(/uncaptured/i)) {
      issues.push(`${pic.uncapturedErrorCount} WebGPU uncapturederror(s)`);
    }
    if (pic.ok === false && issues.length === 0) {
      issues.push("picture check failed");
    }
  }
  if (Array.isArray(entry.brokenReadouts) && entry.brokenReadouts.length > 0) {
    for (const br of entry.brokenReadouts) {
      const snippet = br?.snippet || br?.text || br?.token || "";
      const selector = br?.selector ? `${br.selector}: ` : "";
      const msg = `broken readout (${selector}${snippet})`;
      if (!issues.includes(msg)) issues.push(msg);
    }
  }
  return issues;
}

/** Returns `true` when a non-skipped demo health entry has any hard failure condition. */
export function isDemoFailing(entry) {
  if (!entry || isDemoSkipped(entry)) return false;
  if (entry.status === "fail") return true;
  if (entry.ready === false) return true;
  if (entry.error) return true;
  const pic = entry.picture;
  if (pic) {
    if ((pic.blankFrameCount ?? 0) > 0) return true;
    if ((pic.blackFrameCount ?? 0) > 0) return true;
    if ((pic.frozenFrameCount ?? 0) > 0) return true;
    if ((pic.uncapturedErrorCount ?? 0) > 0) return true;
    if (pic.ok === false) return true;
  }
  if (Array.isArray(entry.brokenReadouts) && entry.brokenReadouts.length > 0) {
    return true;
  }
  return false;
}
