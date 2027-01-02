"""Say whether the pushed tree already passed the Checks workflow as the head of a pull request.

Prints already_checked=true or already_checked=false for a workflow's step outputs, and writes what
it found to the step summary. Whatever cannot be answered counts as not checked.
See specs/run-checks-which-see-the-change/spec.md.
"""
import json
import os
import subprocess
import urllib.parse
import urllib.request

WORKFLOW = ".github/workflows/check.yml"


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, check=True, text=True).stdout.split()


def pull_request_runs(api, repository, token, revision):
    """Read the ended runs which pull requests started for a revision."""
    query = urllib.parse.urlencode({"head_sha": revision, "event": "pull_request", "status": "completed",
                                    "per_page": 100})
    request = urllib.request.Request(
        f"{api}/repos/{repository}/actions/workflows/{WORKFLOW.rsplit('/', 1)[1]}/runs?{query}",
        headers={"Authorization": f"Bearer {token}", "Accept": "application/vnd.github+json"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response)["workflow_runs"]


def proof(repository, runs):
    """Return whether HEAD's tree passed, with the sentence which says so or why not."""
    commits = git("rev-list", "--parents", "-n", "1", "HEAD")
    if len(commits) != 3:
        return False, "The pushed commit is not a merge of two commits."
    _, base, head = commits
    if git("rev-parse", "HEAD^{tree}") != git("rev-parse", f"{head}^{{tree}}"):
        return False, "The merge has another tree than its second parent."
    ended = [run for run in runs(head)
             if run["head_sha"] == head and run["event"] == "pull_request" and run["status"] == "completed"
             and run["path"] == WORKFLOW and run["head_repository"]["full_name"] == repository]
    if not ended:
        return False, f"No ended pull request run of the checks was found for {head}."
    newest = max(ended, key=lambda run: run["id"])
    if newest["conclusion"] != "success":
        return False, f"The newest pull request run for {head} did not succeed."
    # The run tested the branch joined with the main branch of its own moment.
    then = git("rev-list", "-1", "--first-parent", f"--before={newest['created_at']}", base)
    if not then or git("merge-tree", "--write-tree", then[0], head) != git("rev-parse", "HEAD^{tree}"):
        return False, f"The pull request run for {head} tested another tree."
    return True, f"Commit {head} proved this tree in {newest['html_url']}."


def main():
    try:
        repository = os.environ["GITHUB_REPOSITORY"]
        checked, said = proof(repository, lambda revision: pull_request_runs(
            os.environ["GITHUB_API_URL"], repository, os.environ["GITHUB_TOKEN"], revision))
    except Exception as error:  # Any failure to answer must run the checks.
        checked, said = False, f"The question could not be answered ({type(error).__name__})."
    said += " Every job is left out." if checked else " The checks run."
    print(f"already_checked={'true' if checked else 'false'}")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as file:
            file.write(said + "\n")


if __name__ == "__main__":
    main()
