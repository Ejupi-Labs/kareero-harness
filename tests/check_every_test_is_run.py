"""Fail when a test file or a single test does not run and nothing says why.

This reads only the command forms the workflows use and the source forms the tests use. See
specs/run-every-test-file/spec.md and specs/open-documents-of-earlier-versions/spec.md.
"""

from collections import Counter
from fnmatch import fnmatch
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
TEST_NAMES = ("test_*.py", "*_test.py", "*.seam.py", "*.seam.mjs", "*.test.mjs", "*.test.ts", "*.test.ps1")

# Each entry says what the check needs and how to run it from the repository root.
BY_HAND = {
    "tests/hosted-desktop/check-windows-ordinary-launch.test.ps1":
        "Needs Windows, PowerShell 7, Python with PyYAML and full Git history. "
        "Run: pwsh tests/hosted-desktop/check-windows-ordinary-launch.test.ps1",
    "tests/application-delivery/calibrate_installed_mail.py":
        "Needs an installed Linux package and an isolated network namespace. "
        "Run: python3 tests/application-delivery/calibrate_installed_mail.py with the arguments its --help lists",
    "tests/application-delivery/verify_prior_application_history.py":
        "Needs the compiled kareero_lib test program and a loopback-only network namespace. "
        "Run: python3 tests/application-delivery/verify_prior_application_history.py "
        "--binary <test program> --work <new owner-only folder>",
    "tests/plain-cv-comparison/verify_retained_plain_cv.py":
        "Needs native test output and independently written ledgers. "
        "Run: as tests/plain-cv-comparison/README.md describes",
    "tests/plain-cv-comparison/verify_graphical_cv.py":
        "Needs native test output and independently written ledgers. "
        "Run: as tests/plain-cv-comparison/README.md describes",
    "tests/retained-cv/qualify_retained_cv.py":
        "Needs Windows ARM64, the staged office toolchain and independent reviewers. "
        "Run: as tests/retained-cv/README.md describes",
    "tests/portal-credentials/qualified_unix_terminal.py":
        "Needs a built frontend and the operating system's password store; on macOS, a disposable user. "
        "Run: python3 tests/portal-credentials/qualified_unix_terminal.py --target-dir <folder outside the repository>",
    "tests/copilot-subscription-auth/official-offline-probe.py":
        "Needs the pinned official Linux ARM64 Copilot program and an isolated network namespace. "
        "Run: python3 tests/copilot-subscription-auth/official-offline-probe.py <program>",
    "src-tauri/tests/enrollment_journal/compare_first_use.py":
        "Needs Linux and the fixture built from persistent_transaction.c with the bundled SQLite source. "
        "Run: python3 src-tauri/tests/enrollment_journal/compare_first_use.py <fixture> <new results folder>",
    "src-tauri/tests/fixtures/cv-section-drag/compare_saved_files.py":
        "Needs the saved files captured by the native fixture. "
        "Run: as src-tauri/tests/fixtures/cv-section-drag/README.md describes",
}


def repository_files(root):
    listed = subprocess.check_output(
        ["git", "-C", str(root), "ls-files", "--cached", "--others", "--exclude-standard", "-z"], text=True)
    return [name for name in listed.split("\0") if name and (root / name).is_file()]


def is_test(path):
    return any(fnmatch(PurePosixPath(path).name, pattern) for pattern in TEST_NAMES)


SWITCHED_OFF = re.compile(r"""(?m)^    if: *(['"]?)(?:false|\$\{\{ *false *\}\})\1 *(?:#.*)?$""")


def jobs_which_can_run(workflow):
    """Return the text before the jobs, and each job which is not switched off."""
    head, jobs = workflow.read_text(encoding="utf-8").split("\njobs:\n", 1)
    return head, [job for job in re.split(r"(?m)^(?=  [\w-]+:$)", jobs)
                  if not SWITCHED_OFF.search(job)]


