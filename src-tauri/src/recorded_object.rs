//! Recognize a recorded file or folder as the one found today. btrfs, among
//! others, can give an unchanged object another device number after a restart,
//! so a comparison with a record ignores it. Records keep the numbers they were
//! written with: after a match, digests and stored comparisons use the record.

/// Ordinary equality stays strict for checks within one process. Use this one
/// wherever one side was recorded, including to prove two objects different.
pub(crate) trait RecordedObject {
    /// Every identifier kept for the object matches, apart from the device number.
    fn is_same_object(&self, other: &Self) -> bool;
}

/// A device number and inode, or a volume serial number and file index, where
/// no file handle was recorded.
impl RecordedObject for (u64, u64) {
    fn is_same_object(&self, other: &Self) -> bool {
        self.1 == other.1
    }
}

/// A store's folder and file together.
impl RecordedObject for crate::store_file::Witness {
    fn is_same_object(&self, other: &Self) -> bool {
        self.0.is_same_object(&other.0) && self.1.is_same_object(&other.1)
    }
}

/// Makes every witness taken on this thread report another device number, as
/// after a restart which renumbers the disk. Release builds have no such seam.
#[cfg(all(test, target_os = "linux"))]
pub(crate) mod renumbered_disk {
    use std::cell::Cell;

    thread_local! {
        static SHIFT: Cell<u64> = const { Cell::new(0) };
    }

    pub(crate) struct Renumbered;

    impl Drop for Renumbered {
        fn drop(&mut self) {
            SHIFT.set(0);
        }
    }

    /// The other numbers last until the guard is dropped.
    pub(crate) fn restart() -> Renumbered {
        SHIFT.set(1 << 20);
        Renumbered
    }

    pub(crate) fn device(actual: u64) -> u64 {
        actual.wrapping_add(SHIFT.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_device_number_may_differ_from_a_record() {
        let recorded = ((7, 11), (7, 12));
        assert!(recorded.is_same_object(&((8, 11), (9, 12))));
        assert!(!recorded.is_same_object(&((7, 13), (7, 12))));
        assert!(!recorded.is_same_object(&((7, 11), (7, 13))));
        assert!(!recorded.is_same_object(&((7, 12), (7, 11))));
    }
}
