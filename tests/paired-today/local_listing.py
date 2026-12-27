"""One installed receiver delivery, without starting a browser."""

from contextlib import closing, contextmanager
from dataclasses import dataclass
from datetime import datetime, timezone
import os
from pathlib import Path
import re
import selectors
import struct
import subprocess
import time
import uuid

from installed_firefox_listing import ObservedListing, capture
from installed_inbox_check import CheckFailure, account_preflight, command, require
from installed_inbox_receipts import (
    GOAL, HOST_TIMEOUT, INBOX, MAX_DATABASE, MAX_FRAME, ORIGIN, OTHER_GOAL, VerificationError,
    absent, canonical, cold_db, decode, decode_frame, empty_optional_store, header,
    instant, no_inbox, operation_id, owned_file, private_directory, retained_goals, rows, sha,
)


LOCAL_FAILURES = frozenset({
    'local-listing-scope', 'local-listing-preexisting', 'local-listing-registration',
    'local-listing-cleanup', 'local-listing-send-spent', 'local-listing-submit',
    'local-listing-status', 'local-listing-records', 'local-listing-record-drift',
    'local-listing-protected-drift',
})
PRODUCT_REVISION = '9ad59a9a8096bb68375f125e82878dae915fe491'
HOST_NAME = 'com.ejupilabs.kareero.listing'
BINARY_LIMIT = 128 * 1024 * 1024
EFFECT_STORES = (
    'application-packets.sqlite3', 'application-actions.sqlite3', 'application-followup.sqlite3',
    'campaign-document-packets.sqlite3', 'campaign-reviewed-materials.sqlite3', 'campaigns.sqlite3',
    'career-documents.sqlite3', 'prior-application-reports.sqlite3', 'manual-listings.sqlite3',
    'goal-vacancies.sqlite3', 'career-profile.sqlite3',
)


@dataclass(frozen=True)
class LocalDelivery:
    stamp: str
    operation_id: str
    submit_exchange_id: str
    status_exchange_id: str
    receipt_id: str
    payload_sha256: str


def _check_path_chain(root, path):
    """Exclude aliases even when the last component is still absent."""
    require(path.is_relative_to(root), 'local-listing-scope')
    current = root
    for part in path.relative_to(root).parts:
        current /= part
        if not absent(current):
            private_directory(current)


def _scope(home, workspace, digest):
    require(os.getuid() == os.geteuid() != 0 and type(digest) is str and
            re.fullmatch(r'[0-9a-f]{64}', digest) is not None, 'local-listing-scope')
    env_home = Path(os.environ.get('HOME', ''))
    data = Path(os.environ.get('XDG_DATA_HOME', ''))
    config = Path(os.environ.get('XDG_CONFIG_HOME', ''))
    require(home.is_absolute() and home == env_home and workspace == data / 'com.ejupilabs.kareero'
            and all(path.is_absolute() and path != home and '..' not in path.parts
                    and path.is_relative_to(home) for path in (data, config))
            and not any(name in os.environ for name in ('CHROME_CONFIG_HOME', 'CHROME_USER_DATA_DIR')),
            'local-listing-scope')
    try:
        require(account_preflight() == home, 'local-listing-scope')
        private_directory(home)
        for directory in (workspace, config, home / '.local/bin'):
            private_directory(directory)
        manager = home / '.local/bin/kareero-distribution'
        program = data / 'kareero-programs'
        payload = program / 'releases' / PRODUCT_REVISION
        require(manager.is_symlink() and os.readlink(manager) == str(program / 'current/payload/linux_install.py')
                and manager.resolve(strict=True) == payload / 'linux_install.py', 'local-listing-scope')
        owned_file(payload / 'linux_install.py', 1024 * 1024, 0o700)
        require(sha(owned_file(payload / 'kareero-listing-host', BINARY_LIMIT, 0o700)) == digest, 'local-listing-scope')
        record = workspace / 'listing-host-install.json'
        files = {
            'executable': workspace / 'native-messaging/kareero-listing-host',
            'pairing': workspace / 'listing-companion.origin',
            'manifest': config / 'google-chrome/NativeMessagingHosts' / (HOST_NAME + '.json'),
        }
        for file in files.values():
            _check_path_chain(home, file.parent)
        competing = (
            config / 'chromium/NativeMessagingHosts' / (HOST_NAME + '.json'),
            config / 'microsoft-edge/NativeMessagingHosts' / (HOST_NAME + '.json'),
            home / '.mozilla/native-messaging-hosts' / (HOST_NAME + '.json'),
            Path('/etc/opt/chrome/native-messaging-hosts') / (HOST_NAME + '.json'),
        )
        require(all(absent(path) for path in competing), 'local-listing-preexisting')
        return manager, record, files, (home, workspace, config)
    except CheckFailure as failed:
        if failed.reason in LOCAL_FAILURES:
            raise
        raise CheckFailure('local-listing-scope') from None
    except (OSError, RuntimeError):
        raise CheckFailure('local-listing-scope') from None


