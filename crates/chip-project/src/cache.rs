use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt,
    hash::{Hash, Hasher},
    sync::{Arc, Mutex},
};

use chip_cam::{
    GeneratedToolpath, OperationRotaryMode, OperationStatus, RestMachiningMode, Setup,
    StrategyParams, indexed_angles_match, normalize_indexed_angle_deg,
};
use chip_tools::is_auto_material_preset_id;
use serde::ser;
use sha2::{Digest, Sha256};

use crate::document::ProjectDocument;

/// Zero-allocation error type for [`hash_serde`] (hashing never fails).
#[derive(Debug, Clone, Copy)]
struct HashSerError;

impl fmt::Display for HashSerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("hash serialization error")
    }
}

impl std::error::Error for HashSerError {}

impl ser::Error for HashSerError {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self
    }
}

/// Dual-lane 128-bit in-memory hasher combining SipHash-1-3 (`DefaultHasher`) with an independent
/// SplitMix/Fx lane in a single pass for collision-free fast structural fingerprinting.
struct DualHasher {
    sip: std::collections::hash_map::DefaultHasher,
    fx: u64,
}

impl DualHasher {
    #[inline]
    fn new() -> Self {
        Self {
            sip: std::collections::hash_map::DefaultHasher::new(),
            fx: 0x517c_c1b7_2722_0a95_u64,
        }
    }

    #[inline]
    fn mix_u64(&mut self, v: u64) {
        self.fx = self
            .fx
            .rotate_left(5)
            .bitxor_mul(v.wrapping_add(0x9e37_79b9_7f4a_7c15));
    }

    #[inline]
    fn finish_128(mut self) -> (u64, u64) {
        self.fx ^= self.fx >> 30;
        self.fx = self.fx.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        self.fx ^= self.fx >> 27;
        self.fx = self.fx.wrapping_mul(0x94d0_49bb_1331_11eb);
        self.fx ^= self.fx >> 31;
        (self.sip.finish(), self.fx)
    }
}

trait BitXorMul {
    fn bitxor_mul(self, rhs: u64) -> u64;
}

impl BitXorMul for u64 {
    #[inline]
    fn bitxor_mul(self, rhs: u64) -> u64 {
        (self ^ rhs).wrapping_mul(0x517c_c1b7_2722_0a95)
    }
}

impl Hasher for DualHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.sip.finish()
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        self.sip.write(bytes);
        let (chunks, rem) = bytes.as_chunks::<8>();
        for c in chunks {
            self.mix_u64(u64::from_le_bytes(*c));
        }
        if !rem.is_empty() {
            let mut tail = 0u64;
            for (i, &b) in rem.iter().enumerate() {
                tail |= (b as u64) << (i * 8);
            }
            self.mix_u64(tail ^ ((rem.len() as u64) << 56));
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.sip.write_u8(i);
        self.mix_u64(i as u64);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.sip.write_u32(i);
        self.mix_u64(i as u64);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.sip.write_u64(i);
        self.mix_u64(i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.sip.write_usize(i);
        self.mix_u64(i as u64);
    }
}

/// Zero-allocation `serde::Serializer` that hashes any `Serialize` value directly into `H`
/// (using raw IEEE-754 bit patterns for floats instead of ASCII formatting).
struct SerdeHasher<'a, H: Hasher> {
    hasher: &'a mut H,
}

impl<'a, H: Hasher> SerdeHasher<'a, H> {
    #[inline]
    fn tag(&mut self, t: u8) {
        self.hasher.write_u8(t);
    }
}

/// Hashes any `serde::Serialize` value directly into `hasher` with zero heap allocations.
pub fn hash_serde<T: serde::Serialize + ?Sized, H: Hasher>(value: &T, hasher: &mut H) {
    let _ = value.serialize(SerdeHasher { hasher });
}

impl<'a, H: Hasher> ser::Serializer for SerdeHasher<'a, H> {
    type Ok = ();
    type Error = HashSerError;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    #[inline]
    fn serialize_bool(mut self, v: bool) -> Result<(), HashSerError> {
        self.tag(1);
        self.hasher.write_u8(u8::from(v));
        Ok(())
    }

    #[inline]
    fn serialize_i8(mut self, v: i8) -> Result<(), HashSerError> {
        self.tag(2);
        self.hasher.write_i8(v);
        Ok(())
    }

    #[inline]
    fn serialize_i16(mut self, v: i16) -> Result<(), HashSerError> {
        self.tag(3);
        self.hasher.write_i16(v);
        Ok(())
    }

    #[inline]
    fn serialize_i32(mut self, v: i32) -> Result<(), HashSerError> {
        self.tag(4);
        self.hasher.write_i32(v);
        Ok(())
    }

    #[inline]
    fn serialize_i64(mut self, v: i64) -> Result<(), HashSerError> {
        self.tag(5);
        self.hasher.write_i64(v);
        Ok(())
    }

    #[inline]
    fn serialize_i128(mut self, v: i128) -> Result<(), HashSerError> {
        self.tag(6);
        self.hasher.write_i128(v);
        Ok(())
    }

    #[inline]
    fn serialize_u8(mut self, v: u8) -> Result<(), HashSerError> {
        self.tag(7);
        self.hasher.write_u8(v);
        Ok(())
    }

    #[inline]
    fn serialize_u16(mut self, v: u16) -> Result<(), HashSerError> {
        self.tag(8);
        self.hasher.write_u16(v);
        Ok(())
    }

    #[inline]
    fn serialize_u32(mut self, v: u32) -> Result<(), HashSerError> {
        self.tag(9);
        self.hasher.write_u32(v);
        Ok(())
    }

    #[inline]
    fn serialize_u64(mut self, v: u64) -> Result<(), HashSerError> {
        self.tag(10);
        self.hasher.write_u64(v);
        Ok(())
    }

    #[inline]
    fn serialize_u128(mut self, v: u128) -> Result<(), HashSerError> {
        self.tag(11);
        self.hasher.write_u128(v);
        Ok(())
    }

    #[inline]
    fn serialize_f32(mut self, v: f32) -> Result<(), HashSerError> {
        self.tag(12);
        self.hasher.write_u32(v.to_bits());
        Ok(())
    }

