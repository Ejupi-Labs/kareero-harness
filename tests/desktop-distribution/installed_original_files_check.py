"""Bind the one installed application, the controlled source and both original-file visits."""

from dataclasses import astuple, dataclass
from pathlib import Path
import os
import re

import installed_campaign_cv_visit as campaign
import installed_workspace_visit as first
import installed_workspace_window as windows
from linux_package_smoke import check, git


PRODUCT = 'c2b54c9896f0c54acd1b73a31bb1d56d8251614b'
TREE = 'da41d20e7e05a46dc55e1141277802600283e4c5'
DRIVER = 'tests/desktop-distribution/'
HELPERS = (*campaign.EXTRA_SOURCES, *campaign.WORD_SOURCES)
OBSERVERS = tuple(DRIVER + 'installed_original_files_' + part + '.py'
                  for part in ('records', 'window', 'check', 'visit'))
CONTROLS = tuple(DRIVER + 'test_' + Path(item).name for item in OBSERVERS)
WORKFLOW = '.github/workflows/linux-desktop.yml'
ADDITIONS = (*OBSERVERS, *CONTROLS, DRIVER + 'run_installed_original_files.sh')
EDITS = (WORKFLOW, 'specs/career-campaign-documents/contracts/find-a-saved-file-in-the-packet.md', DRIVER + 'linux_package_smoke.py', DRIVER + 'test_linux_package_smoke.py')
STAGED = tuple(Path(item).name for item in (*HELPERS, *OBSERVERS))


@dataclass(frozen=True)
class Pins:
    first: first.Pins
    campaign: str
    native: str
    verifier: str
    verifier_tree: str

    @classmethod
    def parse(cls, values):
        check(len(values) == 13, 'Wrong number of file visit pins.')
        pins = cls(first.Pins(*values[:9]), *values[9:])
        pins.validate()
        return pins

    def validate(self):
        self.first.validate()
        check(self.first.revision == PRODUCT and self.first.tree == TREE
              and self.verifier != PRODUCT and self.verifier_tree != TREE
              and all(re.fullmatch(r'[a-f0-9]{40}', value) for value in (self.verifier, self.verifier_tree))
              and all(re.fullmatch(r'[a-f0-9]{64}', value) for value in (self.campaign, self.native)),
              'Invalid original-file identities.')

    def values(self):
        return (*astuple(self.first), self.campaign, self.native, self.verifier, self.verifier_tree)

    def fields(self):
        return {**self.first.fields(), 'verifier': self.verifier, 'verifierTree': self.verifier_tree,
                'campaignVerifierSha256': self.campaign, 'sourceInputExecutableSha256': self.native}


def exact_changes(changes):
    expected = sorted(['A\t' + name for name in ADDITIONS] + ['M\t' + name for name in EDITS])
    check(sorted(changes.splitlines()) == expected, 'Unexpected verifier changes.')


def checkout(product, verifier, revision, archive, ordinary, receipt, native):
    check(re.fullmatch(r'[a-f0-9]{40}', revision) and revision != PRODUCT
          and verifier != product and verifier == Path(__file__).resolve().parents[2]
          and git(verifier, 'rev-parse', '--show-toplevel').decode().strip() == str(verifier)
          and git(verifier, 'rev-parse', 'HEAD').decode().strip() == revision
          and not git(verifier, 'status', '--porcelain', '--untracked-files=all', '--ignored')
          and all(row.startswith('H ') for row in git(verifier, 'ls-files', '-v').decode().splitlines()),
          'Unclean or mismatched observer checkout.')
    git(verifier, 'merge-base', '--is-ancestor', PRODUCT, revision)
    exact_changes(git(verifier, 'diff', '--name-status', '--no-renames', PRODUCT, revision).decode())
    tree = git(verifier, 'rev-parse', 'HEAD^{tree}').decode().strip()
    base = first.checkout_pins(product, PRODUCT, TREE, archive, ordinary, receipt)
    for path in (*campaign.OUTER_SOURCES, *campaign.WORD_CONTROL_SOURCES):
        first.checkout_source(product, PRODUCT, path)
    for path in (*CONTROLS, *EDITS, DRIVER + 'run_installed_original_files.sh'):
        first.checkout_source(verifier, revision, path)
    all_names = (*first.FLAT_SOURCES, *STAGED)
    check(len(set(all_names)) == len(all_names), 'Repeated stage name.')
    sources = {Path(path).name: first.checkout_source(product, PRODUCT, path) for path in HELPERS}
    sources.update({Path(path).name: first.checkout_source(verifier, revision, path) for path in OBSERVERS})
    pins = Pins(base, first.source_digest(sources), windows.file_digest(native), revision, tree)
    pins.validate()
    return pins


def verify_stage(home, archive, receipt, pins):
    pins.validate()
    extra_names = STAGED
    report = first.verify_stage(home, archive, receipt, pins.first, extra_inputs=(*extra_names, campaign.NATIVE, campaign.MARKER))
    stage = home.parent
    for name in extra_names:
        campaign.staged(stage / name, 0o440)
    extra = {name: first.bounded_regular(stage / name, first.MAX_SOURCE) for name in extra_names}
    check(first.source_digest(extra) == pins.campaign, 'Wrong campaign observer identity.')
    binary = stage / campaign.NATIVE
    campaign.staged(binary, 0o550)
    with binary.open('rb') as image:
        header = image.read(64)
    check(len(header) == 64 and header[:7] == b'\x7fELF\x02\x01\x01' and int.from_bytes(header[18:20], 'little') == 62
          and windows.file_digest(binary) == pins.native, 'Wrong native source image.')
    campaign.staged(stage / campaign.MARKER, 0o440)
    check(first.bounded_regular(stage / campaign.MARKER, 32) == f'{os.geteuid()}\n'.encode(), 'Wrong native source account.')
    return report
