"""Check how the guard of the test list follows invented Rust sources, and what its report says."""
import importlib.util
import unittest
from pathlib import Path


spec = importlib.util.spec_from_file_location(
    "guard", Path(__file__).resolve().parents[1] / "tests" / "check_every_test_is_run.py")
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


TESTS = '''pub const CHILD: &str = "child_test";

#[test]
#[ignore = "started by another test"]
fn child_test() {}
'''
STARTING = '''#[test]
fn parent_test() {
    start(super::CHILD);
}
'''


def starts(parent_file, inner_file=STARTING, root="mod a;\nmod other;\n"):
    """Say whether the ignored test counts as started, with these files of an invented crate."""
    sources = {"crate/src/lib.rs": root, "crate/src/other.rs": TESTS, "crate/src/a.rs": parent_file,
               "crate/src/a/inner.rs": inner_file}
    return guard.Starters(sources, []).starts("child_test", "crate/src/other.rs")


class ConstantFromAParentInAnotherFile(unittest.TestCase):
    def test_a_constant_which_the_parent_file_takes_in_is_followed(self):
        for use in ("use crate::other::CHILD;", "use crate::other::{CHILD};", "use crate::other::*;"):
            with self.subTest(use=use):
                self.assertTrue(starts(use + "\nmod inner;\n"))

    def test_a_constant_which_the_parent_does_not_take_in_is_not_followed(self):
        for parent in ("mod inner;\n", "use crate::elsewhere::CHILD;\nmod inner;\n",
                       "// use crate::other::CHILD;\nmod inner;\n"):
            with self.subTest(parent=parent):
                self.assertFalse(starts(parent))

    def test_the_parent_in_the_same_file_is_followed_as_before(self):
        same = "use crate::other::CHILD;\nmod tests {\n    #[test]\n    fn parent_test() {\n        start(super::CHILD);\n    }\n}\n"
        self.assertTrue(starts(same, inner_file=""))


if __name__ == "__main__":
    unittest.main()