    #[inline]
    fn serialize_f64(mut self, v: f64) -> Result<(), HashSerError> {
        self.tag(13);
        self.hasher.write_u64(v.to_bits());
        Ok(())
    }

    #[inline]
    fn serialize_char(mut self, v: char) -> Result<(), HashSerError> {
        self.tag(14);
        self.hasher.write_u32(v as u32);
        Ok(())
    }

    #[inline]
    fn serialize_str(mut self, v: &str) -> Result<(), HashSerError> {
        self.tag(15);
        self.hasher.write_usize(v.len());
        self.hasher.write(v.as_bytes());
        Ok(())
    }

    #[inline]
    fn serialize_bytes(mut self, v: &[u8]) -> Result<(), HashSerError> {
        self.tag(16);
        self.hasher.write_usize(v.len());
        self.hasher.write(v);
        Ok(())
    }

    #[inline]
    fn serialize_none(mut self) -> Result<(), HashSerError> {
        self.tag(17);
        Ok(())
    }

    #[inline]
    fn serialize_some<T: ?Sized + ser::Serialize>(mut self, value: &T) -> Result<(), HashSerError> {
        self.tag(18);
        value.serialize(self)
    }

    #[inline]
    fn serialize_unit(mut self) -> Result<(), HashSerError> {
        self.tag(19);
        Ok(())
    }

    #[inline]
    fn serialize_unit_struct(mut self, _name: &'static str) -> Result<(), HashSerError> {
        self.tag(20);
        Ok(())
    }

    #[inline]
    fn serialize_unit_variant(
        mut self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
    ) -> Result<(), HashSerError> {
        self.tag(21);
        self.hasher.write_u32(variant_index);
        Ok(())
    }

    #[inline]
    fn serialize_newtype_struct<T: ?Sized + ser::Serialize>(
        mut self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), HashSerError> {
        self.tag(22);
        value.serialize(self)
    }

    #[inline]
    fn serialize_newtype_variant<T: ?Sized + ser::Serialize>(
        mut self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        value: &T,
    ) -> Result<(), HashSerError> {
        self.tag(23);
        self.hasher.write_u32(variant_index);
        value.serialize(self)
    }

    #[inline]
    fn serialize_seq(mut self, len: Option<usize>) -> Result<Self::SerializeSeq, HashSerError> {
        self.tag(24);
        if let Some(l) = len {
            self.hasher.write_usize(l);
        }
        Ok(self)
    }

    #[inline]
    fn serialize_tuple(mut self, len: usize) -> Result<Self::SerializeTuple, HashSerError> {
        self.tag(25);
        self.hasher.write_usize(len);
        Ok(self)
    }

    #[inline]
    fn serialize_tuple_struct(
        mut self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, HashSerError> {
        self.tag(26);
        self.hasher.write_usize(len);
        Ok(self)
    }

    #[inline]
    fn serialize_tuple_variant(
        mut self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, HashSerError> {
        self.tag(27);
        self.hasher.write_u32(variant_index);
        self.hasher.write_usize(len);
        Ok(self)
    }

    #[inline]
    fn serialize_map(mut self, len: Option<usize>) -> Result<Self::SerializeMap, HashSerError> {
        self.tag(28);
        if let Some(l) = len {
            self.hasher.write_usize(l);
        }
        Ok(self)
    }

    #[inline]
    fn serialize_struct(
        mut self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, HashSerError> {
        self.tag(29);
        self.hasher.write_usize(len);
        Ok(self)
    }

    #[inline]
    fn serialize_struct_variant(
        mut self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, HashSerError> {
        self.tag(30);
        self.hasher.write_u32(variant_index);
        self.hasher.write_usize(len);
        Ok(self)
    }
}

impl<H: Hasher> ser::SerializeSeq for SerdeHasher<'_, H> {
    type Ok = ();
    type Error = HashSerError;

    #[inline]
    fn serialize_element<T: ?Sized + ser::Serialize>(
        &mut self,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(SerdeHasher {
            hasher: self.hasher,
        })
    }

    #[inline]
    fn end(mut self) -> Result<(), Self::Error> {
        self.tag(0xF1);
        Ok(())
    }
}

impl<H: Hasher> ser::SerializeTuple for SerdeHasher<'_, H> {
    type Ok = ();
    type Error = HashSerError;

    #[inline]
    fn serialize_element<T: ?Sized + ser::Serialize>(
        &mut self,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(SerdeHasher {
            hasher: self.hasher,
        })
    }

    #[inline]
    fn end(mut self) -> Result<(), Self::Error> {
        self.tag(0xF2);
        Ok(())
    }
}

impl<H: Hasher> ser::SerializeTupleStruct for SerdeHasher<'_, H> {
    type Ok = ();
    type Error = HashSerError;

    #[inline]
    fn serialize_field<T: ?Sized + ser::Serialize>(
        &mut self,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(SerdeHasher {
            hasher: self.hasher,
        })
    }

    #[inline]
    fn end(mut self) -> Result<(), Self::Error> {
        self.tag(0xF3);
        Ok(())
    }
}

impl<H: Hasher> ser::SerializeTupleVariant for SerdeHasher<'_, H> {
    type Ok = ();
    type Error = HashSerError;

    #[inline]
    fn serialize_field<T: ?Sized + ser::Serialize>(
        &mut self,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(SerdeHasher {
            hasher: self.hasher,
        })
    }

    #[inline]
    fn end(mut self) -> Result<(), Self::Error> {
        self.tag(0xF4);
        Ok(())
    }
}

impl<H: Hasher> ser::SerializeMap for SerdeHasher<'_, H> {
    type Ok = ();
    type Error = HashSerError;

    #[inline]
    fn serialize_key<T: ?Sized + ser::Serialize>(&mut self, key: &T) -> Result<(), Self::Error> {
        key.serialize(SerdeHasher {
            hasher: self.hasher,
        })
    }

    #[inline]
    fn serialize_value<T: ?Sized + ser::Serialize>(
        &mut self,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(SerdeHasher {
            hasher: self.hasher,
        })
    }

    #[inline]
    fn end(mut self) -> Result<(), Self::Error> {
        self.tag(0xF5);
        Ok(())
    }
}

