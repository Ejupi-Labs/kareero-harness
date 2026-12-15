use super::{
    Failure, Limits, Work,
    pdf::{Pdf, WORKER_PDF},
    process::{self, FONTS, Tool},
};
use crate::{
    contract::{EndReason, PageEvidence, PageKey, PageSet, sha256},
    ordered_content::{Boundary, DecodedOutput, DecodedPage, OrderedDocument, Segment},
};
use regex::Regex;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    sync::atomic::AtomicBool,
    time::Instant,
};

#[derive(Clone, Debug, Serialize)]
struct Geometry {
    media: [f64; 4],
    crop: [f64; 4],
    rotation: u16,
}

impl Geometry {
    fn dimensions(&self) -> Result<(f64, f64), Failure> {
        let [left, top, right, bottom] = self.crop;
        let width = right - left;
        let height = bottom - top;
        if !self.media.into_iter().chain(self.crop).all(f64::is_finite)
            || width <= 0.0
            || height <= 0.0
            || left < self.media[0]
            || top < self.media[1]
            || right > self.media[2]
            || bottom > self.media[3]
        {
            return Err(Failure::evidence());
        }
        match self.rotation {
            0 | 180 => Ok((width, height)),
            90 | 270 => Ok((height, width)),
            _ => Err(Failure::evidence()),
        }
    }
}

pub(super) struct Decoded {
    pub output: DecodedOutput,
    pub pages: Vec<PageEvidence>,
    pub font_members: [bool; 2],
    pub raster_failure: Option<Failure>,
}

struct Decoder<'a> {
    work: &'a Work<'a>,
    pdf: &'a Pdf,
    deadline: Instant,
    interrupted: &'a AtomicBool,
}

impl Decoder<'_> {
    fn run(
        &self,
        tool: Tool,
        number_args: &[&OsStr],
        dest: Option<&str>,
        label: &str,
    ) -> Result<String, Failure> {
        self.work.observe(super::Observation::BeforeDecoder(label));
        let mut args = number_args.to_vec();
        args.push(OsStr::new(WORKER_PDF));
        if let Some(dest) = dest {
            args.push(OsStr::new(dest));
        }
        let bytes = process::run(
            self.work,
            tool,
            &args,
            label,
            self.deadline,
            self.interrupted,
            Some(self.pdf),
        )?;
        self.work.observe(super::Observation::CapturedDecoder {
            label,
            deadline: self.deadline,
        });
        super::check_active(self.deadline, self.interrupted)?;
        String::from_utf8(bytes).map_err(|_| Failure::evidence())
    }
}

