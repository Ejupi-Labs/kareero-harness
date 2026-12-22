//! Read the closed Photo-off package without regenerating the reviewed file.
use super::{Error, Frozen, layout_preview};
use crate::{campaign_materials::Provenance, packet_export::graphical_cv::ColumnWidths};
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

fn expect<'a>(remaining: &mut &'a str, prefix: &str) -> Result<(), Error> {
    *remaining = remaining
        .strip_prefix(prefix)
        .ok_or(Error::StoreUnavailable)?;
    Ok(())
}

fn document(frozen: &Frozen, mut xml: &str) -> Result<(), Error> {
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
    for (index, line) in paragraphs.iter().enumerate() {
        expect(&mut xml, r#"<w:p><w:pPr><w:pStyle w:val="Normal"/>"#)?;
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
        expect(&mut xml, r#"<w:r><w:t xml:space="preserve">"#)?;
        let (encoded, rest) = xml
            .split_once("</w:t></w:r></w:p>")
            .ok_or(Error::StoreUnavailable)?;
        if encoded
            != line
                .text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        {
            return Err(Error::StoreUnavailable);
        }
        xml = rest;
    }
    let (left, right) = match frozen.composition.widths() {
        ColumnWidths::Equal => (4333, 4333),
        ColumnWidths::WiderLeft => (5070, 3596),
        ColumnWidths::WiderRight => (3596, 5070),
    };
    expect(
        &mut xml,
        &format!(
            r#"<w:sectPr><w:type w:val="continuous"/>{PAGE}<w:cols w:space="360" w:num="2" w:equalWidth="0"><w:col w:w="{left}" w:space="360"/><w:col w:w="{right}" w:space="0"/></w:cols></w:sectPr></w:body></w:document>"#
        ),
    )?;
    if !xml.is_empty() {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

pub(super) fn verify_archive(frozen: &Frozen, bytes: &[u8]) -> Result<(), Error> {
    if bytes.is_empty() || bytes.len() > layout_preview::ARCHIVE_LIMIT {
        return Err(Error::StoreUnavailable);
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Error::StoreUnavailable)?;
    if archive.len() != 5 {
        return Err(Error::StoreUnavailable);
    }
    let mut total = 0u64;
    let mut parts = BTreeMap::new();
    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|_| Error::StoreUnavailable)?;
        let name = file
            .name()
            .map_err(|_| Error::StoreUnavailable)?
            .to_string();
        if !matches!(
            name.as_str(),
            "[Content_Types].xml"
                | "_rels/.rels"
                | "word/styles.xml"
                | "word/_rels/document.xml.rels"
                | "word/document.xml"
        ) || file.compression() != CompressionMethod::Stored
            || parts.contains_key(&name)
        {
            return Err(Error::StoreUnavailable);
        }
        let length = file.size();
        total = total.checked_add(length).ok_or(Error::StoreUnavailable)?;
        if total > 8 * 1024 * 1024 {
            return Err(Error::StoreUnavailable);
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
    let styles = expected_styles();
    for (part, expected) in [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", ROOT_RELS),
        ("word/_rels/document.xml.rels", DOC_RELS),
        ("word/styles.xml", styles.as_str()),
    ] {
        if parts.get(part).map(String::as_str) != Some(expected) {
            return Err(Error::StoreUnavailable);
        }
    }
    document(
        frozen,
        parts
            .get("word/document.xml")
            .ok_or(Error::StoreUnavailable)?,
    )
}
