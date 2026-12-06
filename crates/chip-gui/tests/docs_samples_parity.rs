#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Automated parity and Markdown link/image audit for the Sample Projects Gallery (`docs/samples/`),
//! Tutorials library (`docs/tutorials/`), auto-generated CLI Reference (`docs/cli-reference.{html,md}`),
//! website landing page (`docs/index.html`), progression dashboard (`docs/progression.html`),
//! and root `README.md` (M71, extended M135, M136).

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use chip_gui::panels::{
    sample_thumbs::{
        SAMPLE_THUMB_HEIGHT, SAMPLE_THUMB_WIDTH, decode_sample_thumb_rgba,
        embedded_sample_thumb_jpeg,
    },
    welcome_gallery::{SAMPLE_CATALOG, SampleProjectId},
};

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("failed to canonicalize repo root from CARGO_MANIFEST_DIR")
}

fn assert_valid_png(path: &Path) {
    let bytes = fs::read(path)
        .unwrap_or_else(|e| panic!("expected PNG image at {} to exist: {e}", path.display()));
    assert!(
        bytes.len() > PNG_SIGNATURE.len() && bytes.starts_with(PNG_SIGNATURE),
        "expected non-empty valid PNG header at {} (size={})",
        path.display(),
        bytes.len()
    );
}

#[test]
fn all_catalog_samples_have_gallery_pages_images_and_index_links() {
    let root = repo_root();
    let samples_dir = root.join("docs/samples");
    let images_dir = root.join("docs/images/samples");
    let gallery_index_path = samples_dir.join("README.md");
    let gallery_index = fs::read_to_string(&gallery_index_path).unwrap_or_else(|e| {
        panic!("failed to read {}: {e}", gallery_index_path.display());
    });

    let mut expected_ids: Vec<SampleProjectId> = SAMPLE_CATALOG.iter().map(|s| s.id).collect();
    if !expected_ids.contains(&SampleProjectId::CadRevisionV2Reload) {
        expected_ids.push(SampleProjectId::CadRevisionV2Reload);
    }

    let mut seen_slugs = BTreeSet::new();
    for id in expected_ids {
        let slug = id.cli_slug();
        assert!(
            seen_slugs.insert(slug),
            "duplicate sample slug '{slug}' in SAMPLE_CATALOG"
        );
        assert_eq!(
            SampleProjectId::from_cli_slug(slug),
            Ok(id),
            "SampleProjectId::from_cli_slug('{slug}') did not roundtrip to {id:?}"
        );

        let page_path = samples_dir.join(format!("{slug}.md"));
        let page_body = fs::read_to_string(&page_path).unwrap_or_else(|e| {
            panic!(
                "missing dedicated Sample Gallery page {} for {id:?}: {e}",
                page_path.display()
            )
        });
        assert!(
            !page_body.trim().is_empty(),
            "Sample Gallery page {} must not be empty",
            page_path.display()
        );

        assert_valid_png(&images_dir.join(slug).join("hero.png"));
        assert_valid_png(&images_dir.join(slug).join("thumb.png"));

        let page_link = format!("]({slug}.md)");
        assert!(
            gallery_index.contains(&page_link),
            "{} must link to '{slug}.md' via '{page_link}'",
            gallery_index_path.display()
        );
        let thumb_link = format!("../images/samples/{slug}/thumb.png");
        assert!(
            gallery_index.contains(&thumb_link),
            "{} must reference thumbnail '{thumb_link}'",
            gallery_index_path.display()
        );
    }

    assert_eq!(
        seen_slugs.len(),
        SAMPLE_CATALOG.len() + 1,
        "expected SAMPLE_CATALOG ({}) + revision-v2 = {} unique documented samples",
        SAMPLE_CATALOG.len(),
        SAMPLE_CATALOG.len() + 1
    );
}

