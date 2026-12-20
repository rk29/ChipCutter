//! Compact embedded Sample Projects Gallery JPEG thumbnails & lazy per-card `egui::TextureHandle`
//! cache.
//!
//! Each built-in `SAMPLE_CATALOG` entry embeds a deterministic `320x198` baseline JPEG generated
//! via `cargo run --locked -p chip-gui --example generate_sample_thumbs`. Textures are decoded
//! lazily on first visible render and cached in [`SampleThumbCache`] with zero startup cost and
//! zero per-frame re-allocation.

use std::{
    collections::{HashMap, hash_map::Entry},
    fmt,
};

use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::panels::welcome_gallery::SampleProjectId;

/// Canonical embedded sample thumbnail width in pixels.
pub const SAMPLE_THUMB_WIDTH: u32 = 320;
/// Canonical embedded sample thumbnail height in pixels.
pub const SAMPLE_THUMB_HEIGHT: u32 = 198;
/// Canonical embedded sample thumbnail aspect ratio (`height / width`).
pub const SAMPLE_THUMB_ASPECT_H_OVER_W: f32 =
    SAMPLE_THUMB_HEIGHT as f32 / SAMPLE_THUMB_WIDTH as f32;

/// Returns the static embedded baseline JPEG bytes for `id`, or `None` for non-catalog reload IDs.
#[must_use]
pub const fn embedded_sample_thumb_jpeg(id: SampleProjectId) -> Option<&'static [u8]> {
    match id {
        SampleProjectId::CamTortureBlock => {
            Some(include_bytes!("../../assets/sample_thumbs/cam-torture.jpg"))
        }
        SampleProjectId::AdaptiveRest => Some(include_bytes!(
            "../../assets/sample_thumbs/adaptive-rest.jpg"
        )),
        SampleProjectId::Pure2dPanel => {
            Some(include_bytes!("../../assets/sample_thumbs/pure-2d.jpg"))
        }
        SampleProjectId::EngravedNameplate => {
            Some(include_bytes!("../../assets/sample_thumbs/nameplate.jpg"))
        }
        SampleProjectId::VCarveSignInlay => {
            Some(include_bytes!("../../assets/sample_thumbs/vcarve.jpg"))
        }
        SampleProjectId::MultiFeatureBracket => Some(include_bytes!(
            "../../assets/sample_thumbs/multi-feature.jpg"
        )),
        SampleProjectId::Tilted30Bracket => Some(include_bytes!(
            "../../assets/sample_thumbs/tilted-bracket.jpg"
        )),
        SampleProjectId::CadRevisionV1 => {
            Some(include_bytes!("../../assets/sample_thumbs/revision-v1.jpg"))
        }
        SampleProjectId::CadRevisionV2Reload => None,
        SampleProjectId::SamplePlate => Some(include_bytes!(
            "../../assets/sample_thumbs/sample-plate.jpg"
        )),
        SampleProjectId::SculptedMeshDome => {
            Some(include_bytes!("../../assets/sample_thumbs/mesh-dome.jpg"))
        }
        SampleProjectId::ReliefWaveMesh => {
            Some(include_bytes!("../../assets/sample_thumbs/mesh-wave.jpg"))
        }
        SampleProjectId::RotaryIndexedShaft => Some(include_bytes!(
            "../../assets/sample_thumbs/rotary-shaft.jpg"
        )),
        SampleProjectId::RotaryWrappedEngraving => {
            Some(include_bytes!("../../assets/sample_thumbs/rotary-wrap.jpg"))
        }
        SampleProjectId::RotaryHelicalFlute => Some(include_bytes!(
            "../../assets/sample_thumbs/rotary-4axis.jpg"
        )),
        SampleProjectId::ThreadMillManifold => {
            Some(include_bytes!("../../assets/sample_thumbs/thread-mill.jpg"))
        }
        SampleProjectId::TwoSidedViseWorkholding => Some(include_bytes!(
            "../../assets/sample_thumbs/two-sided-vise.jpg"
        )),
        SampleProjectId::UndercutAndDeburrBlock => Some(include_bytes!(
            "../../assets/sample_thumbs/undercut-deburr.jpg"
        )),
        SampleProjectId::FeedOptPocket => Some(include_bytes!(
            "../../assets/sample_thumbs/feed-opt-pocket.jpg"
        )),
        SampleProjectId::FlipJigSoftJaws => Some(include_bytes!(
            "../../assets/sample_thumbs/flip-jig-softjaws.jpg"
        )),
        SampleProjectId::CurvedDeburr3D => Some(include_bytes!(
            "../../assets/sample_thumbs/curved-deburr-3d.jpg"
        )),
        SampleProjectId::DovetailRailKeyway => Some(include_bytes!(
            "../../assets/sample_thumbs/dovetail-rail-keyway.jpg"
        )),
        SampleProjectId::SvgBadgeSign => {
            Some(include_bytes!("../../assets/sample_thumbs/svg-badge.jpg"))
        }
        SampleProjectId::Mesh3mfBracket => Some(include_bytes!(
            "../../assets/sample_thumbs/mesh-3mf-bracket.jpg"
        )),
        SampleProjectId::KeepOutClamps => Some(include_bytes!(
            "../../assets/sample_thumbs/keepout-clamps.jpg"
        )),
        SampleProjectId::IndexedModelBounds => Some(include_bytes!(
            "../../assets/sample_thumbs/indexed-model-bounds.jpg"
        )),
        SampleProjectId::FixturePlateDowelFlip => Some(include_bytes!(
            "../../assets/sample_thumbs/fixture-plate-dowel-flip.jpg"
        )),
        SampleProjectId::RotaryCrankshaftFixture => Some(include_bytes!(
            "../../assets/sample_thumbs/rotary-crankshaft-fixture.jpg"
        )),
        SampleProjectId::RotaryBAxisFixture => Some(include_bytes!(
            "../../assets/sample_thumbs/rotary-b-axis-fixture.jpg"
        )),
        SampleProjectId::MultiSetupOrientedStock => Some(include_bytes!(
            "../../assets/sample_thumbs/multi-setup-oriented-stock.jpg"
        )),
        SampleProjectId::Aluminum6063DeepBore => Some(include_bytes!(
            "../../assets/sample_thumbs/aluminum-6063-deep-bore.jpg"
        )),
        SampleProjectId::TripleHelixOverhang => Some(include_bytes!(
            "../../assets/sample_thumbs/triple-helix-overhang.jpg"
        )),
        SampleProjectId::ReachMeasureBosses => Some(include_bytes!(
            "../../assets/sample_thumbs/reach-measure-bosses.jpg"
        )),
        SampleProjectId::YupStlRescue => Some(include_bytes!(
            "../../assets/sample_thumbs/yup-stl-rescue.jpg"
        )),
        SampleProjectId::SheetNestingSharedTabs => Some(include_bytes!(
            "../../assets/sample_thumbs/sheet-nesting-shared-tabs.jpg"
        )),
        SampleProjectId::MirroredPairBrackets => Some(include_bytes!(
            "../../assets/sample_thumbs/mirrored-pair-brackets.jpg"
        )),
        SampleProjectId::BatchRectangularArray => Some(include_bytes!(
            "../../assets/sample_thumbs/batch-rectangular-array.jpg"
        )),
        SampleProjectId::PolarRadialArray => Some(include_bytes!(
            "../../assets/sample_thumbs/polar-radial-array.jpg"
        )),
    }
}

