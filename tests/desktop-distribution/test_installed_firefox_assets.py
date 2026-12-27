"""Synthetic refusal controls for the installed Firefox input identities."""

import copy
import hashlib
import io
from itertools import product
import json
import os
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile

import installed_firefox_assets as assets
from installed_inbox_check import CheckFailure


# Reject both earlier companions and any mix of source and package identities.
PAIRED_PINS = (
    ("extensionRevision", "f29029f66b5759607118e8c46eedb8758c67cca4",
     "404e88f8a337a01f96660f40023ce29679185070",
     "3ccdd54e631a89442c4601f999b59ea28ff693dc"),
    ("extensionTree", "5763f4b00ac4c2bfe9316fac82afe8064181459a",
     "88d3969e03661c763cf335928b0911155a9c3929",
     "6ab963d9530c9f3ca3464a1cf261f7f8958109c4"),
    ("xpiContentsSha256", "25c1bc86c9b0bc1c976ebe7e56623e964b2aa017f23998d6380e466b9b88a38f",
     "a83550dc86693e53a7a22772fe67b593ac292a5a4bfca26e3be74c8f35c3c961",
     "09fbaeea6ff104139c113dd1a0cd12ada91053a9e7293220cb7c5d7adf7d5f01"),
    ("xpiSourceSha256", "c9783f458d9dfb458fe3cd8bf0c170bd352d8221374dd4e15eaa9911a5e2d1ca",
     "d76d4df468af0afec6208210eeac2cacedca3abef9c023341f46b3a01e962dcb",
     "9b32584f4a9d3755095dc53282aaeaa5a31212b4406a1cdb4cd68567e3d68261"),
)
PAIRED_MEMBERS = {
    "manifest.json", "popup.html", "popup.css", "popup.mjs", "listing.mjs",
    "listing-delivery-client.mjs", "listing-delivery-protocol.mjs", "listing-delivery-background.mjs",
    "firefox-listing-background.mjs", "firefox-transfer-permission.mjs",
    "icons/kareero-16.png", "icons/kareero-32.png", "icons/kareero-48.png", "icons/NOTICE.md",
    "LICENSE", "SOURCE.json",
}


def expected_pins():
    return {**assets.REVIEWED, 'firefoxVersion': '162.0', 'firefoxBuildId': '20261215000000',
            **{name: 'b' * 64 for name in assets.RUNTIME_DIGESTS}}


def native_metadata(version='162.0', build='20261215000000', app_id='{ec8030f7-c20a-464f-9b0e-13a3a9e97384}'):
    return (f'[App]\nName=Firefox\nVendor=Mozilla\nVersion={version}\nBuildID={build}\nID={app_id}\n').encode()