impl<H: Hasher> ser::SerializeStruct for SerdeHasher<'_, H> {
    type Ok = ();
    type Error = HashSerError;

    #[inline]
    fn serialize_field<T: ?Sized + ser::Serialize>(
        &mut self,
        _key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(SerdeHasher {
            hasher: self.hasher,
        })
    }

    #[inline]
    fn end(mut self) -> Result<(), Self::Error> {
        self.tag(0xF6);
        Ok(())
    }
}

impl<H: Hasher> ser::SerializeStructVariant for SerdeHasher<'_, H> {
    type Ok = ();
    type Error = HashSerError;

    #[inline]
    fn serialize_field<T: ?Sized + ser::Serialize>(
        &mut self,
        _key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(SerdeHasher {
            hasher: self.hasher,
        })
    }

    #[inline]
    fn end(mut self) -> Result<(), Self::Error> {
        self.tag(0xF7);
        Ok(())
    }
}

/// Computes a fast zero-allocation 128-bit structural fingerprint of all `ProjectDocument` inputs
/// that affect [`compute_operation_input_hash`] and [`compute_setup_carryover_digest`].
fn fingerprint_project_inputs(project: &ProjectDocument, cad_revision: u64) -> (u64, u64) {
    let mut h = DualHasher::new();
    cad_revision.hash(&mut h);
    match project.display_units {
        chip_math::DisplayUnit::Millimeter => 0_u8,
        chip_math::DisplayUnit::Inch => 1_u8,
    }
    .hash(&mut h);
    project.models.len().hash(&mut h);
    for m in &project.models {
        m.id.hash(&mut h);
        m.path.hash(&mut h);
        m.sha256.hash(&mut h);
        m.role.hash(&mut h);
        hash_serde(&m.unit_override, &mut h);
        hash_serde(&m.transform, &mut h);
    }
    project.machine_id.hash(&mut h);
    hash_serde(&project.workpiece_material, &mut h);
    hash_serde(&project.tools, &mut h);
    hash_serde(&project.sketches, &mut h);
    hash_serde(&project.avoid_regions, &mut h);
    project.setups.len().hash(&mut h);
    for setup in &project.setups {
        setup.id.hash(&mut h);
        setup.carryover_from_setup_id.hash(&mut h);
        setup.auto_avoid_fixtures_on_rapids.hash(&mut h);
        for b in &setup.target_bodies {
            b.0.hash(&mut h);
        }
        hash_serde(&setup.model_transform, &mut h);
        hash_serde(&setup.part_placements, &mut h);
        hash_serde(&setup.part_patterns, &mut h);
        hash_serde(&setup.sheet_nest, &mut h);
        hash_serde(&setup.wcs, &mut h);
        hash_serde(&setup.stock, &mut h);
        hash_serde(&setup.stock_transform, &mut h);
        hash_serde(&setup.heights, &mut h);
        hash_serde(&setup.fixtures, &mut h);
        hash_serde(&setup.rotary, &mut h);
        hash_serde(&setup.operations, &mut h);
    }
    h.finish_128()
}

/// Deterministic 256-bit content digest of all inputs affecting a single operation's toolpath
/// (`CAD revision + Setup WCS/Stock/Heights + Embedded Tool + Operation params + Upstream Rest Hashes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OperationInputHash(pub [u8; 32]);

/// Resolves the ordered indices `u_idx in 0..op_idx` of non-suppressed preceding operations within
/// `setup` referenced by `setup.operations[op_idx]` when `RestMachiningMode::FromPrecedingOperations`
/// is active (empty slice when Rest Machining is `Disabled` or `FromPreviousTool`).
pub fn resolve_upstream_rest_op_indices(setup: &Setup, op_idx: usize) -> Vec<usize> {
    let Some(op) = setup.operations.get(op_idx) else {
        return Vec::new();
    };
    let RestMachiningMode::FromPrecedingOperations { source_op_ids } =
        &op.passes.rest_machining.mode
    else {
        return Vec::new();
    };

    let mut indices = Vec::new();
    for (u_idx, u_op) in setup.operations.iter().enumerate().take(op_idx) {
        if u_op.suppressed {
            continue;
        }
        if source_op_ids.is_empty() || source_op_ids.iter().any(|id| id == &u_op.id) {
            indices.push(u_idx);
        }
    }
    indices
}

/// Memoization table eliminating redundant TOML serialization and recursive carryover/rest
/// recomputation within a single hash evaluation pass while preserving bit-identical SHA-256 bytes.
struct HashMemo {
    sketches_bytes: Option<Vec<u8>>,
    setup_header_bytes: Vec<Option<Vec<u8>>>,
    setup_workholding_bytes: Vec<Option<Vec<u8>>>,
    setup_rotary_bytes: Vec<Option<Vec<u8>>>,
    op_hashes: Vec<Vec<Option<OperationInputHash>>>,
    carryover_blocks: Vec<Option<Vec<u8>>>,
}

impl HashMemo {
    fn new(project: &ProjectDocument) -> Self {
        let num_setups = project.setups.len();
        let op_hashes = project
            .setups
            .iter()
            .map(|s| vec![None; s.operations.len()])
            .collect();
        Self {
            sketches_bytes: None,
            setup_header_bytes: vec![None; num_setups],
            setup_workholding_bytes: vec![None; num_setups],
            setup_rotary_bytes: vec![None; num_setups],
            op_hashes,
            carryover_blocks: vec![None; num_setups],
        }
    }

    fn sketches_bytes(&mut self, project: &ProjectDocument) -> &[u8] {
        if self.sketches_bytes.is_none() {
            let mut buf = Vec::new();
            if !project.sketches.is_empty() {
                buf.extend_from_slice(b"|sketches_v2:");
                for sk in &project.sketches {
                    if let Ok(s) = toml::to_string(sk) {
                        buf.extend_from_slice(s.as_bytes());
                        buf.extend_from_slice(b";");
                    }
                }
            }
            self.sketches_bytes = Some(buf);
        }
        self.sketches_bytes.as_deref().unwrap_or(&[])
    }

