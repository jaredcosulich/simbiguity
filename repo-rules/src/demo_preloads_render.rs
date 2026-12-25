//! HTML and compact JSON rendering for `demo_preloads`.

use crate::demo_preloads::{DemoPreloadPlan, ExecutorKind, BEGIN_MARKER, END_MARKER};

fn json_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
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

fn json_str_array(items: &[String]) -> String {
    let mut out = String::from("[");
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&json_quote(item));
    }
    out.push(']');
    out
}

/// Renders the `simbiguity-early` compact JSON manifest payload, omitting empty
/// default fields (`executor:"none"`, empty `shaders`, empty `graphs`) so small
/// demos stay well within the ≤ 1% HTML byte budget.
pub fn render_manifest_json(plan: &DemoPreloadPlan) -> String {
    let mut fields = Vec::with_capacity(4);
    fields.push(format!("\"wasm\":{}", json_str_array(&plan.wasm_urls)));
    if plan.executor != ExecutorKind::None {
        fields.push(format!(
            "\"executor\":{}",
            json_quote(plan.executor.as_str())
        ));
    }
    if !plan.shaders.is_empty() {
        fields.push(format!("\"shaders\":{}", json_str_array(&plan.shaders)));
    }
    if !plan.webgpu_graph.is_empty() || !plan.webgl2_graph.is_empty() {
        fields.push(format!(
            "\"graphs\":{{\"webgpu\":{},\"webgl2\":{}}}",
            json_str_array(&plan.webgpu_graph),
            json_str_array(&plan.webgl2_graph),
        ));
    }
    format!("{{{}}}", fields.join(","))
}

/// Renders the HTML preload block with `indent` leading spaces on each line.
///
/// Places the JSON manifest, the `async` `fetchpriority=high` `early-start.js`
/// entry script, and a high-priority modulepreload for `wasm-url.js` first so
/// HTTP/1.1 connections fetch and execute `early-start.js` in the very first
/// round trip after HTML arrives, followed by compact modulepreload links for
/// the remaining static import graph.
pub fn render_preload_block(plan: &DemoPreloadPlan, indent: &str) -> String {
    let mut lines = Vec::with_capacity(6);
    lines.push(format!("{indent}{BEGIN_MARKER}"));
    let manifest = render_manifest_json(plan);
    lines.push(format!(
        "{indent}<script type=application/json id=simbiguity-early>{manifest}</script>"
    ));
    let mut wasm_url_href: Option<&str> = None;
    let mut deferred = Vec::with_capacity(plan.modulepreloads.len());
    for (_, href) in &plan.modulepreloads {
        if href == &plan.early_start_src {
            // Already fetched immediately by the high-priority async module script below.
            continue;
        }
        if href.ends_with("/engines/wasm-url.js") || href == "wasm-url.js" {
            wasm_url_href = Some(href.as_str());
        } else {
            deferred.push(href.as_str());
        }
    }
    let mut head_line = format!(
        "{indent}<script type=module async fetchpriority=high src={}></script>",
        plan.early_start_src
    );
    if let Some(href) = wasm_url_href {
        head_line.push_str(&format!(
            "<link rel=modulepreload href={href} fetchpriority=high>"
        ));
    }
    lines.push(head_line);
    if !deferred.is_empty() {
        let mut links = String::from(indent);
        for href in deferred {
            links.push_str("<link rel=modulepreload href=");
            links.push_str(href);
            links.push('>');
        }
        lines.push(links);
    }
    lines.push(format!("{indent}{END_MARKER}"));
    lines.join("\n")
}

/// Rewrites (or inserts before `</head>`) the marked preload block in `html`.
pub fn apply_preload_block(html: &str, plan: &DemoPreloadPlan) -> Result<String, String> {
    if let (Some(begin_pos), Some(end_pos)) = (html.find(BEGIN_MARKER), html.find(END_MARKER)) {
        if end_pos < begin_pos {
            return Err("preload end marker appears before begin marker".into());
        }
        let line_start = html[..begin_pos].rfind('\n').map_or(0, |n| n + 1);
        let indent = &html[line_start..begin_pos];
        let indent_clean = if indent.bytes().all(|b| b == b' ' || b == b'\t') {
            indent
        } else {
            "  "
        };
        let block = render_preload_block(plan, indent_clean);
        let after_end = end_pos + END_MARKER.len();
        let mut out = String::with_capacity(html.len() + block.len());
        out.push_str(&html[..line_start]);
        out.push_str(&block);
        out.push_str(&html[after_end..]);
        return Ok(out);
    }

    let lower = html.to_ascii_lowercase();
    let head_close = lower
        .find("</head>")
        .ok_or_else(|| "missing </head> tag in demo index.html".to_string())?;
    let line_start = html[..head_close].rfind('\n').map_or(0, |n| n + 1);
    let head_indent = &html[line_start..head_close];
    let indent = if head_indent.bytes().all(|b| b == b' ' || b == b'\t') && !head_indent.is_empty()
    {
        format!("{head_indent}  ")
    } else {
        "  ".to_string()
    };
    let block = render_preload_block(plan, &indent);
    let mut out = String::with_capacity(html.len() + block.len() + 2);
    out.push_str(&html[..line_start]);
    out.push_str(&block);
    out.push('\n');
    out.push_str(&html[line_start..]);
    Ok(out)
}
