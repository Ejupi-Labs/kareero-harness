"""Inert Cargo records, isolated account boundaries and fixed libtest output."""
from hashlib import sha256
import json
import os
from pathlib import Path
import signal
import stat
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import receipt_seed as seed


class ArtifactTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        base = Path(temp.name).resolve()
        self.repo, self.out = base/'verifier', base/'out'
        self.out.mkdir(mode=0o700)
        workspace = self.repo/'src-tauri'
        for leaf in ('Cargo.toml', 'Cargo.lock', 'src/lib.rs', 'src/campaign/verify/application_channel.rs'):
            item = workspace/leaf
            item.parent.mkdir(parents=True, exist_ok=True)
            item.write_bytes(b'fixture')
        self.image = self.out/'target/debug/deps/kareero_lib-1234567890abcdef'
        self.image.parent.mkdir(parents=True)
        header = bytearray(64)
        header[:7] = b'\x7fELF\x02\x01\x01'
        header[16:24] = b'\x03\x00\x3e\x00\x01\x00\x00\x00'
        header[52:54] = b'\x40\x00'
        self.image.write_bytes(header)
        self.image.chmod(0o700)
        package = 'path+' + workspace.as_uri() + '#kareero@0.1.0'
        target = {'name':'kareero_lib', 'kind':['lib'], 'test':True, 'edition':'2024',
                  'src_path':str(workspace/'src/lib.rs'), 'crate_types':['staticlib','cdylib','rlib']}
        manifest = str(workspace/'Cargo.toml')
        self.meta = {'version':1, 'target_directory':str(self.out/'target'), 'workspace_root':str(workspace),
                     'workspace_members':[package], 'workspace_default_members':[package], 'resolve':None,
                     'packages':[{'id':package, 'manifest_path':manifest, 'name':'kareero', 'version':'0.1.0',
                                  'targets':[target], 'source':None}]}
        self.row = {'reason':'compiler-artifact', 'package_id':package, 'manifest_path':manifest, 'target':target,
                    'executable':str(self.image), 'filenames':[str(self.image)], 'features':[],
                    'profile':{'test':True}, 'fresh':False}
        self.end = {'reason':'build-finished','success':True}
        self.destination = self.out/'seed-producer'

    def select(self, *records):
        metadata, stream = self.out/'native-metadata.json', self.out/'native.json'
        metadata.write_text(json.dumps(self.meta))
        stream.write_text(''.join((row if type(row) is str else json.dumps(row))+'\n' for row in records))
        for path in (metadata, stream):
            path.chmod(0o600)
        with patch.object(seed.subprocess, 'Popen', side_effect=AssertionError('unexpected launch')):
            return seed.select(self.repo, stream, self.destination)

    def test_select_copies_one_fresh_exact_libtest_and_never_replaces(self):
        digest = self.select(self.row, self.end)
        self.assertEqual(digest, sha256(self.image.read_bytes()).hexdigest())
        self.assertEqual(self.image.read_bytes(), self.destination.read_bytes())
        self.assertEqual(stat.S_IMODE(self.destination.stat().st_mode), 0o500)
        self.assertFalse(self.image.samefile(self.destination))
        with self.assertRaises(seed.SeedFailure):
            self.select(self.row, self.end)

    def test_rejects_unrelated_or_ambiguous_test_images_and_incomplete_builds(self):
        for changed in ({'fresh':True}, {'features':['unexpected']}, {'package_id':'other'},
                        {'manifest_path':'/foreign'}, {'profile':{'test':1}}, {'filenames':[]},
                        {'target':dict(self.row['target'],test=False)},
                        {'executable':str(self.out/'other'), 'filenames':[str(self.out/'other')]}):
            with self.subTest(changed=changed), self.assertRaises(seed.SeedFailure):
                self.select(self.row | changed, self.end)
        for rows in ((self.end,), (self.row,), (self.row,self.row,self.end), (self.row,self.end,self.end),
                     (self.row,dict(self.end,success=False)),
                     (self.row,'{"reason":"build-finished","success":false,"success":true}')):
            with self.assertRaises(seed.SeedFailure):
                self.select(*rows)
        self.meta['workspace_default_members'] = []
        with self.assertRaises(seed.SeedFailure):
            self.select(self.row, self.end)
        self.assertFalse(self.destination.exists())

    def test_rejects_linked_images_and_foreign_architecture(self):
        other = self.out/'other'
        self.image.rename(other)
        self.image.symlink_to(other)
        with self.assertRaises(seed.SeedFailure):
            self.select(self.row,self.end)
        self.image.unlink()
        self.image.hardlink_to(other)
        with self.assertRaises(seed.SeedFailure):
            seed.measure(self.image)
        other.unlink()
        self.image.write_bytes(b'\x7fELF'+bytes(60))
        with self.assertRaises(seed.SeedFailure):
            seed.measure(self.image)


