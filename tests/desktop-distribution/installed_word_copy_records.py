"""Read the original installed packet and its one exact private Word copy."""

from contextlib import ExitStack
from dataclasses import dataclass, field
import os
from pathlib import Path
import sqlite3
import stat

import installed_campaign_cv_records as cv


PACKET_FAILURE = 'WORD_COPY_PACKET'
FOLDER_FAILURE = 'WORD_COPY_FOLDER'
PACKET_DB = 'campaign-document-packets.sqlite3'
PACKET_SCHEMA = {'packet_selections':
    "CREATE TABLE packet_selections(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,"
    "review_digest TEXT NOT NULL,state TEXT NOT NULL CHECK(state IN ('reviewed','saved')),record TEXT NOT NULL) STRICT"}
PACKET_RECORD_LIMIT = 256 * 1024
WORD_LIMIT = 512 * 1024
CV_NAME = 'CV variant.docx'
DIR_FLAGS = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
FILE_FLAGS = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC


@dataclass(frozen=True)
class PacketEvidence:
    packet_id: str
    review_digest: str
    goal_id: str
    campaign_id: str
    assessment_id: str
    vacancy_id: str
    verification_id: str
    original_review_digest: str
    document: cv.observe.Document = field(repr=False)
    records: tuple = field(repr=False)


def workspace_evidence(workspace, inventory):
    """Rejoin the same physical workspace and its original published owner."""
    pub = cv.publication
    origin_keys = (pub.CONFIG, pub.CONTROL, pub.CHAIN, pub.TERMINAL, pub.ORIGIN,
                   pub.MATERIALS, pub.RESERVED, pub.SETTLED)
    settings = {key.removeprefix(pub.CONFIG).lstrip('/'): inventory[key] for key in origin_keys}
    workspace_keys = (cv.observe.WORKSPACE, cv.observe.MATERIALS)
    cv.verify_original(workspace.config, workspace.data, settings,
                       {key.removeprefix(cv.observe.WORKSPACE).lstrip('/'): inventory[key]
                        for key in workspace_keys}, workspace.uid)


def _binding(inputs, scope, source, document):
    cv.require(cv.fields(scope, ('context', 'publication')), PACKET_FAILURE)
    context, publication = scope['context'], scope['publication']
    cv.require(cv.fields(context, ('campaignId', 'assessmentId', 'selection'))
               and cv.fields(publication, ('identity', 'verificationId', 'sourceUrl', 'apiUrl', 'observedAt',
                   'responseSha256', 'contentSha256', 'textSha256', 'title', 'organization', 'location'))
               and cv.fields(source, ('goalId', 'goalTitle', 'vacancyId', 'listingId', 'listingTitle', 'provider',
                   'postingIndex', 'source', 'observedAt', 'lastCheckedAt', 'referenceState', 'advertisedType',
                   'officialSource')), PACKET_FAILURE)
    selection = context['selection']
    ids = inputs.goal, context['campaignId'], context['assessmentId'], publication['verificationId']
    cv.require(cv.fields(selection, ('goalId', 'vacancyId', 'postingIndex', 'revision'))
               and all(cv.observe.canonical_uuid(value) for value in ids) and len(set(ids)) == 4
               and selection['goalId'] == inputs.goal and cv.digest_text(selection['vacancyId'])
               and selection['revision'] == cv.observe.digest(cv.records.canonical(source)), PACKET_FAILURE)
    cv.require(source['goalId'] == inputs.goal and source['vacancyId'] == selection['vacancyId']
               and source['goalTitle'] == cv.GOAL and type(selection['postingIndex']) is int
               and type(source['postingIndex']) is int and source['postingIndex'] == selection['postingIndex'] == 0
               and source['listingTitle'] == publication['title'] == cv.ROLE
               and source['provider'] == 'official_campaign' and publication['organization'] is None
               and publication['identity'] == {'authority': 'greenhouse', 'tenant': 'synthetic', 'postingId': '42'}
               and publication['sourceUrl'] == cv.SOURCE_URL and publication['apiUrl'] == cv.API_URL
               and source['officialSource'] == {**publication['identity'], **{
                   key: publication[key] for key in ('verificationId', 'responseSha256', 'contentSha256', 'textSha256')
               }}, PACKET_FAILURE)
    return {'campaignId': context['campaignId'], 'assessmentId': context['assessmentId'],
            'eligibility': {'goalId': inputs.goal, 'assessmentId': context['assessmentId'],
                'vacancySourceIdentity': publication['identity'], 'observationRevision': publication,
                'selectedFacts': []},
            'selection': selection, 'source': source, 'members': [{'role': 'cv',
                'fileVersionId': document.version, 'filename': document.filename, 'contentDigest': document.digest}]}


