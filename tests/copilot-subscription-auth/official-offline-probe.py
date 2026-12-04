"""Observe the pinned CLI's GitHub CLI fallback without credentials or network.

Run only in an isolated Linux network namespace as an ordinary user. The
argument is the pinned official Linux ARM64 executable, mounted read-only.
This verifies the attempted credential channel, not an authenticated account.
"""

import hashlib
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import time

PIN = "a476d7bab57bd066636e04c52c340d49948092b0e22285aaf973273a3526b984"


def call(process, pending, ident, method):
    raw = json.dumps({"jsonrpc": "2.0", "id": ident, "method": method, "params": {}},
                     separators=(",", ":")).encode()
    process.stdin.write(f"Content-Length: {len(raw)}\r\n\r\n".encode() + raw)
    deadline = time.monotonic() + 60
    while True:
        end = pending.find(b"\r\n\r\n")
        if end >= 0:
            length = int(bytes(pending[:end]).split(b": ", 1)[1])
            assert 0 < length < 65536
            total = end + 4 + length
            if len(pending) >= total:
                message = json.loads(bytes(pending[end + 4:total]))
                del pending[:total]
                if message.get("id") == ident:
                    return message["result"]
        remaining = deadline - time.monotonic()
        assert remaining > 0 and select.select([process.stdout], [], [], remaining)[0]
        more = os.read(process.stdout.fileno(), 8192)
        assert more
        pending.extend(more)
        assert len(pending) <= 65540


def observe(executable, root, number):
    home = root / "home"
    home.mkdir(exist_ok=True)
    state = root / f"state-{number}"
    state.mkdir()
    bin_dir = root / "bin"
    bin_dir.mkdir(exist_ok=True)
    marker = root / f"gh-{number}"
    gh = bin_dir / "gh"
    gh.write_text("#!/bin/sh\nprintf '%s\\n' \"$*\" >> " + str(marker) +
                  "\ncase \"$1 $2\" in 'auth token') printf '%s\\n' fixture_invalid_token ;; "
                  "*) printf '%s\\n' 'gh version 2.0.0' ;; esac\n")
    gh.chmod(0o700)
    env = {"HOME": str(home), "XDG_CONFIG_HOME": str(home), "XDG_CACHE_HOME": str(state / "cache"),
           "XDG_DATA_HOME": str(home), "GH_CONFIG_DIR": str(home), "COPILOT_HOME": str(state),
           "COPILOT_CACHE_HOME": str(state / "cache"),
           "COPILOT_DISABLE_KEYTAR": "1", "COPILOT_TELEMETRY_DISABLED": "true",
           "PATH": str(bin_dir) + ":/usr/bin:/bin", "TMPDIR": str(state), "LANG": "C.UTF-8"}
    process = subprocess.Popen([str(executable), "--server", "--stdio", "--no-auto-update",
                                "--session-idle-timeout", "90"], cwd=state, env=env,
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, bufsize=0)
    try:
        pending = bytearray()
        status = call(process, pending, 1, "status.get")
        auth = call(process, pending, 2, "auth.getStatus")
        assert status["version"] == "1.0.120" and status["protocolVersion"] == 4
        assert auth["isAuthenticated"] is False
        assert marker.exists() and any(line.split()[:2] == ["auth", "token"]
                                       for line in marker.read_text().splitlines())
    finally:
        process.stdin.close()
        try:
            code = process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.terminate()
            code = process.wait(timeout=5)
    assert code == 0


def main():
    assert sys.platform == "linux" and os.geteuid() != 0
    assert {entry.name for entry in Path("/sys/class/net").iterdir()} == {"lo"}
    executable = Path(sys.argv[1]).resolve(strict=True)
    with executable.open("rb") as file:
        assert hashlib.file_digest(file, "sha256").hexdigest() == PIN
    with tempfile.TemporaryDirectory(prefix="copilot-auth-") as temp:
        root = Path(temp)
        observe(executable, root, 1)
        observe(executable, root, 2)
    print("OFFLINE_GH_FALLBACK_OBSERVED_TWICE; SIGNED_OUT_REFUSED; MODEL_TURNS=0")


if __name__ == "__main__":
    main()
