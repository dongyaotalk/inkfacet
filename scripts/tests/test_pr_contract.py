"""Offline examples for the GitHub PR contract."""
from unittest import TestCase
from unittest.mock import patch

from scripts.check_pr_contract import check, validate

REPO = "org/repo"


class ContractTests(TestCase):
    def setUp(self):
        self.issue = {
            "repository": {"nameWithOwner": REPO},
            "number": 4, "state": "OPEN", "createdAt": "2026-01-01T15:00:00Z",
            "labels": {"nodes": [{"name": "claimed"}]},
            "body": "### Task ID\n\nsample\n\n### Owner\n\n@lee\n\n### Branch\n\ntool/sample\n\n"
                    "### Allowed write files\n\na.rs\nb.rs\n\n### Acceptance criteria\n\nRun tests.",
        }
        self.pr = {
            "baseRefName": "main", "headRefName": "tool/sample", "headRefOid": "abc",
            "body": "Closes #4\r\n\r\n### Task ID\r\n\r\nsample\r\n\r\n### Change\r\n\r\nFix it.",
            "author": {"login": "Lee"}, "createdAt": "2026-01-01T15:00:01Z",
            "closingIssuesReferences": {"totalCount": 1, "nodes": [self.issue]},
            "changedFiles": 1,
        }
        self.files = [{"status": "modified", "filename": "a.rs"}]

    def test_valid_task_and_rename(self):
        self.assertEqual(validate(REPO, self.pr, self.files), 4)
        self.files[0].update(status="renamed", previous_filename="b.rs")
        self.assertEqual(validate(REPO, self.pr, self.files), 4)
        self.files[0]["previous_filename"] = "undeclared.rs"
        with self.assertRaisesRegex(ValueError, "outside"):
            validate(REPO, self.pr, self.files)

    def test_issue_time_state_label_and_repository(self):
        for change in [
            {"createdAt": self.pr["createdAt"]}, {"createdAt": "2026-01-02T10:00:00Z"},
            {"state": "CLOSED"}, {"labels": {"nodes": []}},
            {"repository": {"nameWithOwner": "other/repo"}},
        ]:
            links = {"totalCount": 1, "nodes": [self.issue | change]}
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate(REPO, self.pr | {"closingIssuesReferences": links}, self.files)

    def test_requires_native_link_exact_id_and_owner(self):
        for change in [
            {"closingIssuesReferences": {"totalCount": 0, "nodes": []}},
            {"closingIssuesReferences": {"totalCount": 2, "nodes": [self.issue, self.issue]}},
            {"body": self.pr["body"].replace("Closes", "References")},
            {"body": self.pr["body"].replace("#4", "#8")},
            {"body": self.pr["body"].replace("sample", "other")},
            {"author": {"login": "someone"}}, {"headRefName": "other"},
            {"baseRefName": "develop"}, {"changedFiles": 2},
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate(REPO, self.pr | change, self.files)

    def test_no_ambiguous_or_overbroad_scope(self):
        original = self.issue["body"]
        for bad in ["*", "../a.rs", "lib/", "/a.rs", "a.rs\n### Owner\n@lee", "a.rs\n./bad"]:
            self.issue["body"] = original.replace("b.rs", bad)
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                validate(REPO, self.pr, self.files)
        self.issue["body"] = original
        with self.assertRaisesRegex(ValueError, "outside"):
            validate(REPO, self.pr, [{"filename": "aa.rs", "status": "removed"}])

    @patch("scripts.check_pr_contract.api")
    def test_pagination_and_head_changes(self, api):
        self.pr["changedFiles"] = 2
        data = {"data": {"repository": {"pullRequest": self.pr}}}
        pages = [self.files, [{"status": "added", "filename": "b.rs"}]]
        api.side_effect = [data, pages, {"head": {"sha": "abc"}}]
        check(REPO, 9, "abc")
        api.side_effect = [data, pages, {"head": {"sha": "def"}}]
        with self.assertRaisesRegex(ValueError, "head changed"):
            check(REPO, 9, "abc")
        api.side_effect = [data]
        with self.assertRaisesRegex(ValueError, "head changed"):
            check(REPO, 9, "stale")
