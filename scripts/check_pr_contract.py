"""Check one GitHub pull request against the task that authorized it."""
import argparse
from datetime import datetime
import json
import re
import subprocess
import sys

QUERY = """
query($owner: String!, $repo: String!, $number: Int!) {
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $number) {
      body createdAt author { login } baseRefName headRefName headRefOid changedFiles
      closingIssuesReferences(first: 2) {
        totalCount nodes {
          number createdAt state body repository { nameWithOwner }
          labels(first: 100) { nodes { name } }
        }
      }
    }
  }
}
"""


def field(body, name):
    """Read a unique Issue Form section. Keep paths exact, without glob expansion."""
    blocks = re.split(r"(?m)^### ([^\n]+)\n", body.replace("\r\n", "\n").strip() + "\n")
    values = [v.strip() for key, v in zip(blocks[1::2], blocks[2::2]) if key.strip() == name]
    if len(values) != 1 or not values[0] or values[0] == "_No response_":
        raise ValueError(f"missing or ambiguous section: {name}")
    return values[0]


def allowed_files(body):
    paths = field(body, "Allowed write files").splitlines()
    for path in paths:
        if (path.strip() != path or any(c in path for c in "*?[]\\")
                or any(part in {"", ".", ".."} for part in path.split("/"))):
            raise ValueError("list exact repository paths, one per line")
    return set(paths)


def validate(repo, pr, files):
    if pr["baseRefName"] != "main":
        raise ValueError("target main")
    links = pr["closingIssuesReferences"]
    if links["totalCount"] != 1 or len(links["nodes"]) != 1:
        raise ValueError("link exactly one GitHub closing issue")
    issue = links["nodes"][0]
    if issue["repository"]["nameWithOwner"].lower() != repo.lower():
        raise ValueError("the issue must belong to this repository")
    if datetime.fromisoformat(issue["createdAt"].replace("Z", "+00:00")) >= datetime.fromisoformat(
        pr["createdAt"].replace("Z", "+00:00")
    ):
        raise ValueError("the issue must predate the PR")
    if issue["state"] != "OPEN" or "claimed" not in {n["name"] for n in issue["labels"]["nodes"]}:
        raise ValueError("the task must be open and labeled claimed")

    number = issue["number"]
    closing = re.findall(r"(?im)^Closes #([0-9]+)[ \t]*$", pr["body"].replace("\r\n", "\n"))
    if closing != [str(number)]:
        raise ValueError("include one standalone Closes line matching the linked issue")
    task = field(issue["body"], "Task ID")
    if not re.fullmatch("[a-z0-9][a-z0-9-]*", task) or field(pr["body"], "Task ID") != task:
        raise ValueError("task ID mismatch or invalid slug")
    if field(issue["body"], "Owner").lower() != "@" + pr["author"]["login"].lower():
        raise ValueError("task owner must be the PR author")
    if field(issue["body"], "Branch") != pr["headRefName"]:
        raise ValueError("branch differs from the task")
    if not files or len(files) != pr["changedFiles"]:
        raise ValueError("incomplete changed-file list")
    changed = {f["filename"] for f in files}
    for f in files:
        if f["status"] == "renamed":
            changed.add(f["previous_filename"])
    if not changed <= allowed_files(issue["body"]):
        # Do not interpolate untrusted file names into workflow log commands.
        raise ValueError("files outside task scope (check both sides of renames)")
    return number


def api(*args):
    result = subprocess.run(["gh", "api", *args], capture_output=True, check=True)
    return json.loads(result.stdout)


def check(repo, number, expected_head=None):
    owner, name = repo.split("/")
    data = api("graphql", "-f", f"query={QUERY}", "-f", f"owner={owner}",
               "-f", f"repo={name}", "-F", f"number={number}")
    pr = data["data"]["repository"]["pullRequest"]
    if expected_head and pr["headRefOid"] != expected_head:
        raise ValueError("PR head changed since the triggering event")
    endpoint = f"repos/{repo}/pulls/{number}"
    pages = api("--paginate", "--slurp", f"{endpoint}/files?per_page=100")
    files = [item for page in pages for item in page]
    issue = validate(repo, pr, files)
    if api(endpoint)["head"]["sha"] != pr["headRefOid"]:
        raise ValueError("PR head changed during validation")
    print(f"PR #{number} closes task #{issue}. Verified {len(files)} changed files.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("number", type=int)
    parser.add_argument("--repo", default="dongyaotalk/inkfacet")
    parser.add_argument("--head")
    args = parser.parse_args()
    try:
        check(args.repo, args.number, args.head)
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError) as error:
        print(f"PR contract failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