def commands(workflows):
    """Return the workflow lines that can run a test, without comments."""
    lines = []
    for workflow in sorted(workflows.glob("*.yml")):
        for job in jobs_which_can_run(workflow)[1]:
            # A job that checks out only an earlier revision does not test the current files.
            if re.search(r"ref: [0-9a-f]{40}", job) and not re.search(r"(?m)^ +path:", job):
                continue
            joined = re.sub(r"\\\n\s*", " ", job)
            lines += [line.strip() for line in joined.splitlines() if not line.lstrip().startswith("#")]
    return lines


def is_run(path, lines):
    name = PurePosixPath(path).name
    folder = str(PurePosixPath(path).parent)
    named = re.compile(
        rf"(?:\b(?:python3?|node|pwsh)\b.*[\s\"'/]|(?:^|run: |& )\./(?:\S*/)?){re.escape(path)}(?=$|[\s\"'])")
    for line in lines:
        # The folder's own runner splits what discovery finds over processes.
        found = re.search(r"(?:unittest discover|run_in_processes\.py) -s (\S+)(?:.*? -p ['\"]?([^'\"\s]+))?", line)
        if found and found[1].removeprefix("verifier/") == folder and fnmatch(name, found[2] or "test*.py"):
            return True
        if path.startswith("src/") and name.endswith(".test.ts") and re.search(r"(?:^|run: )npm test$", line):
            return True
        if named.search(line):
            return True
    return False


# Single tests which do not run by themselves, each under the reason and how to run it.
NOT_RUN = "tests/tests_which_do_not_run.txt"
# The workflows' own text, and the scripts they run which choose single tests by name.
CHOOSERS = ("tests/desktop-distribution/applicant_assessment_check.py",
            "tests/application-delivery/check_windows_campaign_journeys.py",
            "tests/application-delivery/test_controlled_receiver.py")
# An early return because a setting, a fixture, a system or a permission is missing. A message
# may be printed before it.
# A bracket inside a quoted text is not one of the code.
TEXT = r'''"(?:[^"\\]|\\[\s\S])*"'''
PRINTED = (rf'''(?:\be?print(?:ln)?!\s*\((?:{TEXT}|[^()"]|'''
           rf'''\((?:{TEXT}|[^()"]|\((?:{TEXT}|[^()"])*\))*\))*\)\s*;\s*)*''')
RUST_SKIP = re.compile(
    rf"\belse\s*\{{\s*{PRINTED}return\s*(?:;|\}}|Ok\(\(\)\))"
    rf"|\bif\b[^{{}};]*(?:env::var|is_none\(\)|_supported\(\)|geteuid\(\))[^{{}};]*\{{\s*{PRINTED}return\b"
    rf"|\blet\s+(?:mut\s+)?(\w+)\s*(?::[^=;]*)?=\s*(?:std::)?env::var(?:_os)?\b[^;]*;[\s\S]*?"
    rf"\bif\s+\1\.is_(?:err|none)\(\)\s*\{{\s*{PRINTED}return\b")
SCRIPT_SKIP = re.compile(
    r"(?:\bskipUnless|\bskipIf|\bskipTest|\bSkipTest|\bunittest\.skip)\s*\("
    r"|\braise\s+(?:\w+\.)*SkipTest\b(?!\s*\()"
    r"|^[ \t]*@skip\b"
    r"|^[ \t]*@unittest\.skip\b(?!\s*\()"
    r"|\(\s*\{[^{}]*\bskip\b[^{}]*\}\s*\)\s*=>"
    r"|\b(?:context|ctx|t)\.(?:skip|todo)\s*\("
    r"|\b(?:it|test|describe|suite)(?:\.\w+)*\.(?:skip|skipIf|runIf|todo|only)\b"
    r"|\b(?:it|test|describe|suite)(?:\.\w+)*\.each\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)\.(?:skip|todo|only)\b",
    re.MULTILINE)
