use super::holds_the_same_parts;
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const FIRST: (&str, &str) = ("[Content_Types].xml", "<Types/>");
const SECOND: (&str, &str) = ("word/document.xml", "<w:body>Invented words</w:body>");

fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default())
}

fn package(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        writer.start_file(*name, stored()).unwrap();
        writer.write_all(data.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn position(package: &[u8], signature: &[u8], which: usize) -> usize {
    (0..package.len())
        .filter(|&at| package[at..].starts_with(signature))
        .nth(which)
        .unwrap()
}

/// Inserts bytes and moves the offsets which the directory and its end hold.
fn inserted(package: &[u8], at: usize, extra: &[u8]) -> Vec<u8> {
    let mut changed = package.to_vec();
    let end = package.len() - 22;
    let directory = u32::from_le_bytes(package[end + 16..end + 20].try_into().unwrap()) as usize;
    let mut entry = directory;
    while entry < end {
        let local = u32::from_le_bytes(package[entry + 42..entry + 46].try_into().unwrap());
        if local as usize >= at {
            changed[entry + 42..entry + 46]
                .copy_from_slice(&(local + extra.len() as u32).to_le_bytes());
        }
        entry += 46
            + usize::from(u16::from_le_bytes([
                package[entry + 28],
                package[entry + 29],
            ]));
    }
    if directory >= at {
        changed[end + 16..end + 20]
            .copy_from_slice(&((directory + extra.len()) as u32).to_le_bytes());
    }
    changed.splice(at..at, extra.iter().copied());
    changed
}

#[test]
fn a_file_of_another_system_or_release_with_the_same_parts_is_accepted() {
    let written = package(&[FIRST, SECOND]);
    assert!(holds_the_same_parts(&written, &written));
    let mut saved = written.clone();
    for which in 0..2 {
        let entry = position(&saved, b"PK\x01\x02", which);
        // The release and system which wrote the file, its times and attributes.
        saved[entry + 4..entry + 8].copy_from_slice(&[45, 0, 45, 0]);
        saved[entry + 12..entry + 16].copy_from_slice(&[1, 2, 3, 4]);
        saved[entry + 36..entry + 42].copy_from_slice(&[1, 0, 5, 6, 7, 8]);
        let local = position(&saved, b"PK\x03\x04", which);
        saved[local + 4] = 20;
        saved[local + 10..local + 14].copy_from_slice(&[1, 2, 3, 4]);
    }
    assert!(saved != written);
    assert!(holds_the_same_parts(&saved, &written));
    assert!(holds_the_same_parts(&written, &saved));
}

#[test]
fn other_parts_are_refused() {
    let written = package(&[FIRST, SECOND]);
    let longer = (SECOND.0, "<w:body>Invented words </w:body>");
    let changed = (SECOND.0, "<w:body>Invented wordz</w:body>");
    let renamed = ("word/documenu.xml", SECOND.1);
    let added = ("word/comments.xml", "<w:comments/>");
    for parts in [
        vec![FIRST, changed],
        vec![FIRST, longer],
        vec![FIRST, renamed],
        vec![FIRST],
        vec![SECOND],
        vec![SECOND, FIRST],
        vec![FIRST, SECOND, added],
        vec![],
    ] {
        assert!(!holds_the_same_parts(&package(&parts), &written));
    }
}

#[test]
fn a_name_which_is_there_twice_is_refused() {
    // The writer refuses a repeated name, so one of the same length is renamed.
    let twin = ("word/documenu.xml", SECOND.1);
    let written = package(&[FIRST, SECOND, twin]);
    let mut saved = written.clone();
    let places: Vec<usize> = (0..saved.len())
        .filter(|&at| saved[at..].starts_with(twin.0.as_bytes()))
        .collect();
    assert_eq!(places.len(), 2);
    for at in places {
        saved[at..at + SECOND.0.len()].copy_from_slice(SECOND.0.as_bytes());
    }
    for other in [&saved, &written, &package(&[FIRST, SECOND])] {
        assert!(!holds_the_same_parts(&saved, other));
    }
}

#[test]
fn anything_besides_the_parts_is_refused() {
    let written = package(&[FIRST, SECOND]);
    let second = position(&written, b"PK\x03\x04", 1);
    let directory = position(&written, b"PK\x01\x02", 0);
    let end = written.len() - 22;
    let mut comment = written.clone();
    comment[end + 20] = 4;
    comment.extend_from_slice(b"more");
    let mut after = written.clone();
    after.extend_from_slice(b"more");
    for saved in [
        inserted(&written, 0, b"more"),
        inserted(&written, second, b"more"),
        inserted(&written, directory, b"more"),
        comment,
        after,
        [written.clone(), written.clone()].concat(),
        written[..end].to_vec(),
        Vec::new(),
    ] {
        assert!(!holds_the_same_parts(&saved, &written));
    }
}

#[test]
fn headers_which_disagree_or_hide_data_are_refused() {
    let written = package(&[FIRST, SECOND]);
    let local = position(&written, b"PK\x03\x04", 1);
    let entry = position(&written, b"PK\x01\x02", 1);
    // Flags, method, checksum, sizes, name, extra data and comment lengths.
    for at in [6, 8, 14, 18, 22, 30]
        .map(|field| local + field)
        .into_iter()
        .chain([8, 10, 16, 20, 24, 30, 32, 34, 42, 46].map(|field| entry + field))
    {
        let mut saved = written.clone();
        saved[at] ^= 1;
        assert!(!holds_the_same_parts(&saved, &written), "byte {at}");
    }
}
