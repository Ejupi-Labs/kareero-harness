"""Run the tests of one folder in several processes, each test in exactly one of them.

Every process discovers the same tests and takes each Nth of them. The run fails unless the
processes together started every discovered test once.
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from collections import Counter
from pathlib import Path


def cases(suite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from cases(item)
        else:
            yield item


class Started(unittest.TextTestResult):
    def startTest(self, test):
        self.started = [*getattr(self, "started", []), test.id()]
        super().startTest(test)


def run_share(args):
    number, count = args.share
    found = list(cases(unittest.defaultTestLoader.discover(args.start, pattern=args.pattern)))
    runner = unittest.TextTestRunner(verbosity=2 if args.verbose else 1, resultclass=Started)
    result = runner.run(unittest.TestSuite(found[number::count]))
    Path(args.report).write_text(json.dumps({
        "found": [test.id() for test in found], "started": getattr(result, "started", []),
        "skipped": len(result.skipped), "passed": result.wasSuccessful()}), encoding="utf-8")
    return 0 if result.wasSuccessful() else 1


def relay(number, stream):
    for line in stream:
        print(f"[{number + 1}] {line}", end="", flush=True)


def run_all(args):
    count = args.processes or os.cpu_count() or 1
    with tempfile.TemporaryDirectory() as folder:
        workers = []
        for number in range(count):
            command = [sys.executable, "-B", str(Path(__file__).resolve()), "-s", args.start, "-p", args.pattern,
                       "--share", str(number), str(count), "--report", str(Path(folder) / str(number))]
            process = subprocess.Popen(command + (["-v"] if args.verbose else []), stdout=subprocess.PIPE,
                                       stderr=subprocess.STDOUT, text=True, errors="replace")
            reader = threading.Thread(target=relay, args=(number, process.stdout))
            reader.start()
            workers.append((number, process, reader))
        reports, problems = [], []
        for number, process, reader in workers:
            code = process.wait()
            reader.join()
            report = Path(folder) / str(number)
            if report.is_file():
                reports.append(json.loads(report.read_text(encoding="utf-8")))
            if code or not report.is_file():
                problems.append(f"process {number + 1} ended with {code}")
    found = reports[0]["found"] if reports else []
    started = Counter(name for report in reports for name in report["started"])
    if not found:
        problems.append("no test was found")
    if any(report["found"] != found for report in reports):
        problems.append("the processes did not find the same tests")
    if started != Counter(found):
        problems.append(f"{sum((Counter(found) - started).values())} tests were not run and "
                        f"{sum((started - Counter(found)).values())} more than once")
    print(f"{sum(started.values())} of {len(found)} tests run in {count} processes, "
          f"{sum(report['skipped'] for report in reports)} skipped.")
    for problem in problems:
        print(f"FAILED: {problem}", file=sys.stderr)
    return 1 if problems else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("-s", "--start", required=True)
    parser.add_argument("-p", "--pattern", default="test*.py")
    parser.add_argument("-v", "--verbose", action="store_true")
    parser.add_argument("--processes", type=int, help="one for each processor when left out")
    parser.add_argument("--share", type=int, nargs=2, help=argparse.SUPPRESS)
    parser.add_argument("--report", help=argparse.SUPPRESS)
    args = parser.parse_args()
    return run_share(args) if args.share else run_all(args)


if __name__ == "__main__":
    sys.exit(main())
