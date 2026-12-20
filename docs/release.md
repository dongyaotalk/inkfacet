# Release checklist

This is a manual review procedure. A merge, CI success or an agent handoff does not authorize publication.

- [ ] Confirm the [issue-first workflow](../WORKFLOW.md) and required checks for each included change.
- [ ] Verify the milestone gates in the [roadmap](roadmap.md) against a fresh clone. Record the exact revision and toolchain.
- [ ] Run `bash scripts/check.sh` and inspect Linux, macOS, Windows and dependency checks for that revision. Re-run the README commands. Verify the CLI and help output match both READMEs.
- [ ] Inspect unexpected changes to pixels, supported features and failure behavior. Record architecture, operating system, peak memory methodology and unresolved issues.
- [ ] Confirm ownership, package and repository names, version, changelog, artifact contents, fixture licenses, font notices and dependency license texts. Review the entire tracked tree for credentials and private material.
- [ ] Verify the private security contact and the permissions of any delivery job. Keep signing material outside the repository.
- [ ] Obtain explicit release approval before creating a tag, release, public binary or registry upload. This workspace has `publish = false` and no release job.
- [ ] If distribution is approved, publish only reviewed artifacts with SHA-256 checksums and notices. Download and exercise them independently. For a regression, document affected versions and issue a corrective release without rewriting published history.
