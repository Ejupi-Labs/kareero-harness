"""Cold proof of the two Campaign originals from the same confirmed facts."""

from dataclasses import dataclass, field
from html import escape
from io import BytesIO
import sqlite3
import struct
import time
import zipfile

import installed_campaign_cv_records as cv
import installed_word_copy_records as copy
import installed_workspace_records as first


@dataclass(frozen=True)
class Original:
    kind: str
    operation: str
    review_digest: str
    version: str
    filename: str
    size: int
    digest: str
    document: cv.observe.Document = field(repr=False)


def require(condition):
    cv.require(condition, 'CAMPAIGN_FILE')


# Fixed packet_export parts for both original documents. No alternate styles or relationships.
PARTS = {
    '[Content_Types].xml': (
        '<?xml version="1.0" encoding="UTF-8"?><Types '
        'xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" '
        'ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" '
        'ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.'
        'openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override '
        'PartName="/word/styles.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>'
    ),
    '_rels/.rels': (
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship '
        'Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
        'Target="word/document.xml"/></Relationships>'
    ),
    'word/styles.xml': (
        '<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:r'
        'PrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:color '
        'w:val="222222"/><w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph"'
        ' w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:spacing w:after="140" '
        'w:line="288" w:lineRule="auto"/></w:pPr></w:style><w:style w:type="paragraph" '
        'w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing '
        'w:after="320"/></w:pPr><w:rPr><w:b/><w:sz w:val="44"/></w:rPr></w:style><w:style w:type="paragraph" '
        'w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn '
        'w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="180" w:after="100"/><w:outlineLvl '
        'w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="28"/></w:rPr></w:style></w:styles>'
    ),
    'word/_rels/document.xml.rels': (
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship '
        'Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" '
        'Target="styles.xml"/></Relationships>'
    ),
}


def document_xml(words):
    paragraphs = ''.join(
        f'<w:p><w:pPr><w:pStyle w:val="{"Normal" if index else "Title"}"/></w:pPr>'
        f'<w:r><w:t xml:space="preserve">{escape(text, quote=False)}</w:t></w:r></w:p>'
        for index, text in enumerate(words))
    return ('<?xml version="1.0" encoding="UTF-8"?>'
            '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
            f'<w:body>{paragraphs}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/>'
            '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>'
            '</w:sectPr></w:body></w:document>').encode()


def check_word(content, words):
    expected = {name: part.encode() for name, part in PARTS.items()}
    expected['word/document.xml'] = document_xml(words)
    with zipfile.ZipFile(BytesIO(content)) as archive:
        require(archive.namelist() == list(expected) and not archive.comment)
        offset = 0
        for member in archive.infolist():
            name = member.filename.encode()
            part = expected[member.filename]
            require(member.header_offset == offset and member.orig_filename == member.filename
                    and member.compress_type == zipfile.ZIP_STORED and member.flag_bits in (0, 0x800)
                    and member.file_size == member.compress_size == len(part)
                    and not member.extra and not member.comment and archive.read(member) == part)
            local = struct.unpack_from('<IHHHHHIIIHH', content, offset)
            require(local[0] == 0x04034b50 and local[2:4] == (member.flag_bits, 0)
                    and local[6:] == (member.CRC, len(part), len(part), len(name), 0))
            offset += 30 + len(name) + len(part)
        directory = sum(46 + len(name) for name in expected)
        require(archive.start_dir == offset and len(content) == offset + directory + 22
                and content[-22:] == struct.pack('<4s4H2LH', b'PK\x05\x06', 0, 0, 5, 5, directory, offset, 0))
    cv.saved.docx_words(content, words)


def check_workspace(workspace, sources, current):
    copy.workspace_evidence(workspace, current)
    root = cv.observe.WORKSPACE
    documents = cv.observe.DOCUMENTS
    excluded = {documents, *(root + '/' + name for name in (cv.FACT_DB, *cv.SOURCE_DBS))}
    retained = {name[len(root):].lstrip('/'): entry for name, entry in current.items()
                if (name == root or name.startswith(root + '/')) and name not in excluded}
    first.workspace_inventory(workspace.root, retained, workspace.uid, True)
    browser = set(first.BROWSER) | {first.HSTS}

    def product(inventory):
        return {key for key in inventory if not (
            key.startswith(root + '/') and key[len(root) + 1:].split('/')[0] in browser)}

    require(documents not in sources and product(current) == product(sources) | {documents})
    for key in product(sources):
        previous, now = sources[key], current[key]
        require(cv.publication.identity(previous) == cv.publication.identity(now))
        if key == cv.observe.MATERIALS:
            require(not now.directory and previous.sha256 != now.sha256)
        elif not previous.directory:
            require(previous == now)
    entry = current[documents]
    require(not entry.directory and entry.links == 1 and entry.mode == 0o600 and entry.handle is not None
            and entry.size > 0 and cv.digest_text(entry.sha256)
            and all((entry.device, entry.inode) != (sources[key].device, sources[key].inode) for key in product(sources)))