    fn setup_header_bytes(&mut self, project: &ProjectDocument, setup_idx: usize) -> &[u8] {
        if self.setup_header_bytes[setup_idx].is_none() {
            let setup = &project.setups[setup_idx];
            let mut buf = Vec::new();
            buf.extend_from_slice(b"setup_id:");
            buf.extend_from_slice(&(setup.id.len() as u32).to_le_bytes());
            buf.extend_from_slice(setup.id.as_bytes());
            for b in &setup.target_bodies {
                buf.extend_from_slice(&b.0.to_le_bytes());
            }
            if !setup.model_transform.is_identity() {
                buf.extend_from_slice(b"|model_pose_v1:");
                for v in setup
                    .model_transform
                    .rotate_deg
                    .iter()
                    .chain(setup.model_transform.translate_mm.iter())
                {
                    let canon = if v.abs() <= 1e-12 { 0.0_f64 } else { *v };
                    buf.extend_from_slice(&canon.to_bits().to_le_bytes());
                }
            }
            if !setup.part_placements.is_empty() {
                buf.extend_from_slice(b"|part_placements_v1:");
                for p in &setup.part_placements {
                    buf.extend_from_slice(&(p.model_id.len() as u32).to_le_bytes());
                    buf.extend_from_slice(p.model_id.as_bytes());
                    match p.body_index {
                        Some(bi) => {
                            buf.push(1);
                            buf.extend_from_slice(&bi.to_le_bytes());
                        }
                        None => buf.push(0),
                    }
                    if let Some(ref inst) = p.instance_id {
                        buf.push(1);
                        buf.extend_from_slice(&(inst.len() as u32).to_le_bytes());
                        buf.extend_from_slice(inst.as_bytes());
                    } else {
                        buf.push(0);
                    }
                    if let Some(ref pat) = p.pattern_id {
                        buf.push(1);
                        buf.extend_from_slice(&(pat.len() as u32).to_le_bytes());
                        buf.extend_from_slice(pat.as_bytes());
                    } else {
                        buf.push(0);
                    }
                    buf.push(u8::from(p.included));
                    buf.push(u8::from(p.mirror_x));
                    buf.push(u8::from(p.mirror_y));
                    for v in p
                        .transform
                        .rotate_deg
                        .iter()
                        .chain(p.transform.translate_mm.iter())
                    {
                        let canon = if v.abs() <= 1e-12 { 0.0_f64 } else { *v };
                        buf.extend_from_slice(&canon.to_bits().to_le_bytes());
                    }
                }
            }
            if let Some(ref nest) = setup.sheet_nest
                && let Ok(s) = toml::to_string(nest)
            {
                buf.extend_from_slice(b"|sheet_nest_v1:");
                buf.extend_from_slice(s.as_bytes());
            }
            if let Ok(s) = toml::to_string(&setup.wcs) {
                buf.extend_from_slice(s.as_bytes());
            }
            if let Ok(s) = toml::to_string(&setup.stock) {
                buf.extend_from_slice(s.as_bytes());
            }
            if !setup.stock_transform.is_identity() {
                buf.extend_from_slice(b"|stock_transform_v1:");
                for v in setup
                    .stock_transform
                    .rotate_deg
                    .iter()
                    .chain(setup.stock_transform.translate_mm.iter())
                {
                    let canon = if v.abs() <= 1e-12 { 0.0_f64 } else { *v };
                    buf.extend_from_slice(&canon.to_bits().to_le_bytes());
                }
            }
            if let Ok(s) = toml::to_string(&setup.heights) {
                buf.extend_from_slice(s.as_bytes());
            }
            self.setup_header_bytes[setup_idx] = Some(buf);
        }
        self.setup_header_bytes[setup_idx].as_deref().unwrap_or(&[])
    }

    fn setup_workholding_bytes(&mut self, project: &ProjectDocument, setup_idx: usize) -> &[u8] {
        if self.setup_workholding_bytes[setup_idx].is_none() {
            let setup = &project.setups[setup_idx];
            let mut buf = Vec::new();
            buf.extend_from_slice(b"|workholding_v1:");
            buf.push(u8::from(setup.auto_avoid_fixtures_on_rapids));
            for fix in &setup.fixtures {
                if fix.enabled
                    && let Ok(s) = toml::to_string(fix)
                {
                    buf.extend_from_slice(s.as_bytes());
                    buf.extend_from_slice(b";");
                }
            }
            self.setup_workholding_bytes[setup_idx] = Some(buf);
        }
        self.setup_workholding_bytes[setup_idx]
            .as_deref()
            .unwrap_or(&[])
    }

    fn setup_rotary_bytes(&mut self, project: &ProjectDocument, setup_idx: usize) -> &[u8] {
        if self.setup_rotary_bytes[setup_idx].is_none() {
            let setup = &project.setups[setup_idx];
            let mut buf = Vec::new();
            if setup.rotary.is_enabled() {
                buf.extend_from_slice(b"|rotary_v1:");
                if let Ok(s) = toml::to_string(&setup.rotary) {
                    buf.extend_from_slice(s.as_bytes());
                }
            }
            self.setup_rotary_bytes[setup_idx] = Some(buf);
        }
        self.setup_rotary_bytes[setup_idx].as_deref().unwrap_or(&[])
    }

