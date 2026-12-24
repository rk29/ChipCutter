//! Deterministic seeded domain parameter generator (`GenCtx`, per the behavior testing rules).
//!
//! Uses a zero-dependency SplitMix64 PRNG seeded from FNV-1a(`scenario_id`), a configurable
//! base seed (`CHIP_BDD_SEED`), and iteration index (`CHIP_BDD_SEEDS`). Every generated value
//! is recorded into an audit log for instant failure reproduction.

use std::fmt::Write as _;

/// Default base seed when `CHIP_BDD_SEED` is unset.
pub const DEFAULT_BASE_SEED: u64 = 0xC41B_DD00_2026_0001;

/// Computes deterministic 64-bit FNV-1a hash of `text`.
#[must_use]
pub fn fnv1a_64(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Parses a `--seed` / `CHIP_BDD_SEED` unsigned 64-bit base seed.
pub fn parse_seed_str(raw: &str) -> Result<u64, String> {
    let trimmed = raw.trim();
    trimmed.parse::<u64>().map_err(|_| {
        format!("invalid seed value `{trimmed}` (expected an unsigned 64-bit integer)")
    })
}

/// Parses a positive integer `--seeds` / `CHIP_BDD_SEEDS` iteration count (`>= 1`).
pub fn parse_seeds_str(raw: &str) -> Result<usize, String> {
    let trimmed = raw.trim();
    match trimmed.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n),
        Ok(_) => Err("invalid seeds value `0` (must be an integer >= 1)".to_string()),
        Err(_) => Err(format!(
            "invalid seeds value `{trimmed}` (expected a positive integer >= 1)"
        )),
    }
}

/// Parses a non-negative integer `--seed-offset` / `CHIP_BDD_SEED_OFFSET` starting iteration index.
pub fn parse_seed_offset_str(raw: &str) -> Result<usize, String> {
    let trimmed = raw.trim();
    trimmed.parse::<usize>().map_err(|_| {
        format!("invalid seed-offset value `{trimmed}` (expected a non-negative integer >= 0)")
    })
}

/// Reads optional `CHIP_BDD_SEED=<u64>` from environment, falling back to [`DEFAULT_BASE_SEED`].
#[must_use]
pub fn configured_base_seed() -> u64 {
    std::env::var("CHIP_BDD_SEED")
        .ok()
        .and_then(|raw| parse_seed_str(&raw).ok())
        .unwrap_or(DEFAULT_BASE_SEED)
}

/// Reads optional `CHIP_BDD_SEEDS=<usize>` from environment (default `1`, minimum `1`).
#[must_use]
pub fn configured_seed_iterations() -> usize {
    std::env::var("CHIP_BDD_SEEDS")
        .ok()
        .and_then(|raw| parse_seeds_str(&raw).ok())
        .unwrap_or(1)
}

/// Reads optional `CHIP_BDD_SEED_OFFSET=<usize>` from environment (default `0`).
#[must_use]
pub fn configured_seed_offset() -> usize {
    std::env::var("CHIP_BDD_SEED_OFFSET")
        .ok()
        .and_then(|raw| parse_seed_offset_str(&raw).ok())
        .unwrap_or(0)
}

/// Deterministic SplitMix64 PRNG with recorded parameter audit log.
#[derive(Debug, Clone)]
pub struct GenCtx {
    initial_seed: u64,
    state: u64,
    recorded_params: Vec<(String, String)>,
}

