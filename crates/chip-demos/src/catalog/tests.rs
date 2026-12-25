#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use super::*;

#[test]
fn sample_catalog_slugs_and_aliases_are_unique_and_roundtrip() {
    let mut seen = BTreeSet::new();
    for spec in SAMPLE_CATALOG {
        assert!(
            seen.insert(spec.canonical_slug.to_ascii_lowercase()),
            "duplicate canonical slug '{}'",
            spec.canonical_slug
        );
        assert_eq!(
            SampleCatalog::find_by_slug(spec.canonical_slug),
            Some(spec.id),
            "canonical slug '{}' did not resolve back to {:?}",
            spec.canonical_slug,
            spec.id
        );
        assert_eq!(
            SampleCatalog::find_by_slug(spec.gallery_slug()),
            Some(spec.id),
            "gallery slug '{}' did not resolve back to {:?}",
            spec.gallery_slug(),
            spec.id
        );
        for alias in spec.aliases {
            assert!(
                seen.insert(alias.to_ascii_lowercase()),
                "duplicate alias '{alias}'"
            );
            assert_eq!(
                SampleCatalog::find_by_slug(alias),
                Some(spec.id),
                "alias '{alias}' did not resolve back to {:?}",
                spec.id
            );
        }
    }

    // Verify gallery entries have unique contiguous order indices and zero slug drift
    let mut seen_gallery_ids = BTreeSet::new();
    for (expected_order, spec) in GALLERY_CATALOG.iter().enumerate() {
        let meta = spec
            .gallery_meta()
            .expect("GALLERY_CATALOG entry must have gallery metadata");
        assert_eq!(
            usize::from(meta.order),
            expected_order,
            "gallery entry '{}' has non-contiguous order {}",
            spec.canonical_slug,
            meta.order
        );
        assert!(
            seen_gallery_ids.insert(spec.canonical_slug),
            "duplicate gallery entry '{}'",
            spec.canonical_slug
        );
        assert_eq!(
            SampleCatalog::find_by_slug(spec.id.canonical_slug()),
            Some(spec.id)
        );
        assert_eq!(
            SampleCatalog::find_by_slug(spec.id.gallery_slug()),
            Some(spec.id)
        );
    }

    // Explicitly verify previously-drifted gallery vs canonical slug pairs resolve identically
    for (canonical, legacy) in [
        ("machined-plate", "sample-plate"),
        ("multi-feature-bracket", "multi-feature"),
        ("multi-feature-bracket-tilted", "tilted-bracket"),
        ("adaptive-rest-demo", "adaptive-rest"),
        ("14-reload-v1", "revision-v1"),
        ("14-reload-v2", "revision-v2"),
    ] {
        let id_canonical = SampleCatalog::find_by_slug(canonical).expect(canonical);
        let id_legacy = SampleCatalog::find_by_slug(legacy).expect(legacy);
        assert_eq!(
            id_canonical, id_legacy,
            "canonical '{canonical}' and legacy '{legacy}' must resolve to the same SampleId"
        );
    }
    assert!(SampleId::from_cli_slug("nonexistent-sample").is_err());
    assert_eq!(SampleCatalog::tutorial_slugs().len(), SAMPLE_CATALOG.len());
}

#[test]
fn reach_measure_bosses_exports_companion_fixture_asset() {
    let assets = SampleId::ReachMeasureBosses
        .generate_fixture_assets()
        .unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].0, "fixture_stop_1");
    assert_eq!(assets[0].1, "31-step-stop-fixture.stl");
    assert!(assets[0].2.len() > 84);
}

#[test]
fn every_sample_catalog_asset_and_fixture_roundtrips_via_builtin_uri() {
    use chip_fixtures::{is_valid_builtin_sample_uri, resolve_builtin_sample_asset_bytes};

    for spec in SAMPLE_CATALOG {
        if let Some(expected_bytes) = spec.id.generate_asset_bytes().unwrap() {
            let uri = format_builtin_sample_uri(spec.canonical_slug, spec.default_filename);
            assert!(
                is_valid_builtin_sample_uri(&uri),
                "sample '{}' asset URI '{uri}' is missing from chip-fixtures allowlist",
                spec.canonical_slug
            );
            let resolved = resolve_builtin_sample_asset_bytes(&uri)
                .unwrap()
                .expect("registered builtin URI must resolve to bytes");
            assert_eq!(
                resolved, expected_bytes,
                "byte mismatch resolving builtin URI '{uri}'"
            );
        }
        for (_model_id, fname, expected_fix_bytes) in spec.id.generate_fixture_assets().unwrap() {
            let uri = format_builtin_sample_uri(spec.canonical_slug, &fname);
            assert!(
                is_valid_builtin_sample_uri(&uri),
                "sample '{}' companion fixture URI '{uri}' is missing from allowlist",
                spec.canonical_slug
            );
            let resolved = resolve_builtin_sample_asset_bytes(&uri)
                .unwrap()
                .expect("registered companion fixture URI must resolve to bytes");
            assert_eq!(
                resolved, expected_fix_bytes,
                "byte mismatch resolving companion fixture URI '{uri}'"
            );
        }
    }
}
