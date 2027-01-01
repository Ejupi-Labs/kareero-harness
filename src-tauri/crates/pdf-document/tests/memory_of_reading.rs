//! A small file cannot make the reader ask for much memory. One test, so that
//! nothing else counts against the measure.

mod common;
#[path = "common/parts.rs"]
mod parts;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_document::Direction;

use parts::{Parts, find, refused, repeated_code, written};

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
    content.splice(from..to, repeated_code(code, often));
    parts = parts.compressed(map, compress_to_vec_zlib(&longer, 9));
    parts
        .compressed(page, compress_to_vec_zlib(&content, 9))
        .bytes()
}

/// A file of many pages, whose parent tree names one long list for each.
fn one_list_for_every_page() -> Vec<u8> {
    let lines = vec!["a"; 2_000];
    let mut parts = Parts::of(&written("en", Direction::LeftToRight, &lines));
    let at = parts.holding("/Nums");
    let head = parts.objects[at].0.clone();
    let from = find(head.as_bytes(), b"/Nums").expect("the lists");
    let from = from + head[from..].find('[').expect("their start") + 1;
    let to = from + head[from..].find(']').expect("their end");
    let numbers: Vec<&str> = head[from..to].split_whitespace().collect();
    // A key, and a reference of three words, for each page.
    let pages = numbers.len() / 4;
    assert!(pages > 30, "{pages}");
    let list = format!("{} {} {}", numbers[1], numbers[2], numbers[3]);
    let same: Vec<String> = (0..pages).map(|key| format!("{key} {list}")).collect();
    parts.objects[at].0 = [&head[..from], &same.join(" "), &head[to..]].concat();
    let number: usize = numbers[1].parse().expect("an object");
    parts.objects[number - 1].0 = format!("[{}]", "0 ".repeat(200_000));
    parts.bytes()
}

/// The file with something more in its first page.
fn with_on_the_page(more: &str) -> Parts {
    let parts = Parts::of(&written("en", Direction::LeftToRight, &["a b"]));
    let at = parts.holding("BDC");
    let mut content = parts.objects[at].1.clone().expect("a stream");
    content.extend(more.bytes());
    parts.compressed(at, compress_to_vec_zlib(&content, 9))
}

/// The most found: dictionaries inside one another in the catalogue, which are
/// held while the pages are read, and a long list of names without letters on a
/// page.
fn long_lists_in_the_file_and_on_a_page() -> Vec<u8> {
    let page = format!("[{}] TJ\n", "/".repeat(4_190_000));
    let mut parts = with_on_the_page(&page);
    let at = parts.holding("/Type/Catalog");
    let head = parts.objects[at].0.clone();
    let from = head.find("/Outlines ").expect("the outline") + "/Outlines ".len();
    let to = from + head[from..].find(" R").expect("a reference") + " R".len();
    let nested = ["<</".repeat(14), " 1".into(), ">>".repeat(14)].concat();
    let many = format!("[{}]", nested.repeat(12_300));
    parts.objects[at].0 = [&head[..from], &many, &head[to..]].concat();
    parts.bytes()
}

#[test]
fn a_small_file_asks_for_little_memory() {
    let most = asked_for(
        &long_lists_in_the_file_and_on_a_page(),
        "something is drawn outside marked content",
    );
    // The bound of the contract.
    assert!(most < 512 << 20, "{most}");
    let shared = one_list_for_every_page();
    let most = asked_for(&shared, "the parent tree differs from the tags");
    assert!(most < 96 << 20, "{most}");
    let dictionaries = with_on_the_page(&format!("[{}] TJ\n", "<</a 1>>".repeat(500_000))).bytes();
    assert!(dictionaries.len() < 50_000, "{}", dictionaries.len());
    let most = asked_for(&dictionaries, "a page holds a list inside another");
    assert!(most < 32 << 20, "{most}");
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
