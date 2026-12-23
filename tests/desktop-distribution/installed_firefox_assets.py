#!/usr/bin/env python3
"""Bind the reviewed Firefox package, the native executables and the fixture."""

import configparser
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import datetime
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import zipfile
import zlib

from installed_inbox_check import CheckFailure, bound_file, bounded_bytes, exact_hex, file_identity, require, sha
from linux_package_smoke import git


# Revisit these together when the reviewed companion revision changes.
REVIEWED = {
    'extensionRevision': 'ecac59e0ff92a88ddde30b94bdc04d70b9c086da',
    'extensionTree': 'aa3ed3622e68e748626022d592158ee7bdcf3c26',
    'xpiContentsSha256': 'c78d3bfba5af8ecc3254d6dfa857532d02e83473dccab7cce91dccb7b3a75814',
    'xpiSourceSha256': '5a42f28ccc0239bdabef2a1fdbb9f18daec5000a2f3923bbf227f7a89773b28a',
    'fixtureSha256': '994ba8925cbd3b64d8c1a32304b0c4acdea0319e3744a395edd473ee933cffff',
    'fixtureListingSha256': '68875238e1f549e3bd0a0e79288e827b352980e3941c384170c74c17f589beef',
}
REPOSITORY = 'https://github.com/Ejupi-Labs/kareero-browser-extension'
XPI = 'kareero-firefox-paired.xpi'
FIXTURE = 'tools/serve-listing-preview.mjs'
LISTING = 'src/listing.mjs'
PACKAGE_MEMBERS = {
    'manifest.json', 'popup.html', 'popup.css', 'popup.mjs', 'listing.mjs',
    'listing-delivery-client.mjs', 'listing-delivery-protocol.mjs', 'listing-delivery-background.mjs',
    'firefox-listing-background.mjs', 'firefox-transfer-permission.mjs', 'icons/kareero-16.png',
    'icons/kareero-32.png', 'icons/kareero-48.png', 'icons/NOTICE.md', 'LICENSE', 'SOURCE.json',
}
RUNTIME_DIGESTS = {'xpiSha256', 'firefoxSha256', 'firefoxApplicationSha256', 'nodeSha256'}
ASSET_KEYS = REVIEWED.keys() | RUNTIME_DIGESTS | {'firefoxVersion', 'firefoxBuildId'}
MAX_XPI = 16 * 1024 * 1024
MAX_XPI_MEMBER = 8 * 1024 * 1024
MAX_XPI_EXPANDED = 32 * 1024 * 1024
MAX_EXECUTABLE = 256 * 1024 * 1024
MAX_METADATA = 128 * 1024
REASON = 'firefox-assets'
PRELAUNCH_FAILURES = {REASON, *(REASON + '-' + phase for phase in ('source', 'fixture', 'xpi', 'node', 'program', 'metadata'))}
STOCK_ENTRY = Path('/usr/bin/firefox')
STOCK_DIRECTORY = Path('/usr/lib/firefox')


@contextmanager
def asset_phase(name):
    try:
        yield
    except CheckFailure as failure:
        if failure.reason in PRELAUNCH_FAILURES - {REASON}:
            raise
        raise CheckFailure(REASON + '-' + name) from None
    except (OSError, ValueError, KeyError, TypeError, configparser.Error, zipfile.BadZipFile,
            RuntimeError, EOFError, zlib.error, subprocess.SubprocessError):
        raise CheckFailure(REASON + '-' + name) from None


def unique(pairs):
    values = {}
    for key, value in pairs:
        require(key not in values, REASON)
        values[key] = value
    return values


def load_json(raw):
    return json.loads(raw, object_pairs_hook=unique)


def valid_version(version):
    return (type(version) is str and re.fullmatch(r'[1-9][0-9]{2,3}\.[0-9]{1,3}(?:\.[0-9]{1,3})?', version)
            is not None and int(version.split('.')[0]) >= 153)


