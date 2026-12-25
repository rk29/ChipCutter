//! Strict allowlisted `builtin://sample/<slug>/<asset>` URI scheme for persisting built-in
//! synthetic sample and tutorial assets in `.chip.toml` manifests without filesystem copies.
//!
//! Security invariant: this resolver NEVER touches the filesystem and ONLY accepts statically
//! registered `(canonical_slug, asset_filename)` pairs from ChipCutter's built-in sample catalog.

use crate::{
    SampleStepError, sample_batch_clamp_plate_step_bytes, sample_cam_torture_block_step,
    sample_curved_deburr_overhang_step_bytes, sample_dovetail_rail_keyway_step_bytes,
    sample_eccentric_crankshaft_stl_bytes, sample_handed_mounting_bracket_step_bytes,
    sample_helical_flute_shaft_stl_bytes, sample_indexed_4sided_bar_step_bytes,
    sample_keepout_clamp_plate_step_bytes, sample_machined_plate_step,
    sample_multi_feature_bracket_step, sample_multibody_oriented_part_step_bytes,
    sample_nested_l_gusset_step_bytes, sample_nested_tapered_rib_step_bytes,
    sample_overhang_flange_step, sample_radial_clamp_lug_step_bytes,
    sample_reach_measure_bosses_step_bytes, sample_relief_wave_obj_text,
    sample_revised_part_pair_step, sample_rotary_shaft_stl_bytes, sample_router_panel_dxf,
    sample_sculpted_dome_stl_bytes, sample_sculpted_mount_3mf_bytes,
    sample_sloped_boss_stepped_pocket_step, sample_step_stop_fixture_stl_bytes,
    sample_stl_prismatic_25d_stl_bytes, sample_svg_badge_bytes, sample_threaded_manifold_step,
    sample_triple_helix_loft_stl_bytes, sample_two_sided_vise_part_stl_bytes,
    sample_undercut_deburr_block_step_bytes, sample_vertical_wall_bar_step_bytes,
    tutorial_adaptive_pocket_step, tutorial_chamfer_engrave_block_step,
    tutorial_contour_plate_step, tutorial_drill_bore_plate_step, tutorial_facing_billet_step,
    tutorial_indexed_4side_block_step, tutorial_pocket_block_step, tutorial_yup_bracket_stl_bytes,
};

/// URI scheme prefix for any built-in synthetic ChipCutter asset.
pub const BUILTIN_ASSET_URI_SCHEME: &str = "builtin://";

/// Canonical URI prefix for built-in sample & tutorial geometry assets.
pub const BUILTIN_SAMPLE_URI_PREFIX: &str = "builtin://sample/";

/// Returns `true` when `raw` starts with the `builtin://` URI scheme.
#[must_use]
pub fn is_builtin_asset_uri(raw: &str) -> bool {
    raw.starts_with(BUILTIN_ASSET_URI_SCHEME)
}

/// Returns `true` when `raw` starts with [`BUILTIN_SAMPLE_URI_PREFIX`].
#[must_use]
pub fn is_builtin_sample_uri(raw: &str) -> bool {
    raw.starts_with(BUILTIN_SAMPLE_URI_PREFIX)
}

/// Formats a canonical `builtin://sample/<canonical_slug>/<asset_filename>` URI.
#[must_use]
pub fn format_builtin_sample_uri(canonical_slug: &str, asset_filename: &str) -> String {
    format!("{BUILTIN_SAMPLE_URI_PREFIX}{canonical_slug}/{asset_filename}")
}

/// Alias for [`format_builtin_sample_uri`].
#[must_use]
pub fn builtin_sample_asset_uri(canonical_slug: &str, asset_filename: &str) -> String {
    format_builtin_sample_uri(canonical_slug, asset_filename)
}

