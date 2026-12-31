//! What is read back from a written file is what was written, files of the first
//! writer stay readable, and a file which was changed is refused or says
//! something else.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pdf_document::{
    Answer, Direction, Document, Line, ReadLine, Reading, Refusal, RegionalForm, Style, read, write,
};
use serde_json::Value;

fn folder(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
}

fn style_of(name: &str) -> Style {
    match name {
        "title" => Style::Title,
        "heading" => Style::Heading,
        "body" => Style::Body,
        other => panic!("unknown style {other}"),
    }
}

fn document(language: &str, direction: Direction, lines: &[(Style, &str)]) -> Document {
    Document {
        title: "Maria Rossi CV".into(),
        language: language.into(),
        regional_form: RegionalForm::from_language(language),
        letter: false,
        lines: lines
            .iter()
            .map(|&(style, text)| Line {
                style,
                direction,
                text: text.into(),
            })
            .collect(),
    }
}

fn bytes_of(document: &Document) -> (Vec<u8>, usize) {
    match write(common::fonts(), document) {
        Ok(Answer::Written { bytes, pages }) => (bytes, pages),
        other => panic!("{}: {other:?}", document.title),
    }
}

/// What a reader has to answer for a document of so many pages.
fn expected(document: &Document, pages: usize) -> Reading {
    Reading {
        title: document.title.clone(),
        language: document.language.clone(),
        pages,
        lines: document
            .lines
            .iter()
            .map(|line| ReadLine {
                style: line.style,
                text: if line.text.trim().is_empty() {
                    String::new()
                } else {
                    line.text.clone()
                },
            })
            .collect(),
    }
}

fn comes_back(document: &Document) -> Vec<u8> {
    let (bytes, pages) = bytes_of(document);
    assert_eq!(
        read(&bytes),
        Ok(expected(document, pages)),
        "{} in {}",
        document.title,
        document.language
    );
    bytes
}

#[test]
fn every_sample_comes_back_line_by_line() {
    let mut count = 0;
    for entry in std::fs::read_dir(folder("tests/samples")).expect("the samples") {
        let path = entry.expect("a sample").path();
        let sample: Value =
            serde_json::from_slice(&std::fs::read(path).expect("a sample")).expect("JSON");
        let direction = match sample["direction"].as_str() {
            Some("rtl") => Direction::RightToLeft,
            _ => Direction::LeftToRight,
        };
        for kind in ["cv", "letter"] {
            let lines: Vec<(Style, &str)> = sample[kind]
                .as_array()
                .expect("lines")
                .iter()
                .map(|line| {
                    let style = style_of(line["style"].as_str().expect("a style"));
                    (style, line["text"].as_str().expect("text"))
                })
                .collect();
            let language = sample["language"].as_str().expect("a language");
            let mut input = document(language, direction, &lines);
            input.letter = kind == "letter";
            comes_back(&input);
            count += 1;
        }
    }
    assert!(count >= 76, "{count}");
}