    fn compute_op_hash(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        cad_revision: u64,
    ) -> Option<OperationInputHash> {
        let setup = project.setups.get(setup_idx)?;
        let op = setup.operations.get(op_idx)?;
        if let Some(cached) = self.op_hashes[setup_idx][op_idx] {
            return Some(cached);
        }

        let mut hasher = Sha256::new();
        hasher.update(b"chipcutter_op_v1:");
        hasher.update(cad_revision.to_le_bytes());
        hasher.update([match project.display_units {
            chip_math::DisplayUnit::Millimeter => 0_u8,
            chip_math::DisplayUnit::Inch => 1_u8,
        }]);

        let has_non_default_model_meta = project.models.len() > 1
            || project.models.iter().any(|m| {
                !m.role.is_part() || m.unit_override.is_some() || !m.transform.is_identity()
            });
        for m in &project.models {
            hasher.update(m.id.as_bytes());
            hasher.update(b":");
            hasher.update(m.sha256.as_bytes());
            if has_non_default_model_meta {
                hasher.update(b"|meta:");
                hasher.update(m.path.as_bytes());
                hasher.update([u8::from(m.role.is_fixture())]);
                if let Some(u) = m.unit_override
                    && let Ok(s) = toml::to_string(&u)
                {
                    hasher.update(s.as_bytes());
                }
                if !m.transform.is_identity() {
                    for v in m
                        .transform
                        .translate_mm
                        .iter()
                        .chain(m.transform.rotate_deg.iter())
                        .chain(m.transform.scale.iter())
                    {
                        let canon = if v.abs() <= 1e-12 { 0.0_f64 } else { *v };
                        hasher.update(canon.to_bits().to_le_bytes());
                    }
                }
            }
            hasher.update(b";");
        }

        hasher.update(self.setup_header_bytes(project, setup_idx));

        if let Some(tid) = &op.tool_id
            && let Some(tool) = project.tool(tid)
            && let Ok(s) = toml::to_string(tool)
        {
            hasher.update(s.as_bytes());
        }
        if let Some(ctid) = op.clearing_tool_id()
            && let Some(ctool) = project.tool(ctid)
            && let Ok(s) = toml::to_string(ctool)
        {
            hasher.update(b"|clearing_tool:");
            hasher.update(s.as_bytes());
        }
        if let Ok(s) = toml::to_string(op) {
            hasher.update(s.as_bytes());
        }

        // Fold project workpiece material & active machine ID only when auto-derived presets are
        // active on this operation (skipped for concrete presets so existing hashes stay bit-identical!)
        let uses_auto_preset = is_auto_material_preset_id(op.preset_id.as_deref())
            || matches!(
                &op.strategy,
                Some(StrategyParams::VCarve(vp))
                    if is_auto_material_preset_id(vp.clearing_preset_id.as_deref())
            );
        if uses_auto_preset {
            hasher.update(b"|auto_material_v1:");
            hasher.update(project.effective_machine_id().as_bytes());
            hasher.update(b":");
            if let Ok(s) = toml::to_string(&project.effective_workpiece_material()) {
                hasher.update(s.as_bytes());
            }
        }

        // Fold 2D SketchLayers when present (skipped when `sketches.is_empty()` so v1 hashes stay bit-identical!)
        let sk_bytes = self.sketches_bytes(project);
        if !sk_bytes.is_empty() {
            hasher.update(sk_bytes);
        }

        // Fold linked reusable `SharedAvoidRegion` definitions (skipped when `shared_region_ids.is_empty()`
        // so existing v1/v2/v3 hashes stay bit-identical!)
        if !op.avoid.shared_region_ids.is_empty() {
            hasher.update(b"|shared_avoid_v1:");
            for sid in &op.avoid.shared_region_ids {
                hasher.update(sid.as_bytes());
                hasher.update(b"=");
                if let Some(shared) = project.avoid_region(sid) {
                    if let Ok(s) = toml::to_string(shared) {
                        hasher.update(s.as_bytes());
                    }
                } else {
                    hasher.update(b"<missing>");
                }
                hasher.update(b";");
            }
        }

        // Fold enabled 3D Workholding fixtures + rapid-avoidance toggle (skipped when no fixtures exist,
        // `auto_avoid_fixtures_on_rapids` is default `true`, and `op.avoid` does not reference fixtures
        // so v1/v2/v3 hashes stay bit-identical!)
        let any_enabled_fixture = setup.fixtures.iter().any(|f| f.enabled);
        let op_refs_fixtures = op.avoid.references_fixtures(&project.avoid_regions);
        if any_enabled_fixture || !setup.auto_avoid_fixtures_on_rapids || op_refs_fixtures {
            hasher.update(self.setup_workholding_bytes(project, setup_idx));
        }

        // Fold enabled 4th-axis rotary kinematics (skipped when disabled so v1/v2/v3 hashes stay bit-identical!)
        let rot_bytes = self.setup_rotary_bytes(project, setup_idx);
        if !rot_bytes.is_empty() {
            hasher.update(rot_bytes);
        }

        // Fold upstream Rest Machining operation hashes recursively (`u_idx < op_idx` guarantees DAG acyclicity;
        // skipped completely when `rest_machining` is disabled or `FromPreviousTool` so v1 hashes stay bit-identical!)
        if matches!(
            op.passes.rest_machining.mode,
            RestMachiningMode::FromPrecedingOperations { .. }
        ) {
            hasher.update(b"|rest_preceding_ids:");
            for u_op in setup.operations.iter().take(op_idx) {
                if !u_op.suppressed {
                    hasher.update(u_op.id.as_bytes());
                    hasher.update(b",");
                }
            }
        }
        let upstream_indices = resolve_upstream_rest_op_indices(setup, op_idx);
        if !upstream_indices.is_empty() {
            hasher.update(b"|rest_upstream:");
            for u_idx in upstream_indices {
                hasher.update(setup.operations[u_idx].id.as_bytes());
                hasher.update(b"=");
                if let Some(u_hash) = self.compute_op_hash(project, setup_idx, u_idx, cad_revision)
                {
                    hasher.update(u_hash.0);
                }
                hasher.update(b";");
            }
        }

        // Fold upstream carryover Setup's WCS/stock/heights/operations recursively (`src_idx < setup_idx`
        // guarantees strict DAG acyclicity; skipped completely when `carryover_from_setup_id` is `None`
        // so single-setup v1/v2/v3 hashes stay bit-identical!)
        if let Some(ref src_id) = setup.carryover_from_setup_id {
            hasher.update(b"|carryover_v1:");
            hasher.update(src_id.as_bytes());
            hasher.update(b":");
            if let Some(src_idx) = project.setups[..setup_idx]
                .iter()
                .position(|s| &s.id == src_id)
            {
                let block = self.carryover_block(project, src_idx, cad_revision);
                hasher.update(&block);
            }
        }

        let digest = hasher.finalize();
        let mut bytes = [0_u8; 32];
        bytes.copy_from_slice(digest.as_slice());
        let res = OperationInputHash(bytes);
        self.op_hashes[setup_idx][op_idx] = Some(res);
        Some(res)
    }

