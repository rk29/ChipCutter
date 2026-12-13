//! STEP ISO 10303-21 assembly graph, body naming, and `ITEM_DEFINED_TRANSFORMATION` extraction.
//!
//! Traverses `MANIFOLD_SOLID_BREP`, `PRODUCT`, `PRODUCT_DEFINITION_SHAPE`,
//! `SHAPE_DEFINITION_REPRESENTATION`, `SHAPE_REPRESENTATION_RELATIONSHIP`,
//! `NEXT_ASSEMBLY_USAGE_OCCURRENCE` (`NAUO`), `CONTEXT_DEPENDENT_SHAPE_REPRESENTATION`, and
//! `ITEM_DEFINED_TRANSFORMATION` strictly inside `chip-cad` (keeping all `monstertruck` types
//! encapsulated).

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_math::{DVec3, RigidFrame3};
use monstertruck_io::step::load::{
    ShellAnyHolder, Table,
    step_geometry::{Matrix4, SquareMatrix},
    step_p21::{
        ast::Name,
        tables::{IntoOwned, PlaceHolder},
    },
};

/// Maximum assembly tree recursion depth guarding against cyclic or pathological STEP graphs.
const MAX_ASSEMBLY_DEPTH: usize = 64;

/// Single resolved solid/shell occurrence to be materialized as a [`crate::SolidBody`].
#[derive(Debug, Clone)]
pub(crate) struct ShellOccurrence {
    pub(crate) step_shell_id: u64,
    pub(crate) step_entity_id: u64,
    pub(crate) display_name: Option<String>,
    pub(crate) occurrence_key: String,
    /// Exact `f64` mm rigid transform from shell-local coordinates into assembly root space.
    pub(crate) rigid_transform_mm: RigidFrame3,
}

#[derive(Debug, Clone)]
struct SolidShellRef {
    shell_id: u64,
    entity_id: u64,
    solid_label: Option<String>,
}

#[derive(Debug, Clone)]
struct NauoEdge {
    nauo_id: u64,
    nauo_name: Option<String>,
    child_pd: u64,
    edge_frame_mm: RigidFrame3,
}

