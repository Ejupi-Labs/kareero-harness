"""Small independent negative controls for current native archive checks."""
import copy
import io
import json
from pathlib import Path
import tarfile
import tempfile
import sys
import unittest
from unittest.mock import patch
from linux_package_smoke import check_record, check_native, verify_selection, check, source_record, identity, checked_archive, COPIED, NATIVE, EXECUTABLES, inspect_install, installed_paths

class SmokeControls(unittest.TestCase):
    observed = {}

    def note(self, name):
        self.assertNotIn(name, self.observed)
        self.observed[name] = "PASS"

    def test_record_controls(self):
        rev, tree = '1'*40, '2'*40
        inputs = {'fixture':b'fixture bytes', 'src-tauri/tauri.linux.conf.json':b'overlay'}
        expected = source_record(rev, tree, '1.2.3', inputs, b'instructions')
        check_record(expected, expected)
        for label, change in (
            ('revision',lambda record:record.update(revision='3'*40)),
            ('inputs',lambda record:record['inputs'].update(fixture=identity(b'stale'))),
            ('inputs',lambda record:record['inputs'].pop('src-tauri/tauri.linux.conf.json')),
            ('variant',lambda record:record.update(variant='local-letter-counter')),
            ('install',lambda record:record.update(install=identity(b'changed instructions'))),
        ):
            with self.subTest(label=label):
                mutated=copy.deepcopy(expected)
                change(mutated)
                with self.assertRaisesRegex(RuntimeError,label):
                    check_record(mutated, expected)

    def test_machine_control(self):
        data = bytearray(b'\x7fELF\x02\x01'+b'\0'*14)
        data[18:20]=(62).to_bytes(2,'little')
        check_native(data,'fixture')
        data[18:20]=(183).to_bytes(2,'little')
        with self.assertRaisesRegex(RuntimeError,'architecture'):
            check_native(data,'fixture')

    def test_selected_identity(self):
        verify_selection('1'*40, '1'*40, None, '/expected', '/expected')
        with self.assertRaisesRegex(RuntimeError,'active program'):
            verify_selection('1'*40,'1'*40,None,'/wrong','/expected')

    def test_archive_coherent_negative_fixtures(self):
        rev, tree = '1'*40, '2'*40
        license_data = (Path(__file__).resolve().parents[2] / "LICENSE").read_bytes()
        blobs = {path: b"tracked bytes" for path in COPIED.values()}
        blobs.update({"LICENSE": license_data, "src-tauri/tauri.conf.json": b'{"version":"1.2.3"}',
                      "tools/distribution/linux-install.txt": b"instructions\n", "src/assets/NOTICE.md": b"notice"})
        instructions = b"instructions\n\nnotice"
        elf = bytearray(b"\x7fELF\x02\x01"+b"\0"*14)
        elf[18:20]=(62).to_bytes(2,"little")
        positive = set()
        names = {"revision":"wrong-revision", "inputs":"stale-input", "variant":"wrong-variant",
                 "architecture":"wrong-machine", "install":"changed-instructions", "license":"rehashed-wrong-license"}
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for label, expected_issue in (
                ("positive", None), ("positive-overlay", None), ("revision", "Archive revision"),
                ("inputs", "inputs differs"), ("variant", "variant differs"),
                ("architecture", "ELF architecture"), ("install", "instructions differ"),
                ("license", "code license"),
            ):
                with self.subTest(label=label):
                    archive = root / (label + ".tar.gz")
                    actual = {name: bytes(elf) for name in NATIVE}
                    actual.update({name: blobs[path] for name,path in COPIED.items()})
                    selected = dict(blobs)
                    version = "1.2.3"
                    if label == "positive-overlay":
                        selected["src-tauri/tauri.linux.conf.json"] = b'{"version":"2.3.4"}'
                        version = "2.3.4"
                    record = source_record(rev, tree, version, selected, instructions)
                    actual["INSTALL.txt"] = instructions
                    actual_revision = rev
                    if label == "revision":
                        actual_revision = "3"*40
                        record.update(revision=actual_revision, sourceUrl=record["repository"]+"/tree/"+actual_revision)
                    elif label == "inputs":
                        record["inputs"]["src-tauri/tauri.conf.json"] = identity(b"stale")
                    elif label == "variant":
                        record["variant"] = "local-letter-counter"
                    elif label == "architecture":
                        wrong = bytearray(elf)
                        wrong[18:20] = (183).to_bytes(2,"little")
                        actual["kareero-listing-host"] = bytes(wrong)
                    elif label == "install":
                        actual["INSTALL.txt"] = b"changed instructions"
                        record["install"] = identity(actual["INSTALL.txt"])
                    elif label == "license":
                        actual["LICENSE"] = b"wrong license"
                        record["license"].update(identity(actual["LICENSE"]))
                    actual["SOURCE.json"] = (json.dumps(record,indent=2,sort_keys=True)+"\n").encode()
                    manifest = {"format":3,"revision":actual_revision,"version":version,"architecture":"x86_64",
                                "files":{name:identity(data) for name,data in actual.items()}}
                    actual["release.json"] = json.dumps(manifest).encode()
                    with tarfile.open(archive,"w:gz") as tar:
                        for name,data in actual.items():
                            entry=tarfile.TarInfo(label+"/"+name)
                            entry.mode=0o755 if name in EXECUTABLES else 0o644
                            entry.size=len(data)
                            tar.addfile(entry,io.BytesIO(data))
                    if expected_issue:
                        with self.assertRaisesRegex(RuntimeError,expected_issue):
                            checked_archive(archive,root/(label+"-extracted"),rev,tree,selected)
                        self.note(names[label])
                    else:
                        checked_archive(archive,root/(label+"-extracted"),rev,tree,selected)
                        positive.add(label)
        self.assertEqual(positive, {"positive", "positive-overlay"})
        self.note("positive-control")

    def test_actual_wrong_active_link_fixture(self):
        with tempfile.TemporaryDirectory() as tmp:
            home=Path(tmp)
            bin_dir,root,apps=installed_paths(home)
            revision="1"*40
            payload=root/"releases"/revision
            payload.mkdir(parents=True)
            bin_dir.mkdir(parents=True)
            apps.mkdir(parents=True)
            status={"revision":revision,"previous":None,"desktop":str(bin_dir/"kareero"),
                    "cli":str(bin_dir/"kareero-cli"),"receiver":str(payload/"kareero-listing-host"),
                    "menu":str(apps/"com.ejupilabs.kareero.desktop")}
            raw={name:b"synthetic bytes" for name in EXECUTABLES|{"LICENSE","SOURCE.json","INSTALL.txt","kareero-mark.png","release.json"}}
            for name,data in raw.items():
                target=payload/name
                target.write_bytes(data)
                target.chmod(0o700 if name in EXECUTABLES else 0o600)
            links={"kareero":"kareero","kareero-cli":"kareero-cli","kareero-distribution":"linux_install.py",
                   "kareero-connection-secret":"kareero-connection-secret"}
            activation=root/"activations"/("a"*32)
            activation.mkdir(parents=True)
            (activation/"payload").symlink_to(payload)
            (root/"current").symlink_to("activations/"+("a"*32))
            (activation/"selection.json").write_text(json.dumps({"active":{"revision":revision,
                "manifest":identity(raw["release.json"])["sha256"]},"previous":None}))
            (apps/"com.ejupilabs.kareero.desktop").write_text(str(bin_dir/"kareero"))
            for name,member in links.items():
                (bin_dir/name).symlink_to(root/"current"/"payload"/member)
            inspect_install(status,home,revision,raw)
            (bin_dir/"kareero-cli").unlink()
            (bin_dir/"kareero-cli").symlink_to(payload/"kareero")
            with self.assertRaisesRegex(RuntimeError,"Wrong active program"):
                inspect_install(status,home,revision,raw)
            self.note("wrong-active-program")

