# 0004 · Prepare once and bound view-local reuse

**Status** · Accepted for B1

The fixed grid solves same-page crop disagreement but repeats work. On the A2 column the first B0 run took 3.308 ms per warm 2× redraw (median), up from 2.328 ms in phase A.

## Options and measurements

[B1 samples](../../tools/reference/evidence/b-perf.tsv) use five new processes per route and 50 measured redraws per series per process on the [A3 machine](../../tools/reference/README.md). Times in ms. Setup includes extraction or fixture construction. The first draw includes a cold view. Fixed and changing columns show median / P95. RSS is median process peak in MiB.

| Route | Setup | First | Fixed | Changing | RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| One-shot text | 3.293 | 4.385 | 3.910 / 5.950 | 4.175 / 8.608 | 15.969 |
| Prepared text | 3.602 | 2.920 | 2.384 / 3.656 | 2.457 / 6.957 | 14.809 |
| Text view | 3.885 | 3.801 | 0.050 / 0.083 | 2.621 / 7.820 | 18.023 |
| Prepared large | 0.265 | 5.348 | 4.042 / 5.638 | 3.973 / 5.820 | 6.156 |
| Large view | 0.323 | 9.689 | 0.098 / 0.344 | 0.094 / 0.164 | 8.852 |

The text zoom series changes scale every step and invalidates retained pixels. Both large origins touch the same nine cells, so the measured pan is a full hit after warmup. A separate test moves across cells and counts partial hits. A new scale or distant jump still pays for drawing. No speed claim extends beyond these workloads. No complete Typst page is imported.

## Decision

Use an immutable CPU snapshot when redrawing. The input page can be dropped. Resolve paths once, group identical font data with the same collection index, share unscaled outlines by that identity and glyph ID, and retain identical premultiplied images once. The scene model has no CPU dependency. Each redraw independently preflights geometry and allocations. A one-shot render prepares a fresh snapshot.

For repeated pans a caller can hold a View borrowing one snapshot. Its byte cap is explicit. Scale changes invalidate all entries. Each move drops cells outside the new region. Retained cells spend only the working budget left after reserving target, one worst-case working tile and the peak nested mask stack. On a tight budget reuse falls to zero. Dropping the view releases all pixels. The caller can revert to direct redraw by using the snapshot alone. Revisit the policy for mostly cold zooms or if measured host memory makes the cold cost unacceptable.