def read_packet(workspace, inputs, scope, source, file, packet_id):
    """Verify one saved Campaign selection and re-read its exact Word original."""
    cv.require(cv.observe.canonical_uuid(packet_id), PACKET_FAILURE)
    try:
        document = file.document
        expected = _binding(inputs, scope, source, document)
        cv.require(packet_id not in (inputs.goal, expected['campaignId'], expected['assessmentId'],
                   scope['publication']['verificationId'], document.operation, document.token, document.version), PACKET_FAILURE)
        inventory = workspace.snapshot()
        workspace_evidence(workspace, inventory)
        for name in (PACKET_DB, cv.GOAL_DB, cv.FACT_DB, *cv.SOURCE_DBS, cv.publication.DATABASE,
                     Path(cv.observe.DOCUMENTS).name):
            key = cv.observe.WORKSPACE + '/' + name
            cv.require(key in inventory and not any(key + suffix in inventory
                       for suffix in ('-wal', '-shm', '-journal')), PACKET_FAILURE)
        cv.require(cv.read_inputs(workspace.root) == inputs, PACKET_FAILURE)
        cv.saved.check_source(workspace.root, scope, 'campaign')
        reread = cv.read_file(workspace, inputs, scope, source, document.version, document.size,
                              later=file.later_revision is not None)
        cv.require(reread == file, PACKET_FAILURE)
        original_review = reread.lineage['review']
        cv.require(cv.fields(original_review, ('operationId', 'reviewDigest'))
                   and original_review['operationId'] == document.operation
                   and cv.digest_text(original_review['reviewDigest']), PACKET_FAILURE)
        with cv.observe.reader(workspace.root / PACKET_DB, 0x4b434450) as db:
            cv.saved.exact_schema(db, 1, PACKET_SCHEMA)
            [(operation, goal, review, state, raw)] = cv.observe.rows(db,
                'SELECT operation,goal,review_digest,state,CASE WHEN length(CAST(record AS BLOB)) '
                f'<= {PACKET_RECORD_LIMIT} THEN record END FROM packet_selections', 1)
        cv.require(operation == packet_id and goal == inputs.goal and state == 'saved'
                   and cv.digest_text(review) and type(raw) is str, PACKET_FAILURE)
        encoded = raw.encode('utf-8')
        binding = cv.observe.closed_json(raw)
        cv.require(cv.exact(binding, expected) and list(binding) == list(expected)
                   and cv.records.canonical(binding) == encoded
                   and cv.observe.digest(encoded) == review, PACKET_FAILURE)
        cv.require(workspace.snapshot() == inventory, PACKET_FAILURE)
        return PacketEvidence(packet_id, review, goal, expected['campaignId'], expected['assessmentId'],
                              expected['selection']['vacancyId'], scope['publication']['verificationId'],
                              original_review['reviewDigest'], reread.document, tuple(sorted(inventory.items())))
    except (cv.observe.Refusal, OSError, sqlite3.Error, KeyError, TypeError, ValueError, AttributeError):
        raise cv.observe.Refusal(PACKET_FAILURE) from None


@dataclass(frozen=True)
class FolderEvidence:
    parent: tuple = field(repr=False)
    parent_version: tuple = field(repr=False)
    directory: tuple | None = field(default=None, repr=False)
    file: tuple | None = field(default=None, repr=False)
    content: bytes | None = field(default=None, repr=False)


def _identity(meta):
    return meta.st_dev, meta.st_ino, meta.st_uid, meta.st_gid, meta.st_mode


def _version(meta):
    return (*_identity(meta), meta.st_nlink, meta.st_size, meta.st_mtime_ns, meta.st_ctime_ns)


def _mount(descriptor):
    # A bind mount can preserve st_dev and st_ino under a different pathname.
    with open(f'/proc/self/fdinfo/{descriptor}', 'rb') as info:
        raw = info.read(1025)
    ids = [line.split()[1:] for line in raw.splitlines() if line.startswith(b'mnt_id:')]
    cv.require(len(raw) <= 1024 and len(ids) == 1 and len(ids[0]) == 1 and ids[0][0].isdigit(), FOLDER_FAILURE)
    return int(ids[0][0])


def _open(stack, name, flags, parent=None):
    descriptor = os.open(name, flags, dir_fd=parent)
    stack.callback(os.close, descriptor)
    return descriptor


