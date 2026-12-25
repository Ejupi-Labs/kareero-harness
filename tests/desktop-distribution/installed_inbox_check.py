#!/usr/bin/env python3
"""Verify the installed Linux receiver, a selected browser assessment and cold return."""

import argparse
from contextlib import contextmanager, closing
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import selectors
import shutil
import socket
import stat
import subprocess
import sys
import time

from installed_packet_question import CONTRIBUTION_DETAILS
from installed_first_fact import STAGES as FIRST_FACT_VISIT, FAILURES as FIRST_FACT_FAILURES
from installed_form_reader import FIRST_FACT_READER_FAILURES, REVIEWED_FOLDER_FAILURES, REVIEWED_READER_FAILURES
from linux_installed import unpack
from linux_package_smoke import MEMBERS, identity, inspect_install, read_json


APPLICATION = 'com.ejupilabs.kareero'
PIN_LENGTHS = {'sourceRevision': 40, 'tree': 40, 'archiveSha256': 64, 'desktopSha256': 64, 'receiverSha256': 64}
MAX_OUTPUT = 16384
MAX_MEMBER = 160 * 1024 * 1024
MAX_ARCHIVE = 640 * 1024 * 1024
RESULT_NAME = 'installed-inbox-result.json'
SCHEMA = 'installed-browser-assessment-v1'
STEPS = ('ordinary-account', 'installed-package', 'empty-workspace', 'native-pairing-verified',
         'support-without-inbox', 'first-window', 'both-receipts-linked-and-assessment-selected',
         'first-window-closed', 'first-records-verified', 'second-window', 'original-assessment-reopened',
         'second-window-closed', 'original-records-unchanged', 'scope-retired')
FAILURES = {
    'account-preflight', 'package-verification', 'occupied-workspace', 'unexpected-failure',
    'session-start', 'window-start', 'window-identity', 'accessibility-unavailable', 'control-unavailable',
    'native-pairing', 'native-support', 'native-admission', 'native-state', 'record-drift', 'application-effect',
    'goal-save', 'goal-earlier', 'goal-other-empty', 'inbox-review', 'inbox-link',
    'assessment-direct-review', 'assessment-direct-save', 'assessment-other-empty',
    'agent-open', 'agent-saved-search', 'agent-listing-inspect', 'agent-selection', 'agent-reference',
    'agent-assessment-history', 'agent-reference-return', 'return-focus', 'window-close', 'scope-retirement',
    'original-operation-missing', 'original-operation-changed', 'original-receipt-mismatch',
    'original-receipt-changed', 'original-slot-mismatch', 'receiver-exchange-ledger-mismatch',
    'host-response-timeout', 'host-response-unconfirmed', 'host-process-refused', 'support-mismatch',
    'support-created-inbox', 'inbox-existed-before-support', 'paired-host-mismatch',
    'linked-observation-mismatch', 'wrong-saved-goals', 'assessment-cardinality-mismatch',
    'assessment-source-or-finding-mismatch', 'assessment-identity-mismatch', 'assessment-time-mismatch',
    'agent-selected-wrong-posting', 'agent-assessment-mismatch', 'agent-search-mismatch',
    'other-goal-agent-not-empty', 'store-not-cold', 'store-changed-during-read', 'store-read-unavailable',
}


# This terminal schema requires the reviewed packet and the two Word files.
# A completed assessment alone must never satisfy the document journey.
DOCUMENT_SCHEMA = 'installed-browser-documents-v1'
PREPARE_STEPS = (
    "fact-confirmed", "goals-saved", "first-capture-linked", "second-capture-linked",
    "assessment-saved", "packet-opened", "packet-wording-approved", "packet-reviewed",
    "packet-saved", "packet-returned",
)
REOPEN_STEPS = (
    "other-goal-empty", "goal-reopened", "agent-listing-selected", "original-assessment-reopened",
    "original-packet-reopened", "word-export-confirmed", "packet-returned-to-agent",
)
DOCUMENT_FAILURES = FAILURES | {
    "capture-fact", "capture-packet-open", "capture-packet-identity", "capture-packet-motivation",
    "capture-packet-motivation-question", "capture-packet-motivation-control", "capture-packet-motivation-clipped",
    "capture-packet-motivation-duplicate", "capture-packet-motivation-name", "capture-packet-motivation-state",
    "capture-packet-motivation-role", "capture-packet-motivation-relation",
    "capture-packet-motivation-focus", "capture-packet-motivation-entry", "capture-packet-motivation-readback",
    "capture-fact-control", "capture-fact-focus", "capture-fact-clipped", "capture-fact-already-selected",
    "capture-fact-key", "capture-fact-readback",
    "capture-packet-approval", "capture-packet-fact", "capture-packet-wording", "capture-packet-preview",
    "capture-packet-documents", "capture-packet-evidence", "capture-packet-save", "capture-packet-time",
    "capture-packet-history", "capture-packet-export", "capture-agent-selection", "capture-agent-return",
}
DOCUMENT_FAILURES.update({"capture-packet-form-reader-unavailable", "capture-packet-form-reader-retirement"})
DOCUMENT_FAILURES.update("capture-fact-" + detail for detail in CONTRIBUTION_DETAILS)
DOCUMENT_FAILURES.update(prefix + "-" + detail
    for prefix in ('capture-fact', 'capture-packet-motivation', 'capture-packet-approval', 'capture-packet-wording')
    for detail in ("control", "name", "relation", "role", "state", "duplicate", "focus", "clipped",
                   "already-selected", "key", "entry", "readback"))

