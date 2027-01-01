//! Inspect the frozen text, drawing and normalized pixels without regenerating a file.
use super::{Error, Frozen, layout_preview};
use crate::{
    application_packet::ParagraphStyle,
    campaign_materials::Provenance,
    packet_export::graphical_cv::{ColumnWidths, header_with_details},
    saved_cv_inspection::plain_content::reads_right_to_left,
};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
use zip::{CompressionMethod, ZipArchive};

const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const PAGE: &str = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>"#;
const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
const DOC_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
const FACE: &str = r#"<w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:eastAsia="Times New Roman" w:cs="Times New Roman"/>"#;

fn expected_styles() -> String {
    format!(
        r#"<w:styles xmlns:w="{WORD}">
<w:style w:type="paragraph" w:default="1" w:styleId="Normal">
<w:name w:val="Normal"/><w:qFormat/>
<w:pPr><w:widowControl/><w:spacing w:before="0" w:after="120" w:line="240" w:lineRule="auto"/></w:pPr>
<w:rPr>{FACE}<w:sz w:val="24"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Title">
<w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
<w:pPr><w:keepNext/></w:pPr>
<w:rPr>{FACE}<w:b/><w:color w:val="17365D"/><w:spacing w:val="5"/><w:kern w:val="28"/><w:sz w:val="44"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading1">
<w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
<w:pPr><w:keepNext/><w:keepLines/><w:outlineLvl w:val="0"/></w:pPr>
<w:rPr>{FACE}<w:b/><w:color w:val="365F91"/><w:sz w:val="32"/></w:rPr></w:style>
</w:styles>"#
    )
}

fn expect(remaining: &mut &str, prefix: &str) -> Result<(), Error> {
    *remaining = remaining
        .strip_prefix(prefix)
        .ok_or(Error::StoreUnavailable)?;
    Ok(())
}

