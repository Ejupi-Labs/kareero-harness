"""Run the frozen verifier with separate historical and event checkouts.

The historical product guard and verifier remain unchanged. The event SHA is
never replaced: only the checkout-provenance check is adapted to two roots.
"""
import importlib.util
import os
from pathlib import Path
import re
import sys

HISTORICAL = '598da66e77dbbe92140251b88df38160d74e9e1d'
CHECK_PATHS = ('.github/workflows/linux-desktop.yml', 'tests/linux-desktop/historical-launch.py')


def historical_inputs(workflow, command, environ):
    """Translate the current inputs to the environment expected by the pinned verifier."""
    namespaces = re.findall(r'^ +([A-Z][A-Z0-9_]*)_BUILD_MODE: stock26-product$', workflow, re.M)
    if len(namespaces) != 1:
        raise ValueError('HISTORICAL_INPUT_CONTRACT_UNAVAILABLE')
    suffixes = ('BUILD_MODE', 'SCOPE_MODE')
    if command == 'supervisor':
        suffixes += ('ARTIFACT', 'ARTIFACT_SHA', 'ARTIFACT_BYTES', 'SOURCE', 'DRIVER',
                     'DRIVER_SHA', 'NATIVE_DRIVER_SHA')
    return {f'{namespaces[0]}_{suffix}': environ[f'KAREERO_DESKTOP_{suffix}'] for suffix in suffixes}


def verify_checkouts(baseline, historical, candidate, event, reviewed, expected=HISTORICAL):
    require, git = baseline.require, baseline.git
    require(re.fullmatch('[0-9a-f]{40}', event) is not None
            and re.fullmatch('[0-9a-f]{40}', reviewed) is not None, 'VERIFICATION_HEAD_UNAVAILABLE')
    require(historical.is_absolute() and candidate.is_absolute()
            and historical.is_dir() and candidate.is_dir()
            and not historical.is_symlink() and not candidate.is_symlink()
            and historical != candidate, 'CHECKOUT_ROOT_UNSAFE')
    require(git(historical, 'rev-parse', 'HEAD').strip().decode('ascii') == expected,
            'HISTORICAL_HEAD_MISMATCH')
    require(git(candidate, 'rev-parse', 'HEAD').strip().decode('ascii') == event,
            'CI_HEAD_MISMATCH')
    git(candidate, 'cat-file', '-e', f'{reviewed}^{{commit}}')
    for args in [('diff', '--quiet', reviewed, 'HEAD'), ('diff', '--quiet'), ('diff', '--cached', '--quiet')]:
        git(candidate, *args, '--', *CHECK_PATHS)
    require(not git(candidate, 'ls-files', '--others', '--exclude-standard', '--', *CHECK_PATHS),
            'VERIFICATION_FILES_UNAVAILABLE')

    # Preserve the historical verification-file membership and clean-tree
    # checks, binding them to the historical commit instead of the event tree.
    paths = ('.github/workflows/linux-desktop.yml', 'tests/linux-desktop')
    for args in [('diff', '--quiet', expected, 'HEAD'), ('diff', '--quiet'), ('diff', '--cached', '--quiet')]:
        git(historical, *args, '--', *paths)
    tracked = git(historical, 'ls-files', '-z', '--', 'tests/linux-desktop').split(b'\0')
    expected_files = {item.decode('utf8') for item in tracked if item}
    root = historical / 'tests/linux-desktop'
    require(root.is_dir() and not root.is_symlink() and expected_files, 'VERIFICATION_FILES_UNAVAILABLE')
    actual = set()
    for item in root.rglob('*'):
        require(not item.is_symlink(), 'VERIFICATION_SYMLINK')
        if item.is_file():
            actual.add(item.relative_to(historical).as_posix())
        else:
            require(item.is_dir(), 'VERIFICATION_ENTRY_UNSAFE')
    require(actual == expected_files, 'VERIFICATION_MEMBERSHIP_MISMATCH')
    return expected, event


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ('build', 'supervisor'):
        raise ValueError('HISTORICAL_COMMAND_UNAVAILABLE')
    workspace = Path(os.environ['GITHUB_WORKSPACE'])
    historical, candidate = workspace / 'historical', workspace / 'candidate'
    if Path.cwd() != historical:
        raise ValueError('HISTORICAL_CHECKOUT_UNAVAILABLE')
    sys.path.insert(0, str(historical / 'tests/linux-desktop'))
    import baseline
    workflow = baseline.git(historical, 'show', f'{HISTORICAL}:{CHECK_PATHS[0]}').decode('utf-8')
    os.environ.update(historical_inputs(workflow, sys.argv[1], os.environ))
    event = os.environ.get('GITHUB_SHA', '')
    reviewed = os.environ.get('KAREERO_DESKTOP_SOURCE_REVISION', '')
    baseline.guard_verification = lambda repo: verify_checkouts(baseline, repo, candidate, event, reviewed)
    filename = historical / 'tests/linux-desktop' / (sys.argv[1] + '.py')
    spec = importlib.util.spec_from_file_location('historical_verifier', filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.main()


if __name__ == '__main__':
    sys.exit(main())
