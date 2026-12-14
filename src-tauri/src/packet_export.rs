use crate::{
    application_packet::{self, Paragraph, ParagraphStyle, VersionId},
    vacancies::VacancyError,
};
use serde::Serialize;
use std::{
    fs,
    fs::{DirBuilder, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[cfg(test)]
pub(crate) mod graphical_cv;

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportedFiles {
    pub cv: PathBuf,
    pub letter: PathBuf,
}

const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
const DOC_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
const STYLES: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:color w:val="222222"/><w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:spacing w:after="140" w:line="288" w:lineRule="auto"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:after="320"/></w:pPr><w:rPr><w:b/><w:sz w:val="44"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="180" w:after="100"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="28"/></w:rPr></w:style></w:styles>"#;
pub(crate) fn doc_bytes(paragraphs: &[Paragraph]) -> io::Result<Vec<u8>> {
    let mut writer = ZipWriter::new(io::Cursor::new(Vec::new()));
    let mut document = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for p in paragraphs {
        let style = match p.style {
            ParagraphStyle::Title => "Title",
            ParagraphStyle::Heading => "Heading1",
            ParagraphStyle::Body => "Normal",
        };
        let escaped = p
            .text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        document.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t xml:space="preserve">{escaped}</w:t></w:r></w:p>"#));
    }
    document.push_str(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>"#);
    for (name, data) in [
        ("[Content_Types].xml", TYPES),
        ("_rels/.rels", ROOT_RELS),
        ("word/styles.xml", STYLES),
        ("word/_rels/document.xml.rels", DOC_RELS),
        ("word/document.xml", document.as_str()),
    ] {
        writer.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .last_modified_time(zip::DateTime::default()),
        )?;
        writer.write_all(data.as_bytes())?;
    }
    Ok(writer.finish()?.into_inner())
}
fn directory(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_dir() {
        return Err(io::Error::other("invalid local directory"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("reparse directory"));
        }
    }
    Ok(())
}
pub struct VersionDocuments {
    pub version: application_packet::PacketVersion,
    pub cv: Vec<u8>,
    pub letter: Vec<u8>,
}
pub fn version_documents(dir: &Path, id: &VersionId) -> Result<VersionDocuments, VacancyError> {
    let version = application_packet::get(dir, id)?.ok_or(VacancyError::new("packet_not_found"))?;
    let docs = &version.reviewed.documents;
    let cv = doc_bytes(&docs.cv).map_err(|_| VacancyError::new("packet_export_unavailable"))?;
    let letter =
        doc_bytes(&docs.letter).map_err(|_| VacancyError::new("packet_export_unavailable"))?;
    Ok(VersionDocuments {
        version,
        cv,
        letter,
    })
}
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}
pub fn export(dir: &Path, id: &VersionId) -> Result<ExportedFiles, VacancyError> {
    let result = version_documents(dir, id)?;
    publish(dir, &result, write_new)
}
pub(super) fn publish(
    dir: &Path,
    result: &VersionDocuments,
    write: impl Fn(&Path, &[u8]) -> io::Result<()>,
) -> Result<ExportedFiles, VacancyError> {
    let error = |_: io::Error| VacancyError::new("packet_export_unavailable");
    directory(dir).map_err(error)?;
    let parent = dir.join("application-exports");
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    #[cfg(not(unix))]
    let _ = &mut builder;
    match builder.create(&parent) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        other => other.map_err(error)?,
    }
    directory(&parent).map_err(error)?;
    // An exclusive random parent owns staging and final names. A failed pair is removed together.
    let session = tempfile::Builder::new()
        .prefix("packet-")
        .tempdir_in(&parent)
        .map_err(error)?;
    let stage = session.path().join(".writing");
    builder.create(&stage).map_err(error)?;

    write(&stage.join("CV.docx"), &result.cv).map_err(error)?;
    write(&stage.join("Cover letter.docx"), &result.letter).map_err(error)?;
    let done = session
        .path()
        .join(format!("Version {}", result.version.version));
    fs::rename(&stage, &done).map_err(error)?;
    let _ = session.keep();
    Ok(ExportedFiles {
        cv: done.join("CV.docx"),
        letter: done.join("Cover letter.docx"),
    })
}
