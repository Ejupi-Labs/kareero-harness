//! Every sample of `tests/samples` as pages. With `KAREERO_PDF_OUT` set, the files
//! and a `manifest.json` for `measure_extraction.py` are written there, and in its
//! folder `reading-order` the right-to-left samples with their words drawn in
//! reading order.

mod common;

use std::path::{Path, PathBuf};

use pdf_document::{Answer, Direction, Document, DrawingOrder, Line, RegionalForm, Style, write};
use serde_json::{Value, json};

fn document(sample: &Value, kind: &str, nastaliq: bool, order: DrawingOrder) -> Document {
    let direction = match sample["direction"].as_str() {
        Some("rtl") => Direction::RightToLeft,
        _ => Direction::LeftToRight,
    };
    let lines = sample[kind]
        .as_array()
        .expect("a sample has lines")
        .iter()
        .map(|line| Line {
            style: match line["style"].as_str() {
                Some("title") => Style::Title,
                Some("heading") => Style::Heading,
                _ => Style::Body,
            },
            direction,
            text: line["text"].as_str().expect("a line has text").into(),
        })
        .collect();
    Document {
        title: format!("{} {kind}", sample["sample"].as_str().expect("a name")),
        language: sample["language"].as_str().expect("a language").into(),
        regional_form: sample["regional_form"].as_str().map(|form| match form {
            "JP" => RegionalForm::Japanese,
            "KR" => RegionalForm::Korean,
            "SC" => RegionalForm::Simplified,
            "TW" => RegionalForm::Taiwan,
            "HK" => RegionalForm::HongKong,
            other => panic!("unknown regional form {other}"),
        }),
        nastaliq,
        drawing_order: order,
        lines,
    }
}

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
    let mut reading = Vec::new();
    for path in paths {
        let sample: Value =
            serde_json::from_slice(&std::fs::read(&path).expect("a sample")).expect("JSON");
        let name = sample["sample"].as_str().expect("a name").to_string();
        let mut variants = vec![(name.clone(), false)];
        if sample.get("also_in_font").is_some() {
            variants.push((format!("{name}-nastaliq"), true));
        }
        for (variant, nastaliq) in variants {
            for kind in ["cv", "letter"] {
                let input = document(&sample, kind, nastaliq, DrawingOrder::AsOnThePage);
                let (bytes, count) = pages(&input);
                assert_eq!(
                    bytes,
                    pages(&input).0,
                    "{variant} {kind} differs on a second run"
                );
                if name == "latin" && kind == "cv" {
                    assert_eq!(count, 3, "the Latin CV is three pages long");
                    assert!(bytes.len() < 100_000, "{} bytes", bytes.len());
                }
                let Some(out) = &out else { continue };
                let entry = |file: PathBuf| {
                    json!({"name": format!("{variant}-{kind}"), "sample": path, "document": kind,
                           "pdf": file})
                };
                std::fs::create_dir_all(out.join("reading-order")).expect("the output folder");
                let file = out.join(format!("{variant}-{kind}.pdf"));
                std::fs::write(&file, &bytes).expect("a file");
                manifest.push(entry(file));
                if sample["direction"] == "rtl" {
                    let input = document(&sample, kind, nastaliq, DrawingOrder::Reading);
                    let file = out.join(format!("reading-order/{variant}-{kind}.pdf"));
                    std::fs::write(&file, pages(&input).0).expect("a file");
                    reading.push(entry(file));
                }
            }
        }
    }
    if let Some(out) = out {
        for (folder, entries) in [
            (out.clone(), manifest),
            (out.join("reading-order"), reading),
        ] {
            std::fs::write(folder.join("manifest.json"), json!(entries).to_string())
                .expect("the manifest");
        }
    }
}
