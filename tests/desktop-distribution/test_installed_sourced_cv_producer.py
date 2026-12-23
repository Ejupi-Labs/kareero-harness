"""Synthetic artifact selection and selected native producer refusal controls."""

import copy
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import installed_sourced_cv_producer as producer


def elf():
    header = bytearray(64)
    header[:7] = b'\x7fELF\x02\x01\x01'
    header[16:18] = (3).to_bytes(2, 'little')
    header[18:20] = (62).to_bytes(2, 'little')
    header[20:24] = (1).to_bytes(4, 'little')
    header[52:54] = (64).to_bytes(2, 'little')
    return bytes(header) + b'synthetic image'


def artifacts(product, target, binary):
    manifest = product / 'src-tauri/Cargo.toml'
    package = 'path+' + product.as_uri() + '/src-tauri#kareero@0.1.0'
    library = {'kind': ['lib'], 'crate_types': ['staticlib', 'cdylib', 'rlib'],
               'name': 'kareero_lib', 'src_path': str(manifest.parent / 'src/lib.rs'),
               'edition': '2024', 'test': True}
    metadata = {'target_directory': str(target), 'workspace_root': str(manifest.parent),
                'workspace_members': [package], 'workspace_default_members': [package], 'resolve': None,
                'packages': [{'name': 'kareero', 'id': package, 'source': None, 'version': '0.1.0',
                              'manifest_path': str(manifest), 'targets': [library]}]}
    artifact = {'reason': 'compiler-artifact', 'package_id': package, 'manifest_path': str(manifest),
                'target': library, 'profile': {'test': True}, 'features': [], 'filenames': [str(binary)],
                'executable': str(binary), 'fresh': False}
    return metadata, artifact


class ProducerControls(unittest.TestCase):
    def failure(self):
        return self.assertRaises(producer.ProducerFailure)

    def test_selects_only_the_exact_successful_native_libtest_artifact(self):
        with tempfile.TemporaryDirectory() as name:
            base = Path(name).resolve()
            product, target = base / 'product', base / 'target'
            binary = target / 'debug/deps/kareero_lib-0123456789abcdef'
            binary.parent.mkdir(parents=True)
            product.mkdir()
            binary.write_bytes(elf())
            binary.chmod(0o700)
            metadata, artifact = artifacts(product, target, binary)
            finish = {'reason': 'build-finished', 'success': True}
            messages = [json.dumps(artifact), json.dumps(finish)]
            path, digest = producer.select_artifact(metadata, messages, product / 'src-tauri/Cargo.toml', target)
            self.assertEqual(path, binary)
            self.assertEqual(digest, producer.image_digest(binary))
            for change in ({'package_id': 'other'}, {'fresh': True}, {'features': ['test-hook']},
                           {'executable': str(binary.parent.parent / binary.name)}, {'manifest_path': '/other/Cargo.toml'},
                           {'target': artifact['target'] | {'name': 'other'}}):
                with self.subTest(change=change), self.failure():
                    producer.select_artifact(metadata, [json.dumps(artifact | change), messages[-1]],
                                             product / 'src-tauri/Cargo.toml', target)
            for invalid in ([], [messages[0]], messages + [messages[-1]],
                            [messages[0], messages[0], messages[-1]],
                            [messages[0], json.dumps(finish | {'success': False})]):
                with self.failure():
                    producer.select_artifact(metadata, invalid, product / 'src-tauri/Cargo.toml', target)
            altered = copy.deepcopy(metadata)
            altered['packages'][0]['source'] = 'registry+https://example.invalid/'
            with self.failure():
                producer.select_artifact(altered, messages, product / 'src-tauri/Cargo.toml', target)

    def test_executable_must_be_a_regular_canonical_x86_64_elf(self):
        with tempfile.TemporaryDirectory() as name:
            image = Path(name).resolve() / 'native'
            image.write_bytes(elf())
            image.chmod(0o700)
            self.assertEqual(len(producer.image_digest(image)), 64)
            path = image.with_name('alias')
            path.symlink_to(image)
            with self.failure():
                producer.image_digest(path)
            for damaged in (b'#!/bin/sh\nexit 0', elf()[:18] + b'\xb7\x00' + elf()[20:]):
                image.write_bytes(damaged)
                with self.failure():
                    producer.image_digest(image)

    def test_output_requires_exactly_one_named_pass_and_one_schema_receipt(self):
        receipt = '{"schema":"installed-sourced-cv-seed-v1"}'
        summary = 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 42 filtered out; finished in 0.10s'
        test = 'test ' + producer.TEST_NAME + ' ...'
        with patch.object(producer, 'checked_seed_receipt'):
            self.assertEqual(producer.parse_output(('running 1 test\n' + test + ' \n' + receipt + '\nok\n' + summary + '\n').encode()),
                             {'schema': 'installed-sourced-cv-seed-v1'})
            self.assertEqual(producer.parse_output(('running 1 test\n' + receipt + '\n' + test + ' ok\n' + summary + '\n').encode()),
                             {'schema': 'installed-sourced-cv-seed-v1'})
            for rows in ([test + ' ok', summary], [receipt, 'test foreign ... ok', summary],
                         [receipt, receipt, test + ' ok', summary], [receipt, test + ' ok', summary.replace('1 passed', '2 passed')],
                         [receipt, test, summary], [receipt, test + ' ok', summary, 'unrelated output'],
                         ['{"schema":"installed-sourced-cv-seed-v1","schema":"other"}', test + ' ok', summary]):
                with self.failure():
                    producer.parse_output(('running 1 test\n' + '\n'.join(rows) + '\n').encode())

    def test_environment_is_the_validated_private_profile_only(self):
        with tempfile.TemporaryDirectory() as name:
            home = Path(name).resolve()
            roots = {key: home / leaf for key, leaf in {'XDG_DATA_HOME': 'data', 'XDG_CONFIG_HOME': 'config',
                     'XDG_CACHE_HOME': 'cache', 'XDG_STATE_HOME': 'state', 'XDG_RUNTIME_DIR': 'runtime'}.items()}
            for path in roots.values():
                path.mkdir(mode=0o700)
            root = roots['XDG_DATA_HOME'] / 'com.ejupilabs.kareero'
            root.mkdir(mode=0o700)
            env = {'HOME': str(home), **{key: str(value) for key, value in roots.items()},
                   'GITHUB_TOKEN': 'synthetic secret', 'DISPLAY': ':99', 'KAREERO_CAMPAIGN_ORDER_TEST_ACTION': 'other'}
            with patch.dict(producer.os.environ, env, clear=True):
                actual = producer.private_environment(root)
                self.assertEqual(actual['KAREERO_CAMPAIGN_ORDER_TEST_ACTION'], 'seed-disposable-sourced-cv')
                self.assertEqual(actual['KAREERO_CAMPAIGN_ORDER_TEST_ROOT'], str(root))
                self.assertNotIn('DISPLAY', actual)
                self.assertNotIn('GITHUB_TOKEN', actual)
                (root / 'existing').touch()
                with self.failure():
                    producer.private_environment(root)
            with patch.dict(producer.os.environ, env | {'XDG_CACHE_HOME': '/outside'}, clear=True), self.failure():
                producer.private_environment(root)


if __name__ == '__main__':
    unittest.main()
