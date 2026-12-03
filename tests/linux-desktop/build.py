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

def prepare_ordinary_driver(work,run,versions,facts):
    native=Path('/usr/bin/WebKitWebDriver')
    if native.is_symlink() or not native.is_file() or not os.access(native,os.X_OK):raise StageError('WEBKIT_DRIVER_FILE_INVALID')
    native_bytes=native.read_bytes()
    if len(native_bytes)<20 or native_bytes[:6]!=b'\x7fELF\x02\x01' or struct.unpack('<H',native_bytes[18:20])[0]!=62:raise StageError('WEBKIT_DRIVER_ARCH_INVALID')
    native_sha=hashlib.sha256(native_bytes).hexdigest()
    help_text=run('webkit-driver-help',[str(native),'--help']).read_text(encoding='utf8',errors='strict')
    if '--port' not in help_text or '--host' not in help_text:raise StageError('WEBKIT_DRIVER_HELP_INVALID')
    owner=run('webkit-driver-owner',['dpkg-query','-S',str(native)]).read_text(encoding='utf8',errors='strict').strip()
    if owner not in (f'webkitgtk-webdriver: {native}',f'webkitgtk-webdriver:amd64: {native}'):raise StageError('WEBKIT_DRIVER_OWNER_MISMATCH')
    names=('webkitgtk-webdriver','libwebkit2gtk-4.1-0','libwebkit2gtk-4.1-dev')
    package_text=run('webkit-package-identities',['dpkg-query','-W','-f=${Package}|${Version}|${Architecture}|${db:Status-Status}\n',*names]).read_text(encoding='utf8',errors='strict')
    packages={}
    for line in package_text.splitlines():
        fields=line.split('|')
        if len(fields)!=4 or fields[0] not in names or fields[0] in packages or fields[2:]!=['amd64','installed']:raise StageError('WEBKIT_PACKAGE_IDENTITY_MISMATCH')
        packages[fields[0]]=fields[1]
    if set(packages)!=set(names) or set(packages.values())!={'2.52.6-0ubuntu0.26.04.2'} or versions['webkit']!='2.52.6':raise StageError('WEBKIT_PACKAGE_VERSION_MISMATCH')
    library=Path('/usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0').resolve(strict=True)
    library_sha='1ea3a04e7ba00893d151465847e75dde764798f03ee73beeec063fdec58394fb'
    if not library.is_file() or hashlib.sha256(library.read_bytes()).hexdigest()!=library_sha:raise StageError('WEBKIT_LIBRARY_IDENTITY_MISMATCH')
    library_owner=run('webkit-library-owner',['dpkg-query','-S',str(library)]).read_text(encoding='utf8',errors='strict').strip()
    if library_owner not in (f'libwebkit2gtk-4.1-0: {library}',f'libwebkit2gtk-4.1-0:amd64: {library}'):raise StageError('WEBKIT_LIBRARY_OWNER_MISMATCH')
    pc_dir=run('webkit-pc-dir',['pkg-config','--variable=pcfiledir','webkit2gtk-4.1']).read_text(encoding='utf8',errors='strict').strip()
    pc=Path(pc_dir)/'webkit2gtk-4.1.pc'
    if not pc.is_absolute() or pc.is_symlink() or not pc.is_file():raise StageError('WEBKIT_PC_FILE_INVALID')
    pc_owner=run('webkit-pc-owner',['dpkg-query','-S',str(pc)]).read_text(encoding='utf8',errors='strict').strip()
    if pc_owner not in (f'libwebkit2gtk-4.1-dev: {pc}',f'libwebkit2gtk-4.1-dev:amd64: {pc}'):raise StageError('WEBKIT_PC_OWNER_MISMATCH')
    verified=run('webkit-package-verify',['dpkg','--verify','webkitgtk-webdriver']).read_text(encoding='utf8',errors='strict')
    if verified.strip() or hashlib.sha256(native.read_bytes()).hexdigest()!=native_sha:raise StageError('WEBKIT_DRIVER_PACKAGE_VERIFY_FAILED')
    facts['webkitBinding']={'pkgConfigVersion':versions['webkit'],'packageVersions':packages,'architecture':'amd64',
                            'driverBytes':len(native_bytes),'driverSha256':native_sha,'packageVerifyClean':True,
                            'pcFileSha256':hashlib.sha256(pc.read_bytes()).hexdigest(),'librarySha256':library_sha,'helpOptionsChecked':True}
    crate=work/'tauri-driver-2.2.0.crate'
    run('driver-download',['curl','--fail','--silent','--show-error','--location','--proto','=https','--max-time','90','--output',str(crate),DRIVER_URL])
    if hashlib.sha256(crate.read_bytes()).hexdigest()!=DRIVER_SHA:raise StageError('DRIVER_CRATE_HASH_MISMATCH')
    extracted=work/'driver-source';extracted.mkdir(mode=0o700)
    with tarfile.open(crate,'r:gz') as archive:archive.extractall(extracted,filter='data')
    driver_source=extracted/'tauri-driver-2.2.0'
    metadata=tomllib.loads((driver_source/'Cargo.toml').read_text(encoding='utf8'))
    if metadata.get('package',{}).get('name')!='tauri-driver' or metadata.get('package',{}).get('version')!='2.2.0' or not (driver_source/'Cargo.lock').is_file():raise StageError('DRIVER_SOURCE_INVALID')
    driver_root=work/'driver'
    run('driver-install',['cargo','install','--locked','--path',str(driver_source),'--root',str(driver_root)])
    driver=driver_root/'bin/tauri-driver';driver_sha=hashlib.sha256(driver.read_bytes()).hexdigest()
    facts['driverSha256']=driver_sha;facts['driverCrateSha256']=DRIVER_SHA;facts['driverVersionFromVerifiedCrate']='2.2.0'
    run('driver-help',[str(driver),'--help'])
    if hashlib.sha256(driver.read_bytes()).hexdigest()!=driver_sha or hashlib.sha256(native.read_bytes()).hexdigest()!=native_sha:raise StageError('DRIVER_CHANGED')
    if hashlib.sha256(library.read_bytes()).hexdigest()!=library_sha:raise StageError('WEBKIT_LIBRARY_IDENTITY_MISMATCH')
    return driver,driver_sha,native_sha

