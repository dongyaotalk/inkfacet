use inkfacet_import_typst::{
    Document, Error, ImportLimits, Options, PageText, TextIndexError, TextLimits, compile,
    text_index::{Connection, LabelFragment, ScopeEvidence, TextCluster},
};
use inkfacet_render_cpu::{Raster, render};
use inkfacet_scene::{Item, Request};
use tiny_skia::Transform;
use unicode_segmentation::UnicodeSegmentation;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}
fn open(path: &Path) -> Document {
    compile(
        path,
        &Options {
            font_dir: Some(example("chapter")),
            ..Options::default()
        },
    )
    .unwrap()
}
fn book(src: &str) -> Document {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "inkfacet-text-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("main.typ");
    fs::write(&file, src).unwrap();
    let d = open(&file);
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
    d
}
const COLUMNS: &str = r#"
#set page(width:420pt,height:595pt,margin:36pt,columns:2)
#set text(font:"InkFacet Chapter",size:12pt,lang:"zh")
#set block(spacing:1em)
#block[拱桥#text(fill:red)[测量]弦长] <left>

#block[半径#footnote[弦长] <note>] <outer>

#colbreak()
#block[拱桥] <right>
"#;
const LONG: &str = r#"
#set page(width:420pt,height:595pt,margin:36pt)
#set text(font:"InkFacet Chapter",size:12pt,lang:"zh")
#set block(spacing:1em)
#block[#for i in range(45) { [拱桥测量弦长 \ ] }] <long>
"#;
fn scope<'a>(p: &'a PageText, label: &str) -> &'a LabelFragment {
    p.scopes().iter().find(|s| s.label == label).unwrap()
}
fn find<'a>(p: &'a PageText, s: &str) -> &'a TextCluster {
    p.clusters()
        .iter()
        .find(|c| &p.text()[c.page_bytes.clone()] == s)
        .unwrap_or_else(|| panic!("{s:?} missing from {:?}", p.text()))
}

#[test]
fn two_positions_for_one_label() {
    let d = book(COLUMNS);
    let page = d.page_text(1).unwrap();
    let a = &page.clusters()[0];
    let b = &page.clusters()[1];
    assert_eq!(d.label_position("left"), Some((1, (36.0, 36.0))));
    assert_eq!(&page.text()[a.page_bytes.clone()], "拱");
    assert_eq!(&page.text()[b.page_bytes.clone()], "桥");
    assert!((b.baseline_start.0 - a.baseline_start.0 - 12.0).abs() < 0.001);
    let left = scope(&page, "left");
    assert_eq!(left.evidence, ScopeEvidence::Paired);
    assert_eq!((left.start_run, left.end_run), (Some(0), Some(3)));
    assert_eq!(
        &page.text()[left.page_bytes.clone().unwrap()],
        "拱桥测量弦长"
    );
    assert_eq!(page.runs()[0].next, Connection::Adjacent);
    assert_eq!(page.runs()[2].next, Connection::Block);
    assert_eq!(page.runs()[1].item_bytes, 0..6);
    assert_eq!(page.runs()[1].page_bytes, 6..12);
    assert_eq!(page.glyphs()[2].item_bytes, 0..3);
    let right = scope(&page, "right");
    assert_eq!(&page.text()[right.page_bytes.clone().unwrap()], "拱桥");
    assert_eq!(
        page.runs()[right.start_run.unwrap() - 1].next,
        Connection::ColumnCandidate
    );
    assert_ne!(
        page.runs()[0].flow,
        page.runs()[right.start_run.unwrap()].flow
    );
    let note = scope(&page, "note");
    assert_eq!(note.evidence, ScopeEvidence::Unverified);
    assert_eq!(note.page_bytes, None);
    assert!(page.coverage().detached && page.coverage().uncertain_order);
    assert!(
        page.runs()
            .iter()
            .any(|r| r.detached && &page.text()[r.page_bytes.clone()] == "弦长")
    );
}