def read_rows(root):
    # The generic preparation path has no CV draft, claims or revision tables.
    with cv.observe.reader(root / cv.publication.DATABASE, 0x4b434d54) as db:
        cv.saved.exact_schema(db, 1, {'material_reviews': cv.publication.DATABASE_SCHEMA})
        reviews = cv.observe.rows(db, 'SELECT operation,goal,review_digest,draft_digest,token,record,'
                                  'docx,content_digest,save_attempted FROM material_reviews ORDER BY rowid', 2)
    with cv.observe.reader(root / 'career-documents.sqlite3', 0x4b444f43) as db:
        cv.saved.exact_schema(db, 2, cv.saved.DOCUMENTS_SCHEMA)
        documents = [cv.observe.Document(*row) for row in cv.observe.rows(
            db, 'SELECT operation,token,version_id,filename,format,interpretation,digest,byte_length,'
                'bytes,duplicate_of,parent_version_id FROM document_versions ORDER BY rowid', 2)]
        origins = cv.observe.rows(db, 'SELECT version_id,kind,review_operation,review_digest '
                                  'FROM document_origins ORDER BY rowid', 2)
    require(len(reviews) == len(documents) == len(origins) == 2)
    ids = [key for doc in documents for key in (doc.operation, doc.token, doc.version)]
    require(len(set(ids)) == 6 and all(cv.observe.canonical_uuid(key) for key in ids))
    require(reviews[0][2] != reviews[1][2] and origins == [
        (doc.version, 'generated', doc.operation, row[2]) for doc, row in zip(documents, reviews)])
    # The two kinds use the very same title and selected paragraphs, hence duplicate bytes.
    require(documents[0].content == documents[1].content and documents[0].duplicate_of is None
            and documents[1].duplicate_of == documents[0].version)
    return reviews, documents


def original(inputs, scope, source, row, doc, kind, filename):
    operation, goal, review_digest, draft_digest, token, raw, content, digest, attempted = row
    encoded = raw.encode()
    require(goal == inputs.goal and attempted == 1 and doc.operation == operation and doc.token == token
            and doc.filename == filename and doc.format == 'docx' and doc.interpretation == 'document'
            and doc.parent is None and doc.content == content and doc.size == len(content)
            and 0 < doc.size <= 512 * 1024 and cv.observe.digest(content) == digest == doc.digest
            and 0 < len(encoded) <= 128 * 1024 and cv.observe.digest(encoded) == draft_digest
            and cv.observe.digest(b'[' + encoded + b',' + cv.records.canonical(digest) + b']') == review_digest)
    facts = list(inputs.facts)
    refs = [{'id': fact['id'], 'revision': fact['revision']} for fact in facts]
    request = {'operationId': operation, **scope['context'], 'kind': kind, 'language': 'en',
               'facts': [{**ref, 'wording': fact['contribution']} for ref, fact in zip(refs, facts)],
               'narrative': None}
    eligibility = {'goalId': goal, 'assessmentId': scope['context']['assessmentId'],
                   'vacancySourceIdentity': scope['publication']['identity'],
                   'observationRevision': scope['publication'], 'selectedFacts': []}
    paragraphs = [{'text': cv.ROLE, 'provenance': {'kind': 'opportunity'}}] + [
        {'text': fact['contribution'], 'provenance': {'kind': 'fact', **ref}} for fact, ref in zip(facts, refs)]
    record = cv.observe.closed_json(raw)
    require(cv.records.canonical(record) == encoded and cv.exact(record, {
        'request': request, 'eligibility': eligibility, 'source': source, 'facts': facts, 'paragraphs': paragraphs}))
    check_word(content, tuple(paragraph['text'] for paragraph in paragraphs))
    return Original(kind, operation, review_digest, doc.version, filename, doc.size, digest, doc)


def read_originals(workspace, inputs, seed, scope, source, sources):
    """Read the settled workspace after each retirement against the same pre-save inventory."""
    try:
        current = workspace.snapshot()
        check_workspace(workspace, sources, current)
        active, evidence = cv.verify_source(workspace.root, seed, inputs)
        require(cv.exact(active, scope) and cv.exact(evidence, source))
        reviews, documents = read_rows(workspace.root)
        owners = {inputs.goal, scope['context']['campaignId'], scope['context']['assessmentId'],
                  scope['publication']['verificationId'], *(fact['id'] for fact in inputs.facts)}
        require(all(owners.isdisjoint((doc.operation, doc.token, doc.version)) for doc in documents))
        pair = tuple(original(inputs, scope, source, row, doc, kind, filename)
                     for row, doc, (kind, filename) in zip(reviews, documents, (
                         ('cv', 'CV variant.docx'), ('letter', 'Cover letter.docx')), strict=True))
        require(workspace.snapshot() == current and time.time() < seed['validUntil'])
        return pair
    except (OSError, sqlite3.Error, zipfile.BadZipFile, struct.error, ValueError, TypeError,
            KeyError, IndexError, RuntimeError, EOFError):
        raise cv.observe.Refusal('CAMPAIGN_FILE') from None
