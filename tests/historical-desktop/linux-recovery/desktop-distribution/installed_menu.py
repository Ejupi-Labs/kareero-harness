"""Verify one current-user package by launching its installed menu on an owned desktop."""

import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import tempfile

from linux_installed import check, command, digest, optional_window, unpack


def verified_archive(build_log, package_directory, revision, root, architecture="aarch64"):
    build = json.loads(build_log.read_text().splitlines()[-1])
    name = f"Kareero-0.1.0-linux-{architecture}-{revision[:12]}.tar.gz"
    source = package_directory.resolve(strict=True) / name
    check(build["product"] == revision and Path(build["package"]) == source and not source.is_symlink(),
          "The build receipt does not identify this package.")
    check(source.is_file() and source.stat().st_size == build["bytes"], "Package size differs from the build receipt.")
    archive = root / name
    shutil.copyfile(source, archive)
    check(digest(archive) == build["sha256"], "Package digest differs from the build receipt.")
    return archive


def verify(build_log, package_directory, revision):
    check(platform.system() == "Linux" and platform.machine() == "aarch64", "Expected Linux ARM64.")
    check(os.getuid() == os.geteuid() != 0, "Expected an ordinary desktop user.")
    with tempfile.TemporaryDirectory(prefix="installed-menu-") as directory:
        root = Path(directory)
        home, runtime = root / "Home for the menu", root / "runtime"
        home.mkdir(mode=0o700)
        runtime.mkdir(mode=0o700)
        data = home / ".local/share"
        env = {"HOME": str(home), "PATH": f"{home}/.local/bin:{os.defpath}", "LANG": "C.UTF-8",
               "XDG_DATA_HOME": str(data), "XDG_CONFIG_HOME": str(home / ".config"),
               "XDG_RUNTIME_DIR": str(runtime)}
        archive = verified_archive(build_log, package_directory, revision, root)
        package = root / "package"
        check(unpack(archive, package) == revision, "Unexpected package revision.")
        manifest = json.loads((package / "release.json").read_bytes())
        check(manifest["architecture"] == "aarch64", "Unexpected package architecture.")
        command([package / "linux_install.py", "install"], env)
        status = json.loads(command(["kareero-distribution", "status"], env))
        check(status["revision"] == revision and status["previous"] is None, "A fresh install was expected.")
        menu = data / "applications/com.ejupilabs.kareero.desktop"
        desktop = home / ".local/bin/kareero"
        check(Path(status["menu"]) == menu and Path(status["desktop"]) == desktop, "Unexpected installed paths.")
        check(desktop.resolve(strict=True).is_relative_to(data) and
              digest(desktop) == manifest["files"]["kareero"]["sha256"], "Unexpected installed executable.")
        command(["desktop-file-validate", menu], env)
        window = optional_window(env, require_clean_exit=True)
        result = {"revision": revision, "architecture": manifest["architecture"], "archiveSha256": digest(archive),
                  "desktopSha256": digest(desktop), "installedWindow": window}
    print(json.dumps(result, indent=2), flush=True)
    check(window.get("menuLaunch") == "observed" and window.get("ownedKareeroWindow") is True
          and window.get("wrapperExit") == 0 and window.get("familyHandback") == "empty before recovery"
          and window.get("appExitCode") == 0 and window.get("loadedWebKit", {}).get("version"),
          "The installed-window journey did not qualify.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build_log", type=Path)
    parser.add_argument("package_directory", type=Path)
    parser.add_argument("revision")
    args = parser.parse_args()
    verify(args.build_log, args.package_directory, args.revision)