def valid_build(build):
    if type(build) is not str or re.fullmatch(r'[0-9]{14}', build) is None:
        return False
    try:
        return datetime.strptime(build, '%Y%m%d%H%M%S').strftime('%Y%m%d%H%M%S') == build
    except ValueError:
        return False


def parse_assets(text):
    try:
        require(type(text) is str and 0 < len(text) <= 4096, REASON)
        result = load_json(text)
        require(type(result) is dict and result.keys() == ASSET_KEYS, REASON)
        require(all(result[key] == expected for key, expected in REVIEWED.items()), REASON)
        require(all(exact_hex(result[key], 64) for key in RUNTIME_DIGESTS), REASON)
        require(valid_version(result['firefoxVersion']) and valid_build(result['firefoxBuildId']), REASON)
        return result
    except (ValueError, KeyError, TypeError, RecursionError):
        raise CheckFailure(REASON) from None


def checked_source(checkout):
    require(checkout.is_absolute() and checkout.resolve(strict=True) == checkout, REASON)
    revision = REVIEWED['extensionRevision']
    require(git(checkout, 'rev-parse', '--show-toplevel').decode().strip() == str(checkout)
            and git(checkout, 'rev-parse', 'HEAD').decode().strip() == revision
            and git(checkout, 'rev-parse', revision + '^{tree}').decode().strip() == REVIEWED['extensionTree']
            and not git(checkout, 'status', '--porcelain', '--untracked-files=all')
            and all(line.startswith('H ') for line in git(checkout, 'ls-files', '-v').decode().splitlines()), REASON)


def checked_fixture(root):
    for name, pin in ((FIXTURE, 'fixtureSha256'), (LISTING, 'fixtureListingSha256')):
        path = root / name
        require(path.resolve(strict=True) == path and sha(bounded_bytes(path, MAX_METADATA)) == REVIEWED[pin], REASON)


def archive_members(raw):
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        entries = archive.infolist()
        require(len(entries) == len(PACKAGE_MEMBERS) and {entry.filename for entry in entries} == PACKAGE_MEMBERS,
                REASON)
        require(sum(entry.file_size for entry in entries) <= MAX_XPI_EXPANDED, REASON)
        data = {}
        for entry in entries:
            name = entry.filename
            mode = entry.external_attr >> 16
            require(name == entry.orig_filename and not entry.is_dir() and not entry.flag_bits & 1
                    and stat.S_IFMT(mode) in (0, stat.S_IFREG) and 0 < entry.file_size <= MAX_XPI_MEMBER, REASON)
            payload = archive.read(entry)
            require(len(payload) == entry.file_size and name not in data, REASON)
            data[name] = payload
    return data


def content_digest(members):
    contents = hashlib.sha256()
    for name in sorted(members):
        contents.update(name.encode('utf-8') + b'\0' + hashlib.sha256(members[name]).digest())
    return contents.hexdigest()


def check_source_manifest(members):
    source = load_json(members['SOURCE.json'])
    require(type(source) is dict and type(source.get('formatVersion')) is int and source['formatVersion'] == 1
            and source.get('repository') == REPOSITORY and source.get('target') == 'firefox-paired', REASON)
    records = source['members']
    require(type(records) is dict and records.keys() == members.keys() - {'SOURCE.json'}, REASON)
    require(all(type(record) is dict and record.get('sha256') == sha(members[name])
                for name, record in records.items()), REASON)
    manifest = load_json(members['manifest.json'])
    gecko = manifest['browser_specific_settings']['gecko']
    require(type(manifest['manifest_version']) is int and manifest['manifest_version'] == 3
            and manifest['name'] == 'Kareero Listing Inbox' and manifest['optional_permissions'] == ['nativeMessaging']
            and gecko['id'] == 'listing-inbox@kareero.org' and gecko['strict_min_version'] == '153.0'
            and gecko['data_collection_permissions'] == {'required': ['none'],
                                                        'optional': ['browsingActivity', 'websiteContent']}, REASON)


