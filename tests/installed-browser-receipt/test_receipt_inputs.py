"""Check the staged launcher against the package and workflow before the build."""

import os
from pathlib import Path
import re
import unittest

from receipt_inputs import SOURCE, TREE


def admitted(launcher, env):
    pair = re.findall(r'^\[\[ "\$revision" == ([0-9a-f]{40}) && "\$tree" == ([0-9a-f]{40}) \]\]$',
                      launcher, re.MULTILINE)
    return pair == [(SOURCE, TREE)] and (env.get('SOURCE'), env.get('SOURCE_TREE')) == (SOURCE, TREE)


class SourceIdentity(unittest.TestCase):
    launcher = Path(__file__).with_name('run_receipt.sh').read_text(encoding='utf-8')

    def test_staged_launcher_and_workflow_identify_the_reviewed_product(self):
        self.assertTrue(admitted(self.launcher, os.environ))

    def test_reject_another_commit_tree_or_second_assertion(self):
        env = {'SOURCE': SOURCE, 'SOURCE_TREE': TREE}
        for field, value in env.items():
            wrong = '0' * 40
            self.assertFalse(admitted(self.launcher.replace(value, wrong), env))
            self.assertFalse(admitted(self.launcher, {**env, field: wrong}))
        self.assertFalse(admitted(self.launcher + '\n' + self.launcher, env))
        self.assertFalse(admitted(self.launcher, {}))
