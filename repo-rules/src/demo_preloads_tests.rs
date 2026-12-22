use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::demo_preloads::{
    apply_preload_block, check_all, discover_demo_dirs, extract_static_imports, extract_wasm_urls,
    parse_entry_script, parse_webgl2_shaders, plan_demo, relative_href, render_manifest_json,
    render_preload_block, stale_demos, walk_static_graph, write_all, ExecutorKind, BEGIN_MARKER,
    END_MARKER,
};

static NEXT_TMP: AtomicUsize = AtomicUsize::new(1);

fn temp_site(label: &str) -> PathBuf {
    let id = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-preloads-{label}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("site/demos/mini")).unwrap();
    fs::create_dir_all(dir.join("site/js/engines")).unwrap();
    fs::create_dir_all(dir.join("site/pkg")).unwrap();
    dir
}

/// Acceptance invariant `preload_graph_follows_static_imports_only`: walking a
/// 3-module static chain plus one dynamic `import()` emits exactly 3
/// `<link rel="modulepreload">` tags and ignores commented or dynamic imports.
#[test]
fn preload_graph_follows_static_imports_only() {
    let root = temp_site("static-only");
    let demo_dir = root.join("site/demos/mini");
    fs::write(
        demo_dir.join("index.html"),
        "<!doctype html>\n<html>\n  <head>\n    <title>Mini</title>\n  </head>\n  <body>\n    <script type=\"module\" src=\"demo.js\"></script>\n  </body>\n</html>\n",
    )
    .unwrap();
    fs::write(
        demo_dir.join("demo.js"),
        "// import './commented.js';\nimport { b } from './b.js';\nexport async function lazy() { return import('./dynamic.js'); }\n",
    )
    .unwrap();
    fs::write(
        demo_dir.join("b.js"),
        "export { c } from './c.js';\n/* import './block-comment.js'; */\n",
    )
    .unwrap();
    fs::write(demo_dir.join("c.js"), "export const c = 42;\n").unwrap();
    fs::write(demo_dir.join("dynamic.js"), "export const dyn = true;\n").unwrap();
    fs::write(demo_dir.join("commented.js"), "export const nope = 1;\n").unwrap();

    let plan = plan_demo(&root, &demo_dir).unwrap();
    assert_eq!(plan.modulepreloads.len(), 3);
    let hrefs: Vec<&str> = plan
        .modulepreloads
        .iter()
        .map(|(_, h)| h.as_str())
        .collect();
    assert_eq!(hrefs, vec!["demo.js", "b.js", "c.js"]);

    let block = render_preload_block(&plan, "    ");
    let preload_count = block.matches("<link rel=modulepreload").count();
    assert_eq!(preload_count, 3);
    assert!(!block.contains("dynamic.js"));
    assert!(!block.contains("commented.js"));

    let _ = fs::remove_dir_all(&root);
}

/// `preload_block_collects_wasm_urls_relative_to_their_module`: resolves
/// `new URL("…wasm", import.meta.url)` relative to the declaring module while
/// skipping `// preload:lazy` annotations and `texture-assets.js`.
#[test]
fn preload_block_collects_wasm_urls_relative_to_their_module() {
    let root = temp_site("wasm-urls");
    let demo_dir = root.join("site/demos/mini");
    fs::write(
        demo_dir.join("index.html"),
        "<!doctype html><html><head></head><body><script type=\"module\" src=\"demo.js\"></script></body></html>",
    )
    .unwrap();
    fs::write(
        demo_dir.join("demo.js"),
        "import '../../js/engines/mini.js';\nimport '../../js/texture-assets.js';\n// preload:lazy\nconst lazyUrl = new URL('../../pkg/lazy.wasm', import.meta.url);\n",
    )
    .unwrap();
    fs::write(
        root.join("site/js/engines/mini.js"),
        "export const WASM = new URL('../../pkg/simbiguity_mini_wasm.wasm', import.meta.url);\n",
    )
    .unwrap();
    fs::write(
        root.join("site/js/texture-assets.js"),
        "const TEX = new URL('../pkg/simbiguity_render_wasm.wasm', import.meta.url);\n",
    )
    .unwrap();

    let plan = plan_demo(&root, &demo_dir).unwrap();
    assert_eq!(
        plan.wasm_urls,
        vec!["../../pkg/simbiguity_mini_wasm.wasm".to_string()]
    );
    let manifest = render_manifest_json(&plan);
    assert!(manifest.contains("\"wasm\":[\"../../pkg/simbiguity_mini_wasm.wasm\"]"));
    assert!(!manifest.contains("lazy.wasm"));
    assert!(!manifest.contains("render_wasm.wasm"));

    let _ = fs::remove_dir_all(&root);
}

/// `preload_block_is_byte_identical_on_rerun`: running `write_all` twice on a
/// mini site produces byte-identical HTML and reports zero stale demos.
#[test]
fn preload_block_is_byte_identical_on_rerun() {
    let root = temp_site("idempotent");
    let demo_dir = root.join("site/demos/mini");
    fs::write(
        demo_dir.join("index.html"),
        "<!doctype html>\n<html>\n  <head>\n    <title>Mini</title>\n  </head>\n  <body>\n    <script type=\"module\" src=\"demo.js\"></script>\n  </body>\n</html>\n",
    )
    .unwrap();
    fs::write(
        demo_dir.join("demo.js"),
        "import { WebGL2Executor } from '../../js/webgl2-executor.js';\nexport const x = WebGL2Executor;\n",
    )
    .unwrap();
    fs::write(
        root.join("site/js/webgl2-executor.js"),
        "export const PROGRAMS = [\n  ['a.vert', 'a.frag'],\n  ['a.vert', 'b.frag'],\n];\nexport class WebGL2Executor {}\n",
    )
    .unwrap();

    assert_eq!(stale_demos(&root).unwrap(), vec!["mini".to_string()]);
    assert!(check_all(&root).is_err());

    write_all(&root).unwrap();
    let first = fs::read_to_string(demo_dir.join("index.html")).unwrap();
    assert!(first.contains(BEGIN_MARKER));
    assert!(first.contains(END_MARKER));
    assert!(first.contains("\"executor\":\"webgl2\""));
    assert!(first.contains("\"shaders\":[\"a.vert\",\"a.frag\",\"b.frag\"]"));
    assert_eq!(check_all(&root), Ok(()));

    write_all(&root).unwrap();
    let second = fs::read_to_string(demo_dir.join("index.html")).unwrap();
    assert_eq!(first, second);

    let _ = fs::remove_dir_all(&root);
}

