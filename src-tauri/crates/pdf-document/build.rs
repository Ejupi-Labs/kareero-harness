//! The list of font files to compile in, from `fonts/sources.json`.

use std::fmt::Write;
use std::path::PathBuf;

fn main() {
    let folder = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let list = folder.join("fonts/sources.json");
    println!("cargo::rerun-if-changed={}", list.display());
    let sources: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&list).expect("the font list"))
            .expect("the font list is JSON");
    // A static, so that the program holds each file once.
    let mut code = String::from("static FONT_FILES: &[(&str, &[u8])] = &[\n");
    for source in sources.as_array().expect("the font list is a list") {
        let file = source["file"].as_str().expect("a font has a file name");
        writeln!(
            code,
            "    ({file:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/fonts/\", {file:?}))),"
        )
        .expect("written to a string");
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by Cargo"));
    std::fs::write(out.join("font_files.rs"), code).expect("the list is written");
}
