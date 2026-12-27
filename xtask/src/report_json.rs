//! Pretty-printed JSON serialization for [`crate::report::Report`].

use crate::report::{
    Build, CapabilityReport, CrateReport, RealismDemoReport, Report, Test, ValidationReport,
};

/// Serialize the report as pretty-printed JSON.
pub fn to_json(report: &Report, build: &Build) -> String {
    let mut w = Json::default();
    let total = |f: fn(&CrateReport) -> usize| report.crates.iter().map(f).sum::<usize>();
    w.open('{');
    w.key("commit").str(&build.commit);
    w.key("committedAt").str(&build.committed_at);
    w.key("generatedAt").str(&build.generated_at);
    w.key("repository").str(&build.repository);
    w.key("totals").open('{');
    w.key("passed").num(total(|c| c.passed));
    w.key("failed").num(total(|c| c.failed));
    w.key("ignored").num(total(|c| c.ignored));
    w.key("tests").num(report.tests.len());
    w.key("externalDependencies")
        .num(total(|c| c.external_dependencies.len()));
    let assumptions_total: usize = report
        .capabilities
        .iter()
        .map(|c| c.assumptions.len())
        .sum();
    let assumptions_with_breaks: usize = report
        .capabilities
        .iter()
        .flat_map(|c| c.assumptions.iter())
        .filter(|a| a.breaks.is_some())
        .count();
    w.key("capabilities").num(report.capabilities.len());
    w.key("assumptionsTotal").num(assumptions_total);
    w.key("assumptionsWithBreaks").num(assumptions_with_breaks);
    w.close('}');
    write_crates_json(&mut w, &report.crates);
    write_capabilities_json(&mut w, &report.capabilities);
    write_tests_json(&mut w, &report.tests);
    write_realism_json(&mut w, &report.realism);
    write_validation_json(&mut w, &report.validation);
    w.close('}');
    w.out.push('\n');
    w.out
}

fn write_crates_json(w: &mut Json, crates: &[CrateReport]) {
    w.key("crates").open('[');
    for c in crates {
        w.item().open('{');
        w.key("name").str(&c.name);
        w.key("description").str(&c.description);
        w.key("workspaceDependencies")
            .strs(&c.workspace_dependencies);
        w.key("externalDependencies").strs(&c.external_dependencies);
        w.key("passed").num(c.passed);
        w.key("failed").num(c.failed);
        w.key("ignored").num(c.ignored);
        w.key("buildFailed").boolean(c.build_failed);
        w.close('}');
    }
    w.close(']');
}

fn write_capabilities_json(w: &mut Json, capabilities: &[CapabilityReport]) {
    w.key("capabilities").open('[');
    for c in capabilities {
        w.item().open('{');
        w.key("crate").str(&c.krate);
        w.key("name").str(&c.name);
        w.key("description").str(&c.description);
        w.key("demo").opt_str(c.demo.as_deref());
        w.key("status").str(c.status);
        w.key("tests").strs(&c.tests);
        w.key("unmatched").strs(&c.unmatched);
        w.key("model").opt_str(c.model.as_deref());
        w.key("assumptions").open('[');
        for a in &c.assumptions {
            w.item().open('{');
            w.key("text").str(&a.text);
            w.key("breaks").opt_str(a.breaks.as_deref());
            w.key("watch").opt_str(a.watch.as_deref());
            w.close('}');
        }
        w.close(']');
        w.key("validRange").opt_str(c.valid_range.as_deref());
        w.key("references").open('[');
        for r in &c.references {
            w.item().open('{');
            w.key("title").str(&r.title);
            w.key("url").str(&r.url);
            w.close('}');
        }
        w.close(']');
        w.close('}');
    }
    w.close(']');
}

fn write_tests_json(w: &mut Json, tests: &[Test]) {
    w.key("tests").open('[');
    for t in tests {
        w.item().open('{');
        w.key("id").str(&t.id);
        w.key("crate").str(&t.krate);
        w.key("module").str(&t.module);
        w.key("name").str(&t.name);
        w.key("description").opt_str(t.description.as_deref());
        w.key("status").str(t.status.as_str());
        w.key("file").opt_str(t.file.as_deref());
        match t.line {
            Some(l) => w.key("line").num(l),
            None => w.key("line").raw("null"),
        };
        w.close('}');
    }
    w.close(']');
}

fn write_validation_json(w: &mut Json, validation: &[ValidationReport]) {
    w.key("validation").open('[');
    for v in validation {
        w.item().open('{');
        w.key("id").str(&v.id);
        w.key("crate").str(&v.krate);
        w.key("title").str(&v.title);
        w.key("quantity").str(&v.quantity);
        w.key("unit").str(&v.unit);
        match v.published {
            Some(p) => w.key("published").float_exact(p),
            None => w.key("published").raw("null"),
        };
        w.key("dataset").opt_str(v.dataset.as_deref());
        w.key("measured").float_exact(v.measured);
        w.key("error").float_exact(v.error);
        w.key("metric").str(&v.metric);
        w.key("tolerance").float_exact(v.tolerance);
        w.key("level").str(&v.level);
        w.key("kind").str(&v.kind);
        w.key("status").str(v.status);
        w.key("withinTolerance").boolean(v.within_tolerance);
        w.key("proves").str(&v.proves);
        w.key("note").opt_str(v.note.as_deref());
        w.key("references").open('[');
        for r in &v.references {
            w.item().open('{');
            w.key("title").str(&r.title);
            w.key("year").num(usize::from(r.year));
            w.key("url").str(&r.url);
            w.close('}');
        }
        w.close(']');
        w.key("curve").open('[');
        for pt in &v.curve {
            w.item().open('{');
            w.key("x").float_exact(pt.x);
            w.key("published").float_exact(pt.published);
            w.key("simulated").float_exact(pt.simulated);
            w.close('}');
        }
        w.close(']');
        w.close('}');
    }
    w.close(']');
}

