"""Inspect both saved Word files from the same five-paragraph, photo-free revision."""

import io
import struct
import zipfile
import zlib

import installed_sourced_cv_records as shared
import installed_panta_cv_records as panta
from installed_sourced_cv_records import RecordsFailure, require


FAILURE = 'pair-cv-docx'
WORDS = (shared.TITLE, shared.SENTENCE, shared.SENTENCE, shared.SENTENCE, shared.PROPOSAL)
WORD = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main'
PACKAGE = 'http://schemas.openxmlformats.org/package/2006'
OFFICE = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
TYPE = 'application/vnd.openxmlformats-officedocument.wordprocessingml'
TYPES = (f'<?xml version="1.0" encoding="UTF-8"?><Types xmlns="{PACKAGE}/content-types">'
         '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
         '<Default Extension="xml" ContentType="application/xml"/>'
         f'<Override PartName="/word/document.xml" ContentType="{TYPE}.document.main+xml"/>'
         f'<Override PartName="/word/styles.xml" ContentType="{TYPE}.styles+xml"/></Types>')
PAGE = ('<w:pgSz w:w="11906" w:h="16838"/>'
        '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>')
FACE = ('<w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" '
        'w:eastAsia="Times New Roman" w:cs="Times New Roman"/>')
GRAPHICAL_STYLES = f"""<w:styles xmlns:w="{WORD}">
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
</w:styles>"""
PLAIN_STYLES = (
    f'<w:styles xmlns:w="{WORD}"><w:docDefaults><w:rPrDefault><w:rPr>'
    '<w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:color w:val="222222"/>'
    '<w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults>'
    '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/>'
    '<w:pPr><w:spacing w:after="140" w:line="288" w:lineRule="auto"/></w:pPr></w:style>'
    '<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/>'
    '<w:pPr><w:keepNext/><w:spacing w:after="320"/></w:pPr><w:rPr><w:b/><w:sz w:val="44"/></w:rPr></w:style>'
    '<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/>'
    '<w:pPr><w:keepNext/><w:spacing w:before="180" w:after="100"/><w:outlineLvl w:val="0"/></w:pPr>'
    '<w:rPr><w:b/><w:sz w:val="28"/></w:rPr></w:style></w:styles>')


def relationship(kind, target):
    return (f'<Relationships xmlns="{PACKAGE}/relationships">'
            f'<Relationship Id="rId1" Type="{OFFICE}/{kind}" Target="{target}"/></Relationships>')


def graphical_body():
    # The full-width boundary belongs to the opening paragraph. Automatic
    # flow must leave all four fact paragraphs free of manual column breaks.
    parts = [f'<w:document xmlns:w="{WORD}"><w:body>']
    for index, word in enumerate(WORDS):
        parts.append('<w:p><w:pPr><w:pStyle w:val="Normal"/>')
        if not index:
            parts.append(f'<w:sectPr>{PAGE}<w:cols w:num="1"/></w:sectPr>')
        parts.append(f'</w:pPr><w:r><w:t xml:space="preserve">{word}</w:t></w:r></w:p>')
    parts.append(f'<w:sectPr><w:type w:val="continuous"/>{PAGE}'
                 '<w:cols w:space="360" w:num="2" w:equalWidth="0"><w:col w:w="4333" w:space="360"/>'
                 '<w:col w:w="4333" w:space="0"/></w:cols></w:sectPr></w:body></w:document>')
    return ''.join(parts)


def check_word(raw, *, graphical):
    expected = {
        '[Content_Types].xml': TYPES,
        '_rels/.rels': relationship('officeDocument', 'word/document.xml'),
        'word/styles.xml': GRAPHICAL_STYLES if graphical else PLAIN_STYLES,
        'word/_rels/document.xml.rels': relationship('styles', 'styles.xml'),
        'word/document.xml': graphical_body() if graphical else None,
    }
    try:
        require(type(raw) is bytes and 22 < len(raw) <= 65536, FAILURE)
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            entries = archive.infolist()
            require([entry.orig_filename for entry in entries] == list(expected) and not archive.comment, FAILURE)
            # Refuse extra parts, orphaned local members and unaccounted data.
            offset = 0
            directory_size = 0
            for entry in entries:
                name = entry.filename.encode('ascii')
                require(entry.header_offset == offset and not entry.comment and not entry.extra
                        and entry.flag_bits in (0, 0x800) and entry.compress_type == zipfile.ZIP_STORED
                        and 0 < entry.file_size == entry.compress_size <= len(raw), FAILURE)
                local = struct.unpack_from('<IHHHHHIIIHH', raw, offset)
                require(local[0] == 0x04034b50 and local[2:4] == (entry.flag_bits, 0)
                        and local[6:] == (entry.CRC, entry.file_size, entry.file_size, len(name), 0), FAILURE)
                offset += 30 + len(name) + entry.file_size
                directory_size += 46 + len(name)
                contents = archive.read(entry)
                reference = expected[entry.filename]
                if reference is not None:
                    require(contents == reference.encode('utf-8'), FAILURE)
            require(raw[-22:] == struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, 5, 5, directory_size, offset, 0)
                    and len(raw) == offset + directory_size + 22, FAILURE)
        if graphical:
            require(shared.docx_text(raw) == list(WORDS), FAILURE)
        else:
            panta.check_native_docx(raw, list(WORDS))
    except (zipfile.BadZipFile, KeyError, RuntimeError, EOFError, ValueError, zlib.error, OSError, struct.error):
        raise RecordsFailure(FAILURE) from None
