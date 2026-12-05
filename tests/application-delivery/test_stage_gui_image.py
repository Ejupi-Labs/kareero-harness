import json
import pathlib
import tempfile
import unittest

from stage_gui_image import cargo_image


class GuiArtifactSelection(unittest.TestCase):
    def test_only_one_opt_in_library_test_can_be_staged(self):
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            image = root / "kareero_lib-test.exe"
            image.touch()
            report = root / "build.jsonl"
            row = {"reason":"compiler-artifact", "target":{"name":"kareero_lib"}, "features":[],
                   "profile":{"test":True}, "executable":str(image)}
            report.write_text(json.dumps(row))
            with self.assertRaisesRegex(ValueError, "opt-in"):
                cargo_image(report)
            row["features"] = ["gui-network-qualification"]
            report.write_text(json.dumps(row))
            self.assertEqual(cargo_image(report), image.resolve())
            report.write_text((json.dumps(row) + "\n") * 2)
            with self.assertRaisesRegex(ValueError, "exactly one"):
                cargo_image(report)