pub(super) fn decode(
    work: &Work,
    attempt: &str,
    pdf: &Pdf,
    ordered: &OrderedDocument,
    opened_faces: [bool; 2],
    deadline: Instant,
    interrupted: &AtomicBool,
) -> Result<Decoded, Failure> {
    let decoder = Decoder {
        work,
        pdf,
        deadline,
        interrupted,
    };
    let output_digest = pdf.digest().to_owned();
    let info = decoder.run(Tool::Info, &[], None, "page-count")?;
    let count = info
        .lines()
        .find_map(|line| line.strip_prefix("Pages:"))
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| (1..=PageSet::MAX_PAGES).contains(value))
        .ok_or_else(Failure::evidence)?;
    let last = count.to_string();
    let range = [
        OsStr::new("-f"),
        OsStr::new("1"),
        OsStr::new("-l"),
        OsStr::new(&last),
    ];
    let boxes = decoder.run(
        Tool::Info,
        &[range.as_slice(), &[OsStr::new("-box")]].concat(),
        None,
        "boxes",
    )?;
    let frames = geometry(&boxes, count)?;
    let mut pixel_budget = 0u64;
    for frame in &frames {
        let (width, height) = frame.dimensions()?;
        let pixels = (2.0 * width + 0.03).ceil() * (2.0 * height + 0.03).ceil();
        if pixels > Limits::PAGE_PIXELS as f64 {
            return Err(Failure::evidence());
        }
        pixel_budget += pixels as u64;
    }
    if pixel_budget > Limits::TOTAL_PIXELS {
        return Err(Failure::evidence());
    }
    let raw = decoder.run(Tool::Raw, &range, Some("-"), "raw-text")?;
    let raw_pages: Vec<_> = raw
        .strip_suffix('\x0c')
        .ok_or_else(Failure::evidence)?
        .split('\x0c')
        .collect();
    if raw_pages.len() != count || raw.len() > Limits::TEXT {
        return Err(Failure::evidence());
    }
    let boxes = decoder.run(Tool::Positions, &range, Some("-"), "positions")?;
    let positioned = positions(&boxes, &frames, &raw_pages)?;
    let inventory = decoder.run(Tool::Fonts, &range, None, "embedded-fonts")?;
    let args = [range.as_slice(), &[OsStr::new("-stdout")]].concat();
    let runs = decoder.run(Tool::Runs, &args, None, "run-fonts")?;
    let font_members = attributed_fonts(&inventory, &runs, &raw_pages, opened_faces)?;
    let raster = (|| {
        decoder.run(Tool::Raster, &range, Some("/work/decode/page"), "raster")?;
        let raster_count = std::fs::read_dir(work.path.join("decode"))?
            .filter(|entry| {
                entry
                    .as_ref()
                    .is_ok_and(|entry| entry.file_name().to_str().is_some_and(is_raster))
            })
            .count();
        if raster_count != count {
            return Err(Failure::evidence());
        }
        frames
            .iter()
            .enumerate()
            .map(|(index, frame)| {
                let ordinal = index + 1;
                let label = format!("{ordinal:0width$}", width = last.len());
                let leaf = format!("decode/page-{label}.png");
                let evidence = image_evidence(work, &leaf, frame)?;
                work.capture(&leaf, &evidence.0);
                Ok(evidence)
            })
            .collect::<Result<Vec<_>, _>>()
    })();
    let (images, raster_failure) = match raster {
        Ok(images) => {
            super::check_active(deadline, interrupted)?;
            (images, None)
        }
        Err(failure)
            if failure.cleanup != crate::contract::Cleanup::Unknown
                && matches!(
                    failure.reason,
                    EndReason::RenderFailed | EndReason::EvidenceUnavailable
                ) =>
        {
            super::check_active(deadline, interrupted).map_err(|late| Failure {
                reason: late.reason,
                cleanup: failure.cleanup,
            })?;
            (Vec::new(), Some(failure))
        }
        Err(failure) => return Err(failure),
    };
    let mut evidence = Vec::new();
    let mut pages = Vec::new();
    let mut ordered_position = OrderedPosition::default();
    for (index, (lines, text)) in positioned.into_iter().zip(raw_pages).enumerate() {
        let ordinal = index as u32 + 1;
        let text_digest = sha256(text.as_bytes());
        let image = images.get(index);
        // A text-only comparison has its own identity and cannot be reused as a page key.
        let image_digest = image.map_or_else(
            || sha256(format!("text-only:{attempt}:{output_digest}:{ordinal}").as_bytes()),
            |(digest, _, _)| digest.clone(),
        );
        let key = PageKey {
            ordinal,
            image_digest,
            text_digest,
        };
        let segments = ordered_position.segments(ordered, text, lines, index);
        work.write(&format!("decode/text-{ordinal}.txt"), text.as_bytes())?;
        if let Some((_, width, height)) = image {
            evidence.push(PageEvidence {
                key: key.clone(),
                width: *width,
                height: *height,
            });
        }
        pages.push(DecodedPage {
            key,
            raw_text: text.into(),
            segments,
            terminal_line_ending: text.ends_with('\n'),
        });
    }

    work.write(
        "decode/frames.json",
        &serde_json::to_vec(&frames).map_err(|_| Failure::evidence())?,
    )?;
    work.write(
        "decode/font-use.json",
        &serde_json::to_vec(&(opened_faces, font_members)).map_err(|_| Failure::evidence())?,
    )?;
    if !work.output_within_bound() {
        return Err(Failure::evidence());
    }
    super::check_active(deadline, interrupted)?;
    Ok(Decoded {
        output: DecodedOutput {
            attempt_id: attempt.into(),
            output_digest,
            actual_page_count: count,
            pages,
        },
        pages: evidence,
        font_members,
        raster_failure,
    })
}

