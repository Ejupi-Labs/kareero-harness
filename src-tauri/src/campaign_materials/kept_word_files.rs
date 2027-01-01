//! Word files kept in the repository were made on Linux. A Word file records
//! which system wrote it, in one byte of each entry of its central directory.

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