#[test]
fn page_fragments_keep_location_but_never_invent_coverage() {
    let doc = book(LONG);
    assert_eq!(doc.pages(), 2);
    let first = doc.page_text(1).unwrap();
    let second = doc.page_text(2).unwrap();
    drop(doc);
    let other = book(LONG).page_text(2).unwrap();
    assert_eq!(second.text(), other.text());
    assert_eq!(first.physical(), 1);
    assert_eq!(second.size_pt(), (420., 595.));
    first.validate_next(&second).unwrap();
    assert!(first.same_location(0, &second, 0).unwrap());
    assert!(matches!(
        first.same_location(0, &other, 0),
        Err(TextIndexError::DifferentLayout)
    ));
    assert!(matches!(
        first.validate_next(&other),
        Err(TextIndexError::DifferentLayout)
    ));
    assert!(matches!(
        second.validate_next(&first),
        Err(TextIndexError::NonconsecutivePages)
    ));
    assert!(matches!(
        second.validate_next(&second),
        Err(TextIndexError::NonconsecutivePages)
    ));
    assert_eq!(scope(&first, "long").evidence, ScopeEvidence::MissingEnd);
    assert_eq!(scope(&second, "long").evidence, ScopeEvidence::MissingStart);
    for p in [&first, &second] {
        assert_eq!(scope(p, "long").page_bytes, None);
        assert!(p.coverage().incomplete_tags);
        assert!(p.text().contains("弦长\n拱桥"));
    }
    assert_eq!(first.runs()[0].next, Connection::Line);
}

#[test]
fn latin_ligatures_spaces_and_graphemes_cross_style_boundaries() {
    let p = book(
        r#"#set text(font:"Libertinus Serif")
office fi é #text("a")#text(fill:red,"\u{301}") $a / (b+c)$
"#,
    )
    .page_text(1)
    .unwrap();
    let ffi = find(&p, "ffi");
    assert_eq!(ffi.glyphs.len(), 1);
    assert_eq!(p.glyphs()[ffi.glyphs.start].item_bytes, 1..4);
    assert_eq!(find(&p, "fi").glyphs.len(), 1);
    assert!(find(&p, "e\u{301}").mapped);
    let across = find(&p, "a\u{301}");
    assert_eq!(across.glyphs.len(), 2);
    let [a, b] = &p.glyphs()[across.glyphs.clone()] else {
        unreachable!()
    };
    assert_ne!(a.run, b.run);
    assert_eq!(
        p.runs()[a.run].clusters.end - 1,
        p.runs()[b.run].clusters.start
    );
    let space = find(&p, " ");
    assert!(space.ink.is_none());
    let band = space.selection.unwrap().bounds();
    assert!(band.max.0 > band.min.0 && band.max.1 > band.min.1);
    assert!(find(&p, "𝑎").ink.is_some());
    assert!(p.coverage().uncertain_order);
    let boundaries: Vec<_> = p
        .text()
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .chain([p.text().len()])
        .collect();
    for c in p.clusters() {
        assert!(boundaries.contains(&c.page_bytes.start) && boundaries.contains(&c.page_bytes.end));
    }
}

#[test]
fn physical_pages_and_every_budget_boundary() {
    let d = book(COLUMNS);
    for physical in [0, d.pages() + 1, usize::MAX] {
        assert!(matches!(d.page_size_pt(physical),Err(Error::Page{physical:i,..}) if i==physical));
        assert!(
            matches!(d.page_text(physical),Err(TextIndexError::Page(Error::Page{physical:i,..})) if i==physical)
        );
    }
    let p = d.page_text(1).unwrap();
    let u = p.usage();
    assert_eq!(u.index_bytes, p.accounted_bytes());
    assert_eq!(u.text_bytes, p.text().len());
    assert_eq!(d.page_text_with_limits(1, u).unwrap().usage(), u);
    macro_rules! below {
        ($field:ident,$kind:literal)=>{
            let limit=u.$field-1;
            let err=d.page_text_with_limits(1,TextLimits{$field:limit,..u}).unwrap_err();
            assert!(matches!(err,TextIndexError::Limit{kind:$kind,requested,limit:l} if l==limit&&requested==limit+1),"{err}");
        };
    }
    below!(depth, "depth");
    below!(items, "items");
    below!(glyphs, "glyphs");
    below!(runs, "runs");
    below!(clusters, "clusters");
    below!(tags, "tags");
    below!(text_bytes, "text bytes");
    below!(index_bytes, "index bytes");
    below!(scratch_bytes, "scratch bytes");
    assert_eq!(
        d.page_size_pt(1).unwrap(),
        d.import(1, ImportLimits::default()).unwrap().scene.size
    );
}