def build_stock26():
    facts={'schema':'ubuntu-desktop-build-v1','mode':'stock26-product','outcome':'INCOMPLETE','stage':'INITIAL',
           'baseline':baseline.BASELINE,'tree':baseline.TREE,'commands':{},'lockForwarding':False,'archiveRechecked':False,
           'artifactSha256':None,'artifactBytes':None,'elfMachine':None,'startupUnit':'NOT_RUN','failurePostAudit':'NOT_NEEDED'}
    repo=Path.cwd();source=None;expected=None;work=None
    env=dict(os.environ,RUSTUP_TOOLCHAIN='1.96.0',PYTHONDONTWRITEBYTECODE='1')
    def run(name,argv,cwd=None):
        facts['stage']=name;facts['commands'][name]=None
        with (work/(name+'.log')).open('xb') as log:
            result=subprocess.run(argv,cwd=cwd,env=env,stdout=log,stderr=subprocess.STDOUT,check=False)
        facts['commands'][name]=result.returncode
        if result.returncode!=0:raise StageError(name.upper()+'_FAILED')
        return work/(name+'.log')
    try:
        os_release=Path('/etc/os-release').read_text(encoding='utf8')
        if os.uname().machine!='x86_64' or not re.search(r'^ID=ubuntu$',os_release,re.M) or not re.search(r'^VERSION_ID=(?:"26\.04"|26\.04)$',os_release,re.M):raise StageError('OS_IDENTITY_UNKNOWN')
        facts['os']='ubuntu-26.04-x86_64'
        work=Path(tempfile.mkdtemp(prefix='kareero-desktop-stock26-build-',dir=Path(os.environ['RUNNER_TEMP']).resolve(strict=True)));work.chmod(0o700)
        source=work/'source';env['CARGO_TARGET_DIR']=str(work/'target')
        facts['stage']='BASELINE_PREPARE';baseline.guard_checkout(repo);facts['sourceHead'],facts['ciHead']=baseline.guard_verification(repo)
        expected=baseline.prepare_candidate(repo,source)
        run('rustup-install',['rustup','toolchain','install','1.96.0','--profile','minimal'])
        run('rustup-target',['rustup','target','add','x86_64-unknown-linux-gnu','--toolchain','1.96.0'])
        versions={}
        for name,argv in [('node',['node','--version']),('npm',['npm','--version']),('rustc',['rustc','--version']),('cargo',['cargo','--version']),('arch',['uname','-m']),('node-arch',['node','-p','process.arch']),('webkit',['pkg-config','--modversion','webkit2gtk-4.1'])]:
            versions[name]=run(name,argv).read_text(encoding='utf8',errors='strict').strip()
        if versions['node']!='v24.18.1' or not versions['rustc'].startswith('rustc 1.96.0 ') or versions['arch']!='x86_64' or versions['node-arch']!='x64':raise StageError('TOOLCHAIN_VERSION_MISMATCH')
        facts['versions']=versions
        unit=work/'startup-entry-unit'
        run('startup-unit-compile',['rustc','--edition','2024','--test','--target','x86_64-unknown-linux-gnu','src-tauri/src/main.rs','-o',str(unit)],source)
        unit_log=run('startup-unit',[str(unit),'--test-threads=1'],source).read_text(encoding='utf8',errors='strict')
        names=re.findall(r'^test (\S+) \.\.\. ok\s*$',unit_log,re.M)
        required={'tests::linux_sandbox_handoff_only_skips_the_exact_safe_environment','tests::sandbox_command_preserves_os_arguments_and_sets_only_required_overrides'}
        if len(names)!=2 or set(names)!=required or not re.search(r'^running 2 tests\s*$',unit_log,re.M) or not re.search(r'^test result: ok\. 2 passed; 0 failed;',unit_log,re.M):raise StageError('STARTUP_UNIT_MEMBERSHIP_UNKNOWN')
        baseline.verify(source,expected,False);baseline.guard_checkout(repo);baseline.guard_verification(repo);facts['startupUnit']='PASS'
        run('npm-ci',['npm','ci','--no-audit','--no-fund'],source)
        log=run('tauri-build',['npm','run','tauri','--','build','--verbose','--target','x86_64-unknown-linux-gnu','--','--locked'],source)
        if not re.search(r'cargo[^\r\n]*--locked',log.read_text(encoding='utf8',errors='replace'),re.IGNORECASE):raise StageError('CARGO_LOCKED_FORWARDING_UNPROVED')
        facts['lockForwarding']=True;facts['stage']='BASELINE_AFTER'
        baseline.verify(source,expected,False);baseline.guard_checkout(repo);baseline.guard_verification(repo);facts['archiveRechecked']=True
        artifact=work/'target/x86_64-unknown-linux-gnu/release/kareero';facts['stage']='ARTIFACT'
        if artifact.is_symlink() or not artifact.is_file():raise StageError('ARTIFACT_FILE_INVALID')
        data=artifact.read_bytes()
        if len(data)<20 or data[:6]!=b'\x7fELF\x02\x01' or struct.unpack('<H',data[18:20])[0]!=62:raise StageError('ARTIFACT_NOT_ELF_X86_64')
        facts['artifactSha256']=hashlib.sha256(data).hexdigest();facts['artifactBytes']=len(data);facts['elfMachine']='x86_64'
        if facts['artifactSha256']!='0f724ff930ffd6a65260e8c5a188a51fa72ac6faf2f0379328576309c1401390' or facts['artifactBytes']!=13756224:raise StageError('RELEASE_ARTIFACT_PIN_MISMATCH')
        facts['stage']='DRIVER_BINDING';driver,driver_sha,native_sha=prepare_ordinary_driver(work,run,versions,facts)
        baseline.verify(source,expected,False);baseline.guard_checkout(repo);baseline.guard_verification(repo)
        if hashlib.sha256(artifact.read_bytes()).hexdigest()!=facts['artifactSha256']:raise StageError('ARTIFACT_CHANGED')
        with open(os.environ['GITHUB_OUTPUT'],'a',encoding='utf8') as out:
            out.write('artifact={}\nartifact_sha={}\nartifact_bytes={}\nsource={}\ndriver={}\ndriver_sha={}\nnative_driver_sha={}\n'.format(artifact,facts['artifactSha256'],facts['artifactBytes'],source,driver,driver_sha,native_sha))
        facts['stage']='COMPLETE';facts['outcome']='PASS'
    except (StageError,baseline.GuardError,OSError,ValueError,KeyError,subprocess.SubprocessError,tarfile.TarError) as error:
        facts['reason']=str(error) if isinstance(error,(StageError,baseline.GuardError)) else 'BUILD_IO_OR_PROCESS_ERROR'
        if source is not None and expected is not None and source.is_dir():
            try:baseline.verify(source,expected,False);baseline.guard_checkout(repo);facts['failurePostAudit']='MATCHED'
            except (baseline.GuardError,OSError,ValueError,subprocess.SubprocessError):facts['failurePostAudit']='MISMATCH_OR_UNKNOWN'
    print(json.dumps(facts,sort_keys=True))
    return 0 if facts['outcome']=='PASS' else 1

