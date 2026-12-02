use std::collections::HashMap;

use monstertruck_io::step::load::{
    DirectionHolder, Table,
    step_geometry::{InnerSpace, Vector3},
    step_p21::{ast::Name, tables::PlaceHolder},
};

/// Sanitizes `AXIS2_PLACEMENT_3D` entries in `table` before `monstertruck-io` converts
/// them into 4×4 transforms.
///
/// `monstertruck-io 0.4.2` (`step/load/step_types/placement.rs`) checks only
/// `z.near(&Vector3::unit_x())` (`+X`) when `ref_direction` is omitted (`$`), so an
/// axis of `(-1, 0, 0)` picks `fallback = (+1, 0, 0)` and produces `NaN` basis vectors
/// (dropping the entire face). Likewise, an explicit `ref_direction` collinear with `axis`
/// degenerates to `NaN` when `axis` is anti-parallel to `+X`.
///
/// Injecting an explicit orthogonal `DirectionHolder` in sorted placement-ID order
/// guarantees deterministic, orthonormal frames for every placement.
pub(crate) fn sanitize_step_axis2_placements(table: &mut Table) {
    let mut placement_ids: Vec<u64> = table.axis2_placement_3d.keys().copied().collect();
    placement_ids.sort_unstable();

    let mut next_dir_id = table
        .direction
        .keys()
        .copied()
        .max()
        .unwrap_or(0)
        .saturating_add(1);

    for pid in placement_ids {
        let Some((axis_ph, ref_ph)) = table
            .axis2_placement_3d
            .get(&pid)
            .map(|p| (p.axis.clone(), p.ref_direction.clone()))
        else {
            continue;
        };

        let z = match &axis_ph {
            Some(ph) => match resolve_step_direction(ph, &table.direction) {
                Some(unit) => unit,
                None => continue,
            },
            None => Vector3::new(0.0, 0.0, 1.0),
        };

        let needs_synth = match &ref_ph {
            None => z.x.abs() > 0.99,
            Some(ph) => match resolve_step_direction(ph, &table.direction) {
                Some(x) => x.dot(z).abs() > 0.9999,
                None => z.x.abs() > 0.99,
            },
        };

        if !needs_synth {
            continue;
        }

        while table.direction.contains_key(&next_dir_id) {
            next_dir_id = next_dir_id.saturating_add(1);
        }
        let synth_id = next_dir_id;
        next_dir_id = next_dir_id.saturating_add(1);

        let ortho = if z.y.abs() < 0.9 {
            vec![0.0, 1.0, 0.0]
        } else {
            vec![0.0, 0.0, 1.0]
        };

        table.direction.insert(
            synth_id,
            DirectionHolder {
                label: String::new(),
                direction_ratios: ortho,
            },
        );
        if let Some(placement) = table.axis2_placement_3d.get_mut(&pid) {
            placement.ref_direction = Some(PlaceHolder::Ref(Name::Entity(synth_id)));
        }
    }
}

fn resolve_step_direction(
    ph: &PlaceHolder<DirectionHolder>,
    directions: &HashMap<u64, DirectionHolder>,
) -> Option<Vector3> {
    let ratios = match ph {
        PlaceHolder::Owned(dir) => &dir.direction_ratios,
        PlaceHolder::Ref(Name::Entity(id)) => &directions.get(id)?.direction_ratios,
        PlaceHolder::Ref(_) => return None,
    };
    let v = match ratios.len() {
        0 => Vector3::new(0.0, 0.0, 0.0),
        1 => Vector3::new(ratios[0], 0.0, 0.0),
        2 => Vector3::new(ratios[0], ratios[1], 0.0),
        _ => Vector3::new(ratios[0], ratios[1], ratios[2]),
    };
    let mag2 = v.dot(v);
    if !mag2.is_finite() || mag2 <= 1e-24 {
        return None;
    }
    Some(v / mag2.sqrt())
}