pub(super) fn is_raster(leaf: &str) -> bool {
    leaf.starts_with("page-") && leaf.ends_with(".png")
}

pub(super) fn raster_member(leaf: &str) -> bool {
    is_raster(leaf) || matches!(leaf, "raster.stdout" | "raster.stderr" | "raster.settled")
}

fn geometry(value: &str, count: usize) -> Result<Vec<Geometry>, Failure> {
    let pattern = Regex::new(r"(?m)^Page\s+(\d+)\s+(MediaBox|CropBox|rot):\s*([^\n]+)$")
        .expect("fixed box grammar");
    let mut fields = BTreeMap::new();
    for row in pattern.captures_iter(value) {
        let page: usize = row[1].parse().map_err(|_| Failure::evidence())?;
        if page == 0
            || page > count
            || fields
                .insert((page, row[2].to_owned()), row[3].to_owned())
                .is_some()
        {
            return Err(Failure::evidence());
        }
    }
    (1..=count)
        .map(|page| {
            let field = |key: &str| {
                fields
                    .get(&(page, key.into()))
                    .ok_or_else(Failure::evidence)
            };
            let four = |key| -> Result<[f64; 4], Failure> {
                field(key)?
                    .split_whitespace()
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| Failure::evidence())?
                    .try_into()
                    .map_err(|_| Failure::evidence())
            };
            Ok(Geometry {
                media: four("MediaBox")?,
                crop: four("CropBox")?,
                rotation: field("rot")?
                    .trim()
                    .parse()
                    .map_err(|_| Failure::evidence())?,
            })
        })
        .collect()
}

#[derive(Clone, Debug)]
struct Line {
    left: f64,
    top: f64,
    bottom: f64,
}

