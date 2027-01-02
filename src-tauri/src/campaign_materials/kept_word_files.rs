//! Word files kept in the repository were made on Linux. A Word file records
//! which system wrote it, in one byte of each entry of its central directory.

use std::{
    cell::{Cell, RefCell},
    io::{Cursor, Read, Write},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const LINUX: u8 = 3;
const WINDOWS: u8 = 0;

/// A kept file as the writer gives it on this system. Nothing else differs.
pub(super) fn as_written_here(kept: &[u8]) -> Vec<u8> {
    let system = if cfg!(windows) { WINDOWS } else { LINUX };
    let mut bytes = kept.to_vec();
    for entry in central_entries(kept) {
        assert_eq!(bytes[entry + 5], LINUX);
        bytes[entry + 5] = system;
    }
    bytes
}

/// Where each central directory entry starts, in a package without a comment.
fn central_entries(package: &[u8]) -> Vec<usize> {
    let end = package.len() - 22;
    assert_eq!(&package[end..end + 4], b"PK\x05\x06");
    let count = number(package, end + 10, 2);
    let mut start = number(package, end + 16, 4);
    (0..count)
        .map(|_| {
            let entry = start;
            assert_eq!(&package[entry..entry + 4], b"PK\x01\x02");
            start += 46
                + number(package, entry + 28, 2)
                + number(package, entry + 30, 2)
                + number(package, entry + 32, 2);
            entry
        })
        .collect()
}

fn number(package: &[u8], at: usize, length: usize) -> usize {
    package[at..at + length]
        .iter()
        .rev()
        .fold(0, |number, byte| number * 256 + usize::from(*byte))
}

thread_local! {
    static ANOTHER_SYSTEM: Cell<bool> = const { Cell::new(false) };
}

/// Lasts while this thread writes Word files as the other kind of system does.
pub(super) struct AnotherSystem;

impl Drop for AnotherSystem {
    fn drop(&mut self) {
        ANOTHER_SYSTEM.set(false);
    }
}

pub(super) fn write_as_another_system() -> AnotherSystem {
    ANOTHER_SYSTEM.set(true);
    AnotherSystem
}

/// Says from the lines of a file whether the writer gives other words for it.
type Chosen = Box<dyn Fn(&[String]) -> bool>;

thread_local! {
    static OTHER_WORDS: RefCell<Option<Chosen>> = const { RefCell::new(None) };
}

/// Lasts while this thread writes other words for the chosen files. A file saved
/// meanwhile keeps them, and every digest of it is made over them.
pub(super) struct OtherWords;

impl Drop for OtherWords {
    fn drop(&mut self) {
        OTHER_WORDS.set(None);
    }
}

pub(super) fn write_other_words_where(chosen: impl Fn(&[String]) -> bool + 'static) -> OtherWords {
    OTHER_WORDS.set(Some(Box::new(chosen)));
    OtherWords
}

/// The words of each line of a Word file.
pub(super) fn lines_of(package: &[u8]) -> Vec<String> {
    let mut document = String::new();
    ZipArchive::new(Cursor::new(package))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut document)
        .unwrap();
    document
        .split(r#"<w:t xml:space="preserve">"#)
        .skip(1)
        .map(|rest| rest.split_once("</w:t>").unwrap().0.to_owned())
        .collect()
}

/// The same parts, with one more word at the end of the last line.
pub(super) fn with_another_word(package: &[u8]) -> Vec<u8> {
    let mut source = ZipArchive::new(Cursor::new(package)).unwrap();
    let mut written = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..source.len() {
        let mut part = source.by_index(index).unwrap();
        let name = part.name().unwrap().to_string();
        let mut data = Vec::new();
        part.read_to_end(&mut data).unwrap();
        if name == "word/document.xml" {
            let mut document = String::from_utf8(data).unwrap();
            let end = document.rfind("</w:t>").unwrap();
            document.insert_str(end, " otherwise");
            data = document.into_bytes();
        }
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        written.start_file(name, stored).unwrap();
        written.write_all(&data).unwrap();
    }
    written.finish().unwrap().into_inner()
}

/// What the writer gives to the draft and letter writers, in test builds.
pub(super) fn from_the_writer(mut written: Vec<u8>) -> Vec<u8> {
    if OTHER_WORDS.with_borrow(|chosen| {
        chosen
            .as_ref()
            .is_some_and(|chosen| chosen(&lines_of(&written)))
    }) {
        written = with_another_word(&written);
    }
    if !ANOTHER_SYSTEM.get() {
        return written;
    }
    let mut bytes = written.clone();
    for entry in central_entries(&written) {
        bytes[entry + 5] = if written[entry + 5] == LINUX {
            WINDOWS
        } else {
            LINUX
        };
    }
    bytes
}
