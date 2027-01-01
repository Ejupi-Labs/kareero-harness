//! Every sample of `tests/samples` as pages. With `KAREERO_PDF_OUT` set, the files
//! and a `manifest.json` for `measure_extraction.py` are written there.

mod common;
#[path = "common/samples.rs"]
mod samples;

use std::path::{Path, PathBuf};

use pdf_document::{Answer, Document, write};
use serde_json::{Value, json};

use samples::document;

fn pages(document: &Document) -> (Vec<u8>, usize) {
    match write(common::fonts(), document) {
        Ok(Answer::Written { bytes, pages }) => (bytes, pages),
        other => panic!("{}: {other:?}", document.title),
    }
}

#[test]
fn every_sample_gives_the_same_pages_twice() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples");
    let out = std::env::var_os("KAREERO_PDF_OUT")
        .filter(|out| !out.is_empty())
        .map(PathBuf::from);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&samples)
        .expect("the samples")
        .map(|entry| entry.expect("a sample").path())
        .collect();
    paths.sort();

    let mut manifest = Vec::new();
    for path in paths {
        let sample: Value =
            serde_json::from_slice(&std::fs::read(&path).expect("a sample")).expect("JSON");
        let name = sample["sample"].as_str().expect("a name").to_string();
        for kind in ["cv", "letter"] {
            let input = document(&sample, kind);
            let (bytes, count) = pages(&input);
            assert_eq!(
                bytes,
                pages(&input).0,
                "{name} {kind} differs on a second run"
            );
            if name == "latin" && kind == "cv" {
                assert_eq!(count, 3, "the Latin CV is three pages long");
                assert!(bytes.len() < 100_000, "{} bytes", bytes.len());
            }
            let Some(out) = &out else { continue };
            let entry = |file: PathBuf| {
                json!({"name": format!("{name}-{kind}"), "sample": path, "document": kind,
                           "pdf": file})
            };
            std::fs::create_dir_all(out).expect("the output folder");
            let file = out.join(format!("{name}-{kind}.pdf"));
            std::fs::write(&file, &bytes).expect("a file");
            manifest.push(entry(file));
        }
    }
    if let Some(out) = out {
        std::fs::write(out.join("manifest.json"), json!(manifest).to_string())
            .expect("the manifest");
    }
}