# The same as an option of a test, in the interface and Node tests.
SKIP_OPTION = re.compile(r"\{[^{}]*?\b(?:skip|todo|only)\s*:(?!\s*false\b)\s*")
TEST_ATTRIBUTE = re.compile(r"#\[(?:\w+::)*test\b")
ACCOUNT_REASON = re.compile(r'\bignore = "needs an isolated account"')


def returns_early(lines):
    """Say whether these lines of a test can return before its checks."""
    body = "\n".join(line.split("//")[0] for line in lines)
    # The braces of an unsafe block are not those of the condition around it.
    return RUST_SKIP.search(re.sub(r"\bunsafe\s*\{([^{}]*)\}", r"\1", body))


def rust_tests_which_do_not_run(path, text):
    """Return the names of the tests which are ignored or can return early."""
    lines = text.split("\n")
    found = []
    for start, line in enumerate(lines):
        indent = line[:len(line) - len(line.lstrip())]
        if not re.match(r"#\[(?:[\w]+::)*test\b|#\[(?:ignore|cfg_attr)\b", line.strip()):
            continue
        attributes, written_by_macro = [], False
        for index in range(start, len(lines)):
            name = re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)", lines[index])
            if name:
                break
            # A macro writes this test. Its uses name it, not the function which follows.
            if re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+\$", lines[index]):
                written_by_macro = True
                break
            attributes.append(lines[index].strip())
        else:
            continue
        attributes = " ".join(attributes)
        if not TEST_ATTRIBUTE.search(attributes) and not any(
                TEST_ATTRIBUTE.search(before.strip()) for before in lines[max(0, start - 3):start]):
            continue
        closing = lines[index][:len(lines[index]) - len(lines[index].lstrip())] + "}"
        body = []
        for following in lines[index + 1:]:
            if following == closing:
                break
            body.append(following)
        if written_by_macro:
            # The list of account cases names each use of the macro. No other list does.
            macros = re.findall(r"macro_rules!\s+(\w+)", "\n".join(lines[:start]))
            ignored = re.search(r"\bignore\b", attributes) and not ACCOUNT_REASON.search(attributes)
            if macros and (ignored or returns_early(body)):
                found.append(macros[-1] + "!")
            continue
        if not name:
            continue
        if re.search(r"\bignore\b", attributes) or returns_early(body):
            found.append(name[1])
    return found


def rust_functions(text):
    """Return every function of a source with its first and last line, and whether it is a test."""
    lines = text.split("\n")
    found = []
    for index, line in enumerate(lines):
        name = re.match(r"( *)(?:pub(?:\([^)]*\))? +)?(?:const +)?(?:async +)?(?:unsafe +)?fn +(\w+)", line)
        if not name:
            continue
        before = index
        while before and lines[before - 1].lstrip().startswith(("#[", "//")):
            before -= 1
        end = index
        if not line.rstrip().endswith(("}", ";")):
            end = next((following for following in range(index + 1, len(lines))
                        if lines[following] == name[1] + "}"), index)
        is_test = any(TEST_ATTRIBUTE.search(attribute) for attribute in lines[before:index])
        found.append((name[2], index, end, is_test))
    return found


def inline_modules(lines):
    """Return, for each line, the names of the modules written around it in its file."""
    around, open_ones = [], []
    for line in lines:
        if open_ones and line == open_ones[-1][0] + "}":
            open_ones.pop()
        around.append(tuple(name for _, name in open_ones))
        found = re.match(r"( *)(?:pub(?:\([^)]*\))? +)?mod +(\w+) *\{$", line)
        if found:
            open_ones.append((found[1], found[2]))
    return around