/// A line in the script of every family of the set, but the East Asian, emoji,
/// symbol and mathematics files, which other lines here use.
const FAMILIES: [(&str, &str, &str); 64] = [
    ("NotoSans", "en", "Maria Ελλάδα Київ"),
    ("NotoSansArabic", "ar", "مرحبا بكم"),
    ("NotoSansHebrew", "he", "שלום עולם"),
    ("NotoSansArmenian", "hy", "Հայերեն լեզու"),
    ("NotoSansGeorgian", "ka", "ქართული ენა"),
    ("NotoSansEthiopic", "am", "አማርኛ ቋንቋ"),
    ("NotoSansDevanagari", "hi", "हिन्दी भाषा"),
    ("NotoSansBengali", "bn", "বাংলা ভাষা"),
    ("NotoSansGurmukhi", "pa", "ਪੰਜਾਬੀ ਭਾਸ਼ਾ"),
    ("NotoSansGujarati", "gu", "ગુજરાતી ભાષા"),
    ("NotoSansOriya", "or", "ଓଡ଼ିଆ ଭାଷା"),
    ("NotoSansTamil", "ta", "தமிழ் மொழி"),
    ("NotoSansTelugu", "te", "తెలుగు భాష"),
    ("NotoSansKannada", "kn", "ಕನ್ನಡ ಭಾಷೆ"),
    ("NotoSansMalayalam", "ml", "മലയാളം ഭാഷ"),
    ("NotoSansSinhala", "si", "සිංහල භාෂාව"),
    ("NotoSansThai", "th", "ภาษาไทย น้ำใจ"),
    ("NotoSansLao", "lo", "ພາສາລາວ"),
    ("NotoSansKhmer", "km", "ភាសាខ្មែរ"),
    ("NotoSansMyanmar", "my", "မြန်မာဘာသာ"),
    ("NotoSansThaana", "dv", "ދިވެހި ބަސް"),
    ("NotoSerifTibetan", "bo", "བོད་སྐད་ཡིག"),
    ("NotoSansSyriac", "syr", "ܠܫܢܐ ܣܘܪܝܝܐ"),
    ("NotoSansNKo", "nqo", "ߒߞߏ ߞߊ߲"),
    ("NotoSansAdlam", "ff-Adlm", "𞤀𞤣𞤤𞤢𞤥 𞤆𞤵𞥅"),
    ("NotoSansTifinagh", "zgh", "ⵜⴰⵎⴰⵣⵉⵖⵜ"),
    ("NotoSansVai", "vai", "ꕙꔤ ꕪꖷ"),
    ("NotoSansCherokee", "chr", "ᏣᎳᎩ ᎦᏬᏂᎯᏍᏗ"),
    ("NotoSansCanadianAboriginal", "iu", "ᐃᓄᒃᑎᑐᑦ"),
    ("NotoSansOlChiki", "sat", "ᱥᱟᱱᱛᱟᱲᱤ"),
    ("NotoSansMeeteiMayek", "mni", "ꯃꯤꯇꯩ ꯂꯣꯟ"),
    ("NotoSansJavanese", "jv-Java", "ꦧꦱꦗꦮ"),
    ("NotoSansBalinese", "ban", "ᬪᬵᬱᬩᬮᬶ"),
    ("NotoSansSundanese", "su", "ᮘᮞ ᮞᮥᮔ᮪ᮓ"),
    ("NotoSansTaiTham", "nod", "ᨣᩣᩴᨾᩮᩬᩥᨦ"),
    ("NotoSansTaiLe", "tdd", "ᥖᥭᥰᥖᥬᥳ"),
    ("NotoSansNewTaiLue", "khb", "ᦅᧄᦺᦑ"),
    ("NotoSansTaiViet", "blt", "ꪁꪫꪱꪣꪼꪕ"),
    ("NotoSansCham", "cjm", "ꨌꩌ ꨀꨣ"),
    ("NotoSansKayahLi", "kyu", "ꤊꤢꤛꤢ꤭"),
    ("NotoSansLepcha", "lep", "ᰛᰩᰵᰛᰧᰶ"),
    ("NotoSansLimbu", "lif", "ᤕᤠᤰᤌᤢᤱ"),
    ("NotoSansLisu", "lis", "ꓡꓲ-ꓢꓴ"),
    ("NotoSansMiao", "hmd", "𖼀𖼁𖼂 𖼃𖼄"),
    ("NotoSansYi", "ii", "ꆈꌠꁱꂷ"),
    ("NotoSansChakma", "ccp", "𑄌𑄋𑄴𑄟𑄳𑄦"),
    ("NotoSansBamum", "bax", "ꚠꚡꚢꚣ"),
    ("NotoSansBassaVah", "bsq", "𖫐𖫑𖫒"),
    ("NotoSansMendeKikakui", "men-Mend", "𞠀𞠁𞠂 𞠃𞠄"),
    ("NotoSansOsage", "osa", "𐓏𐓘𐓻𐓘𐓻𐓟"),
    ("NotoSansOsmanya", "so-Osma", "𐒘𐒙𐒚𐒛"),
    ("NotoSansPahawhHmong", "hnj", "𖬀𖬁𖬂"),
    ("NotoSerifNPHmong", "hnj-Hmnp", "𞄀𞄁𞄂𞄃"),
    ("NotoSansWancho", "nnp", "𞋀𞋁𞋂𞋃"),
    ("NotoSansWarangCiti", "hoc", "𑣁𑣂𑣃𑣄"),
    ("NotoSansSoraSompeng", "srb", "𑃐𑃑𑃒𑃓"),
    ("NotoSansSylotiNagri", "syl", "ꠍꠤꠟꠐꠤ"),
    ("NotoSansSaurashtra", "saz", "ꢱꣃꢬꢵꢰ꣄ꢜ꣄ꢬꢵ"),
    ("NotoSansBuginese", "bug", "ᨅᨔ ᨕᨘᨁᨗ"),
    ("NotoSansBatak", "btk", "ᯅᯖᯂ᯲"),
    ("NotoSansRejang", "rej", "ꤰꤱꤲꤳ"),
    ("NotoSansHanifiRohingya", "rhg", "𐴀𐴝𐴕𐴞"),
    ("NotoSansNewa", "new", "𑐣𑐾𑐥𑐵𑐮"),
    ("NotoSerifToto", "txo", "𞊐𞊑𞊒𞊓"),
];