/// Consume the one canonical inline picture as a child of the reviewed
/// run, including both independent extent declarations and the internal ID.
fn drawing(xml: &mut &str, width: u32, height: u32) -> Result<(), Error> {
    expect(
        xml,
        r#"<w:r><w:br/><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" distT="0" distB="0" distL="0" distR="0">"#,
    )?;
    let size = format!(r#"cx="{width}" cy="{height}""#);
    expect(xml, &format!("<wp:extent {size}/>"))?;
    expect(
        xml,
        r#"<wp:docPr id="1" name="CV photo" descr="Photo"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>"#,
    )?;
    expect(
        xml,
        r#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="CV photo"/><pic:cNvPicPr><a:picLocks noChangeAspect="1"/></pic:cNvPicPr></pic:nvPicPr>"#,
    )?;
    expect(
        xml,
        r#"<pic:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/>"#,
    )?;
    expect(xml, &format!("<a:ext {size}/>"))?;
    expect(
        xml,
        r#"</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#,
    )
}

// This package has one canonical text run per reviewed paragraph. Decode just
// the entities the writer supports and reject literal markup or other entities.
fn decoded_text(mut remaining: &str) -> Result<String, Error> {
    let mut decoded = String::new();
    loop {
        let (text, rest) = match remaining.split_once('&') {
            Some((text, rest)) => (text, Some(rest)),
            None => (remaining, None),
        };
        if text.contains(['<', '>']) {
            return Err(Error::StoreUnavailable);
        }
        decoded.push_str(text);
        let Some(rest) = rest else {
            return Ok(decoded);
        };
        let (character, after) = if let Some(after) = rest.strip_prefix("amp;") {
            ('&', after)
        } else if let Some(after) = rest.strip_prefix("lt;") {
            ('<', after)
        } else if let Some(after) = rest.strip_prefix("gt;") {
            ('>', after)
        } else {
            return Err(Error::StoreUnavailable);
        };
        decoded.push(character);
        remaining = after;
    }
}

/// The direction and complex-script markup which each paragraph of a document
/// with contact details holds, and which a document without them never holds.
/// `side` is the side of the document, present only with details.
fn marks(side: Option<bool>, title: bool, text: &str) -> (String, String) {
    let Some(right_side) = side else {
        return Default::default();
    };
    let marked = reads_right_to_left(text);
    let (bidi, rtl) = if marked {
        ("<w:bidi/>", "<w:rtl/>")
    } else {
        ("", "")
    };
    let align = if marked == right_side {
        ""
    } else {
        r#"<w:jc w:val="right"/>"#
    };
    let complex = if title {
        r#"<w:bCs/><w:szCs w:val="44"/>"#
    } else {
        r#"<w:szCs w:val="24"/>"#
    };
    (
        format!("{bidi}{align}"),
        format!("<w:rPr>{complex}{rtl}</w:rPr>"),
    )
}

/// The markup of the job title in a document with contact details: bold, and
/// with space before it.
fn job_title_marks(side: bool, text: &str) -> (String, String) {
    let marked = reads_right_to_left(text);
    let (bidi, rtl) = if marked {
        ("<w:bidi/>", "<w:rtl/>")
    } else {
        ("", "")
    };
    let align = if marked == side {
        ""
    } else {
        r#"<w:jc w:val="right"/>"#
    };
    (
        format!(r#"{bidi}<w:spacing w:before="180"/>{align}"#),
        format!(r#"<w:rPr><w:b/><w:bCs/><w:szCs w:val="24"/>{rtl}</w:rPr>"#),
    )
}

/// Consumes one run of text, which must hold exactly `expected`.
fn text_run(xml: &mut &str, run: &str, expected: &str) -> Result<String, Error> {
    expect(xml, &format!(r#"<w:r>{run}<w:t xml:space="preserve">"#))?;
    let (encoded, rest) = xml
        .split_once("</w:t></w:r>")
        .ok_or(Error::StoreUnavailable)?;
    let actual = decoded_text(encoded)?;
    if actual != expected {
        return Err(Error::StoreUnavailable);
    }
    *xml = rest;
    Ok(actual)
}

/// The paragraphs of the draft as the file holds them. Contact lines stand above
/// them, are checked here and are not among them.
fn document(frozen: &Frozen, mut xml: &str) -> Result<Vec<String>, Error> {
    let paragraphs = &frozen.draft.paragraphs;
    let body_start = paragraphs
        .iter()
        .position(|p| matches!(p.provenance, Provenance::Fact { .. }))
        .filter(|&index| index > 0)
        .ok_or(Error::StoreUnavailable)?;
    let column_break = frozen.composition.start_next().map(|source| {
        paragraphs.iter().position(|paragraph| matches!(&paragraph.provenance, Provenance::Fact {id, revision} if id == &source.id && revision == &source.revision))
            .filter(|&index| index > body_start).ok_or(Error::StoreUnavailable)
    }).transpose()?;
    expect(
        &mut xml,
        &format!(r#"<w:document xmlns:w="{WORD}"><w:body>"#),
    )?;
    let header = header_with_details(&frozen.draft);
    let side = header.as_ref().map(|document| document.right_to_left);
    for line in header.iter().flat_map(|document| {
        let added = document.lines.len().saturating_sub(paragraphs.len());
        &document.lines[..added]
    }) {
        let title = line.style == ParagraphStyle::Title;
        let (direction, run) = marks(side, title, &line.text);
        let style = if title { "Title" } else { "Normal" };
        expect(
            &mut xml,
            &format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{direction}</w:pPr>"#),
        )?;
        text_run(&mut xml, &run, &line.text)?;
        expect(&mut xml, "</w:p>")?;
    }
    let mut decoded = Vec::with_capacity(paragraphs.len());
    for (index, line) in paragraphs.iter().enumerate() {
        let (direction, run) = match side {
            Some(right_side) if line.provenance == Provenance::Opportunity => {
                job_title_marks(right_side, &line.text)
            }
            _ => marks(side, false, &line.text),
        };
        expect(
            &mut xml,
            &format!(r#"<w:p><w:pPr><w:pStyle w:val="Normal"/>{direction}"#),
        )?;
        if index + 1 == body_start {
            expect(
                &mut xml,
                &format!(r#"<w:sectPr>{PAGE}<w:cols w:num="1"/></w:sectPr>"#),
            )?;
        }
        expect(&mut xml, "</w:pPr>")?;
        if column_break == Some(index) {
            expect(&mut xml, r#"<w:r><w:br w:type="column"/></w:r>"#)?;
        }
        decoded.push(text_run(&mut xml, &run, &line.text)?);
        if let Some(picture) = frozen.picture.as_ref().filter(|p| p.anchor == index) {
            if index + 1 != body_start {
                return Err(Error::StoreUnavailable);
            }
            drawing(&mut xml, picture.width_emu, picture.height_emu)?;
        }
        expect(&mut xml, "</w:p>")?;
    }
    let (left, right) = match frozen.composition.widths() {
        ColumnWidths::Equal => (4333, 4333),
        ColumnWidths::WiderLeft => (5070, 3596),
        ColumnWidths::WiderRight => (3596, 5070),
    };
    let direction = if side == Some(true) {
        // A document with details which stands on the right has equal columns.
        if left != right {
            return Err(Error::StoreUnavailable);
        }
        "<w:bidi/>"
    } else {
        ""
    };
    expect(
        &mut xml,
        &format!(
            r#"<w:sectPr><w:type w:val="continuous"/>{PAGE}<w:cols w:space="360" w:num="2" w:equalWidth="0"><w:col w:w="{left}" w:space="360"/><w:col w:w="{right}" w:space="0"/></w:cols>{direction}</w:sectPr></w:body></w:document>"#
        ),
    )?;
    if !xml.is_empty() {
        return Err(Error::StoreUnavailable);
    }
    Ok(decoded)
}

pub(super) struct SavedContents {
    pub paragraphs: Vec<String>,
    pub preview_png: Option<Vec<u8>>,
}

pub(super) fn verify_archive(frozen: &Frozen, bytes: &[u8]) -> Result<(), Error> {
    inspect_archive(frozen, bytes, false).map(|_| ())
}

pub(super) fn read_saved_archive(frozen: &Frozen, bytes: &[u8]) -> Result<SavedContents, Error> {
    inspect_archive(frozen, bytes, true)
}

fn inspect_archive(
    frozen: &Frozen,
    bytes: &[u8],
    include_preview: bool,
) -> Result<SavedContents, Error> {
    if bytes.is_empty() || bytes.len() > layout_preview::ARCHIVE_LIMIT {
        return Err(Error::StoreUnavailable);
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Error::StoreUnavailable)?;
    if archive.len() != 5 + usize::from(frozen.picture.is_some()) {
        return Err(Error::StoreUnavailable);
    }
    let mut total = 0u64;
    let mut seen_picture = false;
    let mut preview_png = None;
    let mut parts = BTreeMap::new();
    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|_| Error::StoreUnavailable)?;
        let name = file
            .name()
            .map_err(|_| Error::StoreUnavailable)?
            .to_string();
        let is_picture = name == "word/media/cv-photo.png";
        if (!is_picture
            && !matches!(
                name.as_str(),
                "[Content_Types].xml"
                    | "_rels/.rels"
                    | "word/styles.xml"
                    | "word/_rels/document.xml.rels"
                    | "word/document.xml"
            ))
            || file.compression() != CompressionMethod::Stored
            || parts.contains_key(&name)
        {
            return Err(Error::StoreUnavailable);
        }
        let length = file.size();
        total = total.checked_add(length).ok_or(Error::StoreUnavailable)?;
        if total > 8 * 1024 * 1024 {
            return Err(Error::StoreUnavailable);
        }
        if is_picture {
            let proof = frozen
                .picture
                .as_ref()
                .filter(|_| !seen_picture)
                .ok_or(Error::StoreUnavailable)?;
            let mut png = Vec::new();
            (&mut file)
                .take(length + 1)
                .read_to_end(&mut png)
                .map_err(|_| Error::StoreUnavailable)?;
            if png.len() as u64 != length {
                return Err(Error::StoreUnavailable);
            }
            if include_preview {
                preview_png =
                    Some(proof.saved_preview(frozen.photo.choice(), &frozen.draft, &png)?);
            } else {
                proof.verify(frozen.photo.choice(), &frozen.draft, &png)?;
            }
            seen_picture = true;
            continue;
        }
        let mut text = String::new();
        (&mut file)
            .take(length + 1)
            .read_to_string(&mut text)
            .map_err(|_| Error::StoreUnavailable)?;
        if text.len() as u64 != length {
            return Err(Error::StoreUnavailable);
        }
        parts.insert(name, text);
    }
    if seen_picture != frozen.picture.is_some() {
        return Err(Error::StoreUnavailable);
    }
    let mut content_types = CONTENT_TYPES.to_owned();
    let mut relationships = DOC_RELS.to_owned();
    if seen_picture {
        let prefix = CONTENT_TYPES
            .strip_suffix("</Types>")
            .ok_or(Error::StoreUnavailable)?;
        content_types = format!(
            r#"{prefix}<Override PartName="/word/media/cv-photo.png" ContentType="image/png"/></Types>"#
        );
        let prefix = DOC_RELS
            .strip_suffix("</Relationships>")
            .ok_or(Error::StoreUnavailable)?;
        relationships = format!(
            r#"{prefix}<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/cv-photo.png"/></Relationships>"#
        );
    }
    let styles = expected_styles();
    for (part, expected) in [
        ("[Content_Types].xml", content_types.as_str()),
        ("_rels/.rels", ROOT_RELS),
        ("word/_rels/document.xml.rels", relationships.as_str()),
        ("word/styles.xml", styles.as_str()),
    ] {
        if parts.get(part).map(String::as_str) != Some(expected) {
            return Err(Error::StoreUnavailable);
        }
    }
    let paragraphs = document(
        frozen,
        parts
            .get("word/document.xml")
            .ok_or(Error::StoreUnavailable)?,
    )?;
    Ok(SavedContents {
        paragraphs,
        preview_png,
    })
}