type Mark = (u16, (f32, f32));

fn originals(items: &[Item], ts: Transform, out: &mut Vec<Vec<Mark>>) {
    for item in items {
        match item {
            Item::Group { transform, items } => {
                let [a, b, c, d, e, f] = transform.0;
                originals(
                    items,
                    ts.pre_concat(Transform::from_row(a, b, c, d, e, f)),
                    out,
                );
            }
            Item::Clip(_, items) => originals(items, ts, out),
            Item::Glyphs { glyphs, .. } => out.push(
                glyphs
                    .iter()
                    .map(|g| {
                        let mut p = tiny_skia::Point::from_xy(g.baseline.0, g.baseline.1);
                        ts.map_point(&mut p);
                        (g.id, (p.x, p.y))
                    })
                    .collect(),
            ),
            _ => (),
        }
    }
}

// Retain only the original draw command for one glyph, without copying any
// coordinates from the index under test.
fn isolate(items: &mut Vec<Item>, run: &mut usize, which: usize, ordinal: usize) {
    items.retain_mut(|item| match item {
        Item::Group { items, .. } | Item::Clip(_, items) => {
            isolate(items, run, which, ordinal);
            !items.is_empty()
        }
        Item::Glyphs { glyphs, .. } => {
            *run += 1;
            if *run != which + 1 {
                return false;
            }
            let g = glyphs.remove(ordinal);
            glyphs.clear();
            glyphs.push(g);
            true
        }
        _ => false,
    });
}

fn pixel_bounds(image: &Raster) -> Option<[f32; 4]> {
    let w = image.size().0 as usize;
    let mut bounds = [usize::MAX, usize::MAX, 0, 0];
    for (i, px) in image.pixels().as_chunks::<4>().0.iter().enumerate() {
        if px[3] == 0 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x + 1),
            bounds[3].max(y + 1),
        ];
    }
    (bounds[2] > 0).then(|| bounds.map(|v| v as f32))
}

fn verify_ink(d: &Document, p: &PageText, s: &str) {
    let cluster = find(p, s);
    assert_eq!(cluster.glyphs.len(), 1);
    let g = &p.glyphs()[cluster.glyphs.start];
    let mut scene = d
        .import(p.physical(), ImportLimits::default())
        .unwrap()
        .scene;
    scene.background = [0; 4];
    isolate(&mut scene.items, &mut 0, g.run, g.ordinal);
    for scale in [1.25, 2.0] {
        let pixels = render(
            &scene,
            Request {
                scale,
                ..Default::default()
            },
        )
        .unwrap();
        let observed = pixel_bounds(&pixels);
        if s == " " {
            assert!(observed.is_none() && cluster.ink.is_none());
            continue;
        }
        let b = cluster.ink.unwrap();
        let expected = [b.min.0, b.min.1, b.max.0, b.max.1].map(|x| x * scale);
        let error = expected
            .into_iter()
            .zip(observed.unwrap())
            .map(|(e, o)| (e - o).abs())
            .fold(0., f32::max);
        println!("ink {s} {scale}x max edge error {error:.4}px");
        assert!(error <= 1.1, "{expected:?} {observed:?}");
    }
}