def synthetic_archive(entries):
    stream = io.BytesIO()
    with warnings.catch_warnings():
        warnings.simplefilter('ignore', UserWarning)
        with zipfile.ZipFile(stream, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
            for name, value in entries:
                archive.writestr(name, value)
    return stream.getvalue()


class FirefoxAssetControls(unittest.TestCase):
    def failure(self):
        return self.assertRaisesRegex(CheckFailure, '^firefox-assets$')

    def test_reviewed_paired_companion_moves_all_pins_together_and_keeps_fixture_and_members(self):
        current = {key: value for key, _, _, value in PAIRED_PINS}
        unchanged = {
            "fixtureSha256": "994ba8925cbd3b64d8c1a32304b0c4acdea0319e3744a395edd473ee933cffff",
            "fixtureListingSha256": "68875238e1f549e3bd0a0e79288e827b352980e3941c384170c74c17f589beef",
        }
        self.assertEqual(assets.REVIEWED, current | unchanged)
        self.assertEqual(assets.PACKAGE_MEMBERS, PAIRED_MEMBERS)
        pins = expected_pins() | current
        self.assertEqual(assets.parse_assets(json.dumps(pins)), pins)
        names = [entry[0] for entry in PAIRED_PINS]
        for values in product(*(entry[1:] for entry in PAIRED_PINS)):
            proposed = dict(zip(names, values, strict=True))
            if proposed == current:
                continue
            with self.subTest(proposed=proposed), self.failure():
                assets.parse_assets(json.dumps(pins | proposed))

    def test_identity_schema_refuses_other_companions_extra_metadata_and_duplicate_keys(self):
        pins = expected_pins()
        self.assertEqual(assets.parse_assets(json.dumps(pins)), pins)
        for key in assets.REVIEWED:
            with self.subTest(key=key), self.failure():
                assets.parse_assets(json.dumps(pins | {key: 'e' * len(pins[key])}))
        for changes in ({'firefoxVersion': '152.9.9'}, {'firefoxVersion': '162.0a1'}, {'firefoxVersion': '163'},
                        {'firefoxBuildId': '20260230000000'}, {'nodeSha256': 'x' * 64}, {'xpiSha256': True},
                        {'profilePath': '/synthetic/demo'}, {'firefoxApplicationSha256': 'B' * 64}):
            with self.subTest(changes=changes), self.failure():
                assets.parse_assets(json.dumps(pins | changes))
        clone = copy.copy(pins)
        del clone['firefoxBuildId']
        with self.failure():
            assets.parse_assets(json.dumps(clone))
        with self.failure():
            assets.parse_assets(json.dumps(pins)[:-1] + ', "firefoxVersion": "162.0"}')
        with self.failure():
            assets.parse_assets(' ' * 4097)

    def test_checkout_is_bound_to_commit_tree_and_an_unobscured_clean_index(self):
        with tempfile.TemporaryDirectory() as name:
            checkout = Path(name).resolve()
            replies = [str(checkout).encode(), assets.REVIEWED['extensionRevision'].encode(),
                       assets.REVIEWED['extensionTree'].encode(), b'', b'H LICENSE\nH src/listing.mjs\n']
            with patch.object(assets, 'checked_fixture') as fixture:
                with patch.object(assets, 'git', side_effect=replies):
                    assets.checked_source(checkout)
                fixture.assert_not_called()
                for index, replacement in ((0, b'/other'), (1, b'0' * 40), (2, b'0' * 40),
                                           (3, b' M src/listing.mjs'), (4, b'S src/listing.mjs')):
                    altered = list(replies)
                    altered[index] = replacement
                    with self.subTest(index=index), patch.object(assets, 'git', side_effect=altered), self.failure():
                        assets.checked_source(checkout)

    def test_archive_rejects_duplicate_wrong_empty_oversized_and_symlink_members(self):
        entries = [(name, name.encode()) for name in sorted(assets.PACKAGE_MEMBERS)]
        self.assertEqual(assets.archive_members(synthetic_archive(entries)), dict(entries))
        symbolic = zipfile.ZipInfo(entries[0][0])
        symbolic.create_system = 3
        symbolic.external_attr = (stat.S_IFLNK | 0o777) << 16
        for altered in ([*entries, entries[0]], [('wrong.js', b'x'), *entries[1:]],
                        [(entries[0][0], b''), *entries[1:]], [(symbolic, b'elsewhere'), *entries[1:]]):
            with self.subTest(first=altered[0][0]), self.failure():
                assets.archive_members(synthetic_archive(altered))
        with patch.object(assets, 'MAX_XPI_MEMBER', 1), self.failure():
            assets.archive_members(synthetic_archive(entries))
        with patch.object(assets, 'MAX_XPI_EXPANDED', 1), self.failure():
            assets.archive_members(synthetic_archive(entries))

    def test_uncompressed_digest_binds_names_and_bytes_independently_of_order(self):
        first = hashlib.sha256(b'first').digest()
        second = hashlib.sha256(b'second').digest()
        expected = hashlib.sha256(b'a\0' + first + b'b\0' + second).hexdigest()
        self.assertEqual(assets.content_digest({'b': b'second', 'a': b'first'}), expected)
        for mutated in ({'a': b'second', 'b': b'first'}, {'c': b'first', 'b': b'second'}, {'a': b'first'}):
            self.assertNotEqual(assets.content_digest(mutated), expected)

    def test_archive_requires_the_independently_pinned_content_and_source_manifest(self):
        members = {name: name.encode() for name in PAIRED_MEMBERS - {"SOURCE.json"}}
        members["manifest.json"] = json.dumps({
            "manifest_version": 3, "name": "Kareero Listing Inbox", "optional_permissions": ["nativeMessaging"],
            "browser_specific_settings": {"gecko": {
                "id": "listing-inbox@kareero.org", "strict_min_version": "153.0",
                "data_collection_permissions": {"required": ["none"], "optional": ["browsingActivity", "websiteContent"]},
            }},
        }).encode()
        source = {"formatVersion": 1, "repository": assets.REPOSITORY, "target": "firefox-paired",
                  "members": {name: {"sha256": assets.sha(data)} for name, data in members.items()}}
        members["SOURCE.json"] = json.dumps(source).encode()
        approved = {"xpiContentsSha256": assets.content_digest(members),
                    "xpiSourceSha256": assets.sha(members["SOURCE.json"])}
        with tempfile.TemporaryDirectory() as name:
            xpi = Path(name) / assets.XPI
            payload = synthetic_archive(sorted(members.items()))
            xpi.write_bytes(payload)
            with self.failure():
                assets.checked_xpi(xpi)
            with patch.dict(assets.REVIEWED, approved):
                self.assertEqual(assets.checked_xpi(xpi), assets.sha(payload))
                for changed in (
                        members | {"popup.mjs": b"substituted code"},
                        members | {"SOURCE.json": members["SOURCE.json"] + b"\n"},
                        {key: value for key, value in members.items() if key != "popup.mjs"},
                        members | {"additional.mjs": b"unknown member"}):
                    xpi.write_bytes(synthetic_archive(sorted(changed.items())))
                    with self.failure():
                        assets.checked_xpi(xpi)
            xpi.write_bytes(payload)
            for key, first, previous, _ in PAIRED_PINS[2:]:
                for earlier in (first, previous):
                    with self.subTest(key=key, earlier=earlier), patch.dict(assets.REVIEWED, approved | {key: earlier}), self.failure():
                        assets.checked_xpi(xpi)

    def test_fixture_requires_both_original_files(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            fixture = root / assets.FIXTURE
            module = root / assets.LISTING
            for path, data in ((fixture, b'synthetic fixture'), (module, b'synthetic module')):
                path.parent.mkdir()
                path.write_bytes(data)
            pinned = {'fixtureSha256': assets.sha(fixture.read_bytes()),
                      'fixtureListingSha256': assets.sha(module.read_bytes())}
            with patch.dict(assets.REVIEWED, pinned):
                assets.checked_fixture(root)
                for path in (fixture, module):
                    original = path.read_bytes()
                    path.write_bytes(b'changed source')
                    with self.failure():
                        assets.checked_fixture(root)
                    path.write_bytes(original)

    def test_build_metadata_refuses_old_prerelease_wrong_product_and_invalid_build(self):
        raw = native_metadata()
        self.assertEqual(assets.build_metadata(raw), {'firefoxVersion': '162.0', 'firefoxBuildId': '20261215000000',
                                                       'firefoxApplicationSha256': assets.sha(raw)})
        self.assertEqual(assets.build_metadata(native_metadata('153.0.1'))['firefoxVersion'], '153.0.1')
        for bad in (native_metadata('152.9.1'), native_metadata('153.0b1'), native_metadata(build='20261232000000'),
                    native_metadata(app_id='other'), raw.replace(b'Name=Firefox', b'Name=Other')):
            with self.subTest(metadata=bad), self.failure():
                assets.build_metadata(bad)

    def test_executable_identity_rejects_wrappers_other_architecture_and_symlinks(self):
        with tempfile.TemporaryDirectory() as name:
            executable = Path(name) / 'node'
            header = b'\x7fELF\x02\x01\x01' + b'\0' * 9 + b'\x03\x00\x3e\x00'
            for bad in (b'#!/bin/sh\nexit 0', header[:-2] + b'\xb7\x00', header[:16] + b'\x01\0\x3e\0'):
                executable.write_bytes(bad)
                executable.chmod(0o700)
                with self.failure():
                    assets.checked_elf(executable)
            executable.write_bytes(header)
            self.assertEqual(assets.checked_elf(executable), assets.sha(header))
            link = executable.parent / 'link'
            link.symlink_to(executable)
            with self.assertRaises(OSError):
                assets.checked_elf(link)

    def test_staged_inputs_and_browser_recheck_the_measured_identities(self):
        pins = expected_pins()
        browser_keys = ('firefoxVersion', 'firefoxBuildId', 'firefoxApplicationSha256', 'firefoxSha256')
        measured = {key: pins[key] for key in browser_keys}
        stage, browser = Path('/synthetic/stage'), Path('/synthetic/firefox')
        with patch.object(assets, 'rooted_directory'), patch.object(assets, 'rooted_file', side_effect=lambda path, _: path), \
             patch.object(assets, 'checked_fixture') as fixture, patch.object(assets, 'checked_xpi', return_value=pins['xpiSha256']) as xpi, \
             patch.object(assets, 'checked_node', return_value=pins['nodeSha256']) as node, \
             patch.object(assets, 'checked_firefox', return_value=measured) as firefox:
            assets.verify_staged(stage, browser, pins)
            fixture.assert_called_once_with(stage)
            xpi.assert_called_once_with(stage / assets.XPI)
            node.assert_called_once_with(stage / 'node')
            firefox.assert_called_once_with(browser)
            for key, changed in (('firefoxVersion', '162.0.1'), ('firefoxBuildId', '20261215000001'),
                                 ('firefoxApplicationSha256', 'd' * 64), ('firefoxSha256', 'd' * 64)):
                firefox.return_value = measured | {key: changed}
                with self.subTest(key=key), self.failure():
                    assets.verify_staged(stage, browser, pins)
            firefox.return_value = measured
            node.return_value = 'd' * 64
            with self.failure():
                assets.verify_staged(stage, browser, pins)
            node.return_value = pins['nodeSha256']
            xpi.return_value = 'd' * 64
            with self.failure():
                assets.verify_staged(stage, browser, pins)

    def test_stock_launcher_resolves_only_the_matching_verified_package_files(self):
        header = b'\x7fELF\x02\x01\x01' + b'\0' * 9 + b'\x03\x00\x3e\x00'
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            installation, bin_dir = root / 'lib/firefox', root / 'bin'
            installation.mkdir(parents=True)
            bin_dir.mkdir()
            launcher, image = bin_dir / 'firefox', installation / 'firefox'
            app, alias = installation / 'application.ini', installation / 'firefox-bin'
            for path, data in ((launcher, b'#!/bin/sh\nexec /usr/lib/firefox/firefox "$@"\n'),
                               (image, header), (app, native_metadata())):
                path.write_bytes(data)
                path.chmod(0o700 if path != app else 0o600)

            def proof():
                members = {launcher, image, app}
                if alias.exists():
                    members.add(alias)
                return assets.StockPackage('162.0', members, {path: hashlib.md5(path.read_bytes(), usedforsecurity=False).hexdigest()
                                                              for path in members})

            with patch.object(assets, 'STOCK_DIRECTORY', installation), patch.object(assets, 'STOCK_ENTRY', launcher), \
                 patch.object(assets, 'rooted_directory'), patch.object(assets, 'rooted_file', side_effect=lambda path, mode=None: path), \
                 patch.object(assets, 'package_proof', return_value=proof()) as installed:
                self.assertEqual(assets.resolve_firefox(launcher), image)
                self.assertEqual(assets.checked_firefox(image)['firefoxSha256'], assets.sha(header))
                unrelated = bin_dir / 'unrelated'
                unrelated.write_bytes(launcher.read_bytes())
                unrelated.chmod(0o700)
                with self.assertRaises(CheckFailure):
                    assets.resolve_firefox(unrelated)
                launcher.write_bytes(b'#!/bin/sh\nfalse\n')
                with self.assertRaisesRegex(CheckFailure, '^firefox-assets-program$'):
                    assets.resolve_firefox(launcher)
                launcher.write_bytes(b'#!/bin/sh\nexec /usr/lib/firefox/firefox "$@"\n')
                image.write_bytes(header + b'changed')
                with self.assertRaisesRegex(CheckFailure, '^firefox-assets-program$'):
                    assets.resolve_firefox(launcher)
                image.write_bytes(header)
                app.write_bytes(native_metadata('163.0'))
                with self.assertRaisesRegex(CheckFailure, '^firefox-assets-metadata$'):
                    assets.resolve_firefox(launcher)
                installed.return_value = proof()
                with self.assertRaisesRegex(CheckFailure, '^firefox-assets-metadata$'):
                    assets.resolve_firefox(launcher)
                app.write_bytes(native_metadata())
                os.link(image, alias)
                installed.return_value = proof()
                self.assertEqual(assets.resolve_firefox(launcher), image)
                os.link(image, root / 'unowned-alias')
                with self.assertRaisesRegex(CheckFailure, '^firefox-assets-program$'):
                    assets.resolve_firefox(launcher)

    def test_package_version_rejects_confined_downgraded_and_prerelease_versions(self):
        self.assertEqual(assets.package_version('162.0+build1-0ubuntu0.26.04.1~mt1'), '162.0')
        for value in ('1:1snap1-0ubuntu5', '152.0+build1-0ubuntu1', '162.0a1-0ubuntu1', '162.0esr-0ubuntu1', 'other'):
            with self.assertRaisesRegex(CheckFailure, '^firefox-assets-program$'):
                assets.package_version(value)

    def test_prelaunch_failure_reason_is_bounded_to_the_failed_input_phase(self):
        pins = expected_pins()
        browser_keys = ('firefoxVersion', 'firefoxBuildId', 'firefoxApplicationSha256', 'firefoxSha256')
        inputs = (Path('/synthetic/addon'), Path('/synthetic') / assets.XPI,
                  Path('/synthetic/node'), Path('/synthetic/firefox'))
        with patch.multiple(assets, checked_source=unittest.mock.Mock(), checked_fixture=unittest.mock.Mock(),
                            checked_xpi=unittest.mock.Mock(return_value=pins['xpiSha256']),
                            checked_node=unittest.mock.Mock(return_value=pins['nodeSha256']),
                            checked_firefox=unittest.mock.Mock(return_value={key: pins[key] for key in browser_keys})):
            self.assertEqual(assets.collect_assets(*inputs), pins)
            for name, phase in (('checked_source', 'source'), ('checked_fixture', 'fixture'), ('checked_xpi', 'xpi'),
                                ('checked_node', 'node'), ('checked_firefox', 'program')):
                method = getattr(assets, name)
                method.side_effect = CheckFailure('private value')
                with self.assertRaisesRegex(CheckFailure, '^firefox-assets-' + phase + '$'):
                    assets.collect_assets(*inputs)
                method.side_effect = None


if __name__ == '__main__':
    unittest.main()