fn write_realism_json(w: &mut Json, realism: &[RealismDemoReport]) {
    w.key("realism").open('[');
    for r in realism {
        w.item().open('{');
        w.key("slug").str(&r.slug);
        w.key("title").str(&r.title);
        w.key("flip").float(r.flip);
        match r.floor_flip {
            Some(v) => w.key("floorFlip").float(v),
            None => w.key("floorFlip").raw("null"),
        };
        match r.detail_energy {
            Some(v) => w.key("detailEnergy").float(v),
            None => w.key("detailEnergy").raw("null"),
        };
        match r.floor_detail_energy {
            Some(v) => w.key("floorDetailEnergy").float(v),
            None => w.key("floorDetailEnergy").raw("null"),
        };
        match r.temporal_stability {
            Some(v) => w.key("temporalStability").float(v),
            None => w.key("temporalStability").raw("null"),
        };
        match r.floor_temporal_stability {
            Some(v) => w.key("floorTemporalStability").float(v),
            None => w.key("floorTemporalStability").raw("null"),
        };
        w.key("clipped").float(r.clipped);
        w.key("crushed").float(r.crushed);
        w.key("untextured").float(r.untextured);
        w.key("unlit").float(r.unlit);
        w.key("constantAmbient").float(r.constant_ambient);
        w.key("textureRepetition").float(r.texture_repetition);
        w.key("cgFlags").strs(&r.cg_flags);
        w.key("lightsWithoutShadow").num(r.lights_without_shadow);
        w.key("floatingObjects").num(r.floating_objects);
        w.key("luminanceMedian").float(r.luminance_median);
        w.key("luminanceInRange").boolean(r.luminance_in_range);
        w.key("referenceWidth").num(r.reference_width as usize);
        w.key("referenceHeight").num(r.reference_height as usize);
        w.key("referenceSamples").num(r.reference_samples as usize);
        w.key("captureMode").str(&r.capture_mode);
        w.key("passed").boolean(r.passed);
        w.key("liveImage").opt_str(r.live_image.as_deref());
        w.key("referenceImage")
            .opt_str(r.reference_image.as_deref());
        w.key("heatmapImage").opt_str(r.heatmap_image.as_deref());
        w.close('}');
    }
    w.close(']');
}

/// A tiny pretty-printing JSON writer.
#[derive(Default)]
struct Json {
    out: String,
    indent: usize,
    /// Whether the current container already has an element.
    has_item: Vec<bool>,
}

impl Json {
    fn newline(&mut self) {
        self.out.push('\n');
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
    }
    fn separator(&mut self) {
        if let Some(has) = self.has_item.last_mut() {
            if *has {
                self.out.push(',');
            }
            *has = true;
            self.newline();
        }
    }
    fn open(&mut self, c: char) -> &mut Self {
        self.out.push(c);
        self.indent += 1;
        self.has_item.push(false);
        self
    }
    fn close(&mut self, c: char) -> &mut Self {
        self.indent -= 1;
        if self.has_item.pop() == Some(true) {
            self.newline();
        }
        self.out.push(c);
        self
    }
    fn item(&mut self) -> &mut Self {
        self.separator();
        self
    }
    fn key(&mut self, k: &str) -> &mut Self {
        self.separator();
        self.out.push_str(&escape(k));
        self.out.push_str(": ");
        self
    }
    fn str(&mut self, s: &str) -> &mut Self {
        self.out.push_str(&escape(s));
        self
    }
    fn opt_str(&mut self, s: Option<&str>) -> &mut Self {
        match s {
            Some(s) => self.str(s),
            None => self.raw("null"),
        }
    }
    fn strs(&mut self, items: &[String]) -> &mut Self {
        self.out.push('[');
        for (i, s) in items.iter().enumerate() {
            if i > 0 {
                self.out.push_str(", ");
            }
            self.out.push_str(&escape(s));
        }
        self.out.push(']');
        self
    }
    fn num(&mut self, n: usize) -> &mut Self {
        self.out.push_str(&n.to_string());
        self
    }
    fn float(&mut self, v: f64) -> &mut Self {
        if v.is_finite() {
            self.out.push_str(&format!("{v:.4}"));
        } else {
            self.out.push_str("null");
        }
        self
    }
    fn float_exact(&mut self, v: f64) -> &mut Self {
        if v.is_finite() {
            self.out.push_str(&format!("{v}"));
        } else {
            self.out.push_str("null");
        }
        self
    }
    fn boolean(&mut self, b: bool) -> &mut Self {
        self.raw(if b { "true" } else { "false" })
    }
    fn raw(&mut self, s: &str) -> &mut Self {
        self.out.push_str(s);
        self
    }
}

/// Quote and escape a JSON string.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