def _unstaged(paths):
    for directory in {path.parent for path in paths}:
        if absent(directory):
            continue
        private_directory(directory)
        prefixes = tuple('.' + path.name + '.install-' for path in paths if path.parent == directory)
        with os.scandir(directory) as members:
            for index, member in enumerate(members):
                if index >= 256 or member.name.startswith(prefixes):
                    return False
    return True


def _ident(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_nlink, info.st_size,
            info.st_mtime_ns, info.st_ctime_ns)


def _directories(paths):
    for path in paths:
        private_directory(path)
    return tuple((info.st_dev, info.st_ino, info.st_mode, info.st_uid)
                 for info in (path.lstat() for path in paths))


def _read_bound(path, limit, mode):
    before = path.lstat()
    raw = owned_file(path, limit, mode)
    require(_ident(before) == _ident(path.lstat()), 'local-listing-registration')
    return raw, _ident(before)


def verify_registration(record, files, digest):
    """Bind the manager's ordinary record to its exact four owned objects."""
    reason = 'local-listing-registration'
    try:
        raw, record_id = _read_bound(record, 8192, 0o600)
        registered = decode(raw)
        identities = {}
        snapshot = []
        for kind, path in files.items():
            raw_file, ident = _read_bound(path, BINARY_LIMIT if kind == 'executable' else 8192,
                                         0o700 if kind == 'executable' else 0o600)
            fingerprint = sha(raw_file)
            identities[kind] = [*ident[:2], fingerprint]
            snapshot.append((kind, ident, fingerprint))
            if kind == 'executable':
                require(fingerprint == digest, reason)
            elif kind == 'pairing':
                require(raw_file == (ORIGIN + '\n').encode(), reason)
            else:
                require(decode(raw_file) == {
                    'name': HOST_NAME, 'description': 'Review a browser listing in Kareero',
                    'path': str(files['executable']), 'type': 'stdio', 'allowed_origins': [ORIGIN],
                }, reason)
        require(type(registered) is dict and operation_id(registered.get('id'))
                and type(registered.get('version')) is int and registered == {
                    'version': 1, 'id': registered.get('id'), 'browser': 'chrome', 'origin': ORIGIN,
                    'manifestPath': str(files['manifest']), 'files': identities,
                } and record_id == _ident(record.lstat()), reason)
        require(all(_ident(files[kind].lstat()) == ident for kind, ident, _ in snapshot), reason)
        return record_id, sha(raw), tuple(snapshot)
    except (OSError, VerificationError):
        raise CheckFailure(reason) from None