#[test]
fn every_family_of_the_set_has_a_line_which_comes_back() {
    let list = std::fs::read(folder("fonts/sources.json")).expect("the list");
    let list: Value = serde_json::from_slice(&list).expect("JSON");
    let named: BTreeSet<&str> = list
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|source| source["file"].as_str()?.split('-').next())
        .filter(|family| {
            !["CJK", "Emoji", "Symbols", "Math"]
                .iter()
                .any(|other| family.contains(other))
        })
        .collect();
    let sampled: BTreeSet<&str> = FAMILIES.iter().map(|&(family, _, _)| family).collect();
    assert_eq!(named, sampled);

    for (family, language, text) in FAMILIES {
        let right_to_left = matches!(
            family,
            "NotoSansArabic"
                | "NotoSansHebrew"
                | "NotoSansThaana"
                | "NotoSansSyriac"
                | "NotoSansNKo"
                | "NotoSansAdlam"
                | "NotoSansMendeKikakui"
                | "NotoSansHanifiRohingya"
        );
        let direction = if right_to_left {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        };
        let wrapped = format!("{text} ").repeat(30);
        let bytes = comes_back(&document(
            language,
            direction,
            &[(Style::Title, text), (Style::Body, wrapped.trim_end())],
        ));
        let name = format!("+{family}-");
        assert!(
            bytes.windows(name.len()).any(|at| at == name.as_bytes()),
            "{family} is not the family which wrote its line"
        );
    }
}