class ReceiptControls(unittest.TestCase):
    def receipt(self, observed=None, **changes):
        from linux_package_smoke import CONTROL_NAMES
        result={"schema":"current-linux-smoke-controls-v1","observed":{name:"PASS" for name in CONTROL_NAMES},
                "testsRun":5,"skipped":0,"failures":0,"errors":0,"expectedFailures":0,"unexpectedSuccesses":0}
        if observed is not None:
            result["observed"]=observed
        result.update(changes)
        return json.dumps(result).encode()

    def test_missing_skipped_error_and_zero_tests_never_pass(self):
        from linux_package_smoke import validate_control_receipt
        from linux_package_smoke import CONTROL_NAMES
        missing={name:"PASS" for name in CONTROL_NAMES[1:]}
        for raw,code,expected in (
            (self.receipt(),0,"PASS"),(self.receipt(missing),0,"INCOMPLETE"),
            (self.receipt(skipped=1),0,"INCOMPLETE"),(self.receipt(testsRun=0),0,"INCOMPLETE"),
            (self.receipt(errors=1),1,"FAIL"),(self.receipt(failures=1),1,"FAIL"),
            (self.receipt(),1,"FAIL"),(b'not-json /private/secret',0,"INCOMPLETE"),
        ):
            with self.subTest(expected=expected):
                self.assertEqual(validate_control_receipt(raw,code)["outcome"],expected)

    def test_duplicate_extra_and_non_observed_results_never_pass(self):
        from linux_package_smoke import CONTROL_NAMES, validate_control_receipt
        complete={name:"PASS" for name in CONTROL_NAMES}
        self.assertEqual(validate_control_receipt(self.receipt({**complete,"unknown-private-arm":"PASS"}),0)["outcome"],
                         "INCOMPLETE")
        self.assertEqual(validate_control_receipt(self.receipt({**complete,"wrong-revision":"NOT_RUN"}),0)["outcome"],
                         "INCOMPLETE")
        raw=self.receipt().replace(b'"wrong-revision": "PASS"', b'"wrong-revision": "PASS", "wrong-revision": "PASS"')
        self.assertEqual(validate_control_receipt(raw,0)["outcome"],"INCOMPLETE")
        self.assertEqual(validate_control_receipt(self.receipt(expectedFailures=1),0)["outcome"],"INCOMPLETE")
        self.assertEqual(validate_control_receipt(self.receipt(unexpectedSuccesses=1),0)["outcome"],"FAIL")

    def test_real_runner_omitted_skipped_and_error_arms(self):
        from linux_package_smoke import validate_control_receipt
        original_note=SmokeControls.note

        def omitted(self,name):
            if name != "wrong-revision":
                original_note(self,name)

        def error(_self):
            raise RuntimeError("/private/never-printed")

        def disposition():
            raw,code=control_report()
            self.assertNotIn("/private/",json.dumps(raw))
            return validate_control_receipt(json.dumps(raw).encode(),code)

        try:
            with patch.object(SmokeControls,"note",omitted):
                omitted_result=disposition()
                self.assertEqual(omitted_result["outcome"],"INCOMPLETE")
                self.assertNotIn("wrong-revision",omitted_result["observed"])
            method="test_actual_wrong_active_link_fixture"
            with patch.object(SmokeControls,method,unittest.skip("control withheld")(lambda self: None)):
                skipped=disposition()
                self.assertEqual(skipped["outcome"],"INCOMPLETE")
                self.assertEqual(skipped["counts"]["skipped"],1)
                self.assertNotIn("wrong-active-program",skipped["observed"])
            with patch.object(SmokeControls,method,error):
                failed=disposition()
                self.assertEqual(failed["outcome"],"FAIL")
                self.assertEqual(failed["counts"]["errors"],1)
                self.assertNotIn("wrong-active-program",failed["observed"])
        finally:
            SmokeControls.observed={}

    def test_verifier_stops_on_incomplete_controls_before_archive(self):
        import linux_package_smoke
        from types import SimpleNamespace
        args=SimpleNamespace(product=Path("/unneeded-private-path"), archive=Path("/never-opened"),
                             revision="1"*40)
        missing={name:"PASS" for name in linux_package_smoke.CONTROL_NAMES[1:]}
        for raw,process_status,outcome in (
            (self.receipt(missing),0,"INCOMPLETE"),(self.receipt(skipped=1),0,"INCOMPLETE"),
            (self.receipt(errors=1),1,"FAIL"),
        ):
            with self.subTest(outcome=outcome), patch.object(linux_package_smoke,"provenance",
                    return_value=("workflow_dispatch","1"*40,"2"*40,{})), patch.object(
                    linux_package_smoke.subprocess,"run",return_value=SimpleNamespace(stdout=raw,returncode=process_status)):
                code,result=linux_package_smoke.run_verification(args)
                self.assertEqual(code,1)
                self.assertEqual(result["outcome"],outcome)
                self.assertEqual(result["phase"],"control-fixtures")
                self.assertNotIn("archive",result)
                self.assertNotIn("private-path",json.dumps(result))

    def test_failure_receipt_is_bounded_and_exits_nonzero(self):
        from linux_package_smoke import run_verification
        def fail(_args, receipt):
            receipt["phase"]="archive"
            raise RuntimeError("/private/path private-token and unrestricted exception details")
        code,receipt=run_verification(None,fail)
        self.assertNotEqual(code,0)
        self.assertEqual(receipt["outcome"],"FAIL")
        self.assertEqual(receipt["phase"],"archive")
        self.assertNotIn("private",json.dumps(receipt))
        self.assertLess(len(json.dumps(receipt)),512)


