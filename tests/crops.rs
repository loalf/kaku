//! A crop (`--crop`) draws only what it shows, and must still look like the
//! same area of the whole drawing. Photos, opacity and shadows are drawn on
//! layers of their own, which are cut to what is visible: cut wrongly, part
//! of a photo is left blank, as it could be in kaku 0.1.15 to 0.5.0.

use std::path::Path;
use std::process::Command;

/// Each photo is a kind of its own, at the same place in a 200x200 cell.
const DRAWING: &str = r##"board Page 0,0 600x200 #ffffff
  image Opaque 20,20 160x160 "photo.png"
  image Faded 220,20 160x160 "photo.png" opacity=0.9
  image Shadowed 420,20 160x160 "photo.png" opacity=0.9 shadow=0,4,12,#000@0.4
"##;

const SCALE: u32 = 2;

/// A pixel differs when a channel moves by more than this.
const CHANNEL_TOLERANCE: u8 = 8;

fn render(dir: &Path, crop: Option<&str>) -> image::RgbaImage {
    let out = dir.join("out.png");
    let mut kaku = Command::new(env!("CARGO_BIN_EXE_kaku"));
    kaku.current_dir(dir)
        .args([
            "photos.kaku",
            "--no-font-download",
            "-s",
            &SCALE.to_string(),
        ])
        .arg("-e")
        .arg(&out);
    if let Some(crop) = crop {
        kaku.args(["--crop", crop]);
    }
    let run = kaku.output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    image::open(&out).unwrap().into_rgba8()
}

#[test]
fn crops_look_like_the_whole_drawing() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("crops");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        "docs/examples/oddclay/images/dune-vase.png",
        dir.join("photo.png"),
    )
    .unwrap();
    std::fs::write(dir.join("photos.kaku"), DRAWING).unwrap();

    let whole = render(&dir, None);
    assert_eq!(whole.dimensions(), (600 * SCALE, 200 * SCALE));
    let mut wrong = Vec::new();
    for (cell, kind) in ["opaque", "faded", "shadowed"].iter().enumerate() {
        // Cut off by the crop's top left, by its bottom right, and by all sides.
        for (x, y, w, h) in [(100, 100, 100, 100), (0, 0, 100, 100), (60, 60, 80, 80)] {
            let x = x + 200 * cell as u32;
            let crop = format!("{x},{y},{w}x{h}");
            let part = render(&dir, Some(&crop));
            assert_eq!(part.dimensions(), (w * SCALE, h * SCALE));
            let differing = part
                .enumerate_pixels()
                .filter(|(px, py, p)| {
                    let q = whole.get_pixel(x * SCALE + px, y * SCALE + py);
                    p.0.iter()
                        .zip(q.0)
                        .any(|(a, b)| a.abs_diff(b) > CHANNEL_TOLERANCE)
                })
                .count();
            if differing > 0 {
                wrong.push(format!(
                    "{kind} photo, --crop {crop}: {differing} pixels differ"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