    fn carryover_block(
        &mut self,
        project: &ProjectDocument,
        src_idx: usize,
        cad_revision: u64,
    ) -> Vec<u8> {
        if let Some(cached) = &self.carryover_blocks[src_idx] {
            return cached.clone();
        }
        let Some(src_setup) = project.setups.get(src_idx) else {
            return Vec::new();
        };
        let mut buf = Vec::new();
        buf.extend_from_slice(src_setup.id.as_bytes());
        buf.extend_from_slice(b"{");
        buf.extend_from_slice(self.setup_header_bytes(project, src_idx));
        for (u_op_idx, u_op) in src_setup.operations.iter().enumerate() {
            if u_op.suppressed {
                continue;
            }
            buf.extend_from_slice(u_op.id.as_bytes());
            buf.extend_from_slice(b"=");
            if let Some(h) = self.compute_op_hash(project, src_idx, u_op_idx, cad_revision) {
                buf.extend_from_slice(&h.0);
            }
            buf.extend_from_slice(b";");
        }
        if let Some(ref grand_id) = src_setup.carryover_from_setup_id
            && let Some(grand_idx) = project.setups[..src_idx]
                .iter()
                .position(|s| &s.id == grand_id)
        {
            buf.extend_from_slice(b"<-");
            let grand_block = self.carryover_block(project, grand_idx, cad_revision);
            buf.extend_from_slice(&grand_block);
        }
        buf.extend_from_slice(b"}");
        self.carryover_blocks[src_idx] = Some(buf.clone());
        buf
    }

    fn compute_carryover_digest(
        &mut self,
        project: &ProjectDocument,
        src_idx: usize,
        cad_revision: u64,
    ) -> u64 {
        let mut hasher = Sha256::new();
        hasher.update(b"chipcutter_carryover_digest_v1:");
        hasher.update(cad_revision.to_le_bytes());
        if src_idx < project.setups.len() {
            let block = self.carryover_block(project, src_idx, cad_revision);
            hasher.update(&block);
        }
        let digest = hasher.finalize();
        u64::from_le_bytes([
            digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        ])
    }
}

/// Computes the [`OperationInputHash`] for `project.setups[setup_idx].operations[op_idx]`.
pub fn compute_operation_input_hash(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    cad_revision: u64,
) -> Option<OperationInputHash> {
    if setup_idx >= project.setups.len() || op_idx >= project.setups[setup_idx].operations.len() {
        return None;
    }
    let mut memo = HashMemo::new(project);
    memo.compute_op_hash(project, setup_idx, op_idx, cad_revision)
}

/// Computes a deterministic 64-bit digest of `project.setups[src_idx]` (and any transitive
/// carryover ancestors) for caching intermediate carryover [`chip_sim::TriDexelStock`] solids.
pub fn compute_setup_carryover_digest(
    project: &ProjectDocument,
    src_idx: usize,
    cad_revision: u64,
) -> u64 {
    let mut memo = HashMemo::new(project);
    memo.compute_carryover_digest(project, src_idx, cad_revision)
}

/// Returns `true` when `setup.operations[op_idx]` uses `RestMachiningMode::FromPrecedingOperations`
/// inside a rotary-enabled Setup and at least one resolved preceding operation runs at a different
/// rotary index angle (or is rotary-native / cylindrical-wrapped), requiring in-setup volumetric
/// [`chip_sim::TriDexelStock`] carryover.
pub fn op_needs_in_setup_rotary_carryover(setup: &Setup, op_idx: usize) -> bool {
    if !setup.rotary.is_enabled() {
        return false;
    }
    let Some(op) = setup.operations.get(op_idx) else {
        return false;
    };
    if op.kind.is_rotary_native() || matches!(op.rotary, OperationRotaryMode::WrapCylinder { .. }) {
        return false;
    }
    let upstream_indices = resolve_upstream_rest_op_indices(setup, op_idx);
    if upstream_indices.is_empty() {
        return false;
    }

    let target_angle = match op.rotary {
        OperationRotaryMode::Indexed3Plus1 { angle_deg } => {
            Some(normalize_indexed_angle_deg(angle_deg))
        }
        OperationRotaryMode::None => None,
        OperationRotaryMode::WrapCylinder { .. } => return false,
    };

    upstream_indices.into_iter().any(|u_idx| {
        let u_op = &setup.operations[u_idx];
        if u_op.kind.is_rotary_native() {
            return true;
        }
        match u_op.rotary {
            OperationRotaryMode::WrapCylinder { .. } => true,
            OperationRotaryMode::Indexed3Plus1 { angle_deg } => match target_angle {
                Some(t_ang) => !indexed_angles_match(angle_deg, t_ang, 1e-3),
                None => true,
            },
            OperationRotaryMode::None => target_angle.is_some(),
        }
    })
}