DOCUMENT_FAILURES.update({
    'profile-cardinality-mismatch', 'profile-fact-mismatch', 'profile-receipt-mismatch',
    'packet-cardinality-mismatch', 'packet-version-or-identity-mismatch', 'packet-time-mismatch',
    'packet-source-or-wording-mismatch', 'unexpected-agent-store-schema',
    'agent-invocation-cardinality-mismatch', 'agent-session-mismatch', 'agent-event-mismatch',
    'agent-event-time-mismatch', 'agent-selection-or-effect-mismatch', 'agent-request-record-invalid',
    'agent-request-digest-mismatch', 'unexpected-delegated-effect', 'unexpected-goal-aim',
    'assessment-record-changed', 'document-before-assessment', 'visible-saved-time-mismatch',
    'unexpected-prior-export', 'capture-native-state-unconfirmed', 'capture-record-drift',
    'capture-or-word-pair-unconfirmed',
})
DOCUMENT_STEPS = (*STEPS[:6], *PREPARE_STEPS, 'first-window-closed', 'first-records-verified',
                  'second-window', *REOPEN_STEPS, 'second-window-closed',
                  'original-records-and-word-pair-verified', 'scope-retired')


ATTACHMENT_SCHEMA = 'installed-browser-attachments-v1'
ATTACHMENT_VISIT = (
    'attachment-goal-reopened', 'attachment-listing-still-selected', 'attachment-original-packet-reopened',
    'attachment-word-pair-matched', 'attachment-session-choice-offered', 'attachment-session-pair-confirmed',
    'attachment-no-account',
)
ATTACHMENT_STEPS = (*DOCUMENT_STEPS[:-1], 'third-window', *ATTACHMENT_VISIT, 'third-window-closed',
                    'original-selection-and-files-verified', 'scope-retired')
ATTACHMENT_FAILURES = DOCUMENT_FAILURES | {
    'attachment-input', 'attachment-history', 'attachment-identity', 'attachment-word-pair', 'attachment-file-size',
    'attachment-digest-control', 'attachment-file-digest', 'attachment-session-offer',
    'attachment-session-confirmation', 'attachment-session-files', 'attachment-no-account',
}


FIRST_FACT_ATTACHMENT_SCHEMA = 'installed-browser-first-fact-attachments-v1'
FIRST_FACT_PREPARE = (*PREPARE_STEPS[1:5], 'agent-listing-selected', 'packet-opened',
                      *FIRST_FACT_VISIT, *PREPARE_STEPS[6:])
FIRST_FACT_REOPEN = ('other-goal-empty', 'goal-reopened', 'direct-original-packet-reopened',
                     'word-export-confirmed', 'direct-packet-returned', 'agent-listing-retained',
                     'original-assessment-reopened', 'original-packet-reopened', 'packet-returned-to-agent')
FIRST_FACT_ATTACHMENT_STEPS = (*STEPS[:6], *FIRST_FACT_PREPARE, 'first-window-closed', 'first-records-verified',
    'second-window', *FIRST_FACT_REOPEN, 'second-window-closed', 'original-records-and-word-pair-verified',
    'third-window', *ATTACHMENT_VISIT, 'third-window-closed', 'original-selection-and-files-verified', 'scope-retired')


