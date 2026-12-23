#!/usr/bin/env python3
"""Bind the reviewed Firefox package, the native executables and the fixture."""

import configparser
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

from installed_inbox_check import CheckFailure, bound_file, bounded_bytes, exact_hex, require, sha
from linux_package_smoke import git


# Revisit these together when the reviewed companion revision changes.
REVIEWED = {
    'extensionRevision': 'f498a126313dd1b82cc4f1e0877e3a73e3f29736',
    'extensionTree': '9e745633a9f5533ea22240c79a3768f2cc50bf2f',
    'xpiContentsSha256': 'e025aaf39806c4e9817bfb01aa2bd3d92a3a6f7ab52ab5cfab4fe7284c242c4f',
    'xpiSourceSha256': '4c602651b515cd23f6352b5c8bd6e190c2bf71c79eec0c2cc49e87c928d3e8a8',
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
    checked_fixture(checkout)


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


def checked_firefox(firefox):
    require(firefox.is_absolute(), REASON)
    image = firefox.resolve(strict=True)
    require(image.name == 'firefox' and not {'snap', 'snapd', 'flatpak'} & set(image.parts), REASON)
    require(not any(os.environ.get(key) for key in ('SNAP', 'SNAP_NAME', 'FLATPAK_ID'))
            and os.environ.get('GTK_USE_PORTAL', '0') in ('', '0')
            and not any(os.environ.get(key) for key in ('MOZ_DISABLE_CONTENT_SANDBOX', 'MOZ_DISABLE_RDD_SANDBOX',
                                                         'MOZ_DISABLE_SOCKET_PROCESS_SANDBOX', 'MOZ_DISABLE_GPU_SANDBOX')),
            REASON)
    for directory in image.parents:
        rooted_directory(directory)
    executable = checked_elf(rooted_file(image))
    metadata = build_metadata(bounded_bytes(rooted_file(image.parent / 'application.ini'), MAX_METADATA))
    return {'firefoxSha256': executable, **metadata}


def checked_node(node):
    require(node.is_absolute(), REASON)
    image = node.resolve(strict=True)
    require(image.name in ('node', 'nodejs'), REASON)
    return checked_elf(image)


def collect_assets(checkout, xpi, node, firefox):
    require(all(path.is_absolute() for path in (checkout, xpi, node, firefox)) and xpi.name == XPI, REASON)
    checked_source(checkout)
    pins = {**REVIEWED, 'xpiSha256': checked_xpi(xpi), 'nodeSha256': checked_node(node),
            **checked_firefox(firefox)}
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
        require(len(argv) == 4, REASON)
        pins = collect_assets(*(Path(argument) for argument in argv))
        print(json.dumps(pins, sort_keys=True, separators=(',', ':')))
        return 0
    except (CheckFailure, OSError, ValueError, KeyError, TypeError, configparser.Error, zipfile.BadZipFile,
            RuntimeError, EOFError, zlib.error, subprocess.SubprocessError):
        print(REASON, file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main(sys.argv[1:]))
