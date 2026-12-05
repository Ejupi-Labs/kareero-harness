import contextlib
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import installed_recovery


class RecoveryInputTests(unittest.TestCase):
    def test_both_build_receipts_must_match_before_the_installer_runs(self):
        for arch in ("aarch64", "x86_64"):
            with self.subTest(architecture=arch), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                revisions = ("1" * 40, "2" * 40)
                logs = []
                archives = []
                for revision in revisions:
                    archive = root / f"Kareero-0.1.0-linux-{arch}-{revision[:12]}.tar.gz"
                    payload = revision.encode()
                    archive.write_bytes(payload)
                    receipt = {"product": revision, "package": str(archive), "bytes": len(payload),
                               "sha256": hashlib.sha256(payload).hexdigest()}
                    log = root / f"{revision}.log"
                    log.write_text(json.dumps(receipt))
                    archives.append(archive)
                    logs.append(log)

                def check_pair(earlier, later, *, window, expected_revisions, require_clean_exit):
                    self.assertEqual((earlier.read_bytes(), later.read_bytes()), tuple(r.encode() for r in revisions))
                    self.assertEqual(expected_revisions, revisions)
                    self.assertTrue(window and require_clean_exit)
                    return {"syntheticGoal": "private", "draftDatabaseIdentityAndBytesRetained": True}

                with patch.object(installed_recovery.platform, "system", return_value="Linux"), \
                        patch.object(installed_recovery.platform, "machine", return_value=arch), \
                        patch.object(installed_recovery, "verify", side_effect=check_pair) as install:
                    output = io.StringIO()
                    with contextlib.redirect_stdout(output):
                        installed_recovery.run(*logs, root, *revisions, arch)
                    self.assertEqual(json.loads(output.getvalue()), {"draftDatabaseIdentityAndBytesRetained": True})
                    archives[1].write_bytes(b"x" * 40)
                    with self.assertRaises(RuntimeError):
                        installed_recovery.run(*logs, root, *revisions, arch)
                    self.assertEqual(install.call_count, 1)