LINKED_PREPARE_STAGES = {
    'linked-prepare-focus': 'second-capture-linked',
    'linked-original-editor': 'linked-prepare-focused',
    'linked-listing-return': 'linked-original-editor-opened',
}
LINKED_PREPARE_STEPS = ('linked-prepare-focused', 'linked-original-editor-opened', 'linked-listing-returned')
SEARCH_STEPS = (
    'saved-search-goal-reopened', 'saved-search-query-completed', 'saved-search-other-result-matched',
    'saved-search-other-returned', 'saved-search-original-result-matched', 'saved-search-original-packet-reopened',
    'saved-search-word-pair-matched', 'saved-search-version-returned', 'saved-search-listing-returned',
    'saved-search-results-returned', 'saved-search-goal-returned', 'saved-search-agent-selection-preserved',
)
SEARCH_FAILURES = {
    'saved-search-query', 'saved-search-result', 'saved-search-source', 'saved-search-packet',
    'saved-search-files', 'saved-search-return', 'saved-search-focus', 'saved-search-selection',
}


REVIEWED_WORD_STAGES = {
    **dict.fromkeys(REVIEWED_READER_FAILURES, 'saved-search-word-pair-matched'),
    'reviewed-word-origin': 'saved-search-word-pair-matched',
    'reviewed-word-digest-focus': 'saved-search-word-pair-matched',
    'reviewed-word-save-focus': 'saved-search-word-pair-matched',
    'reviewed-word-window': 'saved-search-word-pair-matched',
    'reviewed-word-tab': 'saved-search-word-pair-matched',
    'reviewed-word-save': 'saved-search-word-pair-matched',
    **dict.fromkeys(REVIEWED_FOLDER_FAILURES | {'reviewed-word-folder'}, 'reviewed-word-save-activated'),
}


FIRST_FACT_HANDBACK_SCHEMA = 'installed-browser-first-fact-attachment-handback-v1'
HANDBACK_VISIT = ('attachment-handback-focus', 'attachment-handback-version', 'attachment-handback-pair-matched',
                  'attachment-handback-returned')
FIRST_FACT_HANDBACK_STEPS = (*FIRST_FACT_ATTACHMENT_STEPS[:-3], *HANDBACK_VISIT, *FIRST_FACT_ATTACHMENT_STEPS[-3:])
HANDBACK_FAILURES = {'attachment-handback-focus', 'attachment-handback-version', 'attachment-handback-pair'}
CLOSE_FAILURES = {'window-close-timeout', 'window-close-exit', 'window-close-group', 'window-close-descendants',
                  'window-close-image'}


def contract(documents, attachments, first_fact_attachments=False, first_fact_attachment_handback=False,
             saved_search=False, saved_search_word_export=False):
    if saved_search_word_export:
        if saved_search or documents or attachments or first_fact_attachments or first_fact_attachment_handback:
            raise ValueError('Choose a single installed visit.')
        _, passive, failures = contract(False, False, saved_search=True)
        measured = passive.index('saved-search-word-pair-matched') + 1
        steps = (*passive[:measured], 'reviewed-word-save-activated', 'reviewed-word-folder-confirmed',
                 *passive[measured:-1], 'reviewed-word-files-verified', 'scope-retired')
        return 'installed-browser-saved-search-word-export-v1', steps, failures | set(REVIEWED_WORD_STAGES)
    if saved_search:
        _, handback, failures = contract(False, False, first_fact_attachment_handback=True)
        linked = handback.index('second-capture-linked') + 1
        steps = (*handback[:linked], *LINKED_PREPARE_STEPS, *handback[linked:-1],
                 'fourth-window', *SEARCH_STEPS, 'fourth-window-closed',
                 'saved-search-records-and-files-verified', 'scope-retired')
        return 'installed-browser-saved-search-return-v2', steps, failures | SEARCH_FAILURES | set(LINKED_PREPARE_STAGES)
    if first_fact_attachment_handback:
        return (FIRST_FACT_HANDBACK_SCHEMA, FIRST_FACT_HANDBACK_STEPS,
                (ATTACHMENT_FAILURES | FIRST_FACT_FAILURES | HANDBACK_FAILURES | CLOSE_FAILURES) - {'window-close'})
    if first_fact_attachments:
        return FIRST_FACT_ATTACHMENT_SCHEMA, FIRST_FACT_ATTACHMENT_STEPS, ATTACHMENT_FAILURES | FIRST_FACT_FAILURES
    if attachments:
        return ATTACHMENT_SCHEMA, ATTACHMENT_STEPS, ATTACHMENT_FAILURES
    if documents:
        return DOCUMENT_SCHEMA, DOCUMENT_STEPS, DOCUMENT_FAILURES
    return SCHEMA, STEPS, FAILURES


class CheckFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason='native-state'):
    if not condition:
        raise CheckFailure(reason)


def exact_hex(value, length):
    return isinstance(value, str) and re.fullmatch(rf'[a-f0-9]{{{length}}}', value) is not None


