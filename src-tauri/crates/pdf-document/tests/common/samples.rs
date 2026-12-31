//! A sample of `tests/samples` as the writer takes it.

use pdf_document::{Direction, Document, Line, RegionalForm, Style};
use serde_json::Value;

pub fn document(sample: &Value, kind: &str) -> Document {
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
        letter: kind == "letter",
        lines,
    }
}