/// Computes a deterministic 64-bit digest of the Setup-WCS volumetric [`chip_sim::TriDexelStock`]
/// produced by sweeping all preceding in-setup rest operations referenced by
/// `project.setups[setup_idx].operations[op_idx]`.
pub fn compute_in_setup_carryover_digest(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    cad_revision: u64,
) -> u64 {
    let mut memo = HashMemo::new(project);
    let mut hasher = Sha256::new();
    hasher.update(b"chipcutter_in_setup_carryover_v1:");
    hasher.update(cad_revision.to_le_bytes());
    if let Some(setup) = project.setups.get(setup_idx) {
        hasher.update(setup.id.as_bytes());
        hasher.update(b"{");
        hasher.update(memo.setup_header_bytes(project, setup_idx));
        if let Ok(s) = toml::to_string(&setup.rotary) {
            hasher.update(s.as_bytes());
        }
        if let Some(ref src_id) = setup.carryover_from_setup_id
            && let Some(src_idx) = project.setups[..setup_idx]
                .iter()
                .position(|s| &s.id == src_id)
        {
            hasher.update(b"<-");
            let block = memo.carryover_block(project, src_idx, cad_revision);
            hasher.update(&block);
        }
        for u_idx in resolve_upstream_rest_op_indices(setup, op_idx) {
            let u_op = &setup.operations[u_idx];
            hasher.update(u_op.id.as_bytes());
            hasher.update(b"=");
            if let Some(h) = memo.compute_op_hash(project, setup_idx, u_idx, cad_revision) {
                hasher.update(h.0);
            }
            hasher.update(b";");
        }
        hasher.update(b"}");
    }
    let digest = hasher.finalize();
    u64::from_le_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

/// Memoized snapshot of all [`OperationInputHash`]es and setup carryover digests for a specific
/// `(ProjectDocument, cad_revision)` state, keyed by a fast 128-bit zero-allocation fingerprint.
#[derive(Debug, Clone)]
pub struct ProjectHashSnapshot {
    fingerprint: (u64, u64),
    cad_revision: u64,
    op_hashes: Vec<Vec<OperationInputHash>>,
    carryover_digests: Vec<u64>,
}

impl ProjectHashSnapshot {
    fn compute(project: &ProjectDocument, cad_revision: u64, fingerprint: (u64, u64)) -> Self {
        let mut memo = HashMemo::new(project);
        let mut op_hashes = Vec::with_capacity(project.setups.len());
        let mut carryover_digests = Vec::with_capacity(project.setups.len());
        for s_idx in 0..project.setups.len() {
            let op_len = project.setups[s_idx].operations.len();
            let mut setup_ops = Vec::with_capacity(op_len);
            for o_idx in 0..op_len {
                let h = memo
                    .compute_op_hash(project, s_idx, o_idx, cad_revision)
                    .unwrap_or(OperationInputHash([0u8; 32]));
                setup_ops.push(h);
            }
            op_hashes.push(setup_ops);
            carryover_digests.push(memo.compute_carryover_digest(project, s_idx, cad_revision));
        }
        Self {
            fingerprint,
            cad_revision,
            op_hashes,
            carryover_digests,
        }
    }

    #[inline]
    pub fn op_hash(&self, setup_idx: usize, op_idx: usize) -> Option<OperationInputHash> {
        self.op_hashes.get(setup_idx)?.get(op_idx).copied()
    }

    #[inline]
    pub fn carryover_digest(&self, setup_idx: usize) -> Option<u64> {
        self.carryover_digests.get(setup_idx).copied()
    }
}

/// Out-of-band hash-addressed cache of generated toolpaths (`08-ui-viewport.md` §Undo/Redo).
///
/// Keeps `ProjectDocument` and `.chip.toml` free of heavy toolpath buffers while allowing
/// `Ctrl+Z` / `Ctrl+Y` to restore previously `Clean` toolpaths in `< 1 ms`.
#[derive(Debug)]
pub struct ToolpathCache {
    max_entries: usize,
    entries: VecDeque<((String, OperationInputHash), Arc<GeneratedToolpath>)>,
    errors: HashMap<(String, OperationInputHash), String>,
    hash_snapshot: Mutex<Option<Arc<ProjectHashSnapshot>>>,
}

impl Clone for ToolpathCache {
    fn clone(&self) -> Self {
        let snap = self
            .hash_snapshot
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(Arc::clone));
        Self {
            max_entries: self.max_entries,
            entries: self.entries.clone(),
            errors: self.errors.clone(),
            hash_snapshot: Mutex::new(snap),
        }
    }
}

impl Default for ToolpathCache {
    fn default() -> Self {
        Self::new(128)
    }
}