fn compare(d: &Document, n: usize) -> PageText {
    let before = d.import(n, Default::default()).unwrap();
    let p = d.page_text(n).unwrap();
    let after = d.import(n, Default::default()).unwrap();
    assert_eq!(p.size_pt(), before.scene.size);
    assert_eq!(p.size_pt(), d.page_size_pt(n).unwrap());
    let mut runs = Vec::new();
    originals(&before.scene.items, Transform::identity(), &mut runs);
    assert_eq!(p.runs().len(), runs.len());
    assert_eq!(p.glyphs().len(), before.counts.glyphs);
    let mut max_error = 0_f32;
    for g in p.glyphs() {
        let (id, (x, y)) = runs[g.run][g.ordinal];
        assert_eq!(g.id, id);
        max_error = max_error
            .max((x - g.baseline.0).abs())
            .max((y - g.baseline.1).abs());
    }
    assert!(max_error < 0.001);
    println!(
        "page {n} {:?} baseline {max_error:.7}pt {:?}",
        p.usage(),
        p.coverage()
    );
    for scale in [1.25, 2.0] {
        let req = Request {
            scale,
            ..Default::default()
        };
        let a = render(&before.scene, req).unwrap();
        let b = render(&after.scene, req).unwrap();
        assert_eq!(a.size(), b.size());
        assert!(
            a.pixels() == b.pixels(),
            "pixel change on page {n} at {scale}"
        );
    }
    p
}

#[test]
fn original_chord_and_all_chapter_pages_are_pixel_stable() {
    let chord = open(&example("chord.typ"));
    let p = compare(&chord, 1);
    assert!(p.text().contains("圆与弦"));
    assert_eq!(p.glyphs().len(), 44);
    for s in ["圆", " ", "√"] {
        verify_ink(&chord, &p, s);
    }
    let d = open(&example("chapter/chapter.typ"));
    assert_eq!(d.pages(), 5);
    for n in 1..=5 {
        let p = compare(&d, n);
        if n == 4 {
            assert!(p.text().contains('∑'));
            for s in ["测", "√"] {
                verify_ink(&d, &p, s);
            }
        }
    }
}

#[test]
fn nested_transforms_and_clips_keep_local_corner_semantics() {
    let d = book(
        r#"
#set page(width:240pt,height:200pt,margin:0pt)
#set text(font:"Libertinus Serif",size:18pt)
#place(top+left,dx:70pt,dy:40pt,rotate(90deg,origin:top+left,box(width:90pt,height:35pt,clip:true)[
  #place(top+left,dx:8pt,dy:10pt,scale(x:120%, y:90%)[AX])
]))
#place(top+left,dx:130pt,dy:100pt,skew(ax:16deg)[Text])
"#,
    );
    let p = compare(&d, 1);
    assert!(p.coverage().transformed && p.coverage().clipped && p.coverage().uncertain_order);
    let a = find(&p, "A");
    let run = &p.runs()[p.glyphs()[a.glyphs.start].run];
    assert!(run.clipped && run.direction.1 > 1.1 && run.direction.0.abs() < 0.001);
    let q = a.selection.unwrap();
    assert!(q.top_left.0 > q.bottom_left.0 && q.top_right.1 > q.top_left.1);
    let t = find(&p, "T").selection.unwrap();
    assert!((t.top_left.0 - t.bottom_left.0).abs() > 1.);
    verify_ink(&d, &p, "A");
}

#[test]
fn graphics_do_not_become_text_and_link_targets_are_not_copied() {
    let d = book(
        r##"#rect(width:10pt,height:10pt,fill:red)
#pagebreak()
#block[#link("https://example.org")[abc]] <test>
"##,
    );
    let p = d.page_text(1).unwrap();
    assert!(p.text().is_empty() && p.glyphs().is_empty() && p.clusters().is_empty());
    let p = d.page_text(2).unwrap();
    assert_eq!(p.text(), "abc");
    assert_eq!(scope(&p, "test").page_bytes, Some(0..3));
}

