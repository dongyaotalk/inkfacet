# Two frozen recipe specimens

These are original, data-only examples under the repository's MIT OR Apache-2.0 license. Neither file is an option accepted by v0.2.0. Opening one as chapter JSON is not a recipe test.

| Specimen | Intended use | Physical page | Reading width |
| --- | --- | --- | --- |
| [Reading](reading-v1.json) | Spacious continuous reading | 420 × 595 pt; 36 pt margins; 1 column | 36 body em |
| [Compact](compact-v1.json) | Compact study handout | Same sheet; 27 pt margins; 2 columns | 44 body em |

Both expand **all** author fields on purpose: they are snapshots of predeclared built-ins, not external parents to look up. Identifiers such as `reading-v1` name an author's file; `builtin:reading@1` names a versioned, immutable base. The first custom example is reserved for a real Viewer **Save as** test; there is no third fixture here. The second book is intentionally held back.

Use `python3 -m json.tool examples/edition/recipes/reading-v1.json` to inspect syntax and `python3 scripts/check-project.py` for the frozen byte digests. Neither tool implements a recipe decoder. For units, precedence, cross-field checks and the release control see the [contract](../../../docs/layout-recipes.md).
