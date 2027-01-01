//! Editable two-column output. All text comes from the materialized
//! CV. The caller supplies explicit presentation choices for that same ledger.
use super::{
    DOC_RELS, ROOT_RELS, TYPES,
    with_contact_details::{self, Document},
};
#[cfg(test)]
use crate::campaign_materials::NarrativeChoice;
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    campaign_materials::{Draft, DraftParagraph, FactChoice, Kind, Provenance},
};
use serde::{Deserialize, Serialize};
use std::io::{self, Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ColumnWidths {
    Equal,
    WiderLeft,
    WiderRight,
}

#[cfg(test)]
pub(crate) struct Layout<'a> {
    /// Explicit designation of the selected narrative's two leading lines.
    pub name_and_contact: Option<&'a NarrativeChoice>,
    /// Each selected contribution starts with an existing heading paragraph.
    pub headings: &'a [&'a FactChoice],
    pub widths: ColumnWidths,
    pub start_next: Option<&'a FactChoice>,
}

#[cfg(test)]
pub(crate) struct Composition {
    pub bytes: Vec<u8>,
    pub identity_applied: bool,
}

const PAGE: &str = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>"#;
const FACE: &str = r#"<w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:eastAsia="Times New Roman" w:cs="Times New Roman"/>"#;
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn styles() -> String {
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

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "CV layout does not match the selected paragraphs",
    )
}

// A label or equal sentence in a different occurrence cannot move the break.
fn match_group(
    paragraphs: &[DraftParagraph],
    next: &mut usize,
    text: &str,
    source: Provenance,
    exact_text: bool,
) -> io::Result<()> {
    let first = *next;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let paragraph = paragraphs.get(*next).ok_or_else(invalid)?;
        if (exact_text && paragraph.text != line) || paragraph.provenance != source {
            return Err(invalid());
        }
        *next += 1;
    }
    if *next == first {
        return Err(invalid());
    }
    Ok(())
}

fn start_of_body(draft: &Draft) -> io::Result<usize> {
    let request = &draft.request;
    let paragraphs = &draft.paragraphs;
    if request.kind != Kind::Cv
        || (request.facts.is_empty() && request.narrative.is_none())
        || request.facts.len() != draft.facts.len()
        || paragraphs.len() > 64
        || paragraphs.first().is_none_or(|p| {
            p.provenance != Provenance::Opportunity || p.text != draft.source.listing_title
        })
    {
        return Err(invalid());
    }
    let mut next = 1;
    if let Some(selected) = &request.narrative {
        match_group(
            paragraphs,
            &mut next,
            &selected.excerpt,
            Provenance::Narrative {
                file_version_id: selected.file_version_id.clone(),
                content_digest: selected.content_digest.clone(),
            },
            true,
        )?;
    }
    Ok(next)
}

#[cfg(test)]
pub(crate) fn compose(draft: &Draft, layout: &Layout<'_>) -> io::Result<Composition> {
    let request = &draft.request;
    let paragraphs = &draft.paragraphs;
    if request.facts.is_empty() {
        return Err(invalid());
    }
    let body_start = start_of_body(draft)?;
    let mut next = body_start;
    let identity_applied = body_start == 3 && layout.name_and_contact == request.narrative.as_ref();
    let mut headings = Vec::new();
    let mut column_break = None;
    for (choice, fact) in request.facts.iter().zip(&draft.facts) {
        if choice.id != fact.id
            || choice.revision != fact.revision
            || choice.wording != fact.contribution
        {
            return Err(invalid());
        }
        let first = next;
        match_group(
            paragraphs,
            &mut next,
            &choice.wording,
            Provenance::Fact {
                id: choice.id.clone(),
                revision: choice.revision.clone(),
            },
            true,
        )?;
        if layout.headings.contains(&choice) {
            if next - first < 2 {
                return Err(invalid());
            }
            headings.push(first);
            if Some(choice) == layout.start_next {
                if first == body_start || column_break.is_some() {
                    return Err(invalid());
                }
                column_break = Some(first);
            }
        }
    }
    if next != paragraphs.len()
        || headings.len() != layout.headings.len()
        || column_break.is_some() != layout.start_next.is_some()
    {
        return Err(invalid());
    }
    let bytes = write_columns(
        paragraphs,
        body_start,
        identity_applied,
        &headings,
        layout.widths,
        column_break,
        None,
        None,
    )?;
    Ok(Composition {
        bytes,
        identity_applied,
    })
}