#[test]
fn hyphenated_lines_do_not_become_an_exact_word() {
    let p = book(
        r#"
#set page(width:72pt,height:240pt,margin:8pt)
#set text(font:"Libertinus Serif",lang:"en",hyphenate:true)
#set par(justify:true)
internationalization internationalization
"#,
    )
    .page_text(1)
    .unwrap();
    assert!(p.coverage().possible_hyphen, "{:?}", p.text());
    assert!(
        p.runs()
            .iter()
            .any(|r| r.possible_hyphen && r.next == Connection::Unknown)
    );
}

use inkfacet_import_typst::{
    text_index::TextRect,
    text_query::{PageFragment, Precision, QueryError, QueryLimits, SearchMatch},
};

fn center(c: &TextCluster) -> (f32, f32) {
    let b = c.selection.unwrap().bounds();
    ((b.min.0 + b.max.0) / 2., (b.min.1 + b.max.1) / 2.)
}

#[test]
fn style_wrap_and_flow_boundaries_are_distinct() {
    let p = book(COLUMNS).page_text(1).unwrap();
    let l = QueryLimits::default();
    let styled = p.search("桥测量弦", l).unwrap();
    assert_eq!(styled.hits.len(), 1);
    assert_eq!(styled.hits[0].selection.copy, "桥测量弦");
    assert_eq!(styled.hits[0].selection.fragments.len(), 1);
    for term in ["长半径", "长拱桥", "半径弦长", ""] {
        assert!(p.search(term, l).unwrap().hits.is_empty());
    }
    let a = p.hit_test(center(find(&p, "拱"))).unwrap().unwrap();
    let b = p.hit_test(center(find(&p, "长"))).unwrap().unwrap();
    assert_eq!(p.select_between(&b, &a, l).unwrap().copy, "拱桥测量弦长");
    let col = scope(&p, "right").start_run.unwrap();
    let right = p
        .hit_test(center(&p.clusters()[p.runs()[col].clusters.start]))
        .unwrap()
        .unwrap();
    assert!(matches!(
        p.select_between(&a, &right, l),
        Err(QueryError::Unavailable)
    ));
    let p = book(
        r#"
#set page(width:100pt,height:420pt,margin:12pt)
#set text(font:"InkFacet Chapter",size:12pt,lang:"zh")
#block[圆心先求半弦长再求弦长] <first>

#block[半径 \ 弦长] <second>
"#,
    )
    .page_text(1)
    .unwrap();
    let unlabelled = book(
        r#"
#set page(width:100pt,height:420pt,margin:12pt)
#set text(font:"InkFacet Chapter",size:12pt,lang:"zh")
#block[圆心先求半弦长再求弦长]

#block[半径 \ 弦长]
"#,
    )
    .page_text(1)
    .unwrap();
    assert_eq!(
        unlabelled
            .search("圆心先求半弦长再求弦长", l)
            .unwrap()
            .hits
            .len(),
        1
    );
    assert!(unlabelled.search("长半径", l).unwrap().hits.is_empty());
    let hit = p.search("圆心先求半弦长再求弦长", l).unwrap();
    assert_eq!(hit.hits.len(), 1, "{:?}", p.runs());
    let sel = &hit.hits[0].selection;
    assert_eq!(sel.copy, "圆心先求半弦长再求弦长");
    assert_eq!(sel.fragments.len(), 2);
    assert!(p.search("长半径", l).unwrap().hits.is_empty());
    assert!(p.search("径弦", l).unwrap().hits.is_empty());
    assert_eq!(
        p.fragments(0..p.text().len(), l).unwrap().copy,
        "圆心先求半弦长再求弦长\n半径\n弦长"
    );
}