def sha(data):
    return hashlib.sha256(data).hexdigest()


def private_object(path, directory):
    info = path.lstat()
    require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == (0o700 if directory else 0o600))
    if directory:
        require(stat.S_ISDIR(info.st_mode))
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= 32 * 1024 * 1024)
    return info


def registered_home():
    account = pwd.getpwuid(os.geteuid())
    home = Path(account.pw_dir)
    require(os.getuid() == os.geteuid() != 0 and os.getegid() == account.pw_gid
            and account.pw_name == 'kareero-inbox-check' and account.pw_shell == '/usr/sbin/nologin'
            and str(home) == os.environ.get('HOME'), 'account-preflight')
    require(home.name == 'home' and home.parent.parent == Path('/var/lib')
            and re.fullmatch(r'kareero-inbox\.[a-zA-Z0-9]{10}', home.parent.name), 'account-preflight')
    require(home.resolve() == home and private_object(home, True), 'account-preflight')
    for ancestor in home.parents:
        info = ancestor.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
                and os.access(ancestor, os.R_OK | os.X_OK), 'account-preflight')
    return home


def account_preflight():
    home = registered_home()
    require(socket.if_nameindex() == [(1, 'lo')] and not any(key.startswith('WEBKIT_DISABLE_') for key in os.environ),
            'account-preflight')
    paths = {'XDG_DATA_HOME': home / '.local/share', 'XDG_CONFIG_HOME': home / 'config',
             'XDG_CACHE_HOME': home / 'cache', 'XDG_STATE_HOME': home / 'state', 'XDG_RUNTIME_DIR': home / 'runtime'}
    for key, path in paths.items():
        require(os.environ.get(key) == str(path) and path.resolve() == path, 'account-preflight')
        private_object(path, True)
    require('CHROME_CONFIG_HOME' not in os.environ and 'CHROME_USER_DATA_DIR' not in os.environ, 'account-preflight')
    return home


def command(args):
    """The known package's short diagnostics never enter the public result."""
    deadline = time.monotonic() + 30
    process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        with closing(process.stdout), selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            result = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                require(remaining > 0 and selector.select(remaining), 'package-verification')
                block = os.read(process.stdout.fileno(), min(4096, MAX_OUTPUT + 1 - len(result)))
                if not block:
                    break
                result.extend(block)
                require(len(result) <= MAX_OUTPUT, 'package-verification')
            require(process.wait(timeout=max(0.01, deadline - time.monotonic())) == 0, 'package-verification')
            return bytes(result)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=3)


def file_identity(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_nlink, info.st_size,
            info.st_mtime_ns, info.st_ctime_ns)


@contextmanager
def bound_file(path, limit):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        before = os.fstat(stream.fileno())
        require(stat.S_ISREG(before.st_mode) and before.st_nlink == 1 and 0 < before.st_size <= limit,
                'package-verification')
        yield stream, before
        require(file_identity(before) == file_identity(os.fstat(stream.fileno())) == file_identity(path.lstat()),
                'package-verification')


def bounded_bytes(path, limit):
    with bound_file(path, limit) as (stream, info):
        data = stream.read(limit + 1)
        require(len(data) == info.st_size, 'package-verification')
        return data


def archive_identity(path):
    with bound_file(path, MAX_ARCHIVE) as (stream, info):
        digest = hashlib.sha256()
        count = 0
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            count += len(block)
            require(count <= info.st_size, 'package-verification')
            digest.update(block)
        require(count == info.st_size, 'package-verification')
        return {'sha256': digest.hexdigest(), 'bytes': count}