def module_paths(sources, around):
    """Return the module paths under which each source is compiled, as its `mod` lines say."""
    declared = {}
    for path, text in sources.items():
        for found in re.finditer(r"(?m)^ *((?:#\[[^\n]*\]\s*)*)(?:pub(?:\([^)]*\))? +)?mod +(\w+) *;", text):
            index = text.count("\n", 0, found.end())
            explicit = re.search(r'#\[path *= *"([^"]+)"\]', found[1])
            declared.setdefault(path, []).append((around[path][index], found[2], explicit and explicit[1]))
    # A file which a path names holds its own modules beside it, as mod.rs does.
    by_path = set()

    def target(parent, inline, name, explicit):
        file = PurePosixPath(parent)
        beside = file.name in ("mod.rs", "lib.rs", "main.rs") or parent in by_path
        folder = file.parent if beside or (explicit and not inline) else file.parent / file.stem
        folder = folder.joinpath(*inline)
        if explicit:
            parts = []
            for part in (folder / explicit).parts:
                parts = parts[:-1] if part == ".." else parts + [part]
            return "/".join(parts)
        return next((str(choice) for choice in (folder / f"{name}.rs", folder / name / "mod.rs")
                     if str(choice) in sources), None)

    children = {}
    for parent, modules in declared.items():
        for inline, name, explicit in modules:
            if explicit:
                by_path.add(target(parent, inline, name, explicit))
    for parent, modules in declared.items():
        for inline, name, explicit in modules:
            child = target(parent, inline, name, explicit)
            if child in sources:
                children.setdefault(parent, []).append((child, inline + (name,)))
    below = {child for found in children.values() for child, _ in found}
    paths = {path: set() if path in below else {()} for path in sources}
    waiting = [path for path in sources if path not in below]
    while waiting:
        parent = waiting.pop()
        for child, added in children.get(parent, []):
            new = {module + added for module in paths[parent]} - paths[child]
            # A few levels of the same files are enough to end a loop of paths.
            new = {module for module in new if len(module) < 32}
            if new:
                paths[child] |= new
                waiting.append(child)
    return paths


def qualifier(text):
    """Return the module names written before a test name, without those put in by code."""
    written = re.search(r"[\w{}:]*$", text)[0]
    return tuple(part for part in written.split("::") if part and "{" not in part)


def supplied_by_code(text):
    """Say whether the code puts a part of the module path before a test name when it runs."""
    return "{" in re.search(r"[\w{}:]*$", text)[0]


def use_paths(tree, before=()):
    """Return every path which the tree of a `use` statement brings in, as its names."""
    head, brace, rest = tree.partition("{")
    if not brace:
        return [before + tuple(re.findall(r"\w+|\*", re.split(r"\sas\s", head)[0]))]
    before += tuple(re.findall(r"\w+", head))
    inner, parts, depth, start = rest[:rest.rfind("}")], [], 0, 0
    for index, character in enumerate(inner):
        depth += (character == "{") - (character == "}")
        if character == "," and not depth:
            parts.append(inner[start:index])
            start = index + 1
    parts.append(inner[start:])
    return [path for part in parts if part.strip() for path in use_paths(part, before)]


