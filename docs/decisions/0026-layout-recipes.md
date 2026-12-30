# 0026 · Freeze a layout intent, not a universal page

**Status** · Accepted as a contract and oracle; no recipe reader, writer, CLI switch, or UI preference is implemented by this decision.

## Problem and constraints

A chapter author wants to hand the same text to a reader and to a teacher printing a compact handout. Copying a Markdown source or editing generated Typst/CSS creates two editorial histories. A fixed page screenshot cannot establish that an EPUB retains its hierarchy or that a bookmark still selects the right occurrence. The existing [chapter model](0023-chapter-model.md), [asset boundary](0024-chapter-assets.md), [print layout](0025-chapter-print.md) and [whole-book export](0018-complete-edition.md) already solve different parts of that workflow.

## Alternatives and evidence

1. One CSS or Typst stylesheet for everything: expedient for one backend, but physical columns, browser width and reader font preferences are not interchangeable. The reference chapter has **five** old one-column pages versus **three** two-column pages while the offline HTML/EPUB bytes do not change. Neither count predicts a new recipe's pagination.
2. Replace the semantic model or renderer: unnecessary. Existing Markdown and chapter models keep different source IDs; both can project from a small pure-value recipe. In particular a heading-size edit may change glyph positions, not source text, reference ownership or logical anchors.
3. Accept bounded intentions and project separately for paper, Web and EPUB. The [measured oracle and acceptance protocol](../layout-recipes.md) keep loss of content distinct from an unsupported preference. Missing dynamic UI glyphs and cramped panels are independent host problems, not justification to change document fonts.

## Decision and consequences

Freeze two immutable v1 bases and a strict, integer-valued author file. Preserve explicit overrides; report target capability, effective value and cause. No file means the old code path. Preserve the original source, omit retrospective claims about native platforms not tested, and test two books with three styles and three targets before claiming reuse. If required projections cannot reproduce the semantic oracle or retained old bytes and budgets, stop that path; do not loosen the oracle. New defaults with different meanings need a new built-in revision. This task deliberately changes no production source, test input text, font, release tag or public command.