def install_package(args, home, pins):
    package = args.archive
    receipt = read_json(bounded_bytes(args.package_receipt, 256 * 1024))
    require(receipt['schema'] == 'current-linux-package-v1' and receipt['outcome'] == 'PASS'
            and receipt['sourceRevision'] == pins['sourceRevision'] and receipt['tree'] == pins['tree']
            and receipt['platform'] == 'linux-x86_64' and receipt['variant'] == 'default', 'package-verification')
    require(archive_identity(package) == receipt['archive'] and receipt['archive']['sha256'] == pins['archiveSha256'],
            'package-verification')
    extracted = home / 'extracted'
    require(unpack(package, extracted) == pins['sourceRevision'] and archive_identity(package) == receipt['archive'],
            'package-verification')
    raw = {name: bounded_bytes(extracted / name, MAX_MEMBER) for name in MEMBERS}
    require(read_json(raw['SOURCE.json'])['tree'] == pins['tree'], 'package-verification')
    require(all(identity(raw[name]) == {key: receipt['members'][name][key] for key in ('bytes', 'sha256')}
                for name in MEMBERS) and sha(raw['kareero']) == pins['desktopSha256']
            and sha(raw['kareero-listing-host']) == pins['receiverSha256'], 'package-verification')
    status = read_json(command([extracted / 'linux_install.py', 'install']))
    observed = inspect_install(status, home, pins['sourceRevision'], raw)
    shutil.rmtree(extracted)
    manager = home / '.local/bin/kareero-distribution'
    launcher = home / '.local/bin/kareero'
    require(read_json(command([manager, 'status'])) == status and
            inspect_install(status, home, pins['sourceRevision'], raw) == observed, 'package-verification')
    require(command([launcher, '--check-linux-package']).decode().strip() == pins['sourceRevision'] + ' default',
            'package-verification')
    receiver = Path(status['receiver'])
    require(receiver.resolve(strict=True) == receiver and sha(bounded_bytes(receiver, MAX_MEMBER)) == pins['receiverSha256']
            and sha(bounded_bytes(launcher.resolve(strict=True), MAX_MEMBER)) == pins['desktopSha256'], 'package-verification')
    return launcher, receiver


@contextmanager
def result_directory(home):
    fd = os.open(home, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        info = os.fstat(fd)
        require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700, 'account-preflight')
        yield fd
    finally:
        os.close(fd)


def write_private_result(home, receipt):
    data = json.dumps(receipt, sort_keys=True).encode('utf-8') + b'\n'
    require(len(data) <= MAX_OUTPUT)
    with result_directory(home) as directory:
        fd = os.open(RESULT_NAME, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=directory)
        with os.fdopen(fd, 'wb') as file:
            file.write(data)
            file.flush()
            os.fsync(file.fileno())
        os.fsync(directory)