def checked_xpi(path):
    path = path.resolve(strict=True)
    raw = bounded_bytes(path, MAX_XPI)
    members = archive_members(raw)
    require(content_digest(members) == REVIEWED['xpiContentsSha256']
            and sha(members['SOURCE.json']) == REVIEWED['xpiSourceSha256'], REASON)
    check_source_manifest(members)
    return sha(raw)


def checked_elf(path):
    require(path.is_absolute() and os.access(path, os.X_OK), REASON)
    digest = hashlib.sha256()
    with bound_file(path, MAX_EXECUTABLE) as (stream, info):
        header = stream.read(20)
        require(len(header) == 20 and header[:7] == b'\x7fELF\x02\x01\x01'
                and int.from_bytes(header[16:18], 'little') in (2, 3)
                and int.from_bytes(header[18:20], 'little') == 62, REASON)
        digest.update(header)
        count = len(header)
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            count += len(block)
            require(count <= info.st_size, REASON)
            digest.update(block)
        require(count == info.st_size, REASON)
    return digest.hexdigest()


def rooted_file(path, mode=None):
    require(path.is_absolute() and path.resolve(strict=True) == path, REASON)
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
            and (mode is None or stat.S_IMODE(info.st_mode) == mode), REASON)
    return path


def rooted_directory(path):
    info = path.lstat()
    require(path.is_absolute() and path.resolve(strict=True) == path and stat.S_ISDIR(info.st_mode)
            and info.st_uid == 0 and not info.st_mode & 0o022, REASON)


def build_metadata(raw):
    parser = configparser.ConfigParser(interpolation=None, strict=True)
    parser.read_string(raw.decode('utf-8'))
    app = parser['App']
    version, build = app['Version'], app['BuildID']
    require(app['Name'] == 'Firefox' and app['Vendor'] == 'Mozilla'
            and app['ID'] == '{ec8030f7-c20a-464f-9b0e-13a3a9e97384}'
            and valid_version(version) and valid_build(build), REASON)
    return {'firefoxVersion': version, 'firefoxBuildId': build, 'firefoxApplicationSha256': sha(raw)}


def browser_environment(firefox):
    require(firefox.is_absolute() and not {'snap', 'snapd', 'flatpak'} & set(firefox.parts), REASON)
    require(not any(os.environ.get(key) for key in ('SNAP', 'SNAP_NAME', 'FLATPAK_ID'))
            and os.environ.get('GTK_USE_PORTAL', '0') in ('', '0')
            and not any(os.environ.get(key) for key in ('MOZ_DISABLE_CONTENT_SANDBOX', 'MOZ_DISABLE_RDD_SANDBOX',
                                                         'MOZ_DISABLE_SOCKET_PROCESS_SANDBOX', 'MOZ_DISABLE_GPU_SANDBOX')),
            REASON)


@dataclass(frozen=True)
class StockPackage:
    version: str
    members: set
    checksums: dict


def package_version(value):
    match = re.fullmatch(r'(?:[0-9]+:)?([1-9][0-9]{2,3}\.[0-9]{1,3}(?:\.[0-9]{1,3})?)(?:[+~-][0-9A-Za-z.+~:-]+)?', value)
    require(match is not None and valid_version(match.group(1)), 'firefox-assets-program')
    return match.group(1)


def dpkg_query(*args):
    result = subprocess.run(['/usr/bin/dpkg-query', *args], capture_output=True, check=True, timeout=10,
                            env={'PATH': '/usr/bin:/bin', 'LANG': 'C', 'LC_ALL': 'C'})
    require(0 < len(result.stdout) <= MAX_METADATA, REASON)
    return result.stdout.decode('utf-8')