def _exchange(host, request):
    wire = canonical(request)
    require(0 < len(wire) <= 4092, 'local-listing-registration')
    deadline = time.monotonic() + HOST_TIMEOUT
    process = subprocess.Popen([host, ORIGIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL)
    try:
        with closing(process.stdin), closing(process.stdout), selectors.DefaultSelector() as selector:
            process.stdin.write(struct.pack('=I', len(wire)) + wire)
            process.stdin.close()
            selector.register(process.stdout, selectors.EVENT_READ)
            result = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not selector.select(remaining) or time.monotonic() >= deadline:
                    raise VerificationError('receiver deadline')
                block = os.read(process.stdout.fileno(), min(4096, MAX_FRAME + 5 - len(result)))
                if not block:
                    break
                result.extend(block)
                if len(result) > MAX_FRAME + 4:
                    raise VerificationError('receiver frame')
            remaining = deadline - time.monotonic()
            if remaining <= 0 or process.wait(timeout=remaining) != 0 or time.monotonic() >= deadline:
                raise VerificationError('receiver exit')
            return decode_frame(bytes(result))
    finally:
        if process.poll() is None:
            try:
                process.kill()
                process.wait(timeout=3)
            except (OSError, subprocess.SubprocessError):
                failure = VerificationError('receiver teardown')
                failure.cleanup_incomplete = True
                raise failure from None


def _stamp():
    return datetime.now(timezone.utc).isoformat(timespec='milliseconds').replace('+00:00', 'Z')


def _receipt(answer, request, receipt, committed_exchange, kind, outcome, extra=None):
    if type(answer) is not dict or type(answer.get('version')) is not int:
        return False
    expected = {key: request[key] for key in ('version', 'operationId', 'exchangeId', 'payloadSha256')}
    return answer == {
        **expected, 'kind': kind, 'outcome': outcome,
        'commitReceiptId': receipt, 'committedExchangeId': committed_exchange, **(extra or {}),
    }


def _deliver(host, recheck):
    reason = 'local-listing-submit'
    try:
        stamp = _stamp()
        payload = capture(stamp)
        digest = sha(canonical(payload))
        operation, sent, checked = (str(uuid.uuid4()) for _ in range(3))
        require(all(operation_id(item) for item in (operation, sent, checked))
                and len({operation, sent, checked}) == 3, reason)
        same = {'version': 1, 'operationId': operation, 'payloadSha256': digest}
        submit = {**same, 'kind': 'SUBMIT', 'exchangeId': sent, 'payload': payload}
        recheck()
        answer = _exchange(host, submit)
        receipt = answer.get('commitReceiptId') if type(answer) is dict else None
        require(operation_id(receipt) and receipt not in (operation, sent, checked)
                and _receipt(answer, submit, receipt, sent, 'SUBMIT_RESULT', 'COMMITTED'), reason)

        reason = 'local-listing-status'
        status = {**same, 'kind': 'STATUS', 'exchangeId': checked}
        recheck()
        answer = _exchange(host, status)
        slot = answer.get('currentSlot') if type(answer) is dict else None
        require(type(slot) is dict and set(slot) == {'state', 'checkedAt'} and slot['state'] == 'MATCHING_CURRENT'
                and instant(slot['checkedAt']) >= instant(stamp)
                and _receipt(answer, status, receipt, sent, 'STATUS_RESULT', 'RECORDED_FOR_THIS_SEND',
                             {'currentSlot': slot}), reason)
        recheck()
        return LocalDelivery(stamp, operation, sent, checked, receipt, digest)
    except (OSError, VerificationError, subprocess.SubprocessError) as failed:
        failure = CheckFailure(reason)
        if getattr(failed, 'cleanup_incomplete', False):
            failure.cleanup_incomplete = True
        raise failure from None


@contextmanager
def paired_local(home, workspace, digest):
    """Create and remove only a freshly owned registration around one delivery."""
    manager, record, files, protected_dirs = _scope(home, workspace, digest)
    known = (record, *files.values())
    try:
        require(all(absent(path) for path in known) and _unstaged(known) and no_inbox(workspace),
                'local-listing-preexisting')
        directories = _directories(protected_dirs)
    except (OSError, VerificationError):
        raise CheckFailure('local-listing-scope') from None
    original = None
    pairing_started = False
    active = False
    spent = False
    first = None

    def current():
        require(_scope(home, workspace, digest) == (manager, record, files, protected_dirs)
                and _directories(protected_dirs) == directories and _unstaged(known), 'local-listing-registration')
        for path in known:
            _check_path_chain(home, path.parent)
        verified = verify_registration(record, files, digest)
        require(original is None or verified == original, 'local-listing-registration')
        return verified

    def send():
        nonlocal spent
        require(active and not spent, 'local-listing-send-spent')
        spent = True
        require(no_inbox(workspace), 'local-listing-preexisting')
        return _deliver(files['executable'], current)

    try:
        pairing_started = True
        try:
            command([manager, 'pair', '--browser', 'chrome', '--extension-origin', ORIGIN])
            original = current()
            require(no_inbox(workspace), 'local-listing-preexisting')
        except (OSError, VerificationError, subprocess.SubprocessError):
            raise CheckFailure('local-listing-registration') from None
        except CheckFailure as failed:
            if failed.reason in LOCAL_FAILURES:
                raise
            raise CheckFailure('local-listing-registration') from None
        active = True
        yield send
    except BaseException as failed:
        first = failed
        raise
    finally:
        active = False
        if pairing_started:
            try:
                if original is not None or not all(absent(path) for path in known):
                    # On partial setup, only a fully proven registration can be unpaired.
                    current()
                    command([manager, 'unpair', '--browser', 'chrome'])
                require(_scope(home, workspace, digest) == (manager, record, files, protected_dirs)
                        and _directories(protected_dirs) == directories
                        and _unstaged(known) and all(absent(path) for path in known), 'local-listing-cleanup')
            except (CheckFailure, OSError, VerificationError, subprocess.SubprocessError):
                if first is None:
                    failure = CheckFailure('local-listing-cleanup')
                    failure.cleanup_incomplete = True
                    raise failure from None
                first.cleanup_incomplete = True


def _goals(workspace):
    private_directory(workspace)
    actual = retained_goals(workspace, GOAL, OTHER_GOAL)
    require(all(row[2] is None for row in actual), 'local-listing-records')
    return actual


def _retained(db, delivery, goal):
    reason = 'local-listing-records'
    header(db, 1263095384, (1,))
    payload = canonical(capture(delivery.stamp))
    ids = (delivery.operation_id, delivery.submit_exchange_id, delivery.status_exchange_id, delivery.receipt_id)
    require(all(operation_id(value) for value in ids) and len(set(ids)) == 4
            and delivery.payload_sha256 == sha(payload), reason)
    require(rows(db, "SELECT type,name FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name", 4)
            == [('index', 'one_pending'), ('table', 'exchanges'), ('table', 'listings'), ('table', 'operations')],
            reason)
    operations = rows(db, 'SELECT origin,operation,digest,first_seen,retry_exchange,committed_exchange,receipt FROM operations', 1)
    require(len(operations) == 1, reason)
    first_seen = operations[0][3]
    require(type(first_seen) is int and first_seen > 0 and operations == [
        (ORIGIN, delivery.operation_id, delivery.payload_sha256, first_seen, None,
         delivery.submit_exchange_id, delivery.receipt_id),
    ], reason)
    exchanges = rows(db, 'SELECT exchange,origin,operation,kind FROM exchanges ORDER BY exchange', 2)
    require(exchanges == sorted([
        (delivery.submit_exchange_id, ORIGIN, delivery.operation_id, 'SUBMIT'),
        (delivery.status_exchange_id, ORIGIN, delivery.operation_id, 'STATUS'),
    ]), reason)
    require(rows(db, 'SELECT receipt,payload,goal_id FROM listings', 1) == [(delivery.receipt_id, payload, goal)], reason)
    return ObservedListing(delivery.receipt_id, sha(canonical([operations, exchanges])))


def protected_application_state(workspace):
    """Compare the exact closed effect stores, including present-but-empty stores."""
    reason = 'local-listing-protected-drift'
    try:
        witness = _directories((workspace,))
        protected = []
        for name in EFFECT_STORES:
            empty_optional_store(workspace, name)
            path = workspace / name
            if absent(path):
                protected.append((name, None))
            else:
                before = _ident(path.lstat())
                raw = owned_file(path, MAX_DATABASE, 0o600)
                require(_ident(path.lstat()) == before, reason)
                protected.append((name, (before, sha(raw))))
            require(all(absent(workspace / (name + suffix)) for suffix in ('-wal', '-shm', '-journal')), reason)
        require(_directories((workspace,)) == witness and absent(workspace / 'application-history-recovery')
                and absent(workspace / 'application-exports'), reason)
        return tuple(protected)
    except (OSError, VerificationError):
        raise CheckFailure(reason) from None


def verify_local_closed(workspace, goals=None, delivery=None, *, linked=False, expected=None):
    """Read only cold snapshots and bind the sole allowed ownership change."""
    reason = 'local-listing-records'
    try:
        require(type(linked) is bool and
                ((delivery is None and not linked and expected is None)
                 or (type(delivery) is LocalDelivery and goals is not None
                     and (not linked or type(expected) is ObservedListing))), reason)
        workspace_before = _directories((workspace,))
        actual = _goals(workspace)
        require(goals is None or goals == actual, reason)
        require(absent(workspace / 'application-history-recovery') and absent(workspace / 'application-exports'), reason)
        for store in EFFECT_STORES:
            empty_optional_store(workspace, store)
        if delivery is None:
            require(no_inbox(workspace), reason)
            observed = None
        else:
            with cold_db(workspace, INBOX) as db:
                observed = _retained(db, delivery, actual[0][0] if linked else None)
        require(_goals(workspace) == actual and _directories((workspace,)) == workspace_before, reason)
        require(expected is None or observed == expected, 'local-listing-record-drift')
        return actual, observed
    except (OSError, VerificationError):
        raise CheckFailure(reason) from None