/// Extract all Markdown `[label](target)` and `![alt](target)` destinations outside fenced code
/// blocks and inline code spans, returning `(1-based line number, raw target)`.
fn extract_markdown_link_targets(markdown: &str) -> Vec<(usize, String)> {
    let mut results = Vec::new();
    let mut in_fence = false;

    for (zero_line, line) in markdown.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }

        let bytes = line.as_bytes();
        let len = bytes.len();
        let mut i = 0;
        let mut in_inline_code = false;

        while i < len {
            if bytes[i] == b'`' {
                in_inline_code = !in_inline_code;
                i += 1;
                continue;
            }
            if in_inline_code {
                i += 1;
                continue;
            }
            if bytes[i] == b']' && i + 1 < len && bytes[i + 1] == b'(' {
                let start = i + 2;
                let mut depth = 1usize;
                let mut j = start;
                while j < len && depth > 0 {
                    match bytes[j] {
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        _ => {}
                    }
                    if depth > 0 {
                        j += 1;
                    }
                }
                if depth == 0 && j > start {
                    let raw = line[start..j].trim();
                    if !raw.is_empty() {
                        results.push((zero_line + 1, raw.to_string()));
                    }
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
    }
    results
}

fn normalize_local_target(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    // Strip optional Markdown title: `path/to/file.md "Optional Title"`
    let dest = if let Some(inner) = trimmed.strip_prefix('<') {
        inner.split('>').next().unwrap_or(inner).trim()
    } else {
        trimmed.split_whitespace().next().unwrap_or(trimmed)
    };

    if dest.is_empty()
        || dest.starts_with('#')
        || dest.starts_with("http://")
        || dest.starts_with("https://")
        || dest.starts_with("mailto:")
    {
        return None;
    }

    // Strip `#fragment` and `?query` suffixes
    let without_frag = dest.split('#').next().unwrap_or(dest);
    let without_query = without_frag.split('?').next().unwrap_or(without_frag);
    if without_query.is_empty() {
        None
    } else {
        Some(without_query)
    }
}

fn collect_markdown_files_in_dir(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let entries = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("failed to list directory {}: {e}", dir.display()));
    for entry in entries {
        let path = entry.expect("failed to read dir entry").path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("md") {
            files.push(path);
        }
    }
    files.sort();
    files
}

