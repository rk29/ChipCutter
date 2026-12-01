use std::path::{Component, Path};

use chip_cl::{GeneratedToolpath, RotaryUnwindMode, WorkOffsetSlot};
use chip_math::{DVec3, DisplayUnit};
use chip_tools::Tool;
use serde::{Deserialize, Serialize};

use crate::profile::{PostError, PostProfile, ToolChangeMode};

/// Lightweight stock geometry summary needed for post-processor header comments.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PostStockSummary {
    Box {
        size_mm: DVec3,
    },
    Cylinder {
        axis_label: char,
        diameter_mm: f64,
        length_mm: f64,
    },
}

/// Lightweight 4th-axis rotary kinematics summary needed by `chip-post`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostRotarySetup {
    pub axis_letter: char,
    pub axis_label: &'static str,
    pub mode_label: &'static str,
    pub stock_outer_radius_mm: f64,
    pub clearance_radius_mm: f64,
    pub unwind_mode: RotaryUnwindMode,
}

/// Lightweight probed dowel-pin datum and machinist offset summary needed by `chip-post` (`M107`).
#[derive(Debug, Clone, PartialEq)]
pub struct PostFixtureDatumSummary {
    pub fixture_name: String,
    pub pin_name: String,
    pub grid_col: i32,
    pub grid_row: i32,
    pub pin_diameter_mm: f64,
    pub z_datum_label: String,
    pub wcs_anchored_to_pin: bool,
    pub wcs_offset_from_pin_xy_mm: [f64; 2],
    pub part_center_from_pin_xy_mm: [f64; 2],
    pub display_units: DisplayUnit,
    pub emit_probe_macro: bool,
}

/// Single enabled operation + tool + clean toolpath passed to `chip-post`.
#[derive(Debug, Clone, Copy)]
pub struct OperationPostInput<'a> {
    pub op_name: &'a str,
    pub tool: &'a Tool,
    pub toolpath: &'a GeneratedToolpath,
}

/// Complete Setup payload passed to `post_process_setup` (`07-post-processor.md`).
#[derive(Debug, Clone)]
pub struct SetupPostInput<'a> {
    pub project_name: &'a str,
    pub setup_name: &'a str,
    pub wcs_slot: WorkOffsetSlot,
    pub wcs_origin_description: String,
    pub stock: PostStockSummary,
    pub rotary: Option<PostRotarySetup>,
    pub fixture_datum: Option<PostFixtureDatumSummary>,
    pub clearance_z_wcs: f64,
    pub retract_z_wcs: f64,
    pub operations: Vec<OperationPostInput<'a>>,
}

/// Emitted G-code file ready to preview in UI or write to disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostOutputFile {
    pub filename: String,
    pub content: String,
    pub line_count: usize,
    pub max_line_chars: usize,
    pub tool_numbers: Vec<u32>,
    pub operation_names: Vec<String>,
    pub est_time_sec: f64,
    pub warnings: Vec<String>,
}

/// Partitioned slice of operations that emit into a single output file.
pub(crate) struct PostPartition<'a> {
    pub filename: String,
    pub ops: Vec<OperationPostInput<'a>>,
    pub suppress_m6: bool,
}

pub(crate) fn sanitize_filename_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_underscore = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "job".to_string()
    } else if out.len() > 24 {
        let mut s = out[..24].to_string();
        while s.ends_with('_') {
            s.pop();
        }
        s
    } else {
        out
    }
}

/// Sanitizes a post-processor output file extension to strict ASCII alphanumerics (`1..=16` chars),
/// preventing path-traversal characters (`/`, `\`, `..`) from entering emitted G-code filenames.
pub fn sanitize_file_extension(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(16)
        .collect();
    if clean.is_empty() {
        "nc".to_string()
    } else {
        clean
    }
}

/// Validates that `filename` is a single safe basename with no path separators or traversal segments.
pub fn validate_safe_output_filename(filename: &str) -> Result<&str, PostError> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains('\0')
    {
        return Err(PostError::UnsafeOutputFilename {
            filename: filename.to_string(),
        });
    }
    let mut comps = Path::new(filename).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(seg)), None) => {
            let s = seg.to_string_lossy();
            if s.is_empty() || s == "." || s == ".." {
                Err(PostError::UnsafeOutputFilename {
                    filename: filename.to_string(),
                })
            } else {
                Ok(filename)
            }
        }
        _ => Err(PostError::UnsafeOutputFilename {
            filename: filename.to_string(),
        }),
    }
}

pub(crate) fn partition_operations<'a>(
    ops: &[OperationPostInput<'a>],
    profile: &PostProfile,
    stem: &str,
) -> Vec<PostPartition<'a>> {
    let clean_stem = sanitize_filename_slug(stem);
    let ext = sanitize_file_extension(&profile.extension);

    // Count distinct tool numbers across all operations
    let mut unique_tools: Vec<u32> = Vec::new();
    for item in ops {
        if !unique_tools.contains(&item.tool.tool_number) {
            unique_tools.push(item.tool.tool_number);
        }
    }

    match profile.tool_change_mode {
        ToolChangeMode::M6 => vec![PostPartition {
            filename: format!("{clean_stem}.{ext}"),
            ops: ops.to_vec(),
            suppress_m6: false,
        }],
        ToolChangeMode::IgnoreIfSingleTool => vec![PostPartition {
            filename: format!("{clean_stem}.{ext}"),
            ops: ops.to_vec(),
            suppress_m6: unique_tools.len() <= 1,
        }],
        ToolChangeMode::SplitFilesByTool => {
            // Group consecutive operations sharing the same `tool_number`
            let mut groups: Vec<Vec<OperationPostInput<'a>>> = Vec::new();
            for &item in ops {
                if let Some(last_grp) = groups.last_mut()
                    && last_grp
                        .last()
                        .is_some_and(|prev| prev.tool.tool_number == item.tool.tool_number)
                {
                    last_grp.push(item);
                } else {
                    groups.push(vec![item]);
                }
            }

            groups
                .into_iter()
                .enumerate()
                .map(|(idx, grp)| {
                    let tool = grp[0].tool;
                    let t_slug = sanitize_filename_slug(&tool.name);
                    let filename = format!(
                        "{clean_stem}_{:02}_T{}_{}.{ext}",
                        idx + 1,
                        tool.tool_number,
                        t_slug
                    );
                    PostPartition {
                        filename,
                        ops: grp,
                        suppress_m6: true,
                    }
                })
                .collect()
        }
    }
}