/// The retained Materials read has already verified the full authored and
/// membership ancestry. Count its original occurrences per source, while the
/// exact effective saved paragraph text remains the text written to Word.
pub(crate) fn compose_retained(
    draft: &Draft,
    widths: ColumnWidths,
    start_next: Option<&FactChoice>,
    photo: Option<&cv_photo::RenderedPhoto>,
) -> io::Result<Vec<u8>> {
    let request = &draft.request;
    let paragraphs = &draft.paragraphs;
    let body_start = start_of_body(draft)?;
    let mut next = body_start;
    let mut column_break = None;
    for (choice, fact) in request.facts.iter().zip(&draft.facts) {
        if choice.id != fact.id
            || choice.revision != fact.revision
            || choice.wording != fact.contribution
        {
            return Err(invalid());
        }
        let first = next;
        match_group(
            paragraphs,
            &mut next,
            &fact.contribution,
            Provenance::Fact {
                id: fact.id.clone(),
                revision: fact.revision.clone(),
            },
            false,
        )?;
        if Some(choice) == start_next {
            if first == body_start || column_break.is_some() {
                return Err(invalid());
            }
            column_break = Some(first);
        }
    }
    if next != paragraphs.len() || column_break.is_some() != start_next.is_some() {
        return Err(invalid());
    }
    if photo.is_some() && (body_start == 0 || body_start >= paragraphs.len()) {
        return Err(invalid());
    }
    let header = header_with_details(draft);
    // Such a document has two equal columns, whatever was asked for.
    if header
        .as_ref()
        .is_some_and(|document| document.right_to_left)
        && widths != ColumnWidths::Equal
    {
        return Err(invalid());
    }
    write_columns(
        paragraphs,
        body_start,
        false,
        &[],
        widths,
        column_break,
        photo,
        header.as_ref(),
    )
}

/// The lines of a CV which holds contact details: the details, then every saved
/// paragraph, and the side on which they stand. This layout writes the job title
/// in the size of the body text, so all saved paragraphs stay body text.
pub(crate) fn header_with_details(draft: &Draft) -> Option<Document> {
    let block = draft.contact_details()?;
    let text: Vec<_> = draft
        .paragraphs
        .iter()
        .map(|paragraph| Paragraph {
            style: ParagraphStyle::Body,
            text: paragraph.text.clone(),
        })
        .collect();
    Some(with_contact_details::cv_lines(block.details(), &text))
}