class OriginalFilesDispatchTests(unittest.TestCase):
    revision = "c2b54c9896f0c54acd1b73a31bb1d56d8251614b"
    workflow = "a" * 40
    branch = "check-my-saved-documents-in-the-installed-application"
    repository = "Ejupi-Labs/kareero-harness"

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name).resolve()
        self.product = root / "product"
        self.product.mkdir()
        self.verifier = root / "verifier"
        self.script = self.verifier / "tests/desktop-distribution/linux_package_smoke.py"
        self.script.parent.mkdir(parents=True)
        self.script.touch()
        ref = "refs/heads/" + self.branch
        self.env = dict(GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_RUN_ATTEMPT="1",
                        GITHUB_REPOSITORY=self.repository, GITHUB_SHA=self.workflow,
                        GITHUB_WORKFLOW_SHA=self.workflow, GITHUB_REF=ref, GITHUB_WORKSPACE=str(root),
                        GITHUB_WORKFLOW_REF=self.repository + "/.github/workflows/linux-desktop.yml@" + ref,
                        RUNNER_ENVIRONMENT="github-hosted", RUNNER_OS="Linux", RUNNER_ARCH="X64")
        self.event = {"ref": self.branch, "repository": {"full_name": self.repository}}

    def dispatch(self, *, product=None, script=None, revision=None, event=None, env=None, fault=None):
        import linux_package_smoke as smoke

        def git(root, *args):
            self.assertEqual(root, self.verifier)
            if args == ("rev-parse", "HEAD"):
                return (self.revision if fault == "head" else self.workflow).encode() + b"\n"
            if args == ("status", "--porcelain", "--untracked-files=all"):
                return b"?? extra\n" if fault == "dirty" else b""
            self.assertEqual(args, ("merge-base", "--is-ancestor", self.revision, "HEAD"))
            if fault == "ancestry":
                raise RuntimeError("Unrelated checkout")
            return b""

        with patch.dict("os.environ", self.env | (env or {}), clear=True), \
                patch.object(smoke, "__file__", str(script or self.script)), patch.object(smoke, "git", git):
            return smoke.original_files_dispatch(product or self.product, revision or self.revision, self.workflow,
                                                 self.event if event is None else event)

    def test_exact_dispatch(self):
        self.assertIsNone(self.dispatch())

    def test_only_the_reviewed_product_tree_can_be_packaged(self):
        import linux_package_smoke as smoke

        tree = "da41d20e7e05a46dc55e1141277802600283e4c5"
        event = self.product.parent / "event.json"
        event.write_text(json.dumps(self.event))

        def tool(args):
            return {("rustc", "-vV"): b"rustc 1.96.0 (test)\nhost: x86_64-unknown-linux-gnu\n",
                    ("node", "--version"): b"v24.18.1\n"}[tuple(args)]

        with patch.dict("os.environ", self.env | {"GITHUB_EVENT_PATH": str(event)}, clear=True), \
                patch.object(smoke.sys, "platform", "linux"), patch.object(smoke.platform, "machine", return_value="x86_64"), \
                patch.object(smoke, "run", tool), patch.object(smoke, "source_identity", return_value=(tree, {})) as source:
            with self.assertRaises(RuntimeError):
                smoke.provenance(self.product, self.workflow)
            source.assert_not_called()
            with patch.object(smoke, "original_files_dispatch") as admit:
                self.assertEqual(smoke.provenance(self.product, self.revision),
                                 ("workflow_dispatch", self.workflow, tree, {}))
                admit.assert_called_once_with(self.product, self.revision, self.workflow, self.event)
                source.return_value = ("f" * 40, {})
                with self.assertRaises(RuntimeError):
                    smoke.provenance(self.product, self.revision)
                with patch.dict("os.environ", {"GITHUB_REF": "refs/heads/main"}):
                    with self.assertRaises(RuntimeError):
                        smoke.provenance(self.product, self.revision)
                    self.assertEqual(smoke.provenance(self.product, self.workflow)[1], self.workflow)
                self.assertEqual(admit.call_count, 2)

    def test_dispatch_authority(self):
        for key, value in dict(GITHUB_EVENT_NAME="push", GITHUB_RUN_ATTEMPT="2",
                               GITHUB_REPOSITORY="other/repo", GITHUB_SHA=self.revision,
                               GITHUB_WORKFLOW_SHA=self.revision, GITHUB_REF="refs/heads/main",
                               GITHUB_WORKFLOW_REF=self.env["GITHUB_WORKFLOW_REF"].replace("linux-desktop", "check"),
                               RUNNER_ENVIRONMENT="self-hosted", RUNNER_OS="Windows", RUNNER_ARCH="ARM64").items():
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                self.dispatch(env={key: value})
        for change in ({"ref": "main"}, {"repository": {"full_name": "other/repo"}}):
            with self.subTest(change=change), self.assertRaises(RuntimeError):
                self.dispatch(event=self.event | change)

    def test_checkout_identity(self):
        other = self.product / self.script.relative_to(self.verifier)
        other.parent.mkdir(parents=True)
        other.touch()
        for change in ({"product": self.verifier}, {"script": other},
                       {"revision": "b" * 40}, {"fault": "head"}, {"fault": "dirty"}, {"fault": "ancestry"}):
            with self.subTest(change=change), self.assertRaises(RuntimeError):
                self.dispatch(**change)


def control_report():
    SmokeControls.observed = {}
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(SmokeControls)
    result = unittest.TextTestRunner(stream=io.StringIO()).run(suite)
    report = {"schema": "current-linux-smoke-controls-v1", "observed": SmokeControls.observed,
              "testsRun": result.testsRun, "skipped": len(result.skipped),
              "failures": len(result.failures), "errors": len(result.errors),
              "expectedFailures": len(result.expectedFailures),
              "unexpectedSuccesses": len(result.unexpectedSuccesses)}
    return report, 0 if result.wasSuccessful() else 1


if __name__=='__main__':
    if sys.argv[1:] == ["--report"]:
        report, code = control_report()
        print(json.dumps(report, sort_keys=True))
        sys.exit(code)
    unittest.main()