def main():
    if os.environ.get('KAREERO_DESKTOP_BUILD_MODE')=='stock26-product':return build_stock26()
    print(json.dumps({'schema':'linux-desktop-build-v1','outcome':'INCOMPLETE','reason':'LEGACY_BASELINE_INELIGIBLE'},sort_keys=True));return 1
    facts = {'schema':'linux-desktop-build-v1','stage':'initial','outcome':'INCOMPLETE',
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
        work = Path(tempfile.mkdtemp(prefix='kareero-desktop-linux-', dir=temp))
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
                          ('packages',['dpkg-query','-W','-f=${Package}=${Version}\n','webkit2gtk-driver','libwebkit2gtk-4.1-0','libwebkit2gtk-4.1-dev','xvfb','openbox','bubblewrap','xsettingsd','x11-utils','libxres1','imagemagick'])]:
            versions[name] = run(name,argv).read_text(encoding='utf8',errors='strict').strip()
        if versions['node'] != 'v24.18.1' or not versions['rustc'].startswith('rustc 1.96.0 ') or versions['arch']!='x86_64' or versions['node-arch']!='x64':
            raise StageError('TOOLCHAIN_VERSION_MISMATCH')
        facts['versions'] = versions
        stage('webkit-driver-binding')
        native=Path('/usr/bin/WebKitWebDriver')
        if native.is_symlink() or not native.is_file() or not os.access(native,os.X_OK):
            raise StageError('WEBKIT_DRIVER_FILE_INVALID')
        native_bytes=native.read_bytes()
        if len(native_bytes)<20 or native_bytes[:6]!=b'\x7fELF\x02\x01' or struct.unpack('<H',native_bytes[18:20])[0]!=62:
            raise StageError('WEBKIT_DRIVER_ARCH_INVALID')
        native_sha=hashlib.sha256(native_bytes).hexdigest()
        help_text=run('webkit-driver-help',[str(native),'--help']).read_text(encoding='utf8',errors='strict')
        if '--port' not in help_text or '--host' not in help_text:
            raise StageError('WEBKIT_DRIVER_HELP_INVALID')
        native_owner=run('webkit-driver-owner',['dpkg-query','-S',str(native)]).read_text(encoding='utf8',errors='strict').strip()
        if native_owner not in (f'webkit2gtk-driver: {native}',f'webkit2gtk-driver:amd64: {native}'):
            raise StageError('WEBKIT_DRIVER_OWNER_MISMATCH')
        package_names=('webkit2gtk-driver','libwebkit2gtk-4.1-0','libwebkit2gtk-4.1-dev')
        package_text=run('webkit-package-identities',['dpkg-query','-W','-f=${Package}|${Version}|${Architecture}|${db:Status-Status}\n',*package_names]).read_text(encoding='utf8',errors='strict')
        packages={}
        for line in package_text.splitlines():
            fields=line.split('|')
            if len(fields)!=4 or fields[0] not in package_names or fields[0] in packages or fields[2:]!=['amd64','installed']:
                raise StageError('WEBKIT_PACKAGE_IDENTITY_MISMATCH')
            packages[fields[0]]=fields[1]
        if set(packages)!=set(package_names) or len(set(packages.values()))!=1 or not re.fullmatch(r'(?:\d+:)?'+re.escape(versions['webkit'])+r'(?:[-+~].*)?',packages['webkit2gtk-driver']):
            raise StageError('WEBKIT_PACKAGE_VERSION_MISMATCH')
        pc_dir=run('webkit-pc-dir',['pkg-config','--variable=pcfiledir','webkit2gtk-4.1']).read_text(encoding='utf8',errors='strict').strip()
        pc=Path(pc_dir)/'webkit2gtk-4.1.pc'
        if not pc.is_absolute() or pc.is_symlink() or not pc.is_file():
            raise StageError('WEBKIT_PC_FILE_INVALID')
        pc_owner=run('webkit-pc-owner',['dpkg-query','-S',str(pc)]).read_text(encoding='utf8',errors='strict').strip()
        if pc_owner not in (f'libwebkit2gtk-4.1-dev: {pc}',f'libwebkit2gtk-4.1-dev:amd64: {pc}'):
            raise StageError('WEBKIT_PC_OWNER_MISMATCH')
        verify=run('webkit-package-verify',['dpkg','--verify','webkit2gtk-driver']).read_text(encoding='utf8',errors='strict')
        if verify.strip() or hashlib.sha256(native.read_bytes()).hexdigest()!=native_sha:
            raise StageError('WEBKIT_DRIVER_PACKAGE_VERIFY_FAILED')
        facts['webkitBinding']={'pkgConfigVersion':versions['webkit'],'packageVersions':packages,'architecture':'amd64',
                                'driverBytes':len(native_bytes),'driverSha256':native_sha,'packageVerifyClean':True,
                                'pcFileSha256':hashlib.sha256(pc.read_bytes()).hexdigest(),'helpOptionsChecked':True}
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
        if facts['artifactSha256']!='8aa3091ae3e8c3678480163ae186d43481a59e97a5968d5bd440a4755ddb550b':
            raise StageError('RELEASE_ARTIFACT_PIN_MISMATCH')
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
            out.write('artifact={}\nartifact_sha={}\nsource={}\ndriver={}\ndriver_sha={}\nnative_driver_sha={}\n'.format(artifact,facts['artifactSha256'],source,driver,facts['driverSha256'],native_sha))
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