/// Lines which the map from glyphs to text alone gives wrongly, or which draw
/// nothing.
#[test]
fn what_the_map_to_text_cannot_say_comes_back_too() {
    for language in ["ja", "ko", "zh-Hans", "zh-Hant", "zh-Hant-HK"] {
        comes_back(&document(
            language,
            Direction::LeftToRight,
            &[
                (Style::Title, "山田 〜～ ·・‧"),
                (Style::Body, ""),
                (Style::Heading, "  "),
                (Style::Title, " "),
                (
                    Style::Body,
                    "〜 ～ 長 \u{2ed1} —— \u{2e3a} \u{2015}\u{2015}",
                ),
                (
                    Style::Body,
                    "か\u{3099}\u{3099} き\u{3099}\u{3099} か\u{3099}",
                ),
                (
                    Style::Body,
                    "\u{1100}\u{1161}\u{11a8} \u{ff80}\u{ff9e} 葛城",
                ),
                (
                    Style::Body,
                    "👩‍👩‍👧 👩 ❤\u{fe0f} ❤ A\u{200d} \u{200b}\u{ad}\u{2060} x",
                ),
                (Style::Heading, "经历 〜～ Dvořák Ќ ά"),
            ],
        ));
    }
    // A Japanese form of a name, beside the plain character.
    comes_back(&document(
        "ja",
        Direction::LeftToRight,
        &[(Style::Body, "葛\u{e0100}城 葛城 葛\u{e0100}")],
    ));
    for (language, lines) in [
        (
            "he",
            [
                "שלום (עולם) 2021-2026, Excel: maria@example.com",
                "מס' \u{ad}טלפון \u{ad}055 1234567.",
                "\u{ad}",
                "👩‍👩‍👧 שלום 漢字 〜 ～ 「שלום」 ❤\u{fe0f}",
                "אבג 123 דהו, אבג דהו אבג",
                "Maria אבג Rossi דהו",
            ],
        ),
        (
            "ar",
            [
                "الهاتف: 055 1234567، البريد maria@example.com",
                "أعمل في Microsoft Excel منذ 2019 (خمس سنوات).",
                "لا إله \u{200f}إلا\u{200f} \u{2066}abc\u{2069} مي\u{200c}كنم",
                "السَّنَابِلِي\u{651}\u{64f} ﷺ ﻻ",
                " مرحبا  بكم ",
                "١٢٣ \u{600}٤ ـــ",
            ],
        ),
    ] {
        let lines: Vec<(Style, &str)> = lines.iter().map(|&text| (Style::Body, text)).collect();
        for direction in [Direction::RightToLeft, Direction::LeftToRight] {
            let mut input = document(language, direction, &lines);
            input.regional_form = Some(RegionalForm::Japanese);
            comes_back(&input);
        }
    }
}

/// Words of many scripts, mixed in every style, over several pages.
#[test]
fn mixed_lines_over_several_pages_come_back() {
    const WORDS: [&str; 24] = [
        "office",
        "Ørsted",
        "Ελλάδα",
        "Київ",
        "Việt",
        "שלום",
        "مرحبا",
        "۱۲۳",
        "2019-2021",
        "(a)",
        "हिन्दी",
        "ไทย",
        "မြန်မာ",
        "བོད",
        "ខ្មែរ",
        "ລາວ",
        "東京",
        "한글",
        "👩‍💻",
        "½",
        "→",
        "∑",
        "a\u{301}\u{308}",
        "maria@example.com",
    ];
    let mut state = 7_u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) as usize % below
    };
    for round in 0..40 {
        let right_to_left = round % 2 == 1;
        let lines: Vec<(Style, String)> = (0..12 + next(30))
            .map(|_| {
                let style = [Style::Title, Style::Heading, Style::Body, Style::Body][next(4)];
                let words: Vec<&str> = (0..next(if style == Style::Body { 40 } else { 5 }))
                    .map(|_| WORDS[next(WORDS.len())])
                    .collect();
                (style, words.join(if next(8) == 0 { "" } else { " " }))
            })
            .chain([(Style::Body, "end".to_string())])
            .collect();
        let lines: Vec<(Style, &str)> = lines
            .iter()
            .map(|(style, text)| (*style, text.as_str()))
            .collect();
        let direction = if right_to_left {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        };
        let mut input = document(if right_to_left { "he" } else { "en" }, direction, &lines);
        input.regional_form = Some(RegionalForm::Japanese);
        input.letter = round % 3 == 0;
        comes_back(&input);
    }
}

fn recorded(path: &Path) -> Reading {
    let value: Value =
        serde_json::from_slice(&std::fs::read(path).expect("a record")).expect("JSON");
    let text = |value: &Value| value.as_str().expect("a text").to_string();
    Reading {
        title: text(&value["title"]),
        language: text(&value["language"]),
        pages: value["pages"].as_u64().expect("a number") as usize,
        lines: value["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .map(|line| ReadLine {
                style: style_of(&text(&line[0])),
                text: text(&line[1]),
            })
            .collect(),
    }
}

