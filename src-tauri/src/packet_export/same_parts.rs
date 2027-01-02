//! Whether a saved Word file holds what the file written for it today holds.
//! A Word file names the kind of system which wrote it, and another release of
//! the library which writes it can arrange it differently, so the two files are
//! compared part by part and not byte for byte.
//!
//! This says nothing about whether the saved file was changed. Every caller
//! proves that with the recorded digest of the saved file.

use std::io::{Cursor, Read};
use zip::ZipArchive;

const LOCAL: &[u8] = b"PK\x03\x04";
const ENTRY: &[u8] = b"PK\x01\x02";
const END: &[u8] = b"PK\x05\x06";
/// The one flag which says nothing of the contents: names are encoded as UTF-8.
const UTF_8_NAMES: usize = 0x0800;

#[derive(Eq, PartialEq)]
struct Part<'a> {
    name: &'a [u8],
    data: &'a [u8],
    checksum: usize,
}

/// The same parts, with the same names, in the same order and with the same
/// bytes, and nothing in the saved file besides them.
pub(crate) fn holds_the_same_parts(saved: &[u8], written: &[u8]) -> bool {
    let Some(saved) = parts_and_nothing_else(saved) else {
        return false;
    };
    let Ok(mut written) = ZipArchive::new(Cursor::new(written)) else {
        return false;
    };
    if saved.len() != written.len() {
        return false;
    }
    saved.iter().enumerate().all(|(index, saved)| {
        let Ok(mut part) = written.by_index(index) else {
            return false;
        };
        let mut data = Vec::with_capacity(saved.data.len());
        part.read_to_end(&mut data).is_ok()
            && part.name_raw() == saved.name
            && part.crc32() as usize == saved.checksum
            && data == saved.data
    })
}

fn bytes(package: &[u8], at: usize, length: usize) -> Option<&[u8]> {
    package.get(at..at.checked_add(length)?)
}

fn number(package: &[u8], at: usize, length: usize) -> Option<usize> {
    let digits = bytes(package, at, length)?;
    Some(
        digits
            .iter()
            .rev()
            .fold(0, |number, byte| number * 256 + usize::from(*byte)),
    )
}

/// The parts of an archive which is nothing but them: stored parts one after
/// another from the first byte, then their directory, then its end record. A
/// library which reads archives passes over bytes in between and hides a name
/// which is there twice, so the layout is read here.
fn parts_and_nothing_else(package: &[u8]) -> Option<Vec<Part<'_>>> {
    let end = package.len().checked_sub(22)?;
    let count = number(package, end + 10, 2)?;
    let directory = number(package, end + 16, 4)?;
    if bytes(package, end, 4)? != END
        || number(package, end + 4, 4)? != 0
        || number(package, end + 8, 2)? != count
        || directory.checked_add(number(package, end + 12, 4)?)? != end
        || number(package, end + 20, 2)? != 0
    {
        return None;
    }
    let (mut local, mut entry) = (0, directory);
    let mut parts: Vec<Part> = Vec::new();
    for _ in 0..count {
        let name = bytes(package, entry + 46, number(package, entry + 28, 2)?)?;
        let checksum = number(package, entry + 16, 4)?;
        let size = number(package, entry + 20, 4)?;
        if bytes(package, entry, 4)? != ENTRY
            || number(package, entry + 8, 2)? & !UTF_8_NAMES != 0
            // Stored, without compression.
            || number(package, entry + 10, 2)? != 0
            || number(package, entry + 24, 4)? != size
            // No extra data, no comment and no other disk.
            || number(package, entry + 30, 4)? != 0
            || number(package, entry + 34, 2)? != 0
            || number(package, entry + 42, 4)? != local
            || bytes(package, local, 4)? != LOCAL
            || number(package, local + 6, 2)? & !UTF_8_NAMES != 0
            || number(package, local + 8, 2)? != 0
            || number(package, local + 14, 4)? != checksum
            || number(package, local + 18, 4)? != size
            || number(package, local + 22, 4)? != size
            || number(package, local + 26, 2)? != name.len()
            || number(package, local + 28, 2)? != 0
            || bytes(package, local + 30, name.len())? != name
            || parts.iter().any(|part| part.name == name)
        {
            return None;
        }
        let start = local + 30 + name.len();
        parts.push(Part {
            name,
            data: bytes(package, start, size)?,
            checksum,
        });
        local = start + size;
        entry += 46 + name.len();
    }
    (local == directory && entry == end).then_some(parts)
}

#[cfg(test)]
mod tests;
