"""Check the same bytes that the Linux packager places in the desktop archive."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/distribution"))
import package_unix as package


# Reduced output from GNU readelf --wide --dynamic --dyn-syms.
SHARED = """\
Dynamic section at offset 0x4010 contains 2 entries:
  Tag        Type                         Name/Value
 0x0000000000000001 (NEEDED)             Shared library: [libdbus-1.so.3]
 0x0000000000000000 (NULL)               0x0

Symbol table '.dynsym' contains 3 entries:
   Num:    Value          Size Type    Bind   Vis      Ndx Name
     0: 0000000000000000     0 NOTYPE  LOCAL  DEFAULT  UND
     1: 0000000000000000     0 FUNC    GLOBAL DEFAULT  UND dbus_threads_init_default@LIBDBUS_1_3 (2)
     2: 0000000000001050    32 FUNC    GLOBAL DEFAULT   12 main
"""


class LinuxDesktopRuntimeTests(unittest.TestCase):
    def inspect(self, report, stderr="", status=0):
        result = subprocess.CompletedProcess([], status, report, stderr)

        def read(args, **kwargs):
            self.assertEqual(args[:4], ["readelf", "--wide", "--dynamic", "--dyn-syms"])
            self.assertEqual(kwargs["env"]["LC_ALL"], "C")
            self.assertEqual(Path(args[-1]).read_bytes(), b"desktop in the archive")
            return result

        with patch.object(subprocess, "run", side_effect=read):
            package.check_linux_desktop_dbus(b"desktop in the archive")

    def test_imported_symbols_are_allowed(self):
        self.inspect(SHARED)

    def test_arm64_dynamic_markers_can_have_no_printed_value(self):
        for tag, name in (("1", "BTI_PLT"), ("3", "PAC_PLT"), ("5", "VARIANT_PCS")):
            marker = f" 0x000000007000000{tag} (AARCH64_{name})    "
            report = SHARED.replace("contains 2 entries", "contains 3 entries").replace(
                " 0x0000000000000000 (NULL)", marker + "\n 0x0000000000000000 (NULL)")
            with self.subTest(name=name):
                self.inspect(report)

    def test_large_symbol_sizes_can_be_hexadecimal(self):
        self.inspect(SHARED.replace("32 FUNC", "0x123456 FUNC"))

    def test_a_partial_last_name_or_damaged_symbol_size_is_incomplete(self):
        for report in (SHARED.replace("main\n", "dbu"),
                       SHARED.replace("32 FUNC", "invalid FUNC"),
                       SHARED.replace("Shared library: [libdbus-1.so.3]", "")):
            with self.subTest(report=report[-40:]), self.assertRaisesRegex(ValueError, "readelf"):
                self.inspect(report)

    def test_a_shared_dependency_does_not_excuse_a_private_implementation(self):
        for name in ("dbus_connection_dispatch", "_dbus_object_tree_dispatch_and_unlock",
                     "dbus_threads_init_default@@LIBDBUS_1_3"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "defines"):
                self.inspect(SHARED.replace("12 main", "12 " + name))

    def test_the_exact_system_dependency_is_required(self):
        for name in ("libother.so", "libdbus-1.so.3.old", "libdbus-1.so.2"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "libdbus-1.so.3"):
                self.inspect(SHARED.replace("libdbus-1.so.3", name))

    def test_an_unavailable_tool_or_incomplete_report_stops_packaging(self):
        with patch.object(subprocess, "run", side_effect=FileNotFoundError()), self.assertRaisesRegex(
                ValueError, "readelf"):
            package.check_linux_desktop_dbus(b"desktop")
        for text in ("", "no symbols", SHARED.partition("Symbol table")[0],
                     SHARED.replace("contains 2 entries", "contains 3 entries"),
                     SHARED.rsplit("\n", 2)[0], SHARED.replace("2: 000", "1: 000"),
                     SHARED.replace("12 main", ""), SHARED.replace("UND\n", "ABS\n"),
                     SHARED.replace("(NULL)", "(DEBUG)")):
            with self.subTest(text=text[-32:]), self.assertRaisesRegex(ValueError, "readelf"):
                self.inspect(text)
        for status, error in ((1, ""), (0, "unexpected end of file")):
            with self.subTest(status=status), self.assertRaisesRegex(ValueError, "readelf"):
                self.inspect(SHARED, error, status)

    @unittest.skipUnless(sys.platform == "linux" and shutil.which("cc") and shutil.which("readelf"),
                         "Native ELF control requires a Linux build environment")
    def test_real_desktop_import_and_competing_export(self):
        with tempfile.TemporaryDirectory() as tmp:
            program = Path(tmp) / "sample"
            for definition in ("", "int dbus_connection_dispatch(void) {return 0;}"):
                source = definition + "\nint main(void) {return 0;}\n"
                subprocess.run(["cc", "-x", "c", "-", "-o", os.fspath(program), "-rdynamic",
                                "-Wl,--no-as-needed", "-l:libdbus-1.so.3"], input=source, text=True, check=True)
                if definition:
                    with self.assertRaisesRegex(ValueError, "defines"):
                        package.check_linux_desktop_dbus(program.read_bytes())
                else:
                    package.check_linux_desktop_dbus(program.read_bytes())