#[test]
fn whole_clusters_preserve_spaces_and_reject_partial_graphemes() {
    let p = book(
        r#"#set text(font:"Libertinus Serif")
office fi é #text("a")#text(fill:red,"\u{301}") $a$"#,
    )
    .page_text(1)
    .unwrap();
    let l = QueryLimits::default();
    let result = p.search("fi", l).unwrap();
    assert_eq!(result.hits.len(), 2);
    assert_eq!(result.hits[0].matched, 2..4);
    let s = &result.hits[0].selection;
    assert_eq!(s.precision, Precision::ExpandedToCluster);
    assert_eq!(s.copy, "ffi");
    assert_eq!(s.fragments[0].page_bytes, 1..4);
    assert_eq!(result.hits[1].selection.precision, Precision::Exact);
    assert_eq!(p.search("𝑎", l).unwrap().hits[0].selection.copy, "𝑎");
    assert!(p.search("OFFICE", l).unwrap().hits.is_empty());
    assert!(p.search("é", l).unwrap().hits.is_empty());
    assert!(p.search("\u{301}", l).unwrap().hits.is_empty());
    for term in ["e\u{301}", "a\u{301}", " ", "ffi"] {
        let c = find(&p, term);
        let hit = p.hit_test(center(c)).unwrap().unwrap();
        assert_eq!(p.select_between(&hit, &hit, l).unwrap().copy, term);
        let r = c.selection.unwrap().bounds();
        assert_eq!(p.select_rect(r, l).unwrap().copy, term);
        assert_eq!(p.search(term, l).unwrap().hits[0].selection.copy, term);
    }
    let a = find(&p, "e\u{301}").page_bytes.start;
    for (start, end) in [
        (a, a + 1),
        (a, a + 2),
        (a + 1, a + 3),
        (1, 0),
        (0, 0),
        (0, usize::MAX),
    ] {
        assert!(matches!(
            p.fragments(start..end, l),
            Err(QueryError::InvalidRange)
        ));
    }
    let rect = p.search("office fi", l).unwrap().hits[0]
        .selection
        .fragments[0]
        .quad
        .bounds();
    assert_eq!(p.select_rect(rect, l).unwrap().copy, "office fi");
    assert_eq!(p.search(" ", l).unwrap().hits[0].selection.copy, " ");
}