def read_private_result(home):
    with result_directory(home) as directory:
        fd = os.open(RESULT_NAME, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
        with os.fdopen(fd, 'rb') as file:
            before = os.fstat(file.fileno())
            require(stat.S_ISREG(before.st_mode) and before.st_uid == os.geteuid()
                    and stat.S_IMODE(before.st_mode) == 0o600 and before.st_nlink == 1
                    and 0 < before.st_size <= MAX_OUTPUT)
            data = file.read(MAX_OUTPUT + 1)
            named = os.stat(RESULT_NAME, dir_fd=directory, follow_symlinks=False)
            require(len(data) == before.st_size and file_identity(before) == file_identity(os.fstat(file.fileno()))
                    == file_identity(named))
        return read_json(data)


def new_receipt(pins, *, documents=False, attachments=False, first_fact_attachments=False, first_fact_attachment_handback=False,
                 saved_search=False, saved_search_word_export=False):
    schema, _, _ = contract(documents, attachments, first_fact_attachments, first_fact_attachment_handback,
                                     saved_search, saved_search_word_export)
    return {'schema': schema, 'package': dict(pins), 'outcome': 'FAIL', 'reason': 'unexpected-failure',
            'observations': [], 'viewports': [], 'recordsSha256': None}


def checked_result(data, pins, status, *, documents=False, attachments=False, first_fact_attachments=False, first_fact_attachment_handback=False,
                 saved_search=False, saved_search_word_export=False):
    schema, required, failures = contract(documents, attachments, first_fact_attachments, first_fact_attachment_handback,
                                     saved_search, saved_search_word_export)
    if (type(status) is not int or status != 0 or not isinstance(data, dict) or set(data) != set(new_receipt(pins))
            or set(pins) != set(PIN_LENGTHS) or data['package'] != pins
            or not all(exact_hex(pins[k], length) for k, length in PIN_LENGTHS.items()) or data['schema'] != schema):
        return None
    steps, views, digest = data['observations'], data['viewports'], data['recordsSha256']
    if not isinstance(steps, list) or steps != list(required[:len(steps)]):
        return None
    windows = ('first-window', 'second-window', 'third-window', 'fourth-window')
    if not isinstance(views, list) or len(views) != sum(s in steps for s in windows):
        return None
    if not all(isinstance(v, dict) and set(v) == {'width', 'height'} and all(type(n) is int for n in v.values())
               and 600 <= v['width'] <= 1280 and 480 <= v['height'] <= 800 for v in views):
        return None
    if (documents or attachments or first_fact_attachments or first_fact_attachment_handback or saved_search or
            saved_search_word_export) and any(v != {'width': 960, 'height': 700} for v in views):
        return None
    if 'first-records-verified' in steps:
        if not exact_hex(digest, 64):
            return None
    elif digest is not None:
        return None
    if data['outcome'] == 'PASS':
        return data if steps == list(required) and data['reason'] == 'complete' else None
    if (saved_search or saved_search_word_export) and isinstance(data['reason'], str) and data['reason'].startswith('saved-search-'):
        if 'fourth-window' not in steps or 'fourth-window-closed' in steps:
            return None
    if (data['outcome'] == 'FAIL' and isinstance(data['reason'], str) and data['reason'] in failures
            and len(steps) < len(required)
            and (data['reason'] not in REVIEWED_WORD_STAGES or steps[-1:] == [REVIEWED_WORD_STAGES[data['reason']]])
            and (data['reason'] not in LINKED_PREPARE_STAGES or steps[-1:] == [LINKED_PREPARE_STAGES[data['reason']]])
            and (data['reason'] not in FIRST_FACT_READER_FAILURES or steps[-1:] == ['fact-draft-entered'])
            and (data['reason'] not in CLOSE_FAILURES or steps[-1:] in (
                ['packet-returned'], ['packet-returned-to-agent'], ['attachment-handback-returned'],
                ['saved-search-agent-selection-preserved']))
            and (data['reason'] != 'attachment-handback-focus' or steps[-1:] in (
                ['attachment-no-account'], ['attachment-handback-pair-matched']))
            and (data['reason'] != 'attachment-handback-version' or steps[-1:] in (
                ['attachment-handback-focus'], ['attachment-handback-pair-matched']))
            and (data['reason'] != 'attachment-handback-pair' or steps[-1:] == ['attachment-handback-version'])):
        return data
    return None


def accepted(result):
    return result is not None and result['outcome'] == 'PASS'


def verify_observed_snapshot(saved, selected, when, reason='native-state'):
    require(isinstance(when, str) and saved.selected_vacancy == selected.vacancy_id
            and saved.assessment_time == when, reason)


def native_reason(error, fallback):
    reason = error.args[0] if len(error.args) == 1 else None
    if reason in ('unexpected-application-effect', 'unexpected-application-history-recovery',
                  'agent-session-effect-or-identity-mismatch'):
        return 'application-effect'
    return reason if isinstance(reason, str) and reason in FAILURES else fallback


def prove_documents(desktop, receiver, workspace, receipt, *, attachments=False, first_fact_attachments=False,
                    first_fact_attachment_handback=False,
                    saved_search=False, saved_search_word_export=False):
    from installed_capture_records import confirm_export, snapshot
    from installed_capture_window import prepare, reopen
    from installed_inbox_receipts import A, B, VerificationError

    observed = receipt['observations']
    search = saved_search or saved_search_word_export
    handback = first_fact_attachment_handback or search
    options = {'first_fact': True} if first_fact_attachments or handback else {}
    prepare_options = {**options, 'saved_search': True} if search else options
    close_options = {'qualified': True} if handback else {}
    handback_options = {'handback': True} if handback else {}
    try:
        with desktop.launch() as first_window:
            receipt['viewports'].append(first_window.viewport)
            observed.append('first-window')
            first, second, assessment, packet = prepare(first_window, receiver, observed.append, **prepare_options)
            require(first.posting == A and second.posting == B, 'native-admission')
            checks = tuple(receiver.checks)
            require([item.operation_id for item in checks] == [first.operation_id, first.operation_id,
                    second.operation_id, second.operation_id], 'receiver-exchange-ledger-mismatch')
            first_window.close(**close_options)
        observed.append('first-window-closed')
        saved = snapshot(workspace, first, second, checks=checks,
                         assessment_saved_at=assessment, packet_saved_at=packet, **options)
        verify_observed_snapshot(saved, second, assessment)
        require(saved.packet_version == 1 and saved.packet_time == packet, 'packet-time-mismatch')
        receipt['recordsSha256'] = saved.retained_digest
        observed.append('first-records-verified')

        with desktop.launch() as second_window:
            receipt['viewports'].append(second_window.viewport)
            observed.append('second-window')
            seen, reopened = reopen(second_window, first, second, assessment, packet, observed.append, **options)
            require(seen == assessment and reopened == packet, 'visible-saved-time-mismatch')
            second_window.close(**close_options)
        require(len(desktop.past_processes) == 2, 'window-identity')
        observed.append('second-window-closed')
        require(tuple(receiver.checks) == checks, 'receiver-exchange-ledger-mismatch')
        confirm_export(workspace, first, second, saved, checks=checks,
                       assessment_saved_at=seen, packet_saved_at=reopened, **options)
        observed.append('original-records-and-word-pair-verified')

        if attachments or first_fact_attachments or handback:
            from installed_capture_records import confirm_selection, verified_exports
            from installed_capture_window import review_attachments

            files, identity = verified_exports(workspace, saved)
            with desktop.launch() as third_window:
                receipt['viewports'].append(third_window.viewport)
                observed.append('third-window')
                review_attachments(third_window, first, second, saved, files, observed.append, **handback_options)
                third_window.close(**close_options)
            require(len(desktop.past_processes) == 3, 'window-identity')
            observed.append('third-window-closed')
            require(tuple(receiver.checks) == checks, 'receiver-exchange-ledger-mismatch')
            before_search = confirm_selection(workspace, first, second, saved, files, checks=checks,
                                              export_identity=identity, assessment_saved_at=seen,
                                              packet_saved_at=reopened, **options)
            observed.append('original-selection-and-files-verified')
            if search:
                from installed_capture_records import confirm_after_search
                from installed_capture_window import review_saved_search

                with desktop.launch() as fourth_window:
                    receipt['viewports'].append(fourth_window.viewport)
                    observed.append('fourth-window')
                    visit = {'save_word_files': True} if saved_search_word_export else {}
                    folder = review_saved_search(fourth_window, first, second, saved, files, observed.append, **visit)
                    fourth_window.close(**close_options)
                require(len(desktop.past_processes) == 4, 'window-identity')
                observed.append('fourth-window-closed')
                require(tuple(receiver.checks) == checks, 'receiver-exchange-ledger-mismatch')
                disk = {'reviewed_folder': folder} if saved_search_word_export else {}
                confirm_after_search(workspace, first, second, saved, files, checks=checks, export_identity=identity,
                                     assessment_saved_at=seen, packet_saved_at=reopened, before_search=before_search,
                                     **options, **disk)
                observed.append('saved-search-records-and-files-verified')
                if saved_search_word_export:
                    observed.append('reviewed-word-files-verified')
    except VerificationError as failed:
        reason = failed.args[0] if len(failed.args) == 1 else None
        if not isinstance(reason, str) or reason not in contract(
                not search, attachments, first_fact_attachments, first_fact_attachment_handback,
                saved_search, saved_search_word_export)[2]:
            reason = native_reason(failed, 'capture-native-state-unconfirmed')
        raise CheckFailure(reason) from None


def prove_route(args, pins, receipt):
    from installed_desktop_window import Desktop
    from installed_inbox_receipts import A, B, CRITERION, GOAL, OTHER_GOAL, Receiver, VerificationError, snapshot
    from installed_inbox_window import prepare, reopen

    observed = receipt['observations']
    home = account_preflight()
    observed.append('ordinary-account')
    try:
        launcher, installed_receiver = install_package(args, home, pins)
    except Exception:
        raise CheckFailure('package-verification') from None
    observed.append('installed-package')
    workspace = Path(os.environ['XDG_DATA_HOME']) / APPLICATION
    config = Path(os.environ['XDG_CONFIG_HOME']) / APPLICATION
    require(not os.path.lexists(config) and not os.path.lexists(workspace), 'occupied-workspace')
    observed.append('empty-workspace')
    try:
        receiver = Receiver(installed_receiver, os.environ)
        require(receiver.data == workspace, 'native-pairing')
        receiver.pair(installed_receiver.parent / 'pair_listing_browser.py')
        require(sha(bounded_bytes(receiver.paired, MAX_MEMBER)) == pins['receiverSha256'], 'native-pairing')
    except VerificationError as failed:
        raise CheckFailure(native_reason(failed, 'native-pairing')) from None
    observed.append('native-pairing-verified')
    try:
        receiver.probe()
    except VerificationError as failed:
        raise CheckFailure(native_reason(failed, 'native-support')) from None
    observed.append('support-without-inbox')

    first_fact_attachments = getattr(args, "first_fact_attachments", False)
    first_fact_attachment_handback = getattr(args, "first_fact_attachment_handback", False)
    saved_search = getattr(args, "saved_search", False)
    export = getattr(args, "saved_search_word_export", False)
    if args.documents or args.attachments or first_fact_attachments or first_fact_attachment_handback or saved_search or export:
        with Desktop(launcher, pins['desktopSha256']) as desktop:
            prove_documents(desktop, receiver, workspace, receipt, attachments=args.attachments,
                            first_fact_attachments=first_fact_attachments,
                            first_fact_attachment_handback=first_fact_attachment_handback, saved_search=saved_search,
                            saved_search_word_export=export)
        observed.append('scope-retired')
        receipt.update(outcome='PASS', reason='complete')
        return

    def cold_snapshot(first, second, checks, failure):
        try:
            return snapshot(workspace, first, second, GOAL, OTHER_GOAL, CRITERION, checks=checks)
        except VerificationError as failed:
            raise CheckFailure(native_reason(failed, failure)) from None

    with Desktop(launcher, pins['desktopSha256']) as desktop:
        with desktop.launch() as first_window:
            receipt['viewports'].append(first_window.viewport)
            observed.append('first-window')
            try:
                first, second, when = prepare(first_window, receiver)
            except VerificationError as failed:
                raise CheckFailure(native_reason(failed, 'native-admission')) from None
            require(first.posting == A and second.posting == B, 'native-admission')
            checks = receiver.checks
            require([item.operation_id for item in checks] == [first.operation_id, first.operation_id,
                    second.operation_id, second.operation_id], 'receiver-exchange-ledger-mismatch')
            observed.append('both-receipts-linked-and-assessment-selected')
            first_window.close()
        observed.append('first-window-closed')
        saved = cold_snapshot(first, second, checks, 'native-state')
        verify_observed_snapshot(saved, second, when)
        receipt['recordsSha256'] = saved.retained_digest
        observed.append('first-records-verified')
        with desktop.launch() as second_window:
            receipt['viewports'].append(second_window.viewport)
            observed.append('second-window')
            reopened_time = reopen(second_window, first, second)
            verify_observed_snapshot(saved, second, reopened_time, 'record-drift')
            observed.append('original-assessment-reopened')
            second_window.close()
        require(len(desktop.past_processes) == 2, 'window-identity')
        observed.append('second-window-closed')
        require(receiver.checks == checks and cold_snapshot(first, second, checks, 'record-drift') == saved,
                'record-drift')
        observed.append('original-records-unchanged')
    observed.append('scope-retired')
    receipt.update(outcome='PASS', reason='complete')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in PIN_LENGTHS:
        parser.add_argument('--' + name, required=True)
    route = parser.add_mutually_exclusive_group()
    route.add_argument('--documents', action='store_true')
    route.add_argument('--attachments', action='store_true')
    route.add_argument('--first-fact-attachments', action='store_true')
    route.add_argument('--first-fact-attachment-handback', action='store_true')
    route.add_argument('--saved-search', action='store_true')
    route.add_argument('--saved-search-word-export', action='store_true')
    sub = parser.add_subparsers(dest='action', required=True)
    run = sub.add_parser('run')
    run.add_argument('archive', type=Path)
    run.add_argument('package_receipt', type=Path)
    sub.add_parser('recover')
    report = sub.add_parser('summarize')
    report.add_argument('result', type=Path)
    report.add_argument('status', type=int)
    args = parser.parse_args()
    options = dict(documents=args.documents, attachments=args.attachments, first_fact_attachments=args.first_fact_attachments,
                   first_fact_attachment_handback=args.first_fact_attachment_handback, saved_search=args.saved_search,
                   saved_search_word_export=args.saved_search_word_export)
    _, _, failures = contract(**options)
    pins = {name: getattr(args, name) for name in PIN_LENGTHS}
    if not all(exact_hex(pins[name], length) for name, length in PIN_LENGTHS.items()):
        return 2
    if args.action == 'summarize':
        result = None
        try:
            result = checked_result(read_json(bounded_bytes(args.result, MAX_OUTPUT)), pins, args.status, **options)
        except (ValueError, KeyError, TypeError, OSError, AssertionError, RuntimeError, CheckFailure):
            pass
        print(json.dumps(result or {'outcome': 'INCOMPLETE', 'reason': 'carrier-incomplete'}, sort_keys=True))
        return 0 if accepted(result) else 1
    if args.action == 'recover':
        try:
            result = checked_result(read_private_result(registered_home()), pins, 0, **options)
            require(result is not None)
            print(json.dumps(result, sort_keys=True))
            return 0
        except Exception:
            return 2
    receipt = new_receipt(pins, **options)
    try:
        prove_route(args, pins, receipt)
    except CheckFailure as failed:
        receipt['reason'] = failed.reason if isinstance(failed.reason, str) and failed.reason in failures else 'unexpected-failure'
    except Exception:
        receipt['reason'] = 'unexpected-failure'
    try:
        require(checked_result(receipt, pins, 0, **options) is not None)
        write_private_result(registered_home(), receipt)
    except Exception:
        return 2
    return 0


if __name__ == '__main__':
    # The window driver must use the same CheckFailure type under the CLI.
    sys.modules['installed_inbox_check'] = sys.modules[__name__]
    sys.exit(main())