#[test]
fn all_markdown_links_and_images_resolve_on_disk() {
    let root = repo_root();
    let mut md_files = vec![
        root.join("README.md"),
        root.join("docs/cli-reference.md"),
        root.join("docs/mcp-and-agents.md"),
        root.join("skills/chipcutter-cli/SKILL.md"),
    ];
    md_files.extend(collect_markdown_files_in_dir(
        &root.join("skills/chipcutter-cli/references"),
    ));
    md_files.extend(collect_markdown_files_in_dir(&root.join("docs/tutorials")));
    md_files.extend(collect_markdown_files_in_dir(&root.join("docs/samples")));

    assert!(
        md_files.len() >= 68,
        "expected README.md + 35 tutorial docs + 35 sample docs, found only {} markdown files",
        md_files.len()
    );

    let mut broken = Vec::new();
    let mut checked_links = 0usize;

    for md_path in &md_files {
        let content = fs::read_to_string(md_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", md_path.display()));
        let base_dir = md_path
            .parent()
            .expect("markdown file must have a parent directory");

        for (line_no, raw_target) in extract_markdown_link_targets(&content) {
            let Some(local_rel) = normalize_local_target(&raw_target) else {
                continue;
            };
            checked_links += 1;
            let resolved = base_dir.join(local_rel);
            if !resolved.exists() {
                let rel_doc = md_path
                    .strip_prefix(&root)
                    .unwrap_or(md_path)
                    .display()
                    .to_string();
                broken.push(format!(
                    "{rel_doc}:{line_no} -> '{local_rel}' (resolved: {})",
                    resolved.display()
                ));
            } else if resolved.extension().and_then(|s| s.to_str()) == Some("png") {
                assert_valid_png(&resolved);
            }
        }
    }

    assert!(
        checked_links > 100,
        "expected to audit > 100 relative Markdown links/images, checked only {checked_links}"
    );
    assert!(
        broken.is_empty(),
        "found {} broken relative Markdown link(s)/image(s):\n  {}",
        broken.len(),
        broken.join("\n  ")
    );
}

#[test]
fn all_tutorial_starter_assets_are_documented_in_tutorials_readme() {
    let root = repo_root();
    let assets_dir = root.join("docs/tutorials/assets");
    let tutorials_readme_path = root.join("docs/tutorials/README.md");
    let tutorials_readme = fs::read_to_string(&tutorials_readme_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", tutorials_readme_path.display()));

    let mut assets = Vec::new();
    for entry in fs::read_dir(&assets_dir)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", assets_dir.display()))
    {
        let path = entry.expect("failed to read asset entry").path();
        if path.is_file() {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .expect("asset filename must be valid UTF-8")
                .to_string();
            if !name.starts_with('.') {
                assets.push(name);
            }
        }
    }
    assets.sort();

    assert!(
        assets.len() >= 20,
        "expected >= 20 checked-in starter assets under {}, found {}",
        assets_dir.display(),
        assets.len()
    );

    let mut missing = Vec::new();
    for asset in &assets {
        let needle = format!("assets/{asset}");
        if !tutorials_readme.contains(&needle) {
            missing.push(needle);
        }
    }

    assert!(
        missing.is_empty(),
        "the following starter assets in docs/tutorials/assets/ are not documented in docs/tutorials/README.md:\n  {}",
        missing.join("\n  ")
    );
}

#[test]
fn all_tutorials_are_indexed_with_valid_numbered_files() {
    let root = repo_root();
    let tutorials_dir = root.join("docs/tutorials");
    let readme_path = tutorials_dir.join("README.md");
    let readme = fs::read_to_string(&readme_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", readme_path.display()));

    let mut numbered_files = Vec::new();
    for path in collect_markdown_files_in_dir(&tutorials_dir) {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .expect("tutorial filename must be valid UTF-8");
        if name == "README.md" {
            continue;
        }
        numbered_files.push(name.to_string());
    }

    const EXPECTED_TUTORIAL_COUNT: usize = 34;
    assert_eq!(
        numbered_files.len(),
        EXPECTED_TUTORIAL_COUNT,
        "expected {EXPECTED_TUTORIAL_COUNT} numbered tutorials (00..=33) under {}, found {}",
        tutorials_dir.display(),
        numbered_files.len()
    );

    for idx in 0..EXPECTED_TUTORIAL_COUNT {
        let prefix = format!("{idx:02}-");
        let matches: Vec<&String> = numbered_files
            .iter()
            .filter(|name| name.starts_with(&prefix))
            .collect();
        assert_eq!(
            matches.len(),
            1,
            "expected exactly one tutorial file starting with '{prefix}' under {}, found {:?}",
            tutorials_dir.display(),
            matches
        );
        let filename = matches[0];
        let body = fs::read_to_string(tutorials_dir.join(filename))
            .unwrap_or_else(|e| panic!("failed to read {filename}: {e}"));
        assert!(
            !body.trim().is_empty(),
            "tutorial file {filename} must not be empty"
        );
        let link_needle = format!("]({filename})");
        assert!(
            readme.contains(&link_needle),
            "{} must link to '{filename}' via '{link_needle}'",
            readme_path.display()
        );
    }
}

#[test]
fn landing_page_and_progression_dashboard_stay_synchronized() {
    let root = repo_root();
    let expected_samples = SAMPLE_CATALOG.len() + 1;
    let expected_tutorials = 34usize;

    // 1. docs/index.html sample/tutorial counts & local thumbnail images
    let index_path = root.join("docs/index.html");
    let index_html = fs::read_to_string(&index_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", index_path.display()));

    let samples_phrase = format!("Explore {expected_samples} Sample Projects");
    assert!(
        index_html.contains(&samples_phrase),
        "{} must contain '{samples_phrase}'",
        index_path.display()
    );
    let view_all_samples = format!("View All {expected_samples} Samples");
    assert!(
        index_html.contains(&view_all_samples),
        "{} must contain '{view_all_samples}'",
        index_path.display()
    );
    let tutorials_phrase = format!("Read {expected_tutorials} Illustrated Tutorials");
    assert!(
        index_html.contains(&tutorials_phrase),
        "{} must contain '{tutorials_phrase}'",
        index_path.display()
    );

    let mut thumb_count = 0usize;
    let mut cursor = index_html.as_str();
    while let Some(pos) = cursor.find("images/samples/") {
        let rest = &cursor[pos..];
        let end = rest.find(['\'', '"', ' ', '}']).unwrap_or(rest.len());
        let rel = &rest[..end];
        assert!(
            rel.ends_with("/thumb.png"),
            "unexpected sample image reference '{rel}' in {}",
            index_path.display()
        );
        assert_valid_png(&root.join("docs").join(rel));
        thumb_count += 1;
        cursor = &rest[end..];
    }
    assert!(
        thumb_count >= 9,
        "expected >= 9 featured sample thumbnails in {}, found {thumb_count}",
        index_path.display()
    );

    // 2. docs/progression.html embeds valid parseable `const DATA = {...};` JSON with v0.32.0..v0.34.0
    let prog_path = root.join("docs/progression.html");
    let prog_html = fs::read_to_string(&prog_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", prog_path.display()));
    let data_line = prog_html
        .lines()
        .find(|line| line.starts_with("const DATA = ") && line.ends_with(';'))
        .unwrap_or_else(|| {
            panic!(
                "{} must contain a complete `const DATA = {{...}};` line",
                prog_path.display()
            )
        });
    let json_str = data_line
        .strip_prefix("const DATA = ")
        .and_then(|s| s.strip_suffix(';'))
        .expect("const DATA line prefix/suffix");
    let data: serde_json::Value = serde_json::from_str(json_str).unwrap_or_else(|e| {
        panic!(
            "failed to parse embedded `const DATA` JSON in {}: {e}",
            prog_path.display()
        )
    });

    assert!(
        data.get("meta").and_then(|v| v.as_object()).is_some(),
        "progression DATA JSON missing 'meta' object"
    );
    let series = data
        .get("series")
        .and_then(|v| v.as_array())
        .expect("progression DATA JSON missing 'series' array");
    assert!(
        !series.is_empty(),
        "progression DATA JSON 'series' must not be empty"
    );
    let releases = data
        .get("releases")
        .and_then(|v| v.as_array())
        .expect("progression DATA JSON missing 'releases' array");
    let release_tags: BTreeSet<&str> = releases
        .iter()
        .filter_map(|r| r.get("tag").and_then(|t| t.as_str()))
        .collect();
    for required_tag in ["v0.32.0", "v0.33.0", "v0.34.0"] {
        assert!(
            release_tags.contains(required_tag),
            "{} DATA.releases must include '{required_tag}' (found {:?})",
            prog_path.display(),
            release_tags
        );
    }
}

#[test]
fn cli_reference_pages_exist_and_are_linked_across_site_and_docs() {
    let root = repo_root();

    let html_path = root.join("docs/cli-reference.html");
    let md_path = root.join("docs/cli-reference.md");
    let html_body = fs::read_to_string(&html_path)
        .unwrap_or_else(|e| panic!("missing CLI reference HTML at {}: {e}", html_path.display()));
    let md_body = fs::read_to_string(&md_path).unwrap_or_else(|e| {
        panic!(
            "missing CLI reference Markdown at {}: {e}",
            md_path.display()
        )
    });
    assert!(
        !html_body.trim().is_empty(),
        "{} must not be empty",
        html_path.display()
    );
    assert!(
        !md_body.trim().is_empty(),
        "{} must not be empty",
        md_path.display()
    );

    for (rel_path, needle) in [
        ("docs/index.html", "cli-reference.html"),
        ("docs/_layouts/default.html", "cli-reference.html"),
        ("README.md", "docs/cli-reference.md"),
        (
            "docs/tutorials/33-scriptable-cli-project-authoring.md",
            "../cli-reference.md",
        ),
    ] {
        let full_path = root.join(rel_path);
        let body = fs::read_to_string(&full_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", full_path.display()));
        assert!(
            body.contains(needle),
            "{rel_path} must link to CLI Reference via '{needle}'"
        );
    }
}

#[test]
fn mcp_guide_and_cli_skill_exist_and_are_linked_across_site_and_docs() {
    let root = repo_root();

    let guide_path = root.join("docs/mcp-and-agents.md");
    let skill_path = root.join("skills/chipcutter-cli/SKILL.md");
    let guide_body = fs::read_to_string(&guide_path).unwrap_or_else(|e| {
        panic!(
            "missing MCP & Agents guide at {}: {e}",
            guide_path.display()
        )
    });
    let skill_body = fs::read_to_string(&skill_path)
        .unwrap_or_else(|e| panic!("missing CLI skill at {}: {e}", skill_path.display()));
    assert!(
        !guide_body.trim().is_empty(),
        "{} must not be empty",
        guide_path.display()
    );
    assert!(
        !skill_body.trim().is_empty(),
        "{} must not be empty",
        skill_path.display()
    );

    for (rel_path, needle) in [
        ("docs/index.html", "mcp-and-agents.html"),
        ("docs/_layouts/default.html", "mcp-and-agents.html"),
        ("README.md", "docs/mcp-and-agents.md"),
        (
            "docs/tutorials/33-scriptable-cli-project-authoring.md",
            "../mcp-and-agents.md",
        ),
    ] {
        let full_path = root.join(rel_path);
        let body = fs::read_to_string(&full_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", full_path.display()));
        assert!(
            body.contains(needle),
            "{rel_path} must link to MCP & Agents guide via '{needle}'"
        );
    }
}

#[test]
fn all_catalog_samples_have_compact_embedded_jpeg_thumbnails() {
    const JPEG_SOI: &[u8; 2] = b"\xFF\xD8";
    const MAX_TOTAL_EMBEDDED_BYTES: usize = 750 * 1024;

    let root = repo_root();
    let assets_dir = root.join("crates/chip-gui/assets/sample_thumbs");
    let docs_images_dir = root.join("docs/images/samples");
    let mut total_bytes = 0usize;

    for spec in SAMPLE_CATALOG {
        let slug = spec.id.cli_slug();
        let embedded = embedded_sample_thumb_jpeg(spec.id).unwrap_or_else(|| {
            panic!(
                "missing embedded JPEG thumbnail for sample '{slug}' ({:?})",
                spec.id
            )
        });
        assert!(
            embedded.len() > 2 && embedded.starts_with(JPEG_SOI),
            "embedded thumbnail for '{slug}' must be a valid non-empty JPEG (len={})",
            embedded.len()
        );
        total_bytes += embedded.len();

        let disk_path = assets_dir.join(format!("{slug}.jpg"));
        let disk_bytes = fs::read(&disk_path).unwrap_or_else(|e| {
            panic!(
                "missing checked-in thumbnail asset {}: {e}",
                disk_path.display()
            )
        });
        assert_eq!(
            embedded,
            disk_bytes.as_slice(),
            "embedded bytes for '{slug}' diverged from {}",
            disk_path.display()
        );

        let (w, h, rgba) = decode_sample_thumb_rgba(spec.id)
            .unwrap_or_else(|| panic!("failed to decode embedded JPEG thumbnail for '{slug}'"));
        assert_eq!(
            (w, h),
            (SAMPLE_THUMB_WIDTH, SAMPLE_THUMB_HEIGHT),
            "embedded thumbnail for '{slug}' must be {}x{} (got {w}x{h})",
            SAMPLE_THUMB_WIDTH,
            SAMPLE_THUMB_HEIGHT
        );
        assert_eq!(
            rgba.len(),
            (SAMPLE_THUMB_WIDTH * SAMPLE_THUMB_HEIGHT * 4) as usize,
            "decoded RGBA buffer length mismatch for '{slug}'"
        );

        let docs_png = docs_images_dir.join(slug).join("thumb.png");
        let (png_w, png_h) = image::image_dimensions(&docs_png).unwrap_or_else(|e| {
            panic!(
                "failed to read PNG dimensions from {}: {e}",
                docs_png.display()
            )
        });
        let jpg_aspect = f64::from(w) / f64::from(h);
        let png_aspect = f64::from(png_w) / f64::from(png_h);
        assert!(
            (jpg_aspect - png_aspect).abs() <= 0.02,
            "aspect ratio mismatch for '{slug}': JPEG {w}x{h} ({jpg_aspect:.4}) vs docs PNG {png_w}x{png_h} ({png_aspect:.4})"
        );
    }

    assert!(
        total_bytes <= MAX_TOTAL_EMBEDDED_BYTES,
        "total embedded sample thumbnail payload ({:.1} KB) exceeds compact budget ({:.1} KB)",
        total_bytes as f64 / 1024.0,
        MAX_TOTAL_EMBEDDED_BYTES as f64 / 1024.0
    );
}