fn positions(value: &str, frames: &[Geometry], raw: &[&str]) -> Result<Vec<Vec<Line>>, Failure> {
    let page = Regex::new(r#"(?s)<page width="([^"]+)" height="([^"]+)">(.*?)</page>"#)
        .expect("fixed page grammar");
    let line = Regex::new(
        r#"(?s)<line xMin="([^"]+)" yMin="([^"]+)" xMax="([^"]+)" yMax="([^"]+)">(.*?)</line>"#,
    )
    .expect("fixed line grammar");
    let word = Regex::new(r#"(?s)<word [^>]+>(.*?)</word>"#).expect("fixed word grammar");
    let pages: Vec<_> = page.captures_iter(value).collect();
    if pages.len() != frames.len() {
        return Err(Failure::evidence());
    }
    pages
        .into_iter()
        .zip(frames)
        .zip(raw)
        .map(|((page, frame), raw)| {
            let (width, height) = frame.dimensions()?;
            if !near(number(&page[1])?, width) || !near(number(&page[2])?, height) {
                return Err(Failure::evidence());
            }
            let mut lines = Vec::new();
            let mut texts = Vec::new();
            for row in line.captures_iter(&page[3]) {
                let left = number(&row[1])?;
                let top = number(&row[2])?;
                let right = number(&row[3])?;
                let bottom = number(&row[4])?;
                if left < 0.0
                    || top < 0.0
                    || right <= left
                    || bottom <= top
                    || right > width + 0.05
                    || bottom > height + 0.05
                {
                    return Err(Failure::evidence());
                }
                texts.push(
                    word.captures_iter(&row[5])
                        .map(|text| unescape(&text[1]))
                        .collect::<Result<Vec<_>, _>>()?
                        .join(" "),
                );
                lines.push(Line { left, top, bottom });
            }
            if !texts.iter().map(String::as_str).eq(raw.lines()) {
                return Err(Failure::evidence());
            }
            Ok(lines)
        })
        .collect()
}

fn number(text: &str) -> Result<f64, Failure> {
    let number: f64 = text.parse().map_err(|_| Failure::evidence())?;
    if number.is_finite() {
        Ok(number)
    } else {
        Err(Failure::evidence())
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.035
}

fn unescape(mut text: &str) -> Result<String, Failure> {
    let mut result = String::new();
    while let Some((head, tail)) = text.split_once('&') {
        result.push_str(head);
        let (entity, remaining) = tail.split_once(';').ok_or_else(Failure::evidence)?;
        let character = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            hex if hex.starts_with("#x") => {
                char::from_u32(u32::from_str_radix(&hex[2..], 16).map_err(|_| Failure::evidence())?)
                    .ok_or_else(Failure::evidence)?
            }
            dec if dec.starts_with('#') => {
                char::from_u32(dec[1..].parse().map_err(|_| Failure::evidence())?)
                    .ok_or_else(Failure::evidence)?
            }
            _ => return Err(Failure::evidence()),
        };
        result.push(character);
        text = remaining;
    }
    result.push_str(text);
    Ok(result)
}

#[derive(Default)]
struct OrderedPosition {
    occurrence: usize,
    consumed: usize,
    last: Option<(usize, Line)>,
}

impl OrderedPosition {
    fn segments(
        &mut self,
        ordered: &OrderedDocument,
        text: &str,
        positioned: Vec<Line>,
        page: usize,
    ) -> Vec<Segment> {
        let mut offset = 0;
        text.lines()
            .zip(positioned)
            .map(|(line, position)| {
                let start = offset;
                offset += line.len() + 1;
                let expectation = ordered.occurrences().get(self.occurrence);
                let before = match &self.last {
                    None => Boundary::Start,
                    Some(_) if self.consumed == 0 => Boundary::Paragraph,
                    Some((last_page, previous)) => {
                        let continues = (position.left - previous.left).abs() <= 0.5
                            && if *last_page == page {
                                let space = position.top - previous.bottom;
                                space >= -1.0 && space <= previous.bottom - previous.top
                            } else {
                                page == *last_page + 1 && position.top < previous.top
                            };
                        if continues {
                            Boundary::NaturalSpace
                        } else {
                            Boundary::Unverified
                        }
                    }
                };
                if let Some(expected) = expectation {
                    let expected = expected.text.as_str();
                    let prefix = if self.consumed == 0 {
                        Some("")
                    } else {
                        expected
                            .get(self.consumed..self.consumed + 1)
                            .filter(|space| *space == " ")
                    };
                    if let Some(prefix) = prefix.filter(|prefix| {
                        expected
                            .get(self.consumed + prefix.len()..)
                            .is_some_and(|remaining| {
                                remaining
                                    .strip_prefix(line)
                                    .is_some_and(|tail| tail.is_empty() || tail.starts_with(' '))
                            })
                    }) {
                        self.consumed += prefix.len() + line.len();
                        if self.consumed == expected.len() {
                            self.occurrence += 1;
                            self.consumed = 0;
                        }
                    }
                }
                self.last = Some((page, position));
                Segment {
                    bytes: start..start + line.len(),
                    before,
                }
            })
            .collect()
    }
}

fn attributed_fonts(
    inventory: &str,
    xml: &str,
    raw: &[&str],
    opened: [bool; 2],
) -> Result<[bool; 2], Failure> {
    let mut present = [false; 2];
    let face = |value: &str| {
        let name = value.split_once('+').map_or(value, |(_, name)| name);
        FONTS.iter().position(|(_, font, _)| {
            *font == name || (*font == "LiberationSerif" && name == "LiberationSerif-Regular")
        })
    };
    for row in inventory
        .lines()
        .skip(2)
        .filter(|row| !row.trim().is_empty())
    {
        let fields: Vec<_> = row.split_whitespace().collect();
        if fields.len() < 7 || fields[fields.len() - 5..fields.len() - 2] != ["yes", "yes", "yes"] {
            return Err(Failure::evidence());
        }
        present[face(fields[0]).ok_or_else(Failure::evidence)?] = true;
    }
    if present != [true, true] || !opened.into_iter().all(|face| face) {
        return Err(Failure::evidence());
    }
    let page =
        Regex::new(r#"(?s)<page number="(\d+)"[^>]*>(.*?)</page>"#).expect("fixed font page");
    let font =
        Regex::new(r#"<fontspec id="(\d+)"[^>]* family="([^"]+)""#).expect("fixed font spec");
    let run =
        Regex::new(r#"(?s)<text [^>]*font="(\d+)"[^>]*>(.*?)</text>"#).expect("fixed font run");
    let tags = Regex::new(r"</?[bi]>").expect("fixed font emphasis");
    let pages: Vec<_> = page.captures_iter(xml).collect();
    if pages.len() != raw.len() {
        return Err(Failure::evidence());
    }
    let mut faces = BTreeMap::new();
    let mut used = BTreeSet::new();
    for (index, (page, raw)) in pages.into_iter().zip(raw).enumerate() {
        if page[1].parse::<usize>().ok() != Some(index + 1) {
            return Err(Failure::evidence());
        }
        for item in font.captures_iter(&page[2]) {
            let index = face(&item[2]).ok_or_else(Failure::evidence)?;
            if faces
                .insert(item[1].to_owned(), index)
                .is_some_and(|prior| prior != index)
            {
                return Err(Failure::evidence());
            }
        }
        let mut page_runs = Vec::new();
        for item in run.captures_iter(&page[2]) {
            let index = *faces.get(&item[1]).ok_or_else(Failure::evidence)?;
            used.insert(index);
            page_runs.push(unescape(&tags.replace_all(&item[2], ""))?);
        }
        let run_words = page_runs.iter().flat_map(|run| run.split_whitespace());
        if !run_words.eq(raw.split_whitespace()) {
            return Err(Failure::evidence());
        }
    }
    if used.len() != FONTS.len() {
        return Err(Failure::evidence());
    }
    Ok(present)
}

fn image_evidence(
    work: &Work,
    leaf: &str,
    frame: &Geometry,
) -> Result<(String, u32, u32), Failure> {
    let png = work.read(leaf, Limits::PDF)?;
    let header = png.get(..33).ok_or_else(Failure::evidence)?;
    if &header[..16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"
        || !png.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
    {
        return Err(Failure::evidence());
    }
    let width = u32::from_be_bytes(header[16..20].try_into().expect("fixed PNG field"));
    let height = u32::from_be_bytes(header[20..24].try_into().expect("fixed PNG field"));
    if !complete_png(&png) {
        return Err(Failure::evidence());
    }
    let (page_width, page_height) = frame.dimensions()?;
    if ![width, height]
        .into_iter()
        .zip([page_width, page_height])
        .all(|(pixels, points)| (f64::from(pixels) - 2.0 * points).abs() <= 1.035)
        || u64::from(width) * u64::from(height) > Limits::PAGE_PIXELS
    {
        return Err(Failure::evidence());
    }
    Ok((sha256(&png), width, height))
}

fn complete_png(bytes: &[u8]) -> bool {
    let mut bytes = &bytes[8..];
    let mut saw_image_data = false;
    while let Some(header) = bytes.get(..8) {
        let length =
            u32::from_be_bytes(header[..4].try_into().expect("fixed chunk length")) as usize;
        let size = length + 12;
        let Some(chunk) = bytes.get(..size) else {
            return false;
        };
        let tag = &chunk[4..8];
        let stamp = u32::from_be_bytes(chunk[size - 4..].try_into().expect("fixed chunk checksum"));
        let mut crc = !0u32;
        for byte in &chunk[4..size - 4] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        if !crc != stamp {
            return false;
        }
        if tag == b"IEND" {
            return length == 0 && size == bytes.len() && saw_image_data;
        }
        saw_image_data |= tag == b"IDAT" && length > 0;
        bytes = &bytes[size..];
    }
    false
}