class AccountTests(unittest.TestCase):
    def test_private_environment_is_closed_and_rejects_reuse_or_a_different_account(self):
        home = Path('/var/lib/kareero-inbox.a0BCdef123/home')
        root = home/'.local/share'/seed.APP
        account = SimpleNamespace(pw_name=seed.ACCOUNT, pw_dir=str(home), pw_gid=102)
        env = {'HOME':str(home), 'XDG_DATA_HOME':str(home/'.local/share'), 'XDG_RUNTIME_DIR':str(home/'runtime'),
               'XDG_CONFIG_HOME':str(home/'config'), 'XDG_CACHE_HOME':str(home/'cache'),
               'XDG_STATE_HOME':str(home/'state'), 'DISPLAY':':1', 'DBUS_SESSION_BUS_ADDRESS':'private',
               'LD_PRELOAD':'foreign', 'KAREERO_RECEIPT_SEED':'foreign'}
        def directory(path):
            top = path == home.parent
            return SimpleNamespace(st_uid=0 if top else 101, st_gid=102,
                                   st_mode=stat.S_IFDIR | (0o750 if top else 0o700))
        with (patch.dict(os.environ,env,clear=True), patch.object(seed.pwd,'getpwuid',return_value=account),
              patch.object(os,'getuid',return_value=101), patch.object(os,'geteuid',return_value=101),
              patch.object(os,'getgid',return_value=102), patch.object(os,'getegid',return_value=102),
              patch.object(Path,'resolve',lambda p,strict:p), patch.object(Path,'lstat',directory),
              patch.object(os.path,'lexists',return_value=False) as exists):
            clean = seed.private_environment(root)
            self.assertEqual(clean['KAREERO_RECEIPT_SEED'],'prepare-one-unconfirmed-attempt')
            self.assertFalse({'DISPLAY','LD_PRELOAD','DBUS_SESSION_BUS_ADDRESS'} & clean.keys())
            with self.assertRaises(seed.SeedFailure):
                seed.private_environment(home/'other')
            for taken in (root,home/'config'/seed.APP):
                exists.side_effect = lambda path:path == taken
                with self.assertRaises(seed.SeedFailure):
                    seed.private_environment(root)
            exists.side_effect = None
            account.pw_name = 'other'
            with self.assertRaises(seed.SeedFailure):
                seed.private_environment(root)

    def test_exact_libtest_success_only(self):
        raw = (f'\nrunning 1 test\ntest {seed.TEST} ... ok\n\n'
               'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 231 filtered out; finished in 0.02s\n\n').encode()
        seed.validate_output(raw)
        for bad in (raw+raw, raw+b'other', raw.replace(b'1 passed',b'0 passed'), raw.replace(b'0 ignored',b'1 ignored'),
                    raw.replace(seed.TEST.encode(),b'other'), raw.replace(b'... ok',b'... ignored'), b''):
            with self.assertRaisesRegex(seed.SeedFailure,'^receipt-seed-output$'):
                seed.validate_output(bad)

    def test_runner_uses_exact_argv_and_retires_on_read_failure(self):
        with tempfile.TemporaryDirectory() as name:
            home = Path(name).resolve()/'home'
            home.mkdir()
            root = home/seed.APP
            image = home.parent/'seed-producer'
            image.write_bytes(b'inert')
            env = {'HOME':str(home)}
            process = Mock()
            with (patch.object(seed,'private_environment',return_value=env), patch.object(Path,'home',return_value=home),
                  patch.object(seed,'measure',return_value='a'*64) as measure,
                  patch.object(seed.subprocess,'Popen',return_value=process) as launch,
                  patch.object(seed,'read_process',side_effect=seed.SeedFailure(seed.OUTPUT)),
                  patch.object(seed,'retire') as retire):
                with self.assertRaises(seed.SeedFailure):
                    seed.run_seed(root,'b'*64)
                launch.assert_not_called()
                self.assertFalse(root.exists())
                with self.assertRaisesRegex(seed.SeedFailure,'^receipt-seed-output$'):
                    seed.run_seed(root,'a'*64)
                measure.assert_called_with(image,staged=True)
                launch.assert_called_once_with([image,'--ignored','--exact',seed.TEST,'--test-threads=1'],
                                               env=env,cwd=str(home),stdin=seed.subprocess.DEVNULL,
                                               stdout=seed.subprocess.PIPE,stderr=seed.subprocess.PIPE,start_new_session=True)
                retire.assert_called_once_with(process)
                process.stdout.close.assert_called_once_with()
                process.stderr.close.assert_called_once_with()

    def test_only_the_new_process_group_can_be_retired(self):
        process = Mock(pid=4404)
        process.poll.side_effect = [None, 0]
        with patch.object(os,'killpg') as kill, patch.object(seed,'group_gone',return_value=True):
            seed.retire(process)
            kill.assert_called_once_with(4404,signal.SIGTERM)