/// Acceptance invariant `demo_preload_blocks_are_fresh`: every real demo page
/// under `site/demos/*/index.html` matches the generator output with 0 stale
/// demos.
#[test]
fn demo_preload_blocks_are_fresh() {
    let root = crate::repo_root();
    let dirs = discover_demo_dirs(&root).expect("discover site/demos");
    assert!(
        dirs.len() >= 70,
        "expected full demo catalog, got {}",
        dirs.len()
    );
    let stale = stale_demos(&root).expect("stale_demos succeeds");
    assert_eq!(
        stale.len(),
        0,
        "stale demo preload blocks (run `cargo run -p xtask -- preloads`): {stale:?}"
    );
    assert_eq!(check_all(&root), Ok(()));
}

/// Scanner, executor classification (`auto` vs `webgl2` vs `none`), path
/// normalization, and error paths handle regexes, templates, re-exports, and
/// malformed HTML cleanly.
#[test]
fn scanner_executor_classification_and_error_paths() {
    let src = r#"
      import "./side.js";
      import * as ns from './star.js';
      export { a, b } from "./reexport.js";
      export * from './all.js';
      const re = /import "not-a-module"/g;
      const tpl = `import "template-${1 + 2}"`;
      const obj = { import: 1 };
      obj.import("ignored");
      const meta = import.meta.url;
      const dyn = import('./dynamic.js');
    "#;
    assert_eq!(
        extract_static_imports(src),
        vec!["./side.js", "./star.js", "./reexport.js", "./all.js"]
    );

    let wasm_src = r#"
      const a = new URL('../pkg/a.wasm', import.meta.url);
      const b = new URL('../pkg/b.wasm', import.meta.url); // preload:lazy
      const notWasm = new URL('../pkg/c.json', import.meta.url);
    "#;
    assert_eq!(extract_wasm_urls(wasm_src), vec!["../pkg/a.wasm"]);

    assert_eq!(
        parse_entry_script(
            "<head><!-- simbiguity:preload:begin --><script type=\"module\" async src=\"../../js/early-start.js\"></script><!-- simbiguity:preload:end --></head><script type='module' src='demo.js'></script>"
        ),
        Some("demo.js".into())
    );
    assert_eq!(parse_entry_script("<html></html>"), None);
    assert_eq!(
        parse_webgl2_shaders("export const PROGRAMS = [['v.vert', 'f.frag']];"),
        vec!["v.vert", "f.frag"]
    );
    assert!(parse_webgl2_shaders("const nope = 1;").is_empty());

    assert_eq!(
        relative_href(
            std::path::Path::new("site/demos/glaciers"),
            std::path::Path::new("site/js/early-start.js")
        ),
        "../../js/early-start.js"
    );

    let root = temp_site("auto-exec");
    let demo_dir = root.join("site/demos/mini");
    fs::write(
        demo_dir.join("index.html"),
        "<!doctype html><html><head></head><body><script type=\"module\" src=\"demo.js\"></script></body></html>",
    )
    .unwrap();
    fs::write(
        demo_dir.join("demo.js"),
        "import { pickExecutor } from '../../js/renderer-select.js';\nexport const p = pickExecutor;\n",
    )
    .unwrap();
    fs::write(
        root.join("site/js/renderer-select.js"),
        "export async function pickExecutor() { return import('./webgpu-executor.js'); }\n",
    )
    .unwrap();
    fs::write(
        root.join("site/js/webgpu-executor.js"),
        "import './gpu-helper.js';\nexport class WebGPUExecutor {}\n",
    )
    .unwrap();
    fs::write(
        root.join("site/js/gpu-helper.js"),
        "export const helper = 1;\n",
    )
    .unwrap();
    fs::write(
        root.join("site/js/webgl2-executor.js"),
        "export const PROGRAMS = [['p.vert', 'p.frag']];\nexport class WebGL2Executor {}\n",
    )
    .unwrap();

    let plan = plan_demo(&root, &demo_dir).unwrap();
    assert_eq!(plan.executor, ExecutorKind::Auto);
    assert_eq!(plan.shaders, vec!["p.vert", "p.frag"]);
    assert_eq!(
        plan.webgpu_graph,
        vec!["../../js/webgpu-executor.js", "../../js/gpu-helper.js"]
    );
    assert_eq!(plan.webgl2_graph, vec!["../../js/webgl2-executor.js"]);

    assert!(walk_static_graph(&root.join("does-not-exist.js")).is_err());
    assert!(apply_preload_block("<html><body>no head</body></html>", &plan).is_err());
    assert!(apply_preload_block(&format!("{END_MARKER}\n{BEGIN_MARKER}"), &plan).is_err());

    let _ = fs::remove_dir_all(&root);
}
