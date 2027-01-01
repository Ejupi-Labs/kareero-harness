"""A folder which only a private group may write to is accepted. Invented accounts."""

import importlib.util
import os
from pathlib import Path
import struct
import sys
import tempfile
import unittest
from unittest import mock

TOOL = Path(__file__).resolve().parents[2] / "tools" / "pair_listing_browser.py"


@unittest.skipUnless(sys.platform == "linux", "Linux desktop registration")
class PrivateFolderTests(unittest.TestCase):
    def setUp(self):
        spec = importlib.util.spec_from_file_location("pair_listing_browser", TOOL)
        self.tool = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.tool)
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()

    def lists(self, user=None, group=None):
        user = os.getuid() if user is None else user
        group = os.getegid() if group is None else group
        return {
            "name_services": "passwd: files [NOTFOUND=return] systemd\ngroup: sss files\n",
            "accounts": f"mira:x:{user}:{group}::/srv/mira:/bin/sh\n",
            "groups": f"mira:x:{group}:\n",
            "directory_service_running": False,
            "account_name": "mira",
            "group": ("mira", []),
        }

    def ensure(self, path, **changes):
        def found(user, group):
            return {**self.lists(), **changes}

        with mock.patch.object(self.tool, "account_lists", found):
            self.tool.ensure_directory(path)

    def test_a_private_group_may_write_to_a_folder_and_its_parent(self):
        parent = self.root / "parent"
        folder = parent / "folder"
        folder.mkdir(parents=True)
        parent.chmod(0o775)
        folder.chmod(0o775)
        self.ensure(folder)
        for changes in (
            {"group": ("mira", ["noor"])},
            {"group": None},
            {"groups": None},
            {"account_name": None},
            {"accounts": self.lists()["accounts"] + f"noor:x:4003:{os.getegid()}::/:/bin/sh\n"},
            {"name_services": "passwd: files ldap\ngroup: files\n"},
            {"directory_service_running": True},
        ):
            with self.subTest(changed=sorted(changes)):
                with self.assertRaisesRegex(self.tool.RegistrationError, "is shared"):
                    self.ensure(folder, **changes)
        folder.chmod(0o777)
        with self.assertRaisesRegex(self.tool.RegistrationError, "chmod go-w"):
            self.ensure(folder)

    def test_an_access_list_which_lets_another_account_write_is_refused(self):
        folder = self.root / "folder"
        folder.mkdir()
        folder.chmod(0o775)
        entries = ((1, 7, 2**32 - 1), (2, 7, os.getuid() + 1), (4, 5, 2**32 - 1), (16, 7, 2**32 - 1), (32, 5, 2**32 - 1))
        os.setxattr(folder, "system.posix_acl_access", struct.pack("<I", 2) + b"".join(struct.pack("<HHI", *entry) for entry in entries))
        with self.assertRaisesRegex(self.tool.RegistrationError, "is shared"):
            self.ensure(folder)


if __name__ == "__main__":
    unittest.main()