/// These files were written once by writer 1. Later versions read them.
#[test]
fn files_of_the_first_writer_stay_readable() {
    let mut count = 0;
    for entry in std::fs::read_dir(folder("tests/written_by_version_1")).expect("the files") {
        let path = entry.expect("a file").path();
        if path.extension().is_none_or(|end| end != "pdf") {
            continue;
        }
        let bytes = std::fs::read(&path).expect("a file");
        assert_eq!(
            read(&bytes),
            Ok(recorded(&path.with_extension("json"))),
            "{}",
            path.display()
        );
        count += 1;
    }
    assert_eq!(count, 7);
}

// Changed files.

const LAST_LINE: &[u8] = b"%pdf-document writer 1\n";

fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|at| at == what)
}

/// A file as its objects, each with its stream decompressed, so that a test can
/// change one and put the file together again.
#[derive(Clone)]
struct Parts {
    objects: Vec<(String, Option<Vec<u8>>)>,
    trailer: String,
}

impl Parts {
    fn of(bytes: &[u8]) -> Self {
        let mut rest = &bytes[find(bytes, b"1 0 obj").expect("objects")..];
        let mut objects = Vec::new();
        while !rest.starts_with(b"xref") {
            let start = find(rest, b"obj\n").expect("an object") + 4;
            let end = find(rest, b"endobj").expect("its end");
            let stream = find(&rest[..end], b"\nstream\n");
            let (head, stream, end) = match stream {
                None => (&rest[start..end - 1], None, end),
                Some(at) => {
                    let head = String::from_utf8_lossy(&rest[start..at]).into_owned();
                    let length: usize = head
                        .split("/Length ")
                        .nth(1)
                        .and_then(|after| after.split(['/', '>']).next())
                        .and_then(|digits| digits.trim().parse().ok())
                        .expect("a length");
                    let body = &rest[at + 8..at + 8 + length];
                    let body = if head.contains("/FlateDecode") {
                        miniz_oxide::inflate::decompress_to_vec_zlib(body).expect("a stream")
                    } else {
                        body.to_vec()
                    };
                    let after = at + 8 + length;
                    let end = after + find(&rest[after..], b"endobj").expect("its end");
                    (&rest[start..at], Some(body), end)
                }
            };
            objects.push((String::from_utf8(head.to_vec()).expect("text"), stream));
            rest = &rest[end + 7..];
        }
        let from = find(rest, b"trailer\n").expect("a trailer") + 8;
        let to = find(rest, b"\nstartxref").expect("its end");
        Self {
            objects,
            trailer: String::from_utf8(rest[from..to].to_vec()).expect("text"),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = b"%PDF-1.7\n%\x80\x80\x80\x80\n\n".to_vec();
        let mut places = Vec::new();
        for (number, (head, stream)) in self.objects.iter().enumerate() {
            places.push(bytes.len());
            bytes.extend(format!("{} 0 obj\n", number + 1).bytes());
            match stream {
                None => bytes.extend(head.bytes()),
                Some(body) => {
                    let mut head = head.replace("/Filter/FlateDecode", "");
                    let from = head.find("/Length ").expect("a length") + 8;
                    let to = from + head[from..].find(['/', '>']).expect("its end");
                    head.replace_range(from..to, &body.len().to_string());
                    bytes.extend(head.bytes());
                    bytes.extend(b"\nstream\n");
                    bytes.extend(body);
                    bytes.extend(b"\nendstream");
                }
            }
            bytes.extend(b"\nendobj\n");
        }
        let table = bytes.len();
        bytes.extend(format!("xref\n0 {}\n0000000000 65535 f\r\n", places.len() + 1).bytes());
        for place in places {
            bytes.extend(format!("{place:010} 00000 n\r\n").bytes());
        }
        bytes.extend(format!("trailer\n{}\nstartxref\n{table}\n%%EOF\n", self.trailer).bytes());
        bytes.extend(LAST_LINE);
        bytes
    }

    /// The number of the first object which holds `what`, in its head or stream.
    fn holding(&self, what: &str) -> usize {
        self.objects
            .iter()
            .position(|(head, stream)| {
                head.contains(what)
                    || stream
                        .as_ref()
                        .is_some_and(|body| find(body, what.as_bytes()).is_some())
            })
            .unwrap_or_else(|| panic!("no object holds {what}"))
    }

    fn head(mut self, holding: &str, from: &str, to: &str) -> Vec<u8> {
        let at = self.holding(holding);
        let head = &mut self.objects[at].0;
        assert!(head.contains(from), "{from} in {head}");
        *head = head.replacen(from, to, 1);
        self.bytes()
    }

    fn stream(mut self, holding: &str, from: &str, to: &str) -> Vec<u8> {
        let at = self.holding(holding);
        let body = self.objects[at].1.as_mut().expect("a stream");
        let found = find(body, from.as_bytes()).unwrap_or_else(|| panic!("no {from}"));
        body.splice(found..found + from.len(), to.bytes());
        self.bytes()
    }
}

/// The file which the changes start from: two lines written from left to right,
/// a line of two Hebrew words, and a line with a replacement text on the page.
fn original() -> (Document, Vec<u8>, Parts) {
    let mut input = document(
        "ja",
        Direction::LeftToRight,
        &[
            (Style::Title, "Maria Rossi"),
            (Style::Body, "abc def"),
            (Style::Body, "אבג דהו"),
            (Style::Body, "〜 ～"),
        ],
    );
    input.lines[2].direction = Direction::RightToLeft;
    let bytes = comes_back(&input);
    let parts = Parts::of(&bytes);
    // Put together again without a change, it reads the same.
    assert_eq!(read(&parts.bytes()), read(&bytes));
    (input, bytes, parts)
}

fn refused(bytes: &[u8], reason: &str) {
    assert_eq!(read(bytes).map_err(|refusal| refusal.to_string()), {
        Err(format!("the PDF is refused: {reason}"))
    });
}

#[test]
fn a_changed_file_says_something_else_or_is_refused() {
    let (_, bytes, parts) = original();
    let written = read(&bytes).expect("read");

    // One changed word, in the map from glyphs to text.
    let changed = parts.clone().stream("<0064>", "<0064>", "<007A>");
    let found = read(&changed).expect("read");
    assert_ne!(found, written);
    assert!(found.lines[1].text.contains('z'));

    // Two swapped lines: the tags name them in another order.
    let document_tag = parts.holding("/S/Document");
    let kids = parts.objects[document_tag].0.clone();
    let list = &kids[kids.find("/K[").expect("kids") + 3..];
    let numbers: Vec<&str> = list[..list.find(']').expect("an end")]
        .split(" 0 R")
        .collect();
    let [second, third] = [numbers[1].trim(), numbers[2].trim()];
    let mut swapped = parts.clone();
    swapped.objects[document_tag].0 = kids.replacen(
        &format!("{second} 0 R {third} 0 R"),
        &format!("{third} 0 R {second} 0 R"),
        1,
    );
    assert_ne!(swapped.objects[document_tag].0, kids);
    refused(&swapped.bytes(), "text does not stand where it is read");
}

/// The two words of a right-to-left line change places on the page, while the
/// tags keep the line as it was.
#[test]
fn right_to_left_words_in_the_wrong_places_are_refused() {
    let (_, _, parts) = original();
    let line = parts.holding("/ActualText<FEFF05D005D105D2");
    let words = parts.objects[line].0.clone();
    // The page holds the glyphs from left to right: the codes of the map give
    // the second word, a space and the first word.
    let page = parts.holding("/MCID 2");
    let content = parts.objects[page].1.clone().expect("a stream");
    let from = find(&content, b"/MCID 2").expect("the line");
    let start = from + find(&content[from..], b"[(").expect("codes") + 2;
    let end = start + find(&content[start..], b")]").expect("their end");
    let mut codes = Vec::new();
    let mut at = start;
    while at < end {
        let length = match content[at] {
            b'\\' if content[at + 1].is_ascii_digit() => 4,
            b'\\' => 2,
            _ => 1,
        };
        codes.push(content[at..at + length].to_vec());
        at += length;
    }
    // Seven glyphs of two bytes each.
    assert_eq!(codes.len(), 14, "{words}");
    let moved = [&codes[8..], &codes[6..8], &codes[..6]].concat().concat();
    let mut changed = parts.clone();
    changed.objects[page]
        .1
        .as_mut()
        .expect("a stream")
        .splice(start..end, moved);
    refused(
        &changed.bytes(),
        "right-to-left words stand in the wrong places",
    );
}

#[test]
fn replacement_text_which_its_glyphs_do_not_support_is_refused() {
    let (_, _, parts) = original();
    refused(
        &parts.clone().stream("/Span<<", "<FEFFFF5E>", "<FEFF0078>"),
        "replacement text differs from its glyphs",
    );
    refused(
        &parts
            .clone()
            .head("/ActualText<FEFF05D0", "FEFF05D0", "FEFF05D4"),
        "a line differs from its glyphs",
    );
}

#[test]
fn hidden_and_moved_text_is_refused() {
    let (_, _, parts) = original();
    let title = |from: &str, to: &str| parts.clone().stream("BT", from, to);
    refused(
        &title(" Tr", " Tr 3 Tr"),
        "text is drawn in a way which can hide it",
    );
    refused(
        &title("0.13333334 0.13333334 0.13333334 rg", "1 1 1 rg"),
        "another colour",
    );
    refused(&title(" 20 Tf", " 0.1 Tf"), "text has a size of no style");
    refused(
        &title("1 0 0 -1 72 ", "1 0 0 -1 20 "),
        "text stands outside the margins",
    );
    refused(
        &title("1 0 0 -1 72 ", "0 0 0 0 72 "),
        "text is turned or scaled",
    );
    refused(
        &title(
            "q 1 0 0 -1 0 841.89 cm",
            "q 1 0 0 -1 0 841.89 cm 0 0 1 1 re f",
        ),
        "an operator stands which the writer does not write",
    );
    refused(
        &title("Q\n", "Q\nBT ET\n"),
        "an operator stands which the writer does not write",
    );
    refused(
        &parts
            .clone()
            .head("/MediaBox", "/MediaBox", "/CropBox[0 0 1 1]/MediaBox"),
        "an entry stands which the writer does not write",
    );
}

#[test]
fn attachments_scripts_annotations_and_encryption_are_refused() {
    let (_, _, parts) = original();
    let extra = "an entry stands which the writer does not write";
    for (holding, entry) in [
        ("/Type/Catalog", "/Names<</EmbeddedFiles<</Names[]>>>>"),
        (
            "/Type/Catalog",
            "/OpenAction<</S/JavaScript/JS(app.alert(1))>>",
        ),
        ("/Type/Catalog", "/AcroForm<</Fields[]>>"),
        ("/Type/Page/", "/Annots[]"),
        ("/Type/Page/", "/AA<</O<</S/JavaScript/JS(x)>>>>"),
    ] {
        let changed = parts
            .clone()
            .head(holding, "/Type", &format!("{entry}/Type"));
        refused(&changed, extra);
    }
    let mut encrypted = parts.clone();
    encrypted.trailer = encrypted.trailer.replacen("<<", "<</Encrypt 1 0 R", 1);
    refused(&encrypted.bytes(), extra);
    // A file held by an object which nothing names.
    let mut attached = parts.clone();
    attached.objects.push((
        "<</Type/EmbeddedFile/Length 1>>".into(),
        Some(b"x".to_vec()),
    ));
    attached.trailer = attached.trailer.replacen(
        &format!("/Size {}", parts.objects.len() + 1),
        &format!("/Size {}", parts.objects.len() + 2),
        1,
    );
    refused(
        &attached.bytes(),
        "the file holds an object which nothing uses",
    );
}

#[test]
fn a_missing_glyph_is_refused() {
    let (_, _, parts) = original();
    refused(
        &parts.clone().stream("BT", "(\\000\\001", "(\\000\\000"),
        "a glyph is missing",
    );
    refused(
        &parts.clone().stream("BT", "(\\000\\001", "(\\377\\001"),
        "a glyph stands for no text",
    );
}

#[test]
fn a_file_of_another_program_is_not_made_by_this_writer() {
    let (_, bytes, _) = original();
    let cut = &bytes[..bytes.len() - LAST_LINE.len()];
    let other = b"%PDF-1.4\n1 0 obj\n<</Type/Catalog>>\nendobj\ntrailer\n<<>>\n%%EOF\n";
    let marked = [other.as_slice(), LAST_LINE].concat();
    let large = [
        &bytes[..bytes.len() - LAST_LINE.len()],
        &vec![b' '; pdf_document::MOST_BYTES],
        b"%%EOF\n",
        LAST_LINE,
    ]
    .concat();
    for file in [
        b"".as_slice(),
        b"PK\x03\x04",
        other,
        &marked,
        cut,
        &bytes[1..],
        &large,
    ] {
        assert_eq!(read(file), Err(Refusal::NotByThisWriter));
    }
}

/// Cut, damaged, deep and self-referring files. None of them may stop the
/// thread, and none may reach the catch of last resort.
#[test]
fn a_damaged_file_is_refused() {
    let (_, bytes, parts) = original();
    let written = read(&bytes);
    let never = Err(Refusal::Refused("it cannot be read"));
    let tail = [b"%%EOF\n".as_slice(), LAST_LINE].concat();
    for at in (0..bytes.len() - tail.len()).step_by(7) {
        let cut = [&bytes[..at], &tail].concat();
        let found = read(&cut);
        assert!(found.is_err() && found != never, "cut at {at}: {found:?}");
    }
    let mut state = 11_u64;
    for _ in 0..6_000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        // Damage the file as it is, and its decompressed form, where a change
        // reaches the parts behind the compression.
        for whole in [&bytes, &parts.bytes()] {
            let mut damaged = whole.to_vec();
            let at = (state >> 20) as usize % (damaged.len() - tail.len());
            let byte = b"0123456789 <>[]()/\\RQqj\xff\0"[(state >> 50) as usize % 24];
            damaged[at] = byte;
            let found = read(&damaged);
            assert_ne!(found, never, "{at} {byte}");
            if let (Ok(found), Ok(written)) = (&found, &written) {
                // What is still accepted keeps its shape.
                assert_eq!(found.pages, written.pages, "{at} {byte}");
            }
        }
    }
    // Damage inside each part, keeping the file around it whole.
    for object in 0..parts.objects.len() {
        for step in 0..40 {
            let mut damaged = parts.clone();
            let (head, stream) = &mut damaged.objects[object];
            match stream {
                Some(body) if !body.is_empty() => {
                    let at = step * 97 % body.len();
                    body[at] = b"0 <(["[step % 5];
                }
                _ => {
                    let at = step * 7 % head.len();
                    if head.is_char_boundary(at) && head.is_char_boundary(at + 1) {
                        head.replace_range(at..at + 1, ["0", " ", "[", "<", "9"][step % 5]);
                    }
                }
            }
            assert_ne!(read(&damaged.bytes()), never, "object {object}, {step}");
        }
    }
    let deep = parts.clone().head(
        "/Type/Catalog",
        "/Type",
        &format!("/A{}/Type", "[".repeat(200_000)),
    );
    refused(&deep, "values nest too deep");
    let mut own = parts.clone();
    let at = own.objects.len() - 1;
    own.objects[at].0 = format!("<</Length {} 0 R>>\nstream\nx\nendstream", at + 1);
    refused(&own.bytes(), "a stream does not state its length");
    // A stream which decompresses to far more than any page.
    let bomb = miniz_oxide::deflate::compress_to_vec_zlib(&vec![b' '; 100 << 20], 9);
    let mut large = parts.clone();
    let page = large.holding("BT");
    large.objects[page] = (
        format!("<</Length {}/Filter/FlateDecode>>\nstream\n", bomb.len()),
        None,
    );
    let mut file = large.bytes();
    let at = find(&file, b"/Filter/FlateDecode>>\nstream\n\n").expect("the stream") + 29;
    file.splice(at..at + 1, bomb.iter().copied());
    // The table of places moved with the insertion, so it is put right.
    assert!(matches!(read(&file), Err(Refusal::Refused(_))));
}