def _names(descriptor, expected):
    actual = set()
    # Each complete enumeration gets its own directory offset.
    fresh = os.open('.', DIR_FLAGS, dir_fd=descriptor)
    try:
        with os.scandir(fresh) as entries:
            for entry in entries:
                cv.require(entry.name in expected and entry.name not in actual, FOLDER_FAILURE)
                actual.add(entry.name)
    finally:
        os.close(fresh)
    cv.require(actual == expected, FOLDER_FAILURE)


def _read_folder(workspace, parent, packet=None):
    try:
        folder = Path(parent)
        home, uid = workspace.home, workspace.uid
        cv.require(folder.anchor == '/' and home.anchor == '/' and folder != home
                   and folder.is_relative_to(home) and '..' not in folder.parts and len(folder.parts) <= 48
                   and uid == os.getuid() == os.geteuid(), FOLDER_FAILURE)
        cv.require(all(not folder.is_relative_to(path) and not path.is_relative_to(folder)
                       for path in (workspace.config, workspace.root)), FOLDER_FAILURE)
        with ExitStack() as stack:
            ancestor = _open(stack, '/', DIR_FLAGS)
            chain = []
            identities = [(_identity(os.fstat(ancestor)), _mount(ancestor))]
            home_mount = None
            for depth, name in enumerate(folder.parts[1:], 2):
                child = _open(stack, name, DIR_FLAGS, ancestor)
                current = os.fstat(child)
                mount = _mount(child)
                if depth == len(home.parts):
                    home_mount = mount
                if depth >= len(home.parts):
                    cv.require(current.st_uid == uid and stat.S_IMODE(current.st_mode) == 0o700
                               and mount == home_mount, FOLDER_FAILURE)
                identity = _identity(current), mount
                chain.append((ancestor, name, identity))
                identities.append(identity)
                ancestor = child
            parent_version = _version(os.fstat(ancestor))
            if packet is None:
                _names(ancestor, set())
                result = FolderEvidence(tuple(identities), parent_version)
            else:
                result = _read_copy(stack, ancestor, tuple(identities), parent_version, uid, packet)
            for directory, name, identity in chain:
                current = _open(stack, name, DIR_FLAGS, directory)
                cv.require((_identity(os.fstat(current)), _mount(current)) == identity, FOLDER_FAILURE)
            cv.require(_version(os.fstat(ancestor)) == parent_version, FOLDER_FAILURE)
            return result
    except (cv.observe.Refusal, OSError, ValueError, TypeError, AttributeError):
        raise cv.observe.Refusal(FOLDER_FAILURE) from None


def _read_copy(stack, parent, identities, parent_version, uid, packet):
    document = packet.document
    cv.require(cv.observe.canonical_uuid(packet.packet_id) and document.filename == CV_NAME
               and type(document.size) is int and 0 < document.size <= WORD_LIMIT
               and len(document.content) == document.size
               and cv.observe.digest(document.content) == document.digest, FOLDER_FAILURE)
    packet_folder = 'Kareero application ' + packet.packet_id
    _names(parent, {packet_folder})
    directory = _open(stack, packet_folder, DIR_FLAGS, parent)
    directory_info = os.fstat(directory)
    mount = identities[-1][1]
    cv.require(directory_info.st_uid == uid and stat.S_IMODE(directory_info.st_mode) == 0o700
               and _mount(directory) == mount, FOLDER_FAILURE)
    _names(directory, {CV_NAME})
    descriptor = _open(stack, CV_NAME, FILE_FLAGS, directory)
    info = os.fstat(descriptor)
    cv.require(stat.S_ISREG(info.st_mode) and info.st_uid == uid and stat.S_IMODE(info.st_mode) == 0o600
               and info.st_nlink == 1 and info.st_size == document.size and _mount(descriptor) == mount, FOLDER_FAILURE)
    with os.fdopen(os.dup(descriptor), 'rb') as stream:
        content = stream.read(document.size + 1)
    _names(directory, {CV_NAME})
    _names(parent, {packet_folder})
    current_directory = _open(stack, packet_folder, DIR_FLAGS, parent)
    current_file = _open(stack, CV_NAME, FILE_FLAGS, current_directory)
    cv.require(content == document.content and _version(os.fstat(descriptor)) == _version(info)
               and _version(os.fstat(current_file)) == _version(info) and _mount(current_file) == mount
               and _version(os.fstat(directory)) == _version(directory_info)
               and _version(os.fstat(current_directory)) == _version(directory_info)
               and _mount(current_directory) == mount, FOLDER_FAILURE)
    return FolderEvidence(identities, parent_version, _version(directory_info), _version(info), content)


def read_empty_folder(workspace, parent):
    return _read_folder(workspace, parent)


def read_word_copy(workspace, parent, packet):
    return _read_folder(workspace, parent, packet)
