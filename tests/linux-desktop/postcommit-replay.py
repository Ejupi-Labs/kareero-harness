"""Run source-level replay evidence using REPLAY_SOURCE and REPLAY_ARTIFACT."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import baseline

def main():
    facts={'schema':'linux-postcommit-replay-v1','scope':'native-postcommit-seam-and-ts-replay','result':'INCOMPLETE','rustExit':None,'tsExit':None,'tsReplayExit':None,'rustOneCase':False,'tsCases':False,'tsStickyReplay':False,'baselineRechecked':False}
    try:
        repo=Path.cwd();source=Path(os.environ['REPLAY_SOURCE']);artifact=Path(os.environ['REPLAY_ARTIFACT'])
        expected=baseline.entries(repo);baseline.verify(source,expected,False);baseline.guard_checkout(repo);baseline.guard_verification(repo)
        env=dict(os.environ,RUSTUP_TOOLCHAIN='1.96.0',CARGO_TARGET_DIR=str(artifact.parents[2]),PYTHONDONTWRITEBYTECODE='1')
        logs=Path(tempfile.mkdtemp(prefix='postcommit-replay-',dir=os.environ['RUNNER_TEMP']))
        def run(name,args):
            with (logs/f'{name}.log').open('xb') as out:
                p=subprocess.run(args,cwd=source,env=env,stdout=out,stderr=subprocess.STDOUT,check=False)
            return p.returncode,(logs/f'{name}.log').read_text(encoding='utf8',errors='replace')
        facts['rustExit'],rust=run('rust',['cargo','test','--manifest-path','src-tauri/Cargo.toml','--locked','--target','x86_64-unknown-linux-gnu','lost_ack_after_commit_replays_original_row'])
        facts['rustOneCase']=bool(re.search(r'test\s+[^\r\n]*lost_ack_after_commit_replays_original_row\s+\.\.\.\s+ok',rust) and re.search(r'test result: ok\. 1 passed;',rust))
        adapter_report=logs/'adapter.json'
        facts['tsExit'],_=run('typescript',['npm','run','test','--','src/local-goals.test.ts','--reporter=json',f'--outputFile={adapter_report}'])
        adapter_titles={
            'uses Unicode White_Space, normalizes aim line endings, and leaves other characters intact',
            'enforces scalar limits, forbidden characters and rejects unpaired surrogates',
            'allocates canonical cryptographic v4 identifiers',
            'distinguishes an empty successful read from malformed and failed reads',
            'checks identity and full record on reads and successful saves',
            'accepts title-only confirmation, and treats transport or unrecognized errors as unknown',
            'does not promote a malformed no-write error into a definitive outcome',
            'treats a missing acknowledgment as unknown without inventing a no-write result',
        }
        if adapter_report.is_file() and not adapter_report.is_symlink() and adapter_report.stat().st_size<=1024*1024:
            adapter=json.loads(adapter_report.read_text(encoding='utf8'))
            adapter_files=adapter.get('testResults',[])
            if len(adapter_files)==1 and Path(adapter_files[0].get('name','')).resolve()==(source/'src/local-goals.test.ts').resolve():
                assertions=adapter_files[0].get('assertionResults',[])
                facts['tsCases']=(adapter.get('success') is True and adapter.get('numTotalTests')==8 and adapter.get('numPassedTests')==8 and
                                  adapter.get('numFailedTests')==0 and len(assertions)==8 and
                                  all(item.get('status')=='passed' for item in assertions) and
                                  {item.get('title') for item in assertions}==adapter_titles)
        title='keeps uncertainty sticky, preserves raw values across Today, and replays the exact payload'
        report=logs/'sticky-replay.json'
        facts['tsReplayExit'],_=run('typescript-replay',['npm','run','test','--','src/main.test.ts','-t',title,'--reporter=json',f'--outputFile={report}'])
        if report.is_file() and not report.is_symlink() and report.stat().st_size<=1024*1024:
            data=json.loads(report.read_text(encoding='utf8'))
            files=data.get('testResults',[])
            if len(files)==1 and Path(files[0].get('name','')).resolve()==(source/'src/main.test.ts').resolve():
                assertions=files[0].get('assertionResults',[])
                named=[item for item in assertions if item.get('title')==title]
                passed=[item for item in assertions if item.get('status')=='passed']
                facts['tsStickyReplay']=(data.get('success') is True and data.get('numPassedTests')==1 and data.get('numFailedTests')==0 and
                                         len(named)==1 and named[0].get('status')=='passed' and len(passed)==1 and passed[0] is named[0])
        baseline.verify(source,expected,False);baseline.guard_checkout(repo);baseline.guard_verification(repo);facts['baselineRechecked']=True
        if facts['rustExit']==0 and facts['tsExit']==0 and facts['tsReplayExit']==0 and facts['rustOneCase'] and facts['tsCases'] and facts['tsStickyReplay']:
            facts['result']='PASS'
    except (OSError,KeyError,ValueError,TypeError,AttributeError,baseline.GuardError,subprocess.SubprocessError):
        facts['reason']='POSTCOMMIT_REPLAY_SOURCE_OR_TOOL_UNAVAILABLE'
    print(json.dumps(facts,sort_keys=True))
    return 0 if facts['result']=='PASS' else 1

if __name__=='__main__':
    sys.exit(main())
