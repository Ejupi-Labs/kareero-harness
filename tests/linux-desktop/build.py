"""Build one exact Linux release and install the pinned official W3C intermediary."""
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import tomllib

import baseline

DRIVER_SHA = 'e30cb8c0fed79ad2b125538070ab988296d72dfb67db7acfb2c53a020b26ad31'
DRIVER_URL = 'https://static.crates.io/crates/tauri-driver/tauri-driver-2.2.0.crate'

class StageError(Exception):
    pass

def main():
    facts = {'schema':'kar13-linux-build-v1','stage':'initial','outcome':'INCOMPLETE',
             'commands':{},'baseline':baseline.BASELINE,'tree':baseline.TREE,
             'artifactSha256':None,'artifactBytes':None,'elfMachine':None,'driverSha256':None,
             'lockForwarding':False,'archiveRechecked':False,'failurePostAudit':'NOT_NEEDED'}
    repo = Path.cwd()
    source = None
    expected = None
    work = None
    env = dict(os.environ, RUSTUP_TOOLCHAIN='1.96.0', PYTHONDONTWRITEBYTECODE='1')
    def stage(name):
        facts['stage'] = name
    def run(name, argv, cwd=None):
        stage(name)
        facts['commands'][name] = None
        with (work / f'{name}.log').open('xb') as log:
            proc = subprocess.run(argv, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT, check=False)
        facts['commands'][name] = proc.returncode
        if proc.returncode != 0:
            raise StageError(name.upper() + '_FAILED')
        return work / f'{name}.log'
    try:
        temp = Path(os.environ['RUNNER_TEMP']).resolve(strict=True)
        work = Path(tempfile.mkdtemp(prefix='kar13-linux-', dir=temp))
        work.chmod(0o700)
        source = work / 'source'
        env['CARGO_TARGET_DIR'] = str(work / 'target')
        stage('baseline-prepare')
        baseline.guard_checkout(repo)
        facts['sourceHead'],facts['ciHead']=baseline.guard_verification(repo)
        expected = baseline.entries(repo)
        baseline.prepare(repo,source,expected)
        run('rustup-install',['rustup','toolchain','install','1.96.0','--profile','minimal'])
        run('rustup-target',['rustup','target','add','x86_64-unknown-linux-gnu','--toolchain','1.96.0'])
        versions = {}
        for name,argv in [('node',['node','--version']),('npm',['npm','--version']),
                          ('rustc',['rustc','--version']),('cargo',['cargo','--version']),
                          ('arch',['uname','-m']),('node-arch',['node','-p','process.arch']),
                          ('webkit',['pkg-config','--modversion','webkit2gtk-4.1']),
                          ('webkit-driver',['/usr/bin/WebKitWebDriver','--version']),
                          ('packages',['dpkg-query','-W','-f=${Package}=${Version}\n','webkit2gtk-driver','libwebkit2gtk-4.1-dev','xvfb','openbox','bubblewrap','xsettingsd','x11-utils','imagemagick'])]:
            versions[name] = run(name,argv).read_text(encoding='utf8',errors='strict').strip()
        if versions['node'] != 'v24.18.1' or not versions['rustc'].startswith('rustc 1.96.0 ') or versions['arch']!='x86_64' or versions['node-arch']!='x64':
            raise StageError('TOOLCHAIN_VERSION_MISMATCH')
        facts['versions'] = versions
        run('npm-ci',['npm','ci','--no-audit','--no-fund'],source)
        log = run('tauri-build',['npm','run','tauri','--','build','--verbose','--target','x86_64-unknown-linux-gnu','--','--locked'],source)
        stage('cargo-forwarding')
        if not re.search(r'cargo[^\r\n]*--locked',log.read_text(encoding='utf8',errors='replace'),re.IGNORECASE):
            raise StageError('CARGO_LOCKED_FORWARDING_UNPROVED')
        facts['lockForwarding'] = True
        stage('baseline-after')
        baseline.verify(source,expected,False)
        baseline.guard_checkout(repo)
        baseline.guard_verification(repo)
        facts['archiveRechecked'] = True
        artifact = work / 'target/x86_64-unknown-linux-gnu/release/kareero'
        stage('artifact')
        header = artifact.read_bytes()[:20]
        if len(header) < 20 or header[:4] != b'\x7fELF' or header[4:6] != b'\x02\x01' or struct.unpack('<H',header[18:20])[0] != 62:
            raise StageError('ARTIFACT_NOT_ELF_X86_64')
        facts['artifactSha256'] = hashlib.sha256(artifact.read_bytes()).hexdigest()
        facts['artifactBytes'] = artifact.stat().st_size
        facts['elfMachine'] = 'x86_64'
        crate = work / 'tauri-driver-2.2.0.crate'
        run('driver-download',['curl','--fail','--silent','--show-error','--location','--proto','=https','--max-time','90','--output',str(crate),DRIVER_URL])
        stage('driver-identity')
        if hashlib.sha256(crate.read_bytes()).hexdigest() != DRIVER_SHA:
            raise StageError('DRIVER_CRATE_HASH_MISMATCH')
        extracted = work / 'driver-source'; extracted.mkdir(mode=0o700)
        with tarfile.open(crate,'r:gz') as archive:
            archive.extractall(extracted,filter='data')
        driver_source = extracted / 'tauri-driver-2.2.0'
        metadata = tomllib.loads((driver_source / 'Cargo.toml').read_text(encoding='utf8'))
        if metadata.get('package',{}).get('name') != 'tauri-driver' or metadata.get('package',{}).get('version') != '2.2.0' or not (driver_source / 'Cargo.lock').is_file():
            raise StageError('DRIVER_SOURCE_INVALID')
        driver_root = work / 'driver'
        run('driver-install',['cargo','install','--locked','--path',str(driver_source),'--root',str(driver_root)])
        driver = driver_root / 'bin/tauri-driver'
        facts['driverSha256'] = hashlib.sha256(driver.read_bytes()).hexdigest()
        facts['driverCrateSha256'] = DRIVER_SHA
        facts['driverVersionFromVerifiedCrate']='2.2.0'
        run('driver-help',[str(driver),'--help'])
        stage('final-baseline')
        baseline.verify(source,expected,False)
        baseline.guard_checkout(repo)
        baseline.guard_verification(repo)
        with open(os.environ['GITHUB_OUTPUT'],'a',encoding='utf8') as out:
            out.write('artifact={}\nartifact_sha={}\nsource={}\ndriver={}\ndriver_sha={}\n'.format(artifact,facts['artifactSha256'],source,driver,facts['driverSha256']))
        facts['stage']='complete';facts['outcome']='PASS'
    except (StageError,baseline.GuardError,OSError,ValueError,KeyError,subprocess.SubprocessError,tarfile.TarError) as error:
        facts['reason'] = str(error) if isinstance(error,(StageError,baseline.GuardError)) else 'BUILD_IO_OR_PROCESS_ERROR'
        if source is not None and expected is not None and source.is_dir():
            try:
                baseline.verify(source,expected,False)
                baseline.guard_checkout(repo)
                facts['failurePostAudit']='MATCHED'
            except (baseline.GuardError,OSError,ValueError,subprocess.SubprocessError):
                facts['failurePostAudit']='MISMATCH_OR_UNKNOWN'
    print(json.dumps(facts,sort_keys=True))
    return 0 if facts['outcome'] == 'PASS' else 1

if __name__ == '__main__':
    sys.exit(main())