/// Decodes the embedded JPEG thumbnail for `id` into `(width, height, rgba8)` bytes.
///
/// Returns `None` gracefully if no thumbnail is embedded or JPEG decoding fails (zero panics).
#[must_use]
pub fn decode_sample_thumb_rgba(id: SampleProjectId) -> Option<(u32, u32, Vec<u8>)> {
    let bytes = embedded_sample_thumb_jpeg(id)?;
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    Some((w, h, rgba.into_raw()))
}

/// Lazy per-card GPU texture cache for Sample Projects Gallery preview thumbnails.
///
/// Decodes each visible sample card's embedded JPEG at most once, bounded by a per-frame decode
/// budget so opening or scrolling the gallery stays responsive at 60 FPS with zero layout jump.
#[derive(Default)]
pub struct SampleThumbCache {
    textures: HashMap<SampleProjectId, Option<TextureHandle>>,
}

impl fmt::Debug for SampleThumbCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SampleThumbCache")
            .field("cached_entries", &self.textures.len())
            .field("decoded_textures", &self.decoded_count())
            .finish()
    }
}

impl SampleThumbCache {
    /// Returns the number of successfully decoded and uploaded preview textures in this cache.
    #[must_use]
    pub fn decoded_count(&self) -> usize {
        self.textures.values().filter(|v| v.is_some()).count()
    }

    /// Returns `true` if `id` already has a decoded `TextureHandle` cached.
    #[must_use]
    pub fn has_decoded(&self, id: SampleProjectId) -> bool {
        self.textures.get(&id).is_some_and(Option::is_some)
    }

    /// Returns the cached `TextureHandle` for `id`, lazily decoding and uploading it when
    /// `*decode_budget > 0`.
    ///
    /// If `id` is not yet decoded and `*decode_budget == 0`, schedules a repaint on `ctx` and
    /// returns `None` so the caller renders the identical fixed-aspect placeholder frame without
    /// layout shift.
    pub fn texture_for(
        &mut self,
        ctx: &egui::Context,
        id: SampleProjectId,
        decode_budget: &mut usize,
    ) -> Option<&TextureHandle> {
        if let Entry::Vacant(entry) = self.textures.entry(id) {
            if *decode_budget == 0 {
                ctx.request_repaint();
                return None;
            }
            *decode_budget = decode_budget.saturating_sub(1);
            let loaded = decode_sample_thumb_rgba(id).map(|(w, h, rgba)| {
                let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                ctx.load_texture(
                    format!("sample_thumb_{}", id.cli_slug()),
                    color_img,
                    TextureOptions::LINEAR,
                )
            });
            entry.insert(loaded);
        }
        self.textures.get(&id).and_then(Option::as_ref)
    }

    /// Unconditionally decodes and caches the thumbnail for `id` (used by tests & verification).
    pub fn ensure_decoded(
        &mut self,
        ctx: &egui::Context,
        id: SampleProjectId,
    ) -> Option<&TextureHandle> {
        let mut budget = 1usize;
        self.texture_for(ctx, id, &mut budget)
    }
}