impl GenCtx {
    /// Creates a generator directly from a 64-bit seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            initial_seed: seed,
            state: seed,
            recorded_params: Vec::new(),
        }
    }

    /// Creates a deterministic scenario-scoped generator from `(scenario_id, base_seed, iteration)`.
    #[must_use]
    pub fn for_scenario(scenario_id: &str, base_seed: u64, iteration: usize) -> Self {
        let iter_mix = (iteration as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let seed = fnv1a_64(scenario_id) ^ base_seed ^ iter_mix;
        Self::new(seed)
    }

    /// Creates a deterministic `Given`-prefix generator keyed by the canonical prefix root hash,
    /// `base_seed`, and `iteration` so scenarios sharing a `Given` prefix draw identical setup
    /// values and can safely share cached [`crate::prefix_cache::PrefixSnapshot`]s.
    #[must_use]
    pub fn for_prefix(prefix_root_hash: u64, base_seed: u64, iteration: usize) -> Self {
        let iter_mix = (iteration as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let seed = prefix_root_hash ^ base_seed ^ iter_mix ^ 0x5052_4546_4958_5F31;
        Self::new(seed)
    }

    /// Re-seeds the PRNG state for a scenario's `When`/`Then` tail from
    /// `(scenario_id, base_seed, iteration)` while preserving all recorded `Given` parameters in
    /// the audit table. Returns the new scenario tail seed.
    pub fn reseed_for_scenario_tail(
        &mut self,
        scenario_id: &str,
        base_seed: u64,
        iteration: usize,
    ) -> u64 {
        let iter_mix = (iteration as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let seed = fnv1a_64(scenario_id) ^ base_seed ^ iter_mix;
        self.initial_seed = seed;
        self.state = seed;
        seed
    }

    /// Returns the exact 64-bit seed used to initialize this generator.
    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.initial_seed
    }

    /// Advances SplitMix64 by one step and returns a uniformly distributed `u64`.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a uniform floating-point number in `[0.0, 1.0)`.
    pub fn unit_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11; // 53 bits of mantissa precision
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    /// Generates an `f64` in `[lo, hi]` and records it under `name`.
    pub fn f64_range(&mut self, name: &str, lo: f64, hi: f64) -> f64 {
        let (a, b) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let val = a + self.unit_f64() * (b - a);
        self.record_param(name, format!("{val:.4}"));
        val
    }

    /// Generates a quantized `f64` in `[lo, hi]` aligned to `step` and records it under `name`.
    pub fn f64_step(&mut self, name: &str, lo: f64, hi: f64, step: f64) -> f64 {
        let (a, b) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let val = if step > 0.0 && b > a {
            let steps = ((b - a) / step).floor() as u64;
            let idx = if steps == 0 {
                0
            } else {
                self.next_u64() % (steps + 1)
            };
            (a + (idx as f64) * step).clamp(a, b)
        } else {
            a
        };
        self.record_param(name, format!("{val:.4}"));
        val
    }

    /// Generates an inclusive `usize` in `[lo, hi_inclusive]` and records it under `name`.
    pub fn usize_range(&mut self, name: &str, lo: usize, hi_inclusive: usize) -> usize {
        let (a, b) = if lo <= hi_inclusive {
            (lo, hi_inclusive)
        } else {
            (hi_inclusive, lo)
        };
        let span = (b - a) as u64;
        let val = if span == u64::MAX {
            self.next_u64() as usize
        } else {
            a + (self.next_u64() % (span + 1)) as usize
        };
        self.record_param(name, val.to_string());
        val
    }

    /// Generates an inclusive `u32` in `[lo, hi_inclusive]` and records it under `name`.
    pub fn u32_range(&mut self, name: &str, lo: u32, hi_inclusive: u32) -> u32 {
        let (a, b) = if lo <= hi_inclusive {
            (lo, hi_inclusive)
        } else {
            (hi_inclusive, lo)
        };
        let span = u64::from(b - a);
        let val = a + (self.next_u64() % (span + 1)) as u32;
        self.record_param(name, val.to_string());
        val
    }

    /// Generates an inclusive `i64` in `[lo, hi_inclusive]` and records it under `name`.
    pub fn i64_range(&mut self, name: &str, lo: i64, hi_inclusive: i64) -> i64 {
        let (a, b) = if lo <= hi_inclusive {
            (lo, hi_inclusive)
        } else {
            (hi_inclusive, lo)
        };
        let span = b.abs_diff(a);
        let val = if span == u64::MAX {
            self.next_u64() as i64
        } else {
            let offset = self.next_u64() % (span + 1);
            a.wrapping_add_unsigned(offset)
        };
        self.record_param(name, val.to_string());
        val
    }

    /// Generates a boolean choice and records it under `name`.
    pub fn bool_choice(&mut self, name: &str) -> bool {
        let val = (self.next_u64() & 1) == 1;
        self.record_param(name, val.to_string());
        val
    }

    /// Picks one element from `items` and records its debug formatting under `name`.
    pub fn pick<'a, T: std::fmt::Debug>(&mut self, name: &str, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            return None;
        }
        let idx = (self.next_u64() as usize) % items.len();
        let chosen = items.get(idx)?;
        self.record_param(name, format!("{chosen:?}"));
        Some(chosen)
    }

    /// Appends an arbitrary derived parameter to the audit log.
    pub fn record_param(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.recorded_params.push((name.into(), value.into()));
    }

    /// Returns all generated and recorded parameters in generation order.
    #[must_use]
    pub fn recorded_params(&self) -> &[(String, String)] {
        &self.recorded_params
    }

    /// Formats the recorded parameter table for failure diagnostics.
    #[must_use]
    pub fn format_param_table(&self) -> String {
        if self.recorded_params.is_empty() {
            return "  (no generated parameters recorded)\n".to_string();
        }
        let mut out = String::new();
        for (k, v) in &self.recorded_params {
            let _ = writeln!(out, "  {k} = {v}");
        }
        out
    }
}
