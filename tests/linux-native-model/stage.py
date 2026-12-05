"""Add the qualification entry point to a disposable production source checkout."""

from pathlib import Path
import subprocess
import sys


def main():
    source = Path(sys.argv[1])
    verifier = Path(__file__).with_name("probe.rs")
    src = source / "src-tauri/src"
    with (src / "goal_agent/qualification.rs").open("xb") as file:
        file.write(verifier.read_bytes())
    with (src / "bin/kareero-native-guided-qualification.rs").open("x", encoding="utf-8") as file:
        file.write("fn main() { kareero_lib::run_native_guided_qualification(); }\n")
    for path, addition in [
        ("src-tauri/src/lib.rs", "\npub use goal_agent::qualification::main as run_native_guided_qualification;\n"),
        ("src-tauri/src/goal_agent/mod.rs", "\npub(crate) mod qualification;\n"),
    ]:
        expected = subprocess.check_output(["git", "-C", source, "show", f"HEAD:{path}"])
        file = source / path
        assert file.read_bytes() == expected
        file.write_bytes(expected + addition.encode())


if __name__ == "__main__":
    main()