/// The optional image is a run on the last existing full-width paragraph.
/// It never replaces text, adds an identity, or changes the column break.
fn inline_picture(width: u32, height: u32) -> String {
    format!(
        concat!(
            r#"<w:r><w:br/><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
            r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" "#,
            r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" distT="0" distB="0" distL="0" distR="0">"#,
            r#"<wp:extent cx="{0}" cy="{1}"/><wp:docPr id="1" name="CV photo" descr="Photo"/>"#,
            r#"<wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>"#,
            r#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic>"#,
            r#"<pic:nvPicPr><pic:cNvPr id="1" name="CV photo"/><pic:cNvPicPr><a:picLocks noChangeAspect="1"/></pic:cNvPicPr></pic:nvPicPr>"#,
            r#"<pic:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>"#,
            r#"<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{0}" cy="{1}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>"#,
            r#"</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        ),
        width, height
    )
}

/// One paragraph with its text. `open` is what stands between its style and
/// its run, and `picture` what follows the run.
fn push_paragraph(
    xml: &mut String,
    style: &str,
    marks: (String, String),
    open: (&str, &str),
    text: &str,
    picture: &str,
) -> io::Result<()> {
    if text
        .chars()
        .any(|c| c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}'))
    {
        return Err(invalid());
    }
    let text = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let ((direction, run), (section, column)) = (marks, open);
    xml.push_str(&format!(
        r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{direction}{section}</w:pPr>{column}<w:r>{run}<w:t xml:space="preserve">{text}</w:t></w:r>{picture}</w:p>"#
    ));
    Ok(())
}

/// `details` adds its contact lines above the paragraphs and marks every line.
/// Every index counts the paragraphs alone.
#[allow(clippy::too_many_arguments)]
fn write_columns(
    paragraphs: &[DraftParagraph],
    body_start: usize,
    identity_applied: bool,
    headings: &[usize],
    widths: ColumnWidths,
    column_break: Option<usize>,
    photo: Option<&cv_photo::RenderedPhoto>,
    details: Option<&Document>,
) -> io::Result<Vec<u8>> {
    let mut xml = format!(r#"<w:document xmlns:w="{WORD}"><w:body>"#);
    let marks = |style: &ParagraphStyle, text: &str| {
        details.map_or_else(Default::default, |document| {
            with_contact_details::marks(style, text, document.right_to_left)
        })
    };
    let added = details.map_or(0, |document| document.lines.len() - paragraphs.len());
    for line in details.iter().flat_map(|document| &document.lines[..added]) {
        let style = if line.style == ParagraphStyle::Title {
            "Title"
        } else {
            "Normal"
        };
        let marks = marks(&line.style, &line.text);
        push_paragraph(&mut xml, style, marks, ("", ""), &line.text, "")?;
    }
    // Attach the section boundary to the last real header paragraph.
    let section = format!(r#"<w:sectPr>{PAGE}<w:cols w:num="1"/></w:sectPr>"#);
    for (index, line) in paragraphs.iter().enumerate() {
        let style = if identity_applied && index == 1 {
            "Title"
        } else if headings.contains(&index) {
            "Heading1"
        } else {
            "Normal"
        };
        let last_of_header = index + 1 == body_start;
        let open = (
            if last_of_header { section.as_str() } else { "" },
            if column_break == Some(index) {
                r#"<w:r><w:br w:type="column"/></w:r>"#
            } else {
                ""
            },
        );
        let picture = photo
            .filter(|_| last_of_header)
            .map(|picture| inline_picture(picture.metrics.width_emu, picture.metrics.height_emu))
            .unwrap_or_default();
        let marks = match details {
            Some(document) if line.provenance == Provenance::Opportunity => {
                with_contact_details::job_title_marks(&line.text, document.right_to_left)
            }
            _ => marks(&ParagraphStyle::Body, &line.text),
        };
        push_paragraph(&mut xml, style, marks, open, &line.text, &picture)?;
    }
    let (left, right) = match widths {
        ColumnWidths::Equal => (4333, 4333),
        ColumnWidths::WiderLeft => (5070, 3596),
        ColumnWidths::WiderRight => (3596, 5070),
    };
    // A document with details which stands on the right runs its columns from
    // right to left. Its two widths are equal.
    let direction = if details.is_some_and(|document| document.right_to_left) {
        "<w:bidi/>"
    } else {
        ""
    };
    xml.push_str(&format!(r#"<w:sectPr><w:type w:val="continuous"/>{PAGE}<w:cols w:space="360" w:num="2" w:equalWidth="0"><w:col w:w="{left}" w:space="360"/><w:col w:w="{right}" w:space="0"/></w:cols>{direction}</w:sectPr></w:body></w:document>"#));

    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let mut types = TYPES.to_owned();
    let mut relationships = DOC_RELS.to_owned();
    if photo.is_some() {
        types = types.replace(
            "</Types>",
            r#"<Override PartName="/word/media/cv-photo.png" ContentType="image/png"/></Types>"#,
        );
        relationships=relationships.replace("</Relationships>",r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/cv-photo.png"/></Relationships>"#);
    }
    let style_sheet = styles();
    for (name, value) in [
        ("[Content_Types].xml", types.as_str()),
        ("_rels/.rels", ROOT_RELS),
        ("word/styles.xml", style_sheet.as_str()),
        ("word/_rels/document.xml.rels", relationships.as_str()),
        ("word/document.xml", xml.as_str()),
    ] {
        archive.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .last_modified_time(zip::DateTime::default()),
        )?;
        archive.write_all(value.as_bytes())?;
    }
    if let Some(picture) = photo {
        archive.start_file(
            "word/media/cv-photo.png",
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .last_modified_time(zip::DateTime::default()),
        )?;
        archive.write_all(&picture.png)?;
    }
    Ok(archive.finish()?.into_inner())
}