class Starters:
    """Say which tests that do not run by themselves are started by something which runs.

    A quoted test name, or a literal which ends in it, starts the test if it stands in a running
    function other than that test. In a constant it starts the test if such a function uses that
    constant, not another of the same name. A name with a module path starts only the test of that
    module, and a name whose module path the code supplies starts any test of that name. A function
    which is not a test runs if a running function calls it.
    """

    def __init__(self, sources, texts):
        self.sources = {path: text.split("\n") for path, text in sources.items()}
        self.functions = {path: rust_functions(text) for path, text in sources.items()}
        self.texts = texts
        self.stopped = {path: set(rust_tests_which_do_not_run(path, text)) for path, text in sources.items()}
        self.around = {path: inline_modules(lines) for path, lines in self.sources.items()}
        self.modules = module_paths(sources, self.around)
        self.literals = {}
        for path, lines in self.sources.items():
            for index, line in enumerate(lines):
                for literal in re.findall(r'"([^"\\\n]*)"', line):
                    before, _, name = literal.rpartition("::")
                    self.literals.setdefault(name, []).append(
                        (path, index, qualifier(before), supplied_by_code(before)))
        self.known = {}
        self.declaring = {}

    def enclosing(self, path, index):
        inside = [function for function in self.functions[path] if function[1] <= index <= function[2]]
        return max(inside, key=lambda function: function[1]) if inside else None

    def starts(self, name, path):
        """Say whether something other than the test itself starts the test of this name."""
        return self.runs(path, name, True, set())

    def names_the_module(self, written, path, name):
        """Say whether these module names can stand before the test of this file and name."""
        return any(self.stands_for(written, path, index)
                   for function, index, _, _ in self.functions[path] if function == name)

    def stands_for(self, written, path, index):
        """Say whether these module names can stand before what this line of the file declares."""
        for module in self.modules[path]:
            full = module + self.around[path][index]
            if full[-len(written):] == written or full and written[-len(full):] == full:
                return True
        return False

    def holding(self, modules):
        """Return each file which holds one of these modules, with a line which stands in it."""
        for path, around in self.around.items():
            for outer in self.modules[path]:
                for module in modules:
                    inner = module[len(outer):]
                    if module[:len(outer)] == outer and inner in around:
                        yield path, around.index(inner)

    def declarations(self, path, constant):
        """Return the lines of the file which declare a constant of this name."""
        declares = re.compile(rf" *(?:pub(?:\([^)]*\))? +)?(?:const|static) +{constant} *:")
        return [index for index, line in enumerate(self.sources[path]) if declares.match(line)]

    def modules_declaring(self, constant):
        """Return every module which declares a constant of this name."""
        if constant not in self.declaring:
            self.declaring[constant] = {
                module + self.around[path][index]
                for path in self.sources for index in self.declarations(path, constant)
                for module in self.modules[path]}
        return self.declaring[constant]

    def imports(self, other, index, path, constant, declared, shared):
        """Say whether a `use` of the other file brings this constant to its line.

        A private constant counts only where the `use` lists it: a test which takes in all of its
        parent with `*` mostly compares the constant and starts nothing with it.
        """
        owners = {module + self.around[path][declared] for module in self.modules[path]}
        users = {module + self.around[other][index] for module in self.modules[other]}
        for statement in re.findall(r"(?m)^ *(?:pub(?:\([^)]*\))? +)?use +([^;]+);", "\n".join(self.sources[other])):
            for brought in use_paths(statement):
                if brought[-1:] not in ((constant,), ("*",) if shared else (constant,)):
                    continue
                through = [name for name in brought[:-1] if name not in ("crate", "self", "super")]
                # Through `super` alone the constant comes from a module around this one.
                if not through and any(user[:len(owner)] == owner for user in users for owner in owners):
                    return True
                if any(owner and owner[-1] in through for owner in owners):
                    return True
        return False

    def means(self, other, index, written, path, constant, declared, shared):
        """Say whether the constant's name, written on this line, means this declaration of it."""
        above = written.count("super")
        written = tuple(part for part in written if part not in ("crate", "self", "super", "Self"))
        if above and not written:
            # `super::NAME` means the declaration this many modules around the use.
            targets = {user[:-above] for user in (
                module + self.around[other][index] for module in self.modules[other])}
            if not targets & self.modules_declaring(constant):
                # The parent declares none: the file which holds it takes the constant in.
                return any(self.imports(parent, line, path, constant, declared, shared)
                           for parent, line in self.holding(targets))
            return any(module + self.around[path][declared] in targets for module in self.modules[path])
        if written:
            # A module of that name right below the use hides those of the same name elsewhere.
            below = {module + self.around[other][index] + written for module in self.modules[other]}
            if below & self.modules_declaring(constant):
                return any(module + self.around[path][declared] in below for module in self.modules[path])
            return self.stands_for(written, path, declared)
        declarations = self.declarations(other, constant)
        if other != path:
            return not declarations and self.imports(other, index, path, constant, declared, shared)
        # In one file the nearest declaration around the use hides the others.
        around = self.around[path][index]
        near = [self.around[path][line] for line in declarations
                if around[:len(self.around[path][line])] == self.around[path][line]]
        return not near or self.around[path][declared] == max(near, key=len)

    def sees(self, other, index, path, declared):
        """Say whether this line stands inside the module which declares a private constant."""
        owners = {module + self.around[path][declared] for module in self.modules[path]}
        return any((module + self.around[other][index])[:len(owner)] == owner
                   for module in self.modules[other] for owner in owners)

    def chosen(self, name, path, seen):
        for text in self.texts:
            if re.search(rf"[\"']{name}[\"']", text):
                return True
            for found in re.finditer(rf"::{name}\b", text):
                written = qualifier(text[max(0, found.start() - 300):found.start()])
                if not written or self.names_the_module(written, path, name):
                    return True
        for other, index, written, supplied in self.literals.get(name, []):
            # A bare name means a test of the same file.
            if not (self.names_the_module(written, path, name) if written else supplied or other == path):
                continue
            function = self.enclosing(other, index)
            if function is None:
                constant = self.constant_of(other, index)
                if constant and self.used_constant(*constant, (path, name), seen, set()):
                    return True
            elif (other, function[0]) != (path, name) and self.runs(other, function[0], function[3], seen):
                return True
        return False

    def constant_of(self, path, index):
        """Return the constant in whose value this line stands, with where it is declared."""
        for start in range(index, -1, -1):
            line = self.sources[path][start]
            found = re.match(r" *(pub(?:\([^)]*\))? +)?(?:const|static) +(\w+) *:", line)
            if found:
                return path, found[2], start, bool(found[1])
            if start < index and line.split("//")[0].rstrip().endswith(";"):
                break
        return None

    def used_constant(self, path, constant, declared, shared, test, seen, followed):
        """Say whether a running function other than the test itself uses the constant."""
        followed.add((path, declared))
        for other in self.sources:
            declarations = self.declarations(other, constant)
            for index, line in enumerate(self.sources[other]):
                code = line.split("//")[0]
                # Most lines lack the name, and the look at their module costs more than this one.
                if constant not in code or index in declarations or not (shared or other == path or self.sees(other, index, path, declared)):
                    continue
                if not any(
                        self.means(other, index, qualifier(code[:found.start()]), path, constant, declared, shared)
                        for found in re.finditer(rf"\b{constant}\b", code)):
                    continue
                function = self.enclosing(other, index)
                if function is None:
                    next_one = self.constant_of(other, index)
                    if next_one and (next_one[0], next_one[2]) not in followed and self.used_constant(
                            *next_one, test, seen, followed):
                        return True
                elif (other, function[0]) != test and self.runs(other, function[0], function[3], seen):
                    return True
        return False

    def runs(self, path, name, is_test, seen):
        if (path, name) in self.known:
            return self.known[path, name]
        if (path, name) in seen:
            return False
        seen = seen | {(path, name)}
        if is_test:
            found = (name not in self.stopped[path] and len(seen) > 1) or self.chosen(name, path, seen)
        else:
            found = self.used(path, name, seen)
        if found:
            self.known[path, name] = True
        return found

    def used(self, path, name, seen):
        """Say whether a running function calls this one: one of its own file, else of any."""
        call = re.compile(rf"(?<![.\w]){name}\s*(?:\(|::<)|::{name}\b")
        for paths in ([path], [other for other in self.sources if other != path]):
            called = False
            for other in paths:
                for index, line in enumerate(self.sources[other]):
                    if not call.search(line.split("//")[0]):
                        continue
                    function = self.enclosing(other, index)
                    if function and function[0] != name:
                        called = True
                        if self.runs(other, function[0], function[3], seen):
                            return True
            if called:
                return False
        return False