def package_proof():
    status = dpkg_query('-W', '-f=${binary:Package}\t${Architecture}\t${db:Status-Status}\t${Version}\n', 'firefox')
    parts = status.rstrip('\n').split('\t')
    require(len(parts) == 4 and parts[0] in ('firefox', 'firefox:amd64') and parts[1:3] == ['amd64', 'installed'], REASON)
    version = package_version(parts[3])
    members = {Path(path) for path in dpkg_query('-L', parts[0]).splitlines()}
    manifest = Path('/var/lib/dpkg/info') / (parts[0] + '.md5sums')
    for directory in manifest.parents:
        rooted_directory(directory)
    checksums = {}
    for line in bounded_bytes(rooted_file(manifest), MAX_METADATA).decode('utf-8').splitlines():
        match = re.fullmatch(r'([a-f0-9]{32})  (\S.*)', line)
        require(match is not None, REASON)
        relative = Path(match.group(2))
        require(not relative.is_absolute() and '..' not in relative.parts, REASON)
        path = Path('/') / relative
        require(path not in checksums, REASON)
        checksums[path] = match.group(1)
    return StockPackage(version, members, checksums)


def stock_paths():
    return {STOCK_ENTRY, *(STOCK_DIRECTORY / name for name in ('firefox', 'firefox-bin', 'firefox.sh'))}


def stock_terminal(path, package):
    # A launcher alias may only lead through known, package-owned locations.
    for _ in range(len(stock_paths())):
        require(path in stock_paths() and path in package.members, REASON)
        for directory in path.parents:
            rooted_directory(directory)
        info = path.lstat()
        if not stat.S_ISLNK(info.st_mode):
            require(os.access(path, os.X_OK), REASON)
            return rooted_file(path)
        require(info.st_uid == 0, REASON)
        link = Path(os.readlink(path))
        path = Path(os.path.normpath(path.parent / link))
    raise CheckFailure(REASON)


def package_bytes(path, package, limit):
    require(path in package.members and path in package.checksums, REASON)
    data = bounded_bytes(rooted_file(path), limit)
    require(hashlib.md5(data, usedforsecurity=False).hexdigest() == package.checksums[path], REASON)
    return data


def packaged_elf(path, package):
    images = {STOCK_DIRECTORY / 'firefox', STOCK_DIRECTORY / 'firefox-bin'}
    require(path in images and path in package.members and path in package.checksums and os.access(path, os.X_OK), REASON)
    info = rooted_file(path).lstat()
    alias = None
    if info.st_nlink == 2:
        # Mozilla's two fixed installed image names may be the same inode.
        # Both package entries and their checksums must identify precisely these two links.
        alias = next(iter(images - {path}))
        require(alias in package.members and package.checksums.get(alias) == package.checksums[path]
                and file_identity(rooted_file(alias).lstat()) == file_identity(info), REASON)
    else:
        require(info.st_nlink == 1, REASON)
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        require(file_identity(info) == file_identity(os.fstat(stream.fileno())) and 20 <= info.st_size <= MAX_EXECUTABLE, REASON)
        header = stream.read(20)
        require(len(header) == 20 and header[:7] == b'\x7fELF\x02\x01\x01'
                and int.from_bytes(header[16:18], 'little') in (2, 3)
                and int.from_bytes(header[18:20], 'little') == 62, REASON)
        sha_digest = hashlib.sha256(header)
        md5_digest = hashlib.md5(header, usedforsecurity=False)
        count = len(header)
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            count += len(block)
            require(count <= info.st_size, REASON)
            sha_digest.update(block)
            md5_digest.update(block)
        require(count == info.st_size and md5_digest.hexdigest() == package.checksums[path]
                and file_identity(info) == file_identity(os.fstat(stream.fileno())) == file_identity(path.lstat())
                and (alias is None or file_identity(alias.lstat()) == file_identity(info)), REASON)
    return sha_digest.hexdigest()


def elf_prefix(path):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        return stream.read(4) == b'\x7fELF'


def stock_image(entry, package):
    terminal = stock_terminal(entry, package)
    image = stock_terminal(STOCK_DIRECTORY / 'firefox', package)
    if not elf_prefix(image):
        require(package_bytes(image, package, MAX_METADATA).startswith(b'#!'), REASON)
        image = stock_terminal(STOCK_DIRECTORY / 'firefox-bin', package)
    if terminal != image and not os.path.samefile(terminal, image):
        require(terminal in stock_paths() - {STOCK_DIRECTORY / 'firefox-bin'}
                and package_bytes(terminal, package, MAX_METADATA).startswith(b'#!'), REASON)
    return image, packaged_elf(image, package)


