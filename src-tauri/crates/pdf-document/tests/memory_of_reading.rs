//! A small file cannot make the reader ask for much memory. One test, so that
//! nothing else counts against the measure.

mod common;
#[path = "common/parts.rs"]
mod parts;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_document::Direction;

use parts::{Parts, find, refused, written};

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: every call goes to the allocator of the system.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let held = HELD.fetch_add(layout.size(), SeqCst) + layout.size();
        MOST.fetch_max(held, SeqCst);
        // SAFETY: the layout is the caller's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), SeqCst);
        // SAFETY: the pointer came from `alloc` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The memory which reading the file asks for beyond what is held already.
fn asked_for(bytes: &[u8], reason: &str) -> usize {
    let before = HELD.load(SeqCst);
    MOST.store(before, SeqCst);
    refused(bytes, reason);
    MOST.load(SeqCst) - before
}

/// The space of the file, given a text of so many characters, and shown so
/// often.
fn repeated(characters: usize, often: usize) -> Vec<u8> {
    let mut parts = Parts::of(&written("en", Direction::LeftToRight, &["a b"]));
    let map = parts.holding("beginbfchar");
    let body = parts.objects[map].1.clone().expect("a stream");
    let at = find(&body, b"> <0020>").expect("the space") + 3;
    let code =
        u16::from_str_radix(&String::from_utf8_lossy(&body[at - 7..at - 3]), 16).expect("a code");
    let mut longer = body.clone();
    longer.splice(at..at + 4, "0020".repeat(characters).bytes());
    let page = parts.holding("BDC");
    let mut content = parts.objects[page].1.clone().expect("a stream");
    let from = find(&content, b"Tm[").map_or_else(
        || find(&content, b"Tm\n[").expect("the text") + 3,
        |at| at + 2,
    );
    let to = from + find(&content[from..], b"TJ").expect("its end") + 2;
    let mut shown = b"(".to_vec();
    shown.extend(code.to_be_bytes().repeat(often));
    shown.extend(b")Tj");
    content.splice(from..to, shown);
    parts = parts.compressed(map, compress_to_vec_zlib(&longer, 9));
    parts
        .compressed(page, compress_to_vec_zlib(&content, 9))
        .bytes()
}

#[test]
fn a_small_file_asks_for_little_memory() {
    let long = repeated(100_000, 1_500);
    assert!(long.len() < 50_000, "{}", long.len());
    let most = asked_for(&long, "a glyph stands for too long a text");
    assert!(most < 32 << 20, "{most}");
    // The longest text a glyph may carry, as often as there may be glyphs.
    let often = repeated(64, 190_000);
    assert!(often.len() < 50_000, "{}", often.len());
    let most = asked_for(&often, "a line is too long");
    assert!(most < 96 << 20, "{most}");
}
