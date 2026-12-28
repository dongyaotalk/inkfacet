// Original 24×12 split-field test card: RGB (240,20,10) for x<12,
// (18,25,235) otherwise. Encoded independently with libjpeg-turbo cjpeg
// -quality 95 -sample 1x1 -optimize (plus -progressive or -grayscale).
const RGB: &str = "ffd8ffe000104a46494600010100000100010000ffdb0043000201010101010201010102020202020403020202020504040304060506060605060606070908060709070606080b08090a0a0a0a0a06080b0c0b0a0c090a0a0affdb004301020202020202050303050a0706070a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0affc0001108000c001803011100021101031101ffc4001500010100000000000000000000000000000708ffc40018100100030100000000000000000000000000084584c3ffc400160101010100000000000000000000000000090a08ffc400191101000301010000000000000000000000004684c40809ffda000c03010002110311003f0094d95cde0ce4553e8e44a3cf39352d63dfbbe3b6f28cc940f75309af5080ce4553e8e44a3cf39352d63dfbbe3b6f28cc940f77ffd9";
const GRAY: &str = "ffd8ffe000104a46494600010100000100010000ffdb0043000201010101010201010102020202020403020202020504040304060506060605060606070908060709070606080b08090a0a0a0a0a06080b0c0b0a0c090a0a0affc0000b08000c001801011100ffc4001500010100000000000000000000000000000708ffc40018100100030100000000000000000000000000084584c3ffda0008010100003f0094c6722a9f47219a9819c8aa7d1c866fffd9";
const PROGRESSIVE: &str = "ffd8ffe000104a46494600010100000100010000ffdb0043000201010101010201010102020202020403020202020504040304060506060605060606070908060709070606080b08090a0a0a0a0a06080b0c0b0a0c090a0a0affdb004301020202020202050303050a0706070a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0affc2001108000c001803011100021101031101ffc4001500010100000000000000000000000000000607ffc400160101010100000000000000000000000000080907ffda000c0301000210031000000194e56de32943d994a1ee9935e84194a1ecca50f7ffc400161001010100000000000000000000000000061000ffda0008010100010502c8aa29ffc40019110002030100000000000000000000000007104583c300ffda0008010301013f01e3bc75b933bc75b92fffc40019110002030100000000000000000000000008104583c300ffda0008010201013f01e1e64e9d58f3274eabffc400181000030101000000000000000000000000031082c100ffda0008010100063f02e0d630d62fffc40014100100000000000000000000000000000020ffda0008010100013f21511fffda000c0301000200030000001000003fffc40014110100000000000000000000000000000020ffda0008010301013f10555fffc40014110100000000000000000000000000000020ffda0008010201013f10467fffc40014100100000000000000000000000000000020ffda0008010100013f10423fffd9";

// Independently encoded with cjpeg -rgb, and ImageMagick ppm:- -colorspace CMYK -strip jpeg:-.
const TRUE_RGB: &str = "ffd8ffee000e41646f626500640000000000ffdb0043000201010101010201010102020202020403020202020504040304060506060605060606070908060709070606080b08090a0a0a0a0a06080b0c0b0a0c090a0a0affc0001108000c001803521100471100421100ffc40017000101010100000000000000000000000009040a05ffc4001c1001000104030000000000000000000000000a054886c54281c1ffda000c03520047004200003f0070027827087325b72cbf48aa9bcfaf4e1433ee3f0fdd84354709b7872d87b087325b72cbf48aa9bcfaf4e1433ee3f0fdd84354709fffd9";
const YCCK: &str = "ffd8ffee000e41646f626500640000000002ffdb00430006040506050406060506070706080a100a0a09090a140e0f0c1017141818171416161a1d251f1a1b231c1616202c20232627292a29191f2d302d283025282928ffdb0043010707070a080a130a0a13281a161a2828282828282828282828282828282828282828282828282828282828282828282828282828282828282828282828282828ffc0001408000c001804012200021101031101042200ffc4001800000301010000000000000000000000000002050608ffc4001a1001000105000000000000000000000000000306414482c1ffc400160101010100000000000000000000000000070308ffc4001b11000105010100000000000000000000000002063582b20304ffda000e040100021103110400003f00d8ad53793af5156a9bc9d7aabea0bd15da420664d70b61474a925b1c92d96800cee3c08007ffd9";

