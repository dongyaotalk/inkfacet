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