impl ToolpathCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(8),
            entries: VecDeque::new(),
            errors: HashMap::new(),
            hash_snapshot: Mutex::new(None),
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.errors.clear();
        if let Ok(mut g) = self.hash_snapshot.lock() {
            *g = None;
        }
    }

    /// Evicts cached toolpaths and cached error entries for any operation ID in `op_ids`.
    pub fn invalidate_ops(&mut self, op_ids: &[String]) {
        if op_ids.is_empty() {
            return;
        }
        self.entries.retain(|((id, _), _)| !op_ids.contains(id));
        self.errors.retain(|(id, _), _| !op_ids.contains(id));
        if let Ok(mut g) = self.hash_snapshot.lock() {
            *g = None;
        }
    }

    /// Returns (and caches) a [`ProjectHashSnapshot`] containing exact SHA-256 hashes for every
    /// operation and carryover setup in `project`. On unchanged frames (e.g. camera orbit/pan/zoom),
    /// validates a zero-allocation 128-bit fingerprint and returns in microseconds with zero TOML
    /// serialization.
    pub fn snapshot_hashes(
        &self,
        project: &ProjectDocument,
        cad_revision: u64,
    ) -> Arc<ProjectHashSnapshot> {
        let fp = fingerprint_project_inputs(project, cad_revision);
        if let Ok(guard) = self.hash_snapshot.lock()
            && let Some(snap) = guard.as_ref()
            && snap.fingerprint == fp
            && snap.cad_revision == cad_revision
        {
            return Arc::clone(snap);
        }
        let fresh = Arc::new(ProjectHashSnapshot::compute(project, cad_revision, fp));
        if let Ok(mut guard) = self.hash_snapshot.lock() {
            *guard = Some(Arc::clone(&fresh));
        }
        fresh
    }

    pub fn get(&self, op_id: &str, hash: OperationInputHash) -> Option<Arc<GeneratedToolpath>> {
        self.entries
            .iter()
            .rev()
            .find(|((id, h), _)| id == op_id && *h == hash)
            .map(|(_, tp)| Arc::clone(tp))
    }

    /// Looks up a cached toolpath using a pre-validated [`ProjectHashSnapshot`] (O(1), zero hashing).
    pub fn get_for_operation_with_snapshot(
        &self,
        snapshot: &ProjectHashSnapshot,
        project: &ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
    ) -> Option<(OperationInputHash, Arc<GeneratedToolpath>)> {
        let setup = project.setups.get(setup_idx)?;
        let op = setup.operations.get(op_idx)?;
        let hash = snapshot.op_hash(setup_idx, op_idx)?;
        let tp = self.get(&op.id, hash)?;
        Some((hash, tp))
    }

    /// Returns the resident [`GeneratedToolpath`] for a specific operation in `project` if its
    /// current [`OperationInputHash`] matches a cached `Clean` run.
    pub fn get_for_operation(
        &self,
        project: &ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        cad_revision: u64,
    ) -> Option<(OperationInputHash, Arc<GeneratedToolpath>)> {
        let setup = project.setups.get(setup_idx)?;
        let op = setup.operations.get(op_idx)?;
        let snap = self.snapshot_hashes(project, cad_revision);
        let hash = snap.op_hash(setup_idx, op_idx)?;
        let tp = self.get(&op.id, hash)?;
        Some((hash, tp))
    }

    pub fn insert(
        &mut self,
        op_id: impl Into<String>,
        hash: OperationInputHash,
        toolpath: Arc<GeneratedToolpath>,
    ) {
        let id = op_id.into();
        self.errors.remove(&(id.clone(), hash));
        self.entries
            .retain(|((eid, eh), _)| !(eid == &id && *eh == hash));
        if self.entries.len() >= self.max_entries {
            self.entries.pop_front();
        }
        self.entries.push_back(((id, hash), toolpath));
    }

    pub fn record_error(
        &mut self,
        op_id: impl Into<String>,
        hash: OperationInputHash,
        message: impl Into<String>,
    ) {
        self.errors.insert((op_id.into(), hash), message.into());
    }

    pub fn get_error(&self, op_id: &str, hash: OperationInputHash) -> Option<&str> {
        self.errors
            .get(&(op_id.to_string(), hash))
            .map(String::as_str)
    }

    /// Synchronizes every operation's runtime `Clean` / `Dirty` / `Generating` / `Error` status
    /// against `self` and `in_flight_ops`.
    pub(crate) fn reconcile_project_statuses(
        &self,
        project: &mut ProjectDocument,
        cad_revision: u64,
        in_flight_ops: &HashSet<String>,
    ) {
        let snap = self.snapshot_hashes(project, cad_revision);
        for (s_idx, setup) in project.setups.iter_mut().enumerate() {
            for (o_idx, op) in setup.operations.iter_mut().enumerate() {
                let Some(hash) = snap.op_hash(s_idx, o_idx) else {
                    continue;
                };
                if in_flight_ops.contains(&op.id) {
                    op.runtime_status = OperationStatus::Generating;
                } else if self.get(&op.id, hash).is_some() {
                    op.runtime_status = OperationStatus::Clean;
                } else if let Some(err_msg) = self.errors.get(&(op.id.clone(), hash)) {
                    op.runtime_status = OperationStatus::Error {
                        message: err_msg.clone(),
                    };
                } else if !matches!(op.runtime_status, OperationStatus::NeedsRepick { .. }) {
                    op.runtime_status = OperationStatus::Dirty;
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use chip_cam::{Operation, OperationKind, RestMachiningMode, Setup, WorkOffsetSlot};
    use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

    use super::*;

    #[test]
    fn snapshot_hashes_match_direct_hashes_and_invalidate_on_any_edit() {
        let mut proj = ProjectDocument::new("Carryover Hash Cache Test");
        let mut s0 = Setup::new("setup_0", "Setup 0", WorkOffsetSlot::G54);
        s0.operations
            .push(Operation::new("s0_op1", "Face 0", OperationKind::Facing));

        let mut s1 = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G55);
        s1.carryover_from_setup_id = Some("setup_0".to_string());
        s1.operations.push(Operation::new(
            "s1_op1",
            "Pocket 1",
            OperationKind::Pocket2D,
        ));
        let mut s1_op2 = Operation::new("s1_op2", "Rest 1", OperationKind::Contour2D);
        s1_op2.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec!["s1_op1".to_string()],
        };
        s1.operations.push(s1_op2);

        let mut s2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G56);
        s2.carryover_from_setup_id = Some("setup_1".to_string());
        s2.operations.push(Operation::new(
            "s2_op1",
            "Finish 2",
            OperationKind::Contour2D,
        ));

        proj.setups = vec![s0, s1, s2];

        let mut sk = SketchLayer::new("sk1", "Sketch 1", "setup_0");
        sk.entities.push(SketchEntityEntry {
            id: "c1".to_string(),
            name: "Circle 1".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Circle {
                center_x: chip_math::ParamLength::from_mm(10.0),
                center_y: chip_math::ParamLength::from_mm(0.0),
                center_xy: None,
                diameter: chip_math::ParamLength::from_mm(6.0),
            },
        });
        proj.sketches.push(sk);

        let cache = ToolpathCache::new(64);
        let snap1 = cache.snapshot_hashes(&proj, 7);
        let snap2 = cache.snapshot_hashes(&proj, 7);
        // Unchanged project returns the exact cached Arc without recomputing
        assert!(Arc::ptr_eq(&snap1, &snap2));

        // Every op hash and carryover digest matches direct computation bit-for-bit
        for s_idx in 0..proj.setups.len() {
            assert_eq!(
                snap1.carryover_digest(s_idx),
                Some(compute_setup_carryover_digest(&proj, s_idx, 7))
            );
            for o_idx in 0..proj.setups[s_idx].operations.len() {
                assert_eq!(
                    snap1.op_hash(s_idx, o_idx),
                    compute_operation_input_hash(&proj, s_idx, o_idx, 7)
                );
            }
        }

        // Mutating a sketch coordinate invalidates the snapshot immediately
        if let SketchEntity::Circle { center_x, .. } = &mut proj.sketches[0].entities[0].entity {
            center_x.value_mm = 12.5;
        }
        let snap3 = cache.snapshot_hashes(&proj, 7);
        assert!(!Arc::ptr_eq(&snap1, &snap3));
        assert_ne!(snap1.op_hash(2, 0), snap3.op_hash(2, 0));
        assert_eq!(
            snap3.op_hash(2, 0),
            compute_operation_input_hash(&proj, 2, 0, 7)
        );

        // Changing cad_revision invalidates the snapshot immediately
        let snap4 = cache.snapshot_hashes(&proj, 8);
        assert!(!Arc::ptr_eq(&snap3, &snap4));
        assert_eq!(
            snap4.op_hash(2, 0),
            compute_operation_input_hash(&proj, 2, 0, 8)
        );
    }
}
