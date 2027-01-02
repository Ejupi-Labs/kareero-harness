"""Say whether a hosted job can see what changed between two revisions.

Prints needed=true or needed=false for a workflow's step outputs. Whatever cannot be answered
counts as needed. See specs/run-checks-which-see-the-change/spec.md.
"""
import argparse
import re
import subprocess
import sys


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, check=True).stdout.decode("utf-8")


def job_text(workflow, job):
    """Return what a workflow says about one job: the text before the jobs, and the job itself."""
    head, jobs = workflow.split("\njobs:\n", 1)
    blocks = re.split(r"(?m)^(?=  [\w-]+:$)", jobs)
    found, = [block for block in blocks if block.startswith(f"  {job}:\n")]
    return head, found.rstrip()


def needed(base, head, paths, jobs=()):
    if not base:
        return True
    try:
        if paths and git("diff", "--name-only", "--no-renames", "-z", base, head, "--", *paths):
            return True
        return any(job_text(git("show", f"{base}:{workflow}"), job) != job_text(git("show", f"{head}:{workflow}"), job)
                   for workflow, job in jobs)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"The change could not be read ({type(error).__name__}), so the job runs.", file=sys.stderr)
        return True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", required=True, help="empty when there is nothing to compare with")
    parser.add_argument("--head", required=True)
    parser.add_argument("--job", action="append", default=[], metavar="WORKFLOW:JOB",
                        help="also needed when this job of the workflow changed")
    parser.add_argument("paths", nargs="*")
    args = parser.parse_args()
    jobs = [tuple(job.rsplit(":", 1)) for job in args.job]
    print(f"needed={'true' if needed(args.base, args.head, args.paths, jobs) else 'false'}")


if __name__ == "__main__":
    main()