def measured_firefox(firefox, allow_launcher=False):
    package = None
    with asset_phase('program'):
        browser_environment(firefox)
        for directory in firefox.parents:
            rooted_directory(directory)
        image = firefox.resolve(strict=True)
        browser_environment(image)
        if firefox in stock_paths() or image in stock_paths():
            require(firefox in stock_paths() or (elf_prefix(rooted_file(image)) and firefox.lstat().st_uid == 0), REASON)
            package = package_proof()
            image, executable = stock_image(firefox if firefox in stock_paths() else image, package)
        else:
            require(image.name == 'firefox', REASON)
            for directory in image.parents:
                rooted_directory(directory)
            executable = checked_elf(rooted_file(image))
        require(allow_launcher or firefox == image, REASON)
    with asset_phase('metadata'):
        application = image.parent / 'application.ini'
        metadata = build_metadata(package_bytes(application, package, MAX_METADATA) if package else
                                  bounded_bytes(rooted_file(application), MAX_METADATA))
        require(package is None or metadata['firefoxVersion'] == package.version, REASON)
    return image, {'firefoxSha256': executable, **metadata}


def resolve_firefox(firefox):
    return measured_firefox(firefox, allow_launcher=True)[0]


def checked_firefox(firefox):
    return measured_firefox(firefox)[1]


def checked_node(node):
    require(node.is_absolute(), REASON)
    image = node.resolve(strict=True)
    require(image.name in ('node', 'nodejs'), REASON)
    return checked_elf(image)


def collect_assets(checkout, xpi, node, firefox):
    require(all(path.is_absolute() for path in (checkout, xpi, node, firefox)) and xpi.name == XPI, REASON)
    with asset_phase('source'):
        checked_source(checkout)
    with asset_phase('fixture'):
        checked_fixture(checkout)
    with asset_phase('xpi'):
        xpi_sha = checked_xpi(xpi)
    with asset_phase('node'):
        node_sha = checked_node(node)
    with asset_phase('program'):
        measured = checked_firefox(firefox)
    pins = {**REVIEWED, 'xpiSha256': xpi_sha, 'nodeSha256': node_sha, **measured}
    return parse_assets(json.dumps(pins))


def verify_staged(stage, firefox, pins):
    """Rebind the copied inputs in the ordinary account before any product launch."""
    try:
        pins = parse_assets(json.dumps(pins))
        for directory in (stage, stage / 'src', stage / 'tools'):
            rooted_directory(directory)
        for name in (XPI, FIXTURE, LISTING):
            rooted_file(stage / name, 0o440)
        node = rooted_file(stage / 'node', 0o550)
        checked_fixture(stage)
        require(checked_xpi(stage / XPI) == pins['xpiSha256'] and checked_node(node) == pins['nodeSha256'], REASON)
        require(all(pins[key] == value for key, value in checked_firefox(firefox).items()), REASON)
    except (CheckFailure, OSError, ValueError, KeyError, TypeError, configparser.Error, zipfile.BadZipFile,
            RuntimeError, EOFError, zlib.error):
        raise CheckFailure(REASON) from None


def main(argv):
    try:
        if len(argv) == 2 and argv[0] == 'resolve-firefox':
            print(resolve_firefox(Path(argv[1])))
            return 0
        require(len(argv) == 4, REASON)
        pins = collect_assets(*(Path(argument) for argument in argv))
        print(json.dumps(pins, sort_keys=True, separators=(',', ':')))
        return 0
    except CheckFailure as failure:
        print(failure.reason if failure.reason in PRELAUNCH_FAILURES else REASON, file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError, TypeError, configparser.Error, zipfile.BadZipFile,
            RuntimeError, EOFError, zlib.error, subprocess.SubprocessError):
        print(REASON, file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main(sys.argv[1:]))