/// Resolves every shell occurrence (with composed `NAUO` + `ITEM_DEFINED_TRANSFORMATION` rigid
/// frames and human-readable body/product names) in deterministic order.
///
/// - For non-assembly STEP files (no `NEXT_ASSEMBLY_USAGE_OCCURRENCE` links), preserves the exact
///   ascending `step_shell_id` order of `table.shell` with identity frames and enriched solid /
///   product names.
/// - For assembly STEP files, walks the `NAUO` tree from every root `PRODUCT_DEFINITION`, composes
///   child-to-root `ITEM_DEFINED_TRANSFORMATION` rigid frames in `f64` mm, instantiates shared
///   `CLOSED_SHELL`s once per occurrence, and appends any orphan `table.shell` entries at the end.
pub(crate) fn resolve_step_shell_occurrences(
    table: &Table,
    unit_scale: f64,
) -> Vec<ShellOccurrence> {
    let mut sorted_shell_ids: Vec<u64> = table.shell.keys().copied().collect();
    sorted_shell_ids.sort_unstable();

    // 1. Map CLOSED_SHELL / OPEN_SHELL -> (MANIFOLD_SOLID_BREP id, label)
    let mut shell_to_msb: BTreeMap<u64, (u64, Option<String>)> = BTreeMap::new();
    let mut msb_ids: Vec<u64> = table.manifold_solid_brep.keys().copied().collect();
    msb_ids.sort_unstable();
    for msb_id in msb_ids {
        let Some(msb) = table.manifold_solid_brep.get(&msb_id) else {
            continue;
        };
        if let Some(shell_id) = resolve_shell_any_id(table, &msb.outer) {
            shell_to_msb
                .entry(shell_id)
                .or_insert_with(|| (msb_id, clean_step_name(&msb.label)));
        }
    }

    // 2. Map PRODUCT_DEFINITION -> PRODUCT.name
    let pd_to_product_name = build_pd_to_product_name_map(table);

    // 3. Map PRODUCT_DEFINITION -> sorted SHAPE_REPRESENTATION ids via PDS <- SDR
    let pd_to_srs = build_pd_to_shape_reps_map(table);

    // 4. Map SHAPE_REPRESENTATION -> non-transforming related SHAPE_REPRESENTATION ids (`rep_1 -> rep_2`)
    let sr_to_related = build_sr_relationship_map(table);

    // 5. Map each SHAPE_REPRESENTATION -> reachable solid shells
    let sr_to_shells =
        |sr_id: u64| -> Vec<SolidShellRef> { collect_shells_for_sr(table, sr_id, &sr_to_related) };

    // Map shell_id -> enclosing PRODUCT.name for non-assembly fallback naming
    let mut shell_to_product_name: HashMap<u64, String> = HashMap::new();
    let mut sorted_pds: Vec<u64> = pd_to_srs.keys().copied().collect();
    sorted_pds.sort_unstable();
    for pd_id in sorted_pds {
        let Some(prod_name) = pd_to_product_name.get(&pd_id) else {
            continue;
        };
        if let Some(srs) = pd_to_srs.get(&pd_id) {
            for &sr_id in srs {
                for sref in sr_to_shells(sr_id) {
                    shell_to_product_name
                        .entry(sref.shell_id)
                        .or_insert_with(|| prod_name.clone());
                }
            }
        }
    }

    // 6. Check for NAUO assembly graph
    if !table.next_assembly_usage_occurrence.is_empty() {
        let occurrences = walk_nauo_assembly(
            table,
            unit_scale,
            &pd_to_product_name,
            &pd_to_srs,
            &sr_to_related,
            &shell_to_msb,
            &sorted_shell_ids,
            &shell_to_product_name,
        );
        if !occurrences.is_empty() {
            return occurrences;
        }
    }

    // 7. Non-assembly fallback: preserve exact sorted `table.shell` order!
    sorted_shell_ids
        .into_iter()
        .map(|shell_id| {
            let (step_entity_id, msb_label) = shell_to_msb
                .get(&shell_id)
                .cloned()
                .unwrap_or((shell_id, None));
            let prod_label = shell_to_product_name.get(&shell_id).cloned();
            let display_name = msb_label.or(prod_label);
            let occurrence_key = if step_entity_id != shell_id {
                format!("solid:{step_entity_id}:shell:{shell_id}")
            } else {
                format!("shell:{shell_id}")
            };
            ShellOccurrence {
                step_shell_id: shell_id,
                step_entity_id,
                display_name,
                occurrence_key,
                rigid_transform_mm: RigidFrame3::IDENTITY,
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn walk_nauo_assembly(
    table: &Table,
    unit_scale: f64,
    pd_to_product_name: &HashMap<u64, String>,
    pd_to_srs: &HashMap<u64, Vec<u64>>,
    sr_to_related: &HashMap<u64, Vec<u64>>,
    shell_to_msb: &BTreeMap<u64, (u64, Option<String>)>,
    sorted_shell_ids: &[u64],
    shell_to_product_name: &HashMap<u64, String>,
) -> Vec<ShellOccurrence> {
    // Map NAUO id -> PDS id
    let mut nauo_to_pds: HashMap<u64, u64> = HashMap::new();
    let mut pds_ids: Vec<u64> = table.product_definition_shape.keys().copied().collect();
    pds_ids.sort_unstable();
    for pds_id in pds_ids {
        let Some(pds) = table.product_definition_shape.get(&pds_id) else {
            continue;
        };
        if let PlaceHolder::Ref(Name::Entity(def_id)) = pds.definition
            && table.next_assembly_usage_occurrence.contains_key(&def_id)
        {
            nauo_to_pds.entry(def_id).or_insert(pds_id);
        }
    }

    // Map PDS id -> SRRWT id via CONTEXT_DEPENDENT_SHAPE_REPRESENTATION
    let mut pds_to_srrwt: HashMap<u64, u64> = HashMap::new();
    let mut cdsr_ids: Vec<u64> = table
        .context_dependent_shape_representation
        .keys()
        .copied()
        .collect();
    cdsr_ids.sort_unstable();
    for cdsr_id in cdsr_ids {
        let Some(cdsr) = table.context_dependent_shape_representation.get(&cdsr_id) else {
            continue;
        };
        if let (PlaceHolder::Ref(Name::Entity(pds_id)), PlaceHolder::Ref(Name::Entity(srrwt_id))) = (
            &cdsr.represented_product_relation,
            &cdsr.representation_relation,
        ) {
            pds_to_srrwt.entry(*pds_id).or_insert(*srrwt_id);
        }
    }

    // Build parent_pd -> outgoing NAUO edges (sorted by nauo_id)
    let mut children_by_parent: BTreeMap<u64, Vec<NauoEdge>> = BTreeMap::new();
    let mut all_parents: HashSet<u64> = HashSet::new();
    let mut all_children: HashSet<u64> = HashSet::new();

    let mut nauo_ids: Vec<u64> = table
        .next_assembly_usage_occurrence
        .keys()
        .copied()
        .collect();
    nauo_ids.sort_unstable();

    for nauo_id in nauo_ids {
        let Some(nauo) = table.next_assembly_usage_occurrence.get(&nauo_id) else {
            continue;
        };
        let (PlaceHolder::Ref(Name::Entity(parent_pd)), PlaceHolder::Ref(Name::Entity(child_pd))) = (
            &nauo.relating_product_definition,
            &nauo.related_product_definition,
        ) else {
            continue;
        };

        let edge_frame_mm = nauo_to_pds
            .get(&nauo_id)
            .and_then(|pds_id| pds_to_srrwt.get(pds_id))
            .and_then(|srrwt_id| {
                resolve_srrwt_rigid_frame_mm(
                    table, *srrwt_id, *parent_pd, *child_pd, pd_to_srs, unit_scale,
                )
            })
            .unwrap_or(RigidFrame3::IDENTITY);

        let nauo_name = clean_step_name(&nauo.name).or_else(|| clean_step_name(&nauo.id));
        all_parents.insert(*parent_pd);
        all_children.insert(*child_pd);
        children_by_parent
            .entry(*parent_pd)
            .or_default()
            .push(NauoEdge {
                nauo_id,
                nauo_name,
                child_pd: *child_pd,
                edge_frame_mm,
            });
    }

    // Root product definitions: parents that are not children of any other NAUO
    let mut roots: Vec<u64> = all_parents
        .iter()
        .copied()
        .filter(|pd| !all_children.contains(pd))
        .collect();
    roots.sort_unstable();
    if roots.is_empty() {
        roots = all_parents.into_iter().collect();
        roots.sort_unstable();
    }

    struct RawOcc {
        shell_id: u64,
        entity_id: u64,
        msb_label: Option<String>,
        product_name: Option<String>,
        nauo_name: Option<String>,
        nauo_path: Vec<u64>,
        rigid_transform_mm: RigidFrame3,
    }

    #[allow(clippy::too_many_arguments)]
    fn dfs(
        pd_id: u64,
        acc_frame: RigidFrame3,
        nauo_path: &mut Vec<u64>,
        last_nauo_name: Option<&str>,
        visited: &mut HashSet<u64>,
        depth: usize,
        table: &Table,
        pd_to_product_name: &HashMap<u64, String>,
        pd_to_srs: &HashMap<u64, Vec<u64>>,
        sr_to_related: &HashMap<u64, Vec<u64>>,
        children_by_parent: &BTreeMap<u64, Vec<NauoEdge>>,
        out: &mut Vec<RawOcc>,
    ) {
        if depth > MAX_ASSEMBLY_DEPTH || !visited.insert(pd_id) {
            return;
        }

        // Emit any shells directly represented by this ProductDefinition
        if let Some(srs) = pd_to_srs.get(&pd_id) {
            let mut seen_local_shells: HashSet<u64> = HashSet::new();
            for &sr_id in srs {
                for sref in collect_shells_for_sr(table, sr_id, sr_to_related) {
                    if !seen_local_shells.insert(sref.shell_id) {
                        continue;
                    }
                    out.push(RawOcc {
                        shell_id: sref.shell_id,
                        entity_id: sref.entity_id,
                        msb_label: sref.solid_label,
                        product_name: pd_to_product_name.get(&pd_id).cloned(),
                        nauo_name: last_nauo_name.map(str::to_string),
                        nauo_path: nauo_path.clone(),
                        rigid_transform_mm: acc_frame,
                    });
                }
            }
        }

        if let Some(edges) = children_by_parent.get(&pd_id) {
            for edge in edges {
                let child_frame = compose_rigid_frames(&acc_frame, &edge.edge_frame_mm);
                nauo_path.push(edge.nauo_id);
                dfs(
                    edge.child_pd,
                    child_frame,
                    nauo_path,
                    edge.nauo_name.as_deref(),
                    visited,
                    depth + 1,
                    table,
                    pd_to_product_name,
                    pd_to_srs,
                    sr_to_related,
                    children_by_parent,
                    out,
                );
                nauo_path.pop();
            }
        }

        visited.remove(&pd_id);
    }

    let mut raw_occs: Vec<RawOcc> = Vec::new();
    let mut nauo_path = Vec::new();
    let mut visited = HashSet::new();
    for root_pd in roots {
        dfs(
            root_pd,
            RigidFrame3::IDENTITY,
            &mut nauo_path,
            None,
            &mut visited,
            0,
            table,
            pd_to_product_name,
            pd_to_srs,
            sr_to_related,
            &children_by_parent,
            &mut raw_occs,
        );
    }

    if raw_occs.is_empty() {
        return Vec::new();
    }

    // Count how many times each `shell_id` is instantiated so shared shells get distinct names!
    let mut shell_counts: HashMap<u64, usize> = HashMap::new();
    for occ in &raw_occs {
        *shell_counts.entry(occ.shell_id).or_insert(0) += 1;
    }
    let mut shell_seen_idx: HashMap<u64, usize> = HashMap::new();
    let mut visited_shells: HashSet<u64> = HashSet::new();

    let mut result: Vec<ShellOccurrence> = Vec::with_capacity(raw_occs.len());
    for occ in raw_occs {
        visited_shells.insert(occ.shell_id);
        let total_for_shell = shell_counts.get(&occ.shell_id).copied().unwrap_or(1);
        let idx_for_shell = {
            let e = shell_seen_idx.entry(occ.shell_id).or_insert(0);
            *e += 1;
            *e
        };

        let display_name = if total_for_shell > 1 {
            // Multiple NAUO occurrences share this shell: prefer NAUO occurrence name when distinct,
            // else disambiguate `<base_name> #<n>`.
            if let Some(ref nn) = occ.nauo_name {
                Some(nn.clone())
            } else {
                occ.msb_label
                    .clone()
                    .or_else(|| occ.product_name.clone())
                    .map(|base| format!("{base} #{idx_for_shell}"))
            }
        } else {
            occ.msb_label
                .clone()
                .or_else(|| occ.product_name.clone())
                .or_else(|| occ.nauo_name.clone())
        };

        let occurrence_key = if occ.nauo_path.is_empty() {
            format!("solid:{}:shell:{}", occ.entity_id, occ.shell_id)
        } else {
            let path_str = occ
                .nauo_path
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join("/");
            format!(
                "nauo:{path_str}:solid:{}:shell:{}",
                occ.entity_id, occ.shell_id
            )
        };

        result.push(ShellOccurrence {
            step_shell_id: occ.shell_id,
            step_entity_id: occ.entity_id,
            display_name,
            occurrence_key,
            rigid_transform_mm: occ.rigid_transform_mm,
        });
    }

    // Append any orphan `table.shell` entries not referenced by the NAUO tree so no geometry is lost.
    for &shell_id in sorted_shell_ids {
        if visited_shells.contains(&shell_id) {
            continue;
        }
        let (step_entity_id, msb_label) = shell_to_msb
            .get(&shell_id)
            .cloned()
            .unwrap_or((shell_id, None));
        let display_name = msb_label.or_else(|| shell_to_product_name.get(&shell_id).cloned());
        result.push(ShellOccurrence {
            step_shell_id: shell_id,
            step_entity_id,
            display_name,
            occurrence_key: format!("orphan:shell:{shell_id}"),
            rigid_transform_mm: RigidFrame3::IDENTITY,
        });
    }

    result
}

fn clean_step_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NONE") || trimmed == "$" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn resolve_shell_any_id(table: &Table, ph: &PlaceHolder<ShellAnyHolder>) -> Option<u64> {
    if let PlaceHolder::Ref(Name::Entity(id)) = ph {
        if table.shell.contains_key(id) {
            return Some(*id);
        }
        if let Some(os) = table.oriented_shell.get(id)
            && let PlaceHolder::Ref(Name::Entity(inner_id)) = os.shell_element
            && table.shell.contains_key(&inner_id)
        {
            return Some(inner_id);
        }
    }
    None
}

fn build_pd_to_product_name_map(table: &Table) -> HashMap<u64, String> {
    let mut out = HashMap::new();
    for (&pd_id, pd) in &table.product_definition {
        let PlaceHolder::Ref(Name::Entity(pdf_id)) = pd.formation else {
            continue;
        };
        let Some(pdf) = table.product_definition_formation.get(&pdf_id) else {
            continue;
        };
        let PlaceHolder::Ref(Name::Entity(prod_id)) = pdf.of_product else {
            continue;
        };
        let Some(prod) = table.product.get(&prod_id) else {
            continue;
        };
        if let Some(name) = clean_step_name(&prod.name).or_else(|| clean_step_name(&prod.id)) {
            out.insert(pd_id, name);
        }
    }
    out
}

fn build_pd_to_shape_reps_map(table: &Table) -> HashMap<u64, Vec<u64>> {
    // Map PDS -> PD
    let mut pds_to_pd: HashMap<u64, u64> = HashMap::new();
    for (&pds_id, pds) in &table.product_definition_shape {
        if let PlaceHolder::Ref(Name::Entity(pd_id)) = pds.definition
            && table.product_definition.contains_key(&pd_id)
        {
            pds_to_pd.insert(pds_id, pd_id);
        }
    }

    let mut pd_to_srs: HashMap<u64, Vec<u64>> = HashMap::new();
    for sdr in table.shape_definition_representation.values() {
        let (PlaceHolder::Ref(Name::Entity(pds_id)), PlaceHolder::Ref(Name::Entity(sr_id))) =
            (&sdr.definition, &sdr.used_representation)
        else {
            continue;
        };
        if let Some(&pd_id) = pds_to_pd.get(pds_id)
            && table.shape_representation.contains_key(sr_id)
        {
            let entry = pd_to_srs.entry(pd_id).or_default();
            if !entry.contains(sr_id) {
                entry.push(*sr_id);
            }
        }
    }
    for list in pd_to_srs.values_mut() {
        list.sort_unstable();
    }
    pd_to_srs
}

fn build_sr_relationship_map(table: &Table) -> HashMap<u64, Vec<u64>> {
    let mut map: HashMap<u64, Vec<u64>> = HashMap::new();
    for srr in table.shape_representation_relationship.values() {
        let (PlaceHolder::Ref(Name::Entity(r1)), PlaceHolder::Ref(Name::Entity(r2))) =
            (&srr.rep_1, &srr.rep_2)
        else {
            continue;
        };
        let entry = map.entry(*r1).or_default();
        if !entry.contains(r2) {
            entry.push(*r2);
        }
    }
    for list in map.values_mut() {
        list.sort_unstable();
    }
    map
}

fn collect_shells_for_sr(
    table: &Table,
    root_sr_id: u64,
    sr_to_related: &HashMap<u64, Vec<u64>>,
) -> Vec<SolidShellRef> {
    let mut out = Vec::new();
    let mut visited_sr = HashSet::new();
    let mut stack = vec![root_sr_id];

    while let Some(sr_id) = stack.pop() {
        if !visited_sr.insert(sr_id) {
            continue;
        }
        if let Some(sr) = table.shape_representation.get(&sr_id) {
            for item in &sr.items {
                let PlaceHolder::Ref(Name::Entity(item_id)) = item else {
                    continue;
                };
                if let Some(msb) = table.manifold_solid_brep.get(item_id) {
                    if let Some(shell_id) = resolve_shell_any_id(table, &msb.outer) {
                        out.push(SolidShellRef {
                            shell_id,
                            entity_id: *item_id,
                            solid_label: clean_step_name(&msb.label),
                        });
                    }
                } else if let Some(sbsm) = table.shell_based_surface_model.get(item_id) {
                    for bnd in &sbsm.sbsm_boundary {
                        if let Some(shell_id) = resolve_shell_any_id(table, bnd) {
                            out.push(SolidShellRef {
                                shell_id,
                                entity_id: *item_id,
                                solid_label: clean_step_name(&sbsm.label),
                            });
                        }
                    }
                } else if table.shell.contains_key(item_id) {
                    out.push(SolidShellRef {
                        shell_id: *item_id,
                        entity_id: *item_id,
                        solid_label: None,
                    });
                }
            }
        }
        if let Some(rel) = sr_to_related.get(&sr_id) {
            // Push in reverse so stack pops in deterministic ascending order
            for &next_sr in rel.iter().rev() {
                if !visited_sr.contains(&next_sr) {
                    stack.push(next_sr);
                }
            }
        }
    }

    out
}

fn resolve_srrwt_rigid_frame_mm(
    table: &Table,
    srrwt_id: u64,
    parent_pd: u64,
    child_pd: u64,
    pd_to_srs: &HashMap<u64, Vec<u64>>,
    unit_scale: f64,
) -> Option<RigidFrame3> {
    let srrwt = table
        .shape_representation_relationship_with_transformation
        .get(&srrwt_id)?;
    let idtf = srrwt
        .transformation_operator
        .clone()
        .into_owned(table)
        .ok()?;
    let mut mat4 = Matrix4::try_from(&idtf).ok()?;

    // ISO 10303-43 convention: `rep_1` is child (`related_product_definition`), `rep_2` is parent
    // (`relating_product_definition`), so `Matrix4::try_from(&idtf) = M_2 * M_1^-1` maps child -> parent.
    // Some exporters swap `rep_1` and `rep_2`; detect that explicitly and invert when reversed.
    if let (PlaceHolder::Ref(Name::Entity(r1)), PlaceHolder::Ref(Name::Entity(r2))) =
        (&srrwt.rep_1, &srrwt.rep_2)
    {
        let parent_has_r1 = pd_to_srs
            .get(&parent_pd)
            .is_some_and(|srs| srs.contains(r1));
        let child_has_r2 = pd_to_srs.get(&child_pd).is_some_and(|srs| srs.contains(r2));
        let child_has_r1 = pd_to_srs.get(&child_pd).is_some_and(|srs| srs.contains(r1));
        if parent_has_r1
            && child_has_r2
            && !child_has_r1
            && let Some(inv) = mat4.invert()
        {
            mat4 = inv;
        }
    }

    matrix4_to_rigid_frame_mm(mat4, unit_scale)
}

fn matrix4_to_rigid_frame_mm(m: Matrix4, unit_scale: f64) -> Option<RigidFrame3> {
    // cgmath/monstertruck Matrix4 is column-major: m[col][row]
    let rx = DVec3::new(m[0][0], m[0][1], m[0][2]);
    let ry = DVec3::new(m[1][0], m[1][1], m[1][2]);
    let rz = DVec3::new(m[2][0], m[2][1], m[2][2]);
    let t = DVec3::new(m[3][0], m[3][1], m[3][2]) * unit_scale;

    if !rx.is_finite() || !ry.is_finite() || !rz.is_finite() || !t.is_finite() {
        return None;
    }
    let x_axis = rx.try_normalize()?;
    let z_raw = rz.try_normalize()?;
    let y_axis = z_raw
        .cross(x_axis)
        .try_normalize()
        .or_else(|| ry.try_normalize())?;
    let z_axis = x_axis.cross(y_axis).try_normalize()?;

    let frame = RigidFrame3 {
        origin_mm: t,
        x_axis,
        y_axis,
        z_axis,
    };

    // Snap near-identity frames cleanly to RigidFrame3::IDENTITY
    if frame.origin_mm.length() <= 1e-11
        && (frame.x_axis - DVec3::X).length() <= 1e-11
        && (frame.y_axis - DVec3::Y).length() <= 1e-11
        && (frame.z_axis - DVec3::Z).length() <= 1e-11
    {
        Some(RigidFrame3::IDENTITY)
    } else {
        Some(frame)
    }
}

/// Composes two rigid frames so `result.local_to_world(p) == outer.local_to_world(inner.local_to_world(p))`.
pub(crate) fn compose_rigid_frames(outer: &RigidFrame3, inner: &RigidFrame3) -> RigidFrame3 {
    if *outer == RigidFrame3::IDENTITY {
        return *inner;
    }
    if *inner == RigidFrame3::IDENTITY {
        return *outer;
    }
    RigidFrame3 {
        origin_mm: outer.local_to_world_point(inner.origin_mm),
        x_axis: outer.local_to_world_dir(inner.x_axis).normalize_or_zero(),
        y_axis: outer.local_to_world_dir(inner.y_axis).normalize_or_zero(),
        z_axis: outer.local_to_world_dir(inner.z_axis).normalize_or_zero(),
    }
}
