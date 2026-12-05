"""Build the official intermediary by reusing the qualified Linux x86-64 contract."""

import hashlib
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "linux-desktop"))
from build import prepare_ordinary_driver


NATIVE_SHA = "8f7770ae306427eacb4b677199758ac6333ee73117630d6c1e72c29dfee7743a"


def main(work):
    def run(label, command):
        log = work / (label + ".log")
        with log.open("xb") as stream:
            subprocess.run(command, stdout=stream, stderr=subprocess.STDOUT, check=True, timeout=600)
        return log

    webkit = subprocess.check_output(["pkg-config", "--modversion", "webkit2gtk-4.1"], text=True).strip()
    driver, sha, native_sha = prepare_ordinary_driver(work, run, {"webkit": webkit}, {})
    assert driver == work / "driver/bin/tauri-driver" and native_sha == NATIVE_SHA
    with driver.open("rb") as binary:
        assert hashlib.file_digest(binary, "sha256").hexdigest() == sha


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True))