fn is_safe_uri_segment(seg: &str) -> bool {
    if seg.is_empty() || seg == "." || seg == ".." || seg.contains("..") {
        return false;
    }
    seg.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Parses and syntactically validates `builtin://sample/<slug>/<asset>`.
///
/// Rejects empty segments, extra path separators, backslashes, `..` traversal, whitespace,
/// or non-ASCII / control characters.
#[must_use]
pub fn parse_builtin_sample_uri(uri: &str) -> Option<(&str, &str)> {
    let rest = uri.strip_prefix(BUILTIN_SAMPLE_URI_PREFIX)?;
    let (slug, asset) = rest.split_once('/')?;
    if asset.contains('/') || !is_safe_uri_segment(slug) || !is_safe_uri_segment(asset) {
        return None;
    }
    Some((slug, asset))
}

/// Extracts the concrete asset filename component from a valid `builtin://sample/<slug>/<asset>` URI.
#[must_use]
pub fn builtin_sample_asset_filename(uri: &str) -> Option<&str> {
    parse_builtin_sample_uri(uri).map(|(_, asset)| asset)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BuiltinAssetGenerator {
    MachinedPlateStep,
    MultiFeatureBracketStep,
    MultiFeatureBracketTiltedStep,
    CamTortureBlockStep,
    RevisedPartV1Step,
    RevisedPartV2Step,
    SculptedDomeStl,
    ReliefWaveObj,
    RotaryShaftStl,
    HelicalFluteShaftStl,
    ThreadedManifoldStep,
    TwoSidedVisePartStl,
    UndercutDeburrBlockStep,
    TutorialAdaptivePocketStep,
    TutorialContourPlateStep,
    CurvedDeburrOverhangStep,
    DovetailRailKeywayStep,
    SculptedMount3mf,
    KeepOutClampPlateStep,
    Indexed4SidedBarStep,
    SvgBadge,
    RouterPanelDxf,
    EccentricCrankshaftStl,
    MultibodyOrientedPartStep,
    TripleHelixLoftStl,
    ReachMeasureBossesStep,
    StepStopFixtureStl,
    YupBracketStl,
    TutorialFacingBilletStep,
    TutorialPocketBlockStep,
    TutorialDrillBorePlateStep,
    TutorialChamferEngraveBlockStep,
    TutorialIndexed4SideBlockStep,
    SlopedBossSteppedPocketStep,
    OverhangFlangeStep,
    NestedLGussetStep,
    NestedTaperedRibStep,
    HandedMountingBracketStep,
    BatchClampPlateStep,
    RadialClampLugStep,
    VerticalWallBarStep,
    StlPrismatic25dStl,
}

impl BuiltinAssetGenerator {
    fn generate(self) -> Result<Vec<u8>, SampleStepError> {
        match self {
            Self::MachinedPlateStep => Ok(sample_machined_plate_step()?.into_bytes()),
            Self::MultiFeatureBracketStep => {
                Ok(sample_multi_feature_bracket_step(false)?.into_bytes())
            }
            Self::MultiFeatureBracketTiltedStep => {
                Ok(sample_multi_feature_bracket_step(true)?.into_bytes())
            }
            Self::CamTortureBlockStep => Ok(sample_cam_torture_block_step()?.into_bytes()),
            Self::RevisedPartV1Step => Ok(sample_revised_part_pair_step()?.0.into_bytes()),
            Self::RevisedPartV2Step => Ok(sample_revised_part_pair_step()?.1.into_bytes()),
            Self::SculptedDomeStl => Ok(sample_sculpted_dome_stl_bytes()),
            Self::ReliefWaveObj => Ok(sample_relief_wave_obj_text().into_bytes()),
            Self::RotaryShaftStl => Ok(sample_rotary_shaft_stl_bytes()),
            Self::HelicalFluteShaftStl => Ok(sample_helical_flute_shaft_stl_bytes()),
            Self::ThreadedManifoldStep => Ok(sample_threaded_manifold_step()?.into_bytes()),
            Self::TwoSidedVisePartStl => Ok(sample_two_sided_vise_part_stl_bytes()),
            Self::UndercutDeburrBlockStep => sample_undercut_deburr_block_step_bytes(),
            Self::TutorialAdaptivePocketStep => Ok(tutorial_adaptive_pocket_step()?.into_bytes()),
            Self::TutorialContourPlateStep => Ok(tutorial_contour_plate_step()?.into_bytes()),
            Self::CurvedDeburrOverhangStep => sample_curved_deburr_overhang_step_bytes(),
            Self::DovetailRailKeywayStep => sample_dovetail_rail_keyway_step_bytes(),
            Self::SculptedMount3mf => Ok(sample_sculpted_mount_3mf_bytes()),
            Self::KeepOutClampPlateStep => sample_keepout_clamp_plate_step_bytes(),
            Self::Indexed4SidedBarStep => sample_indexed_4sided_bar_step_bytes(),
            Self::SvgBadge => Ok(sample_svg_badge_bytes()),
            Self::RouterPanelDxf => Ok(sample_router_panel_dxf()),
            Self::EccentricCrankshaftStl => Ok(sample_eccentric_crankshaft_stl_bytes()),
            Self::MultibodyOrientedPartStep => sample_multibody_oriented_part_step_bytes(),
            Self::TripleHelixLoftStl => Ok(sample_triple_helix_loft_stl_bytes()),
            Self::ReachMeasureBossesStep => sample_reach_measure_bosses_step_bytes(),
            Self::StepStopFixtureStl => Ok(sample_step_stop_fixture_stl_bytes()),
            Self::YupBracketStl => Ok(tutorial_yup_bracket_stl_bytes()),
            Self::TutorialFacingBilletStep => Ok(tutorial_facing_billet_step()?.into_bytes()),
            Self::TutorialPocketBlockStep => Ok(tutorial_pocket_block_step()?.into_bytes()),
            Self::TutorialDrillBorePlateStep => Ok(tutorial_drill_bore_plate_step()?.into_bytes()),
            Self::TutorialChamferEngraveBlockStep => {
                Ok(tutorial_chamfer_engrave_block_step()?.into_bytes())
            }
            Self::TutorialIndexed4SideBlockStep => {
                Ok(tutorial_indexed_4side_block_step()?.into_bytes())
            }
            Self::SlopedBossSteppedPocketStep => {
                Ok(sample_sloped_boss_stepped_pocket_step()?.into_bytes())
            }
            Self::OverhangFlangeStep => Ok(sample_overhang_flange_step()?.into_bytes()),
            Self::NestedLGussetStep => sample_nested_l_gusset_step_bytes(),
            Self::NestedTaperedRibStep => sample_nested_tapered_rib_step_bytes(),
            Self::HandedMountingBracketStep => sample_handed_mounting_bracket_step_bytes(),
            Self::BatchClampPlateStep => sample_batch_clamp_plate_step_bytes(),
            Self::RadialClampLugStep => sample_radial_clamp_lug_step_bytes(),
            Self::VerticalWallBarStep => sample_vertical_wall_bar_step_bytes(),
            Self::StlPrismatic25dStl => Ok(sample_stl_prismatic_25d_stl_bytes()),
        }
    }
}

/// Complete allowlist mapping every built-in `(canonical_slug, asset_filename)` to its
/// deterministic synthetic generator.
const ALLOWLIST: &[(&str, &str, BuiltinAssetGenerator)] = &[
    // Core GUI & CLI 3D STEP/Mesh Demos
    (
        "machined-plate",
        "sample_machined_plate.step",
        BuiltinAssetGenerator::MachinedPlateStep,
    ),
    (
        "multi-feature-bracket",
        "sample_multi_feature_bracket.step",
        BuiltinAssetGenerator::MultiFeatureBracketStep,
    ),
    (
        "multi-feature-bracket-tilted",
        "sample_multi_feature_tilted.step",
        BuiltinAssetGenerator::MultiFeatureBracketTiltedStep,
    ),
    (
        "cam-torture",
        "sample_cam_torture_block.step",
        BuiltinAssetGenerator::CamTortureBlockStep,
    ),
    (
        "adaptive-rest-demo",
        "sample_cam_torture_block.step",
        BuiltinAssetGenerator::CamTortureBlockStep,
    ),
    (
        "14-reload-v1",
        "sample_revision_part_v1.step",
        BuiltinAssetGenerator::RevisedPartV1Step,
    ),
    (
        "08-mesh-surfacing",
        "sculpted_dome.stl",
        BuiltinAssetGenerator::SculptedDomeStl,
    ),
    (
        "relief-wave-mesh",
        "relief_wave.obj",
        BuiltinAssetGenerator::ReliefWaveObj,
    ),
    (
        "09-rotary-shaft",
        "rotary_shaft.stl",
        BuiltinAssetGenerator::RotaryShaftStl,
    ),
    (
        "10-simultaneous-4axis",
        "helical_flute_shaft.stl",
        BuiltinAssetGenerator::HelicalFluteShaftStl,
    ),
    (
        "18-thread-milling",
        "18-threaded-manifold.step",
        BuiltinAssetGenerator::ThreadedManifoldStep,
    ),
    (
        "two-sided-vise",
        "two_sided_vise_bracket.stl",
        BuiltinAssetGenerator::TwoSidedVisePartStl,
    ),
    (
        "22-undercut-block",
        "sample_undercut_deburr_block.step",
        BuiltinAssetGenerator::UndercutDeburrBlockStep,
    ),
    (
        "20-feed-opt",
        "20-feed-opt-pocket.step",
        BuiltinAssetGenerator::TutorialAdaptivePocketStep,
    ),
    (
        "flip-jig-softjaws",
        "02-contour-plate.step",
        BuiltinAssetGenerator::TutorialContourPlateStep,
    ),
    (
        "curved-deburr-3d",
        "sample_curved_deburr_overhang.step",
        BuiltinAssetGenerator::CurvedDeburrOverhangStep,
    ),
    (
        "dovetail-rail-keyway",
        "sample_dovetail_rail_keyway.step",
        BuiltinAssetGenerator::DovetailRailKeywayStep,
    ),
    (
        "08-bracket-3mf",
        "08-bracket.3mf",
        BuiltinAssetGenerator::SculptedMount3mf,
    ),
    (
        "keepout-clamps",
        "sample_keepout_clamp_plate.step",
        BuiltinAssetGenerator::KeepOutClampPlateStep,
    ),
    (
        "indexed-model-bounds",
        "sample_indexed_4sided_bar.step",
        BuiltinAssetGenerator::Indexed4SidedBarStep,
    ),
    (
        "fixture-plate-dowel-flip",
        "sample_machined_plate.step",
        BuiltinAssetGenerator::MachinedPlateStep,
    ),
    // Pure-2D Vector Samples
    (
        "13-pure2d-svg",
        "13-badge-logo.svg",
        BuiltinAssetGenerator::SvgBadge,
    ),
    (
        "13-pure2d-dxf",
        "13-router-panel.dxf",
        BuiltinAssetGenerator::RouterPanelDxf,
    ),
    // Phase 35 Showcase Samples & Preloaded Companion Fixtures
    (
        "rotary-crankshaft-fixture",
        "29-eccentric-crankshaft.stl",
        BuiltinAssetGenerator::EccentricCrankshaftStl,
    ),
    (
        "rotary-b-axis-fixture",
        "29-rotary-b-axis-shaft.stl",
        BuiltinAssetGenerator::RotaryShaftStl,
    ),
    (
        "multi-setup-oriented-stock",
        "28-multibody-oriented-block.step",
        BuiltinAssetGenerator::MultibodyOrientedPartStep,
    ),
    (
        "triple-helix-overhang",
        "31-triple-helix-loft.stl",
        BuiltinAssetGenerator::TripleHelixLoftStl,
    ),
    (
        "reach-measure-bosses",
        "31-reach-measure-bosses.step",
        BuiltinAssetGenerator::ReachMeasureBossesStep,
    ),
    (
        "reach-measure-bosses",
        "31-step-stop-fixture.stl",
        BuiltinAssetGenerator::StepStopFixtureStl,
    ),
    (
        "yup-stl-rescue",
        "16-yup-bracket.stl",
        BuiltinAssetGenerator::YupBracketStl,
    ),
    // Phase 47 Nesting, Patterning & Shared Holding Tabs Showcases
    (
        "sheet-nesting-shared-tabs",
        "sheet_l_gusset.step",
        BuiltinAssetGenerator::NestedLGussetStep,
    ),
    (
        "sheet-nesting-shared-tabs",
        "sheet_tapered_rib.step",
        BuiltinAssetGenerator::NestedTaperedRibStep,
    ),
    (
        "mirrored-pair-brackets",
        "handed_mounting_bracket.step",
        BuiltinAssetGenerator::HandedMountingBracketStep,
    ),
    (
        "batch-rectangular-array",
        "batch_clamp_plate.step",
        BuiltinAssetGenerator::BatchClampPlateStep,
    ),
    (
        "polar-radial-array",
        "radial_clamp_lug.step",
        BuiltinAssetGenerator::RadialClampLugStep,
    ),
    // Open-Pocket Single Vertical Face & STL 2.5D Feature Extraction Showcases
    (
        "vertical-wall-bar-rounding",
        "vertical_wall_bar_rounding.step",
        BuiltinAssetGenerator::VerticalWallBarStep,
    ),
    (
        "stl-prismatic-25d",
        "stl_prismatic_25d.stl",
        BuiltinAssetGenerator::StlPrismatic25dStl,
    ),
    // CLI Tutorial Starters
    (
        "01-facing",
        "01-facing-billet.step",
        BuiltinAssetGenerator::TutorialFacingBilletStep,
    ),
    (
        "02-contour",
        "02-contour-plate.step",
        BuiltinAssetGenerator::TutorialContourPlateStep,
    ),
    (
        "03-pocket",
        "03-pocket-block.step",
        BuiltinAssetGenerator::TutorialPocketBlockStep,
    ),
    (
        "04-drill-bore",
        "04-drill-bore-plate.step",
        BuiltinAssetGenerator::TutorialDrillBorePlateStep,
    ),
    (
        "05-adaptive-rest",
        "05-adaptive-pocket.step",
        BuiltinAssetGenerator::TutorialAdaptivePocketStep,
    ),
    (
        "06-chamfer-trace",
        "06-chamfer-engrave-block.step",
        BuiltinAssetGenerator::TutorialChamferEngraveBlockStep,
    ),
    (
        "08-3d-adaptive-waterline",
        "08-sculpted-dome.stl",
        BuiltinAssetGenerator::SculptedDomeStl,
    ),
    (
        "09-3d-surface-finishing",
        "09-relief-wave.obj",
        BuiltinAssetGenerator::ReliefWaveObj,
    ),
    (
        "10-rotary-axial",
        "10-rotary-shaft.stl",
        BuiltinAssetGenerator::RotaryShaftStl,
    ),
    (
        "11-indexed-step",
        "11-indexed-4side-block.step",
        BuiltinAssetGenerator::TutorialIndexed4SideBlockStep,
    ),
    (
        "12-simultaneous-4axis",
        "12-helical-flute-shaft.stl",
        BuiltinAssetGenerator::HelicalFluteShaftStl,
    ),
    (
        "14-reload-v2",
        "14-bracket-v2.step",
        BuiltinAssetGenerator::RevisedPartV2Step,
    ),
    (
        "14-reload-v2",
        "sample_revision_part_v2.step",
        BuiltinAssetGenerator::RevisedPartV2Step,
    ),
    (
        "16-orient-stl",
        "16-yup-bracket.stl",
        BuiltinAssetGenerator::YupBracketStl,
    ),
    (
        "16-orient-step",
        "16-tilted-bracket.step",
        BuiltinAssetGenerator::MultiFeatureBracketTiltedStep,
    ),
    (
        "21-deburr-boss",
        "21-sloped-boss.step",
        BuiltinAssetGenerator::SlopedBossSteppedPocketStep,
    ),
    (
        "21-deburr-flange",
        "21-overhang-flange.step",
        BuiltinAssetGenerator::OverhangFlangeStep,
    ),
];

fn lookup_allowlisted_generator(uri: &str) -> Option<(&'static str, BuiltinAssetGenerator)> {
    let (slug, asset) = parse_builtin_sample_uri(uri)?;
    ALLOWLIST
        .iter()
        .find(|(s, a, _)| *s == slug && *a == asset)
        .map(|(_, a, generator)| (*a, *generator))
}

/// Returns `true` if `uri` is a syntactically valid, statically allowlisted
/// `builtin://sample/<slug>/<asset>` URI.
#[must_use]
pub fn is_valid_builtin_sample_uri(uri: &str) -> bool {
    lookup_allowlisted_generator(uri).is_some()
}

/// Resolves a `builtin://sample/<slug>/<asset>` URI into deterministic raw asset bytes.
///
/// - Returns `Ok(None)` when `uri` does not start with `builtin://` (plain disk path).
/// - Returns `Ok(Some(bytes))` when `uri` matches an allowlisted built-in sample asset.
/// - Returns `Err(SampleStepError::InvalidBuiltinUri(_))` for any malformed, path-traversal,
///   or unregistered `builtin://` URI.
pub fn resolve_builtin_sample_asset_bytes(uri: &str) -> Result<Option<Vec<u8>>, SampleStepError> {
    if !is_builtin_asset_uri(uri) {
        return Ok(None);
    }
    let Some((_, generator)) = lookup_allowlisted_generator(uri) else {
        return Err(SampleStepError::InvalidBuiltinUri(uri.to_string()));
    };
    generator.generate().map(Some)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_backslashes_and_unregistered_uris() {
        let bad_uris = [
            "builtin://sample/../etc/passwd",
            "builtin://sample/cam-torture/../secret.step",
            "builtin://sample/cam-torture/sub/sample_cam_torture_block.step",
            "builtin://sample/cam-torture\\sample_cam_torture_block.step",
            "builtin://sample//sample_cam_torture_block.step",
            "builtin://sample/cam-torture/",
            "builtin://sample/unknown-slug/part.step",
            "builtin://sample/cam-torture/wrong_name.step",
            "builtin://other/foo/bar.step",
            "builtin://sample/.",
            "builtin://sample/..",
        ];
        for uri in bad_uris {
            assert!(is_builtin_asset_uri(uri), "expected builtin scheme: {uri}");
            assert!(
                !is_valid_builtin_sample_uri(uri),
                "bad URI must fail allowlist check: {uri}"
            );
            let res = resolve_builtin_sample_asset_bytes(uri);
            assert!(
                matches!(res, Err(SampleStepError::InvalidBuiltinUri(_))),
                "bad URI '{uri}' must return InvalidBuiltinUri, got {res:?}"
            );
        }

        // Plain disk paths return Ok(None) so callers proceed to filesystem I/O.
        assert_eq!(
            resolve_builtin_sample_asset_bytes("parts/bracket.step").unwrap(),
            None
        );
        assert_eq!(
            resolve_builtin_sample_asset_bytes("/tmp/part.stl").unwrap(),
            None
        );
    }

    #[test]
    fn resolves_representative_step_stl_obj_3mf_fixture_dxf_and_svg_uris() {
        let cases = [
            (
                format_builtin_sample_uri("reach-measure-bosses", "31-reach-measure-bosses.step"),
                sample_reach_measure_bosses_step_bytes().unwrap(),
            ),
            (
                format_builtin_sample_uri("reach-measure-bosses", "31-step-stop-fixture.stl"),
                sample_step_stop_fixture_stl_bytes(),
            ),
            (
                format_builtin_sample_uri(
                    "rotary-crankshaft-fixture",
                    "29-eccentric-crankshaft.stl",
                ),
                sample_eccentric_crankshaft_stl_bytes(),
            ),
            (
                format_builtin_sample_uri("relief-wave-mesh", "relief_wave.obj"),
                sample_relief_wave_obj_text().into_bytes(),
            ),
            (
                format_builtin_sample_uri("08-bracket-3mf", "08-bracket.3mf"),
                sample_sculpted_mount_3mf_bytes(),
            ),
            (
                format_builtin_sample_uri("13-pure2d-dxf", "13-router-panel.dxf"),
                sample_router_panel_dxf(),
            ),
            (
                format_builtin_sample_uri("13-pure2d-svg", "13-badge-logo.svg"),
                sample_svg_badge_bytes(),
            ),
        ];
        for (uri, expected) in cases {
            assert!(is_builtin_sample_uri(&uri));
            assert!(is_valid_builtin_sample_uri(&uri));
            assert!(builtin_sample_asset_filename(&uri).is_some());
            let resolved = resolve_builtin_sample_asset_bytes(&uri)
                .unwrap()
                .expect("expected resolved bytes");
            assert_eq!(resolved, expected, "byte mismatch for {uri}");
        }
    }
}
