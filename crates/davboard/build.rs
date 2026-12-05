//! The binary embeds `web/dist/` (server.rs): rebuild when it changes, and say
//! how to make it where it is missing instead of failing inside a macro.

use std::path::Path;

fn main() {
    let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
    println!("cargo:rerun-if-changed={}", dist.display());
    assert!(
        dist.join("index.html").is_file(),
        "web/dist/ is missing: build the frontend first with `just web` (or `just setup`)"
    );
}
