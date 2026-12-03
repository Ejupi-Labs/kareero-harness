"""Create and verify the immutable public product baseline; no product edits."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile

BASELINE = '4a8b6e2eed1e9a575887f2d0ea774b2a64f31bc0'
TREE = '6a1eba19477bb5419d5a0c7a732108aff0f8de34'
GOVERNANCE = '.specify/memory/constitution.md'
ENTRY = 'src-tauri/src/main.rs'
ENTRY_OLD = '5346e161ed66808a8c2daf8ea56fc291c477ed04'
ENTRY_NEW = '36199d80aeeae70c39d156197eedb21edac10ce1'
ENTRY_SHA256 = '3e012dda5cd6d15c475ae0bda8e9f9a4569a527cc1718bec57e724c364f8e227'
LOCKS = {'package-lock.json':'db902ffc8e9954720e0c4af181e53c90ef2e62a2532fd38135585e454159554b',
         'src-tauri/Cargo.lock':'1c691b421728dbeccd01de01a286da581eb9b0612139fc4a1890dd6ef3d0bbde'}
EXCLUDE = [':(exclude)'+GOVERNANCE,
           ':(exclude).github/workflows/hosted-desktop.yml',
           ':(exclude)specs/001-local-career-goal/hosted-desktop-verification.md',
           ':(exclude)specs/001-local-career-goal/linux-webkit-verification.md',
           ':(exclude)specs/001-local-career-goal/quickstart.md',
           ':(exclude)tests/hosted-desktop/build.ps1',
           ':(exclude)tests/hosted-desktop/runner-preflight.ps1',
           ':(exclude).github/workflows/linux-desktop.yml',
           ':(exclude)tests/linux-desktop/**']

class GuardError(Exception):
    pass

def require(condition, code):
    if not condition:
        raise GuardError(code)

def git(repo, *args):
    env = dict(os.environ, GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL='/dev/null', GIT_ATTR_NOSYSTEM='1')
    result = subprocess.run(['git', '-C', str(repo), *args], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    require(result.returncode == 0, 'GIT_COMMAND_FAILED')
    return result.stdout

def guard_checkout(repo):
    require(git(repo, 'rev-parse', f'{BASELINE}^{{tree}}').strip().decode('ascii') == TREE, 'BASELINE_TREE_MISMATCH')
    governance=repo/GOVERNANCE
    head_entry=git(repo,'ls-tree','HEAD','--',GOVERNANCE).strip()
    index_entry=git(repo,'ls-files','--stage','--',GOVERNANCE).strip()
    require(git(repo,'ls-files','-v','--',GOVERNANCE).strip()==('H '+GOVERNANCE).encode('ascii'),'GOVERNANCE_INDEX_FLAGS_UNSAFE')
    escaped=re.escape(GOVERNANCE.encode('ascii'))
    require(re.fullmatch(rb'100644 blob [0-9a-f]{40}\t'+escaped,head_entry) is not None,'GOVERNANCE_HEAD_UNSAFE')
    require(re.fullmatch(rb'100644 [0-9a-f]{40} 0\t'+escaped,index_entry) is not None,'GOVERNANCE_INDEX_UNSAFE')
    require(governance.is_file() and not governance.is_symlink(),'GOVERNANCE_UNSAFE')
    git(repo,'diff','--quiet','HEAD','--',GOVERNANCE)
    git(repo,'diff','--cached','--quiet',GOVERNANCE)
    entry=git(repo,'ls-tree','HEAD','--',ENTRY).strip()
    require(entry==f'100644 blob {ENTRY_NEW}\t{ENTRY}'.encode('ascii'),'ENTRY_COMMIT_MISMATCH')
    raw=git(repo,'cat-file','blob',f'HEAD:{ENTRY}')
    require(hashlib.sha256(raw).hexdigest()==ENTRY_SHA256,'ENTRY_SHA256_MISMATCH')
    git(repo,'diff','--quiet','HEAD','--',ENTRY)
    git(repo,'diff','--cached','--quiet','--',ENTRY)
    entry_path=repo/ENTRY
    require(entry_path.is_file() and not entry_path.is_symlink() and hashlib.sha256(entry_path.read_bytes()).hexdigest()==ENTRY_SHA256,'ENTRY_WORKTREE_MISMATCH')
    for args in [('diff','--quiet',BASELINE,'HEAD'), ('diff','--quiet'), ('diff','--cached','--quiet')]:
        git(repo, *args, '--', '.', *EXCLUDE, ':(exclude)'+ENTRY)
    require(not git(repo, 'ls-files', '--others', '--exclude-standard', '--', '.', *EXCLUDE), 'CHECKOUT_UNTRACKED')
    guard_automatic_inputs(repo)

def guard_verification(repo):
    reviewed=os.environ.get('KAREERO_DESKTOP_SOURCE_REVISION','')
    ci_head=os.environ.get('GITHUB_SHA','')
    require(re.fullmatch('[0-9a-f]{40}',reviewed) is not None and re.fullmatch('[0-9a-f]{40}',ci_head) is not None,'VERIFICATION_HEAD_UNAVAILABLE')
    require(git(repo,'rev-parse','HEAD').strip().decode('ascii')==ci_head,'CI_HEAD_MISMATCH')
    paths=('.github/workflows/linux-desktop.yml','tests/linux-desktop')
    for args in [('diff','--quiet',reviewed,'HEAD'),('diff','--quiet'),('diff','--cached','--quiet')]:
        git(repo,*args,'--',*paths)
    tracked=git(repo,'ls-files','-z','--','tests/linux-desktop').split(b'\0')
    expected={x.decode('utf8') for x in tracked if x}
    root=repo/'tests/linux-desktop'
    require(root.is_dir() and not root.is_symlink() and expected,'VERIFICATION_FILES_UNAVAILABLE')
    actual=set()
    for p in root.rglob('*'):
        require(not p.is_symlink(),'VERIFICATION_SYMLINK')
        if p.is_file(): actual.add(p.relative_to(repo).as_posix())
        else: require(p.is_dir(),'VERIFICATION_ENTRY_UNSAFE')
    require(actual==expected,'VERIFICATION_MEMBERSHIP_MISMATCH')
    return reviewed,ci_head

def guard_automatic_inputs(root):
    for parent, names in [(root, {'public','.cargo','.npmrc'}), (root / 'src-tauri', {'.cargo'})]:
        require(parent.is_dir() and not parent.is_symlink(), 'INPUT_ROOT_UNSAFE')
        for name in os.listdir(parent):
            folded = name.casefold()
            require(folded not in names and not (parent == root and re.fullmatch(r'\.env(?:\..*)?', folded)), 'AUTOMATIC_INPUT_PRESENT')

def entries(repo):
    raw = git(repo, 'ls-tree','-rz','--full-tree',BASELINE)
    found = {}
    for row in raw.split(b'\0'):
        if not row:
            continue
        match = re.fullmatch(rb'(100644|100755) blob ([0-9a-f]{40})\t([A-Za-z0-9_./-]+)', row)
        require(match is not None, 'BASELINE_ENTRY_UNSUPPORTED')
        mode, oid, name = match.groups()
        path = name.decode('ascii')
        require(path not in found and all(p not in ('.','..','.gitattributes') for p in path.split('/')), 'BASELINE_ENTRY_UNSAFE')
        found[path] = (mode.decode('ascii'), oid.decode('ascii'))
    require(len(found) == 70, 'BASELINE_MEMBERSHIP_UNEXPECTED')
    return found

def candidate_entries(repo):
    result=entries(repo)
    require(result.get(ENTRY)==('100644',ENTRY_OLD),'BASELINE_ENTRY_MISMATCH')
    result[ENTRY]=('100644',ENTRY_NEW)
    return result

def prepare_candidate(repo,root):
    original=entries(repo)
    require(original.get(ENTRY)==('100644',ENTRY_OLD),'BASELINE_ENTRY_MISMATCH')
    prepare(repo,root,original)
    raw=git(repo,'cat-file','blob',f'HEAD:{ENTRY}')
    require(hashlib.sha256(raw).hexdigest()==ENTRY_SHA256,'ENTRY_SHA256_MISMATCH')
    path=root/ENTRY
    require(not path.is_symlink() and blob(path)==ENTRY_OLD,'BASELINE_ENTRY_MISMATCH')
    with path.open('wb') as output:output.write(raw)
    expected=candidate_entries(repo)
    verify(root,expected,True)
    return expected

def blob(path):
    length = path.stat().st_size
    h = hashlib.sha1(f'blob {length}\0'.encode('ascii'))
    with path.open('rb') as f:
        for chunk in iter(lambda: f.read(65536), b''):
            h.update(chunk)
    return h.hexdigest()

def verify(root, expected, initial):
    require(root.is_absolute() and root.is_dir() and not root.is_symlink(), 'SOURCE_ROOT_UNSAFE')
    guard_automatic_inputs(root)
    for name, (_, oid) in expected.items():
        p = root
        for part in name.split('/'):
            p = p / part
            require(not p.is_symlink(), 'SOURCE_SYMLINK')
        require(p.is_file() and blob(p) == oid, 'SOURCE_BLOB_MISMATCH')
    if initial:
        actual = {str(p.relative_to(root).as_posix()) for p in root.rglob('*') if p.is_file()}
        require(actual == set(expected), 'SOURCE_MEMBERSHIP_UNEXPECTED')
    for name, digest in LOCKS.items():
        require(hashlib.sha256((root / name).read_bytes()).hexdigest() == digest, 'LOCKFILE_MISMATCH')

def prepare(repo, root, expected):
    require(root.is_absolute() and not root.exists(), 'SOURCE_ROOT_NOT_FRESH')
    raw = git(repo,'-c','core.autocrlf=false','-c','core.eol=lf','-c','core.attributesFile=/dev/null','archive','--format=tar',BASELINE)
    root.mkdir(mode=0o700, parents=False, exist_ok=False)
    seen = set()
    with tarfile.open(fileobj=io.BytesIO(raw), mode='r:') as archive:
        for member in archive:
            name = member.name.rstrip('/')
            require(name and not name.startswith('/') and all(p not in ('','.','..') for p in name.split('/')), 'ARCHIVE_PATH_UNSAFE')
            if member.isdir():
                continue
            require(member.isfile() and name in expected and name not in seen, 'ARCHIVE_ENTRY_UNEXPECTED')
            dest = root / name
            dest.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            content = archive.extractfile(member)
            require(content is not None, 'ARCHIVE_READ_FAILED')
            with os.fdopen(os.open(dest, os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW, 0o600), 'wb') as output:
                while True:
                    chunk = content.read(65536)
                    if not chunk:
                        break
                    output.write(chunk)
            if expected[name][0] == '100755':
                dest.chmod(0o700)
            seen.add(name)
    require(seen == set(expected), 'ARCHIVE_MEMBERSHIP_UNEXPECTED')
    verify(root, expected, True)

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('action', choices=['prepare','verify'])
    parser.add_argument('--repo', required=True, type=Path)
    parser.add_argument('--source', required=True, type=Path)
    args = parser.parse_args()
    try:
        require(args.repo.is_absolute() and args.source.is_absolute(), 'PATH_NOT_ABSOLUTE')
        guard_checkout(args.repo)
        if args.action == 'prepare':
            expected = prepare_candidate(args.repo,args.source)
        else:
            expected = candidate_entries(args.repo)
            verify(args.source,expected,False)
        guard_checkout(args.repo)
        print(json.dumps({'schema':'linux-desktop-baseline-v2','action':args.action,'result':'PASS',
                          'sourceKind':'CURRENT_CANDIDATE','baselineTree':TREE,'entryBlob':ENTRY_NEW,
                          'entrySha256':ENTRY_SHA256,'files':len(expected),'generatedExtras':'NOT_EXCLUDED' if args.action=='verify' else 'EXCLUDED_AT_PREPARE'}))
    except (GuardError, OSError, ValueError, tarfile.TarError, subprocess.SubprocessError) as error:
        code = str(error) if isinstance(error, GuardError) else 'BASELINE_IO_OR_PROCESS_ERROR'
        print(json.dumps({'schema':'linux-desktop-baseline-v1','action':args.action,'result':'INCOMPLETE','code':code}))
        return 1
    return 0

if __name__ == '__main__':
    sys.exit(main())