use inkfacet_import_typst::{ImportLimits, compile, jpeg_dimensions};
use inkfacet_scene::{Region, Request};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
fn app(mut bytes: Vec<u8>, tag: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![0xff, tag];
    v.extend_from_slice(&((data.len() + 2) as u16).to_be_bytes());
    v.extend(data);
    bytes.splice(2..2, v);
    bytes
}
fn rotated(bytes: Vec<u8>) -> Vec<u8> {
    app(
        bytes,
        0xe1,
        b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0",
    )
}
struct Project(PathBuf);
impl Project {
    fn new(bytes: &[u8]) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-t29-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("test.jpg"), bytes).unwrap();
        fs::write(dir.join("test.typ"),r#"#set page(width: 40pt, height: 40pt, margin: 0pt)
#place(top+left)[#image("test.jpg", width:12pt, height:24pt, fit:"stretch", scaling:"pixelated")]
#place(top+left,dx:20pt)[#image("test.jpg", width:12pt, height:24pt, fit:"stretch", scaling:"smooth")]"#).unwrap();
        Self(dir)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
#[test]
fn ordinary_baseline_progressive_gray_and_orientation_are_bounded() {
    for (s, color) in [
        (RGB, true),
        (TRUE_RGB, true),
        (PROGRESSIVE, true),
        (GRAY, false),
    ] {
        let bytes = rotated(hex(s));
        assert_eq!(jpeg_dimensions(&bytes), Ok((24, 12)));
        let p = Project::new(&bytes);
        let doc = compile(&p.0.join("test.typ"), &Default::default()).unwrap();
        let limits = ImportLimits {
            resource_bytes: 24 * 12 * 4,
            ..Default::default()
        };
        assert!(
            doc.import(
                1,
                ImportLimits {
                    resource_bytes: 24 * 12 * 4 - 1,
                    ..Default::default()
                }
            )
            .is_err()
        );
        let imported = doc.import(1, limits).unwrap();
        assert_eq!(imported.counts.images, 2);
        assert_eq!(imported.counts.resource_bytes, 1152);
        assert_eq!(imported.scene.images.len(), 1);
        let im = &imported.scene.images[0];
        assert_eq!((im.width, im.height), (12, 24));
        for px in im.pixels.as_chunks::<4>().0 {
            assert_eq!(px[3], 255);
            if !color {
                assert_eq!(px[0], px[1]);
                assert_eq!(px[1], px[2]);
            }
        }
        for scale in [1.25, 2.0] {
            let request = Request {
                scale,
                ..Default::default()
            };
            let full = inkfacet_render_cpu::render(&imported.scene, request).unwrap();
            let (w, h) = full.size();
            for x in [5, 25] {
                let pixel = |y: u32| {
                    let i = ((x as f32 * scale) as usize
                        + w as usize * (y as f32 * scale) as usize)
                        * 4;
                    &full.pixels()[i..i + 4]
                };
                if color {
                    // JPEG samples well inside the blocks: at most 15 levels of loss.
                    for (p, want) in [(pixel(5), [240, 20, 10]), (pixel(18), [18, 25, 235])] {
                        assert!(
                            p.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 15),
                            "{p:?}"
                        );
                    }
                } else {
                    assert!(pixel(5)[0] > pixel(18)[0] + 20);
                }
            }
            // Same original sampled twice: nearest and smooth agree on the solid
            // interiors but must not collapse into the same transition.
            let left = (5.0 * scale) as usize;
            let right = left + (20.0 * scale) as usize;
            assert!((2..(22.0 * scale) as usize).any(|y| {
                let p = full.pixels();
                let a = 4 * (y * w as usize + left);
                let b = 4 * (y * w as usize + right);
                p[a..a + 3]
                    .iter()
                    .zip(&p[b..b + 3])
                    .any(|(u, v)| u.abs_diff(*v) >= 2)
            }));
            // Both seams cut through figure interiors, not page margins.
            let a = w / 8;
            let b = w * 5 / 8;
            for (x, width) in [(0, a), (a, b - a), (b, w - b)] {
                let part = inkfacet_render_cpu::render(
                    &imported.scene,
                    Request {
                        region: Some(Region {
                            x,
                            y: 0,
                            width,
                            height: h,
                        }),
                        ..request
                    },
                )
                .unwrap();
                for (y, row) in part.pixels().chunks_exact(width as usize * 4).enumerate() {
                    let i = (y * w as usize + x as usize) * 4;
                    assert_eq!(row, &full.pixels()[i..i + row.len()]);
                }
            }
        }
    }
}
#[test]
fn rejects_profiles_four_components_malformed_and_other_frames() {
    let rgb = hex(RGB);
    let ycck = hex(YCCK);
    assert!(jpeg_dimensions(&ycck).is_err());
    let mut cmyk = ycck.clone();
    let adobe = cmyk.windows(5).position(|s| s == b"Adobe").unwrap();
    cmyk[adobe + 11] = 0;
    assert!(jpeg_dimensions(&cmyk).is_err());
    let sof = rgb.windows(2).position(|p| p == [255, 192]).unwrap();
    let mut unknown = rgb.clone();
    let jfif = unknown.windows(5).position(|b| b == b"JFIF\0").unwrap();
    unknown[jfif] = b'?';
    let sos = unknown.windows(2).position(|b| b == [255, 218]).unwrap();
    for (i, id) in b"Lab".iter().enumerate() {
        unknown[sof + 10 + 3 * i] = *id;
        unknown[sos + 5 + 2 * i] = *id;
    }
    assert!(jpeg_dimensions(&unknown).is_err());
    assert!(jpeg_dimensions(&app(rgb.clone(), 0xe1, b"G3FAX\0")).is_err());
    assert!(jpeg_dimensions(&app(rgb.clone(), 0xe8, b"SPIFF\0")).is_err());
    for n in [0, 2, 4] {
        let mut b = rgb.clone();
        b[sof + 9] = n;
        assert!(jpeg_dimensions(&b).is_err());
    }
    for marker in [0xc1, 0xc3, 0xc9] {
        let mut b = rgb.clone();
        b[sof + 1] = marker;
        assert!(jpeg_dimensions(&b).is_err());
    }
    for after in [false, true] {
        let icc = b"ICC_PROFILE\0\x01\x01bad";
        let mut b = app(rgb.clone(), 0xe2, icc);
        if after {
            let segment = b.drain(2..6 + icc.len()).collect::<Vec<_>>();
            let end = b.len() - 2;
            b.splice(end..end, segment);
        }
        assert!(jpeg_dimensions(&b).is_err());
    }
    assert!(jpeg_dimensions(&app(rgb.clone(), 0xee, b"Adobe\0\x64\0\0\0\0\x02")).is_err());
    assert!(jpeg_dimensions(&app(rgb.clone(), 0xe2, b"MPF\0more")).is_err());
    assert!(jpeg_dimensions(&rgb[..rgb.len() - 2]).is_err());
    let mut b = rgb.clone();
    b.push(0);
    assert!(jpeg_dimensions(&b).is_err());
    let mut b = rgb.clone();
    b[4..6].copy_from_slice(&[255, 255]);
    assert!(jpeg_dimensions(&b).is_err());
    assert!(jpeg_dimensions(&[255, 216, 255, 217]).is_err());
    assert!(jpeg_dimensions(include_bytes!("../../../examples/mark.png")).is_err());
    let profiled = app(rgb, 0xe2, b"ICC_PROFILE\0\x01\x01bad");
    let p = Project::new(&profiled);
    if let Ok(doc) = compile(&p.0.join("test.typ"), &Default::default()) {
        assert!(doc.import(1, Default::default()).is_err());
    }
}
