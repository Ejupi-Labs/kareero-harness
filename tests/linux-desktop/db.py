"""Owned synthetic SQLite reader and lock; output stays in the isolated scope."""
import json
import os
from pathlib import Path
import sqlite3
import stat
import sys

def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ('read', 'lock'):
        raise ValueError('DB_ARGUMENTS')
    path = Path(sys.argv[2])
    base = Path(os.environ['KAREERO_DESKTOP_WORK']) / 'profiles' / 'core' / 'data'
    expected = base / 'com.ejupilabs.kareero' / 'goals.sqlite3'
    if path != expected or path.is_symlink() or not path.is_file():
        raise ValueError('DB_PATH')
    if path.resolve(strict=True) != expected:
        raise ValueError('DB_ANCESTRY')
    info = path.stat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_nlink != 1:
        raise ValueError('DB_IDENTITY')
    if sys.argv[1] == 'read':
        with sqlite3.connect(f'file:{path}?mode=ro', uri=True, timeout=2) as db:
            rows = db.execute('SELECT id,title,aim FROM goals ORDER BY rowid').fetchall()
        print(json.dumps({'dev':info.st_dev,'ino':info.st_ino,'rows':rows}), flush=True)
    else:
        db = sqlite3.connect(f'file:{path}?mode=rw', uri=True, timeout=2)
        try:
            db.execute('BEGIN IMMEDIATE')
            print(json.dumps({'state':'locked','dev':info.st_dev,'ino':info.st_ino}), flush=True)
            if sys.stdin.readline().strip() != 'release':
                raise ValueError('LOCK_DISPOSITION_UNKNOWN')
            db.rollback()
            print(json.dumps({'state':'released'}), flush=True)
        finally:
            db.close()

if __name__ == '__main__':
    main()
