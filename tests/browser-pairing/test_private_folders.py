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
            "alternate_accounts": "",
            "alternate_groups": "",
            "user_records": [],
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

    def test_a_private_folder_below_a_shared_one_is_refused(self):
        parent = self.root / "parent"
        folder = parent / "folder"
        folder.mkdir(parents=True)
        folder.chmod(0o700)
        for mode, changes in ((0o775, {"group": ("mira", ["noor"])}), (0o777, {})):
            with self.subTest(mode=oct(mode)):
                parent.chmod(mode)
                with self.assertRaisesRegex(self.tool.RegistrationError, "is shared"):
                    self.ensure(folder, **changes)

    def test_the_lists_and_records_of_other_local_sources_count(self):
        folder = self.root / "folder"
        folder.mkdir()
        folder.chmod(0o775)
        services = {"name_services": "passwd: files altfiles\ngroup: files altfiles systemd\n"}
        self.ensure(folder, **services, user_records=["noor.user", "notes"])
        for changes in (
            {"alternate_accounts": None},
            {"alternate_groups": None},
            {"alternate_groups": f"mira:x:{os.getegid()}:noor\n"},
            {"alternate_accounts": f"noor:x:4003:{os.getegid()}::/:/bin/sh\n"},
            {"user_records": None},
            {"user_records": ["mira.group"]},
            {"user_records": [f"{os.getegid()}.group"]},
            {"user_records": ["noor:mira.membership"]},
            {"user_records": ["mira.user"]},
        ):
            with self.subTest(changed=sorted(changes)):
                with self.assertRaisesRegex(self.tool.RegistrationError, "is shared"):
                    self.ensure(folder, **{**services, **changes})

    def test_a_record_folder_which_cannot_be_read_tells_nothing_unless_it_is_the_administrators(self):
        opened, closed = self.root / "opened", self.root / "closed"
        opened.mkdir()
        (opened / "mira.group").write_text("{}")
        closed.mkdir()
        self.assertEqual(self.tool.user_records([opened, self.root / "absent"], os.getuid()), ["mira.group"])
        self.assertIsNone(self.tool.user_records([opened / "mira.group"], os.getuid()))
        closed.chmod(0)
        self.addCleanup(closed.chmod, 0o700)
        with mock.patch.object(self.tool.os, "listdir", side_effect=PermissionError):
            self.assertEqual(self.tool.user_records([closed], os.getuid()), [])
            self.assertIsNone(self.tool.user_records([closed], os.getuid() + 1))

    def test_a_shared_folder_of_the_system_gets_no_command_to_run(self):
        folder = self.root / "folder"
        folder.mkdir(mode=0o700)
        root = Path("/")
        with mock.patch.object(self.tool, "only_owner_writes", lambda path, metadata: path != root):
            with self.assertRaisesRegex(self.tool.RegistrationError, "an administrator has to change it") as refused:
                self.tool.ensure_directory(folder)
        self.assertNotIn("chmod", str(refused.exception))

    def test_pairing_is_refused_while_a_group_can_change_the_data_folder_of_kareero(self):
        data = self.root / "data"
        app = data / "com.ejupilabs.kareero"
        app.mkdir(parents=True)
        app.chmod(0o775)
        environment = {"HOME": str(self.root), "XDG_DATA_HOME": str(data)}
        arguments = [str(TOOL), "install", "--browser", "firefox", "--host", str(self.root / "kareero-listing-host"),
                     "--system-root", str(self.root / "no-system")]
        with mock.patch.object(self.tool, "account_lists", lambda user, group: self.lists()):
            with mock.patch.dict(os.environ, environment), mock.patch.object(sys, "argv", arguments):
                with self.assertRaisesRegex(self.tool.RegistrationError, "Open Kareero once"):
                    self.tool.main()
        self.assertEqual(list(app.iterdir()), [])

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