#[test]
fn hit_geometry_uses_local_axes_and_never_snaps() {
    let p = book(
        r#"
#set page(width:280pt,height:220pt,margin:0pt)
#set text(font:"Libertinus Serif",size:20pt)
#place(top+left,dx:60pt,dy:60pt,rotate(45deg)[A])
#place(top+left,dx:120pt,dy:60pt,box(clip:true)[B])
#place(top+left,dx:200pt,dy:60pt)[C]
#place(top+left,dx:200pt,dy:60pt)[C]
#place(top+left,dx:60pt,dy:120pt)[DE]
"#,
    )
    .page_text(1)
    .unwrap();
    let l = QueryLimits::default();
    let a = find(&p, "A");
    let r = a.selection.unwrap().bounds();
    assert!(p.hit_test(r.min).unwrap().is_none());
    assert!(p.hit_test(center(a)).unwrap().is_some());
    assert!(
        p.select_rect(
            TextRect {
                min: r.min,
                max: (r.min.0 + 0.5, r.min.1 + 0.5)
            },
            l
        )
        .unwrap()
        .copy
        .is_empty()
    );
    assert_eq!(p.select_rect(r, l).unwrap().copy, "A");
    assert!(matches!(
        p.hit_test(center(find(&p, "C"))),
        Err(QueryError::Ambiguous)
    ));
    assert!(matches!(
        p.hit_test(center(find(&p, "B"))),
        Err(QueryError::Unavailable)
    ));
    assert!(p.search("B", l).unwrap().coverage_gap);
    let d = find(&p, "D").selection.unwrap();
    let e = p.hit_test(d.top_right).unwrap().unwrap();
    assert_eq!(p.select_between(&e, &e, l).unwrap().copy, "E");
    assert_eq!(p.select_rect(d.bounds(), l).unwrap().copy, "D");
    for pt in [(f32::NAN, 0.), (0., f32::INFINITY)] {
        assert!(matches!(p.hit_test(pt), Err(QueryError::InvalidGeometry)));
    }
    for max in [
        (f32::NAN, 1.),
        (1., f32::INFINITY),
        (0., 0.),
        (1., 0.),
        (-1., 2.),
    ] {
        assert!(matches!(
            p.select_rect(TextRect { min: (0., 0.), max }, l),
            Err(QueryError::InvalidGeometry)
        ));
    }
    let rtl = book(
        r#"#set text(dir:rtl)
אבג"#,
    )
    .page_text(1)
    .unwrap();
    assert!(rtl.search("אבג", l).unwrap().hits.is_empty());
    assert!(matches!(
        rtl.fragments(0..rtl.text().len(), l),
        Err(QueryError::Unavailable)
    ));
    let shy = book(r#"#text("abc\u{ad}def")"#).page_text(1).unwrap();
    assert!(shy.search("abcdef", l).unwrap().hits.is_empty());
}

#[test]
fn exact_budgets_and_snapshot_bound_navigation() {
    let src = "aaaaa\n#pagebreak()\naaaa";
    let doc = book(src);
    let p = doc.page_text(1).unwrap();
    let bytes = size_of::<SearchMatch>() + size_of::<PageFragment>() + 2;
    let full = QueryLimits {
        query_bytes: 2,
        pages: 1,
        scan_bytes: p.text().len(),
        hits: 2,
        fragments: 2,
        result_bytes: 2 * bytes,
    };
    let exact = p.search("aa", full).unwrap();
    assert_eq!(exact.hits.len(), 2);
    assert!(exact.resume.is_none());
    assert_eq!(exact.hits[1].matched, 2..4);
    assert!(matches!(p.search("aaa", full), Err(QueryError::Limit)));
    for short in [
        QueryLimits { hits: 1, ..full },
        QueryLimits {
            fragments: 1,
            ..full
        },
        QueryLimits {
            result_bytes: 2 * bytes - 1,
            ..full
        },
    ] {
        let r = p.search("aa", short).unwrap();
        assert_eq!(r.hits.len(), 1);
        let cursor = r.resume.as_ref().unwrap();
        let next = p.search_from("aa", short, Some(cursor)).unwrap();
        assert_eq!(next.hits.len(), 1);
        assert_eq!(next.hits[0].matched, 2..4);
        assert!(next.resume.is_none());
        assert!(matches!(
            p.search_from("ab", full, Some(cursor)),
            Err(QueryError::Stale)
        ));
    }
    for short in [
        QueryLimits { pages: 0, ..full },
        QueryLimits {
            scan_bytes: p.text().len() - 1,
            ..full
        },
    ] {
        let r = doc.search("aa", short, None, || false).unwrap();
        assert!(r.hits.is_empty() && r.resume.is_some());
        assert!(matches!(p.fragments(0..1, short), Err(QueryError::Limit)));
    }
    let first = doc.search("aa", full, None, || false).unwrap();
    assert_eq!(first.hits.len(), 2);
    let second = doc
        .search("aa", full, first.resume.as_ref(), || false)
        .unwrap();
    assert!(second.resume.is_none());
    assert_eq!(second.hits[0].selection.fragments[0].physical, 2);
    assert!(matches!(
        doc.search("aa", full, None, || true),
        Err(QueryError::Cancelled)
    ));
    let mut calls = 0;
    assert!(matches!(
        doc.search("aa", Default::default(), None, || {
            calls += 1;
            calls == 5
        }),
        Err(QueryError::Cancelled)
    ));
    let other = book(src);
    assert!(matches!(
        other.search("aa", full, first.resume.as_ref(), || false),
        Err(QueryError::Stale)
    ));
    let hit = p.hit_test(center(find(&p, "a"))).unwrap().unwrap();
    let other = other.page_text(1).unwrap();
    assert!(matches!(
        other.select_between(&hit, &hit, full),
        Err(QueryError::Stale)
    ));
    assert!(!first.hits[0].selection.fragments[0].belongs_to(&other));
}

use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::Region;

fn region(r: TextRect, scale: f32, page: Region) -> Region {
    let x = (r.min.0 * scale).floor() as u32;
    let y = (r.min.1 * scale).floor() as u32;
    let right = page.width.min((r.max.0 * scale).ceil() as u32);
    let bottom = page.height.min((r.max.1 * scale).ceil() as u32);
    assert!(right > x && bottom > y);
    Region {
        x,
        y,
        width: right - x,
        height: bottom - y,
    }
}

#[test]
fn searched_chinese_regions_match_full_raster_and_isolate_only_the_expected_glyph() {
    for (file, n, phrase) in [
        ("chord.typ", 1, "圆与弦"),
        ("chapter/chapter.typ", 4, "木工在样板上"),
    ] {
        let d = open(&example(file));
        let p = d.page_text(n).unwrap();
        let found = p.search(phrase, Default::default()).unwrap();
        assert_eq!(found.hits.len(), 1, "{:?}", p.text());
        let at = found.hits[0].matched.start;
        let first = p.fragments(at..at + 3, Default::default()).unwrap();
        let f = &first.fragments[0];
        let c = &p.clusters()[f.clusters.start];
        let neighbor = &p.clusters()[f.clusters.end];
        assert_eq!(first.copy, phrase[..3]);
        assert_eq!(
            p.hit_test(center(c)).unwrap().unwrap().cluster(),
            f.clusters.start
        );
        assert!(p.hit_test((1., 1.)).unwrap().is_none());
        let g = &p.glyphs()[c.glyphs.start];
        let mut scene = d.import(n, Default::default()).unwrap().scene;
        let mut runs = Vec::new();
        originals(&scene.items, Transform::identity(), &mut runs);
        let (id, (x, y)) = runs[g.run][g.ordinal];
        assert_eq!(g.id, id);
        let band = f.quad.bounds();
        assert!((x - band.min.0).abs() < 0.001 && y > band.min.1 && y < band.max.1);
        let prepared = PreparedPage::new(&scene).unwrap();
        scene.background = [0; 4];
        isolate(&mut scene.items, &mut 0, g.run, g.ordinal);
        let glyph = PreparedPage::new(&scene).unwrap();
        for scale in [1.25, 2.] {
            let req = Request {
                scale,
                ..Default::default()
            };
            let grid = req.target(scene.size).unwrap();
            let full = prepared.render(req).unwrap();
            let target = region(band, scale, grid);
            let adjacent = region(neighbor.selection.unwrap().bounds(), scale, grid);
            let blank = Region {
                x: 0,
                y: 0,
                width: 5,
                height: 5,
            };
            for area in [target, adjacent, blank] {
                let local = Request {
                    region: Some(area),
                    ..req
                };
                let tile = prepared.render(local).unwrap();
                for (j, row) in tile
                    .pixels()
                    .chunks_exact(area.width as usize * 4)
                    .enumerate()
                {
                    let pos = 4 * ((j + area.y as usize) * grid.width as usize + area.x as usize);
                    assert_eq!(row, &full.pixels()[pos..pos + row.len()]);
                }
                let mark = glyph.render(local).unwrap();
                let alpha = mark
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|px| px[3] != 0)
                    .count();
                assert_eq!(alpha > 0, area == target, "{file} {scale} {area:?}");
                if area == target {
                    assert!(
                        mark.pixels()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(tile.pixels().as_chunks::<4>().0.iter())
                            .all(|(a, b)| a[3] < 8 || b[..3] != [255; 3])
                    );
                    let ink = pixel_bounds(&glyph.render(req).unwrap()).unwrap();
                    assert!(
                        ink[0] >= area.x as f32
                            && ink[1] >= area.y as f32
                            && ink[2] <= (area.x + area.width) as f32
                            && ink[3] <= (area.y + area.height) as f32
                    );
                    println!(
                        "{file} {n} {scale}x {} {area:?} isolated {alpha}",
                        first.copy
                    );
                }
                if area == blank {
                    assert!(tile.pixels().iter().all(|&v| v == 255))
                }
            }
        }
    }
}