def listed(root):
    """Return each listed test with whether it stands under a reason."""
    entries, reason = {}, False
    path = root / NOT_RUN
    for line in path.read_text(encoding="utf-8").splitlines() if path.is_file() else []:
        if not line.strip():
            reason = False
        elif line.startswith("#"):
            reason = True
        else:
            entries[line.strip()] = reason
    return entries


def single_test_problems(root, files):
    # A step or a job which is commented out starts nothing.
    texts = []
    for workflow in sorted((root / ".github" / "workflows").glob("*.yml")):
        head, jobs = jobs_which_can_run(workflow)
        texts.append("\n".join(line for line in (head + "\n" + "".join(jobs)).splitlines()
                               if not line.lstrip().startswith("#")))
    texts += [(root / path).read_text(encoding="utf-8") for path in CHOOSERS if (root / path).is_file()]
    sources = {path: (root / path).read_text(encoding="utf-8")
               for path in files if path.endswith(".rs") and "/vendor/" not in path}
    starters = Starters(sources, texts)
    stopped = []
    for path, text in sources.items():
        stopped += [f"{path}::{name}" for name in rust_tests_which_do_not_run(path, text)
                    if name.endswith("!") or not starters.starts(name, path)]
    for path in files:
        if path.endswith((".py", ".test.ts", ".mjs")) and path != "tests/check_every_test_is_run.py" and (
                path.endswith(".test.ts") or path.startswith(("tests/", "tools/"))
                or "/tests/" in path and "/vendor/" not in path):
            text = (root / path).read_text(encoding="utf-8")
            matches = list(SCRIPT_SKIP.finditer(text))
            if path.endswith((".test.ts", ".mjs")):
                matches += SKIP_OPTION.finditer(text)
            unnamed = Counter()
            for match in matches:
                message = re.search(r"""(["'])((?:(?!\1).){8,}?)\1\s*\)""", text[match.end() - 1:match.end() + 300])
                if message:
                    stopped.append(f"{path}::{message[2]}")
                    continue
                # A skip which says nothing is told apart by its place among those of its form.
                form = "skip option" if match.re is SKIP_OPTION else match[0]
                unnamed[form] += 1
                stopped.append(f"{path}::{form}" + (f" ({unnamed[form]})" if unnamed[form] > 1 else ""))
    entries = listed(root)
    found = [f"{test}: it does not run by itself and {NOT_RUN} does not name it (if another test starts it, write "
             "its name where the guard follows it; if nothing starts it, list it there with the reason, also when a "
             "hosted job runs it on some systems: specs/open-documents-of-earlier-versions/spec.md says under Limits "
             "which starts are missed)"
             for test in sorted(set(stopped)) if test not in entries]
    found += [f"{test}: listed in {NOT_RUN} but it runs, or no longer exists"
              for test in entries if test not in stopped]
    found += [f"{test}: listed in {NOT_RUN} under no reason" for test, reason in entries.items() if not reason]
    return found


def problems(root):
    files = repository_files(root)
    lines = commands(root / ".github" / "workflows")
    found = [f"{path}: no workflow runs it and it is not listed as run by hand"
             for path in files if is_test(path) and path not in BY_HAND and not is_run(path, lines)]
    for path in BY_HAND:
        if path not in files:
            found.append(f"{path}: listed as run by hand but missing")
        elif is_run(path, lines):
            found.append(f"{path}: listed as run by hand but a workflow runs it")
    return found + single_test_problems(root, files)


def main():
    found = problems(ROOT)
    for problem in found:
        print(problem, file=sys.stderr)
    if found:
        return 1
    tests = [path for path in repository_files(ROOT) if is_test(path)]
    print(f"{len(tests)} test files: each is run by a workflow or listed with a reason ({len(BY_HAND)} by hand).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
