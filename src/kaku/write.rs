//! Writing a built document as a `.penpot` (binfile v3) ZIP archive.

use std::io::{Cursor, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde_json::{Value, json};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use super::compile::Built;

const FEATURES: &[&str] = &[
    "fdata/path-data",
    "design-tokens/v1",
    "variants/v1",
    "layout/grid",
    "components/v2",
    "fdata/shape-data-type",
];

/// File data migrations already applied (copied from a Penpot 2.18 export),
/// so Penpot doesn't try to upgrade the shapes on import.
pub const MIGRATIONS: &[&str] = &[
    "legacy-2",
    "legacy-3",
    "legacy-5",
    "legacy-6",
    "legacy-7",
    "legacy-8",
    "legacy-9",
    "legacy-10",
    "legacy-11",
    "legacy-12",
    "legacy-13",
    "legacy-14",
    "legacy-16",
    "legacy-17",
    "legacy-18",
    "legacy-19",
    "legacy-25",
    "legacy-26",
    "legacy-27",
    "legacy-28",
    "legacy-29",
    "legacy-31",
    "legacy-32",
    "legacy-33",
    "legacy-34",
    "legacy-36",
    "legacy-37",
    "legacy-38",
    "legacy-39",
    "legacy-40",
    "legacy-41",
    "legacy-42",
    "legacy-43",
    "legacy-44",
    "legacy-45",
    "legacy-46",
    "legacy-47",
    "legacy-48",
    "legacy-49",
    "legacy-50",
    "legacy-51",
    "legacy-52",
    "legacy-53",
    "legacy-54",
    "legacy-55",
    "legacy-56",
    "legacy-57",
    "legacy-59",
    "legacy-62",
    "legacy-65",
    "legacy-66",
    "legacy-67",
    "0001-remove-tokens-from-groups",
    "0002-normalize-bool-content-v2",
    "0002-clean-shape-interactions",
    "0003-fix-root-shape",
    "0003-convert-path-content-v2",
    "0005-deprecate-image-type",
    "0006-fix-old-texts-fills",
    "0008-fix-library-colors-v4",
    "0009-clean-library-colors",
    "0009-add-partial-text-touched-flags",
    "0010-fix-swap-slots-pointing-non-existent-shapes",
    "0011-fix-invalid-text-touched-flags",
    "0012-fix-position-data",
    "0013-fix-component-path",
    "0013-clear-invalid-strokes-and-fills",
    "0014-fix-tokens-lib-duplicate-ids",
    "0014-clear-components-nil-objects",
    "0015-fix-text-attrs-blank-strings",
    "0015-clean-shadow-color",
    "0016-copy-fills-from-position-data-to-text-node",
    "0017-fix-layout-flex-dir",
    "0018-remove-unneeded-objects-from-components",
    "0019-fix-missing-swap-slots",
    "0020-sync-component-id-with-near-main",
    "0021-fix-shape-svg-attrs",
    "0022-normalize-component-root-and-resync",
    "0023-repair-token-themes-with-inexistent-sets",
    "0024b-fix-stroke-cap-placement",
    "0025-repair-empty-text-content",
    "0026-fix-svg-raw-shapes-uuids",
];

/// Current UTC time as `YYYY-MM-DDTHH:MM:SS.000Z`.
fn iso_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn pretty(v: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(v).unwrap_or_default()
}

pub fn to_zip(b: &Built) -> Result<Vec<u8>> {
    let now = iso_now();
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    let deflate = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let put = |z: &mut ZipWriter<Cursor<Vec<u8>>>, name: &str, data: &[u8], opts| -> Result<()> {
        z.start_file(name, opts)?;
        z.write_all(data)?;
        Ok(())
    };

    let manifest = json!({
        "type": "penpot/export-files",
        "version": 1,
        "generatedBy": "penpot/2.18.3",
        "referer": "penpot",
        "files": [{"id": b.file_id, "name": b.file_name, "features": FEATURES}],
        "relations": [],
    });
    put(&mut z, "manifest.json", &pretty(&manifest), deflate)?;

    let file = json!({
        "id": b.file_id,
        "name": b.file_name,
        "features": FEATURES,
        "teamId": super::compile::make_id(&format!("team|{}", b.file_id)),
        "projectId": super::compile::make_id(&format!("project|{}", b.file_id)),
        "hasMediaTrimmed": false,
        "revn": 1,
        "vern": 0,
        "version": 67,
        "isShared": false,
        "options": {"componentsV2": true, "baseFontSize": "16px"},
        "migrations": MIGRATIONS,
        "createdAt": now,
        "modifiedAt": now,
    });
    let base = format!("files/{}", b.file_id);
    put(&mut z, &format!("{base}.json"), &pretty(&file), deflate)?;

    for (index, page) in b.pages.iter().enumerate() {
        let mut header = json!({"id": page.id, "name": page.name, "index": index});
        if let Some(bg) = &page.background {
            header["background"] = json!(bg);
        }
        put(
            &mut z,
            &format!("{base}/pages/{}.json", page.id),
            &pretty(&header),
            deflate,
        )?;
        for shape in &page.shapes {
            let id = shape["id"].as_str().unwrap_or_default();
            put(
                &mut z,
                &format!("{base}/pages/{}/{id}.json", page.id),
                &pretty(shape),
                deflate,
            )?;
        }
    }

    for (dir, entries) in [
        ("components", &b.components),
        ("colors", &b.colors),
        ("typographies", &b.typographies),
    ] {
        for e in entries {
            let mut e = e.clone();
            e["modifiedAt"] = json!(now);
            let id = e["id"].as_str().unwrap_or_default().to_string();
            put(
                &mut z,
                &format!("{base}/{dir}/{id}.json"),
                &pretty(&e),
                deflate,
            )?;
        }
    }

    if let Some(tokens) = &b.tokens {
        put(
            &mut z,
            &format!("{base}/tokens.json"),
            &pretty(tokens),
            deflate,
        )?;
    }

    for m in &b.media {
        let mut media = m.media.clone();
        media["createdAt"] = json!(now);
        let id = media["id"].as_str().unwrap_or_default().to_string();
        put(
            &mut z,
            &format!("{base}/media/{id}.json"),
            &pretty(&media),
            deflate,
        )?;
        put(
            &mut z,
            &format!("objects/{}.json", m.storage_id),
            &pretty(&m.object),
            deflate,
        )?;
        put(
            &mut z,
            &format!("objects/{}.{}", m.storage_id, m.ext),
            &m.bytes,
            stored,
        )?;
    }
    Ok(z.finish()?.into_inner())
}
