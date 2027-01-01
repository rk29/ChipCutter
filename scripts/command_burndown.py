#!/usr/bin/env python3
"""Command Architecture Burndown measurement & freshness verification.

Measures Commands/Queries vs. Direct Non-Command Writes/Calls across all 4
ChipCutter surfaces (`gui`, `cli`, `mcp`, `bdd`) over semantic release tags
(`v0.52.0` onward) and live `HEAD`, matching the exact production-code
stripping (`#[cfg(test)]` & `*tests.rs` exclusion) and escape-hatch counting
semantics of `crates/chip-project/tests/command_encapsulation_guard.rs`.
"""

from __future__ import annotations

import json
import re
import subprocess
from pathlib import Path
from typing import Any

SCHEMA_VERSION = 1
DEFAULT_BASELINE_TAG = "v0.52.0"
SURFACE_ORDER: tuple[str, ...] = ("gui", "cli", "mcp", "bdd")

# Historical releases present on linear main history whose Git tags were
# intentionally kept local-only (never pushed to `origin`). Resolving them by
# commit SHA when they are ancestors of `ref` guarantees identical release
# timelines across local checkouts and tag-stripped / fresh CI clones.
UNTAGGED_RELEASE_COMMITS: dict[str, str] = {
    "v0.60.0": "77c82eec62d784716eafed5406b3c175f27b45b0",
}

SURFACE_CONFIG: dict[str, dict[str, Any]] = {
    "gui": {
        "label": "GUI",
        "crate": "chip-gui",
        "scope": "crates/chip-gui/src/",
        "prefixes": ("crates/chip-gui/src",),
    },
    "cli": {
        "label": "CLI",
        "crate": "chip-cli",
        "scope": "crates/chip-cli/src/",
        "prefixes": ("crates/chip-cli/src",),
    },
    "mcp": {
        "label": "MCP",
        "crate": "chip-mcp",
        "scope": "crates/chip-mcp/src/",
        "prefixes": ("crates/chip-mcp/src",),
    },
    "bdd": {
        "label": "BDD Steps",
        "crate": "chip-bdd",
        "scope": "crates/chip-bdd/src/{steps,driver}/",
        "prefixes": ("crates/chip-bdd/src/steps", "crates/chip-bdd/src/driver"),
    },
}

# Exact 8 `pub(crate)`-locked lifecycle helpers from `command_encapsulation_guard.rs`.
LOCKED_LIFECYCLE_HELPERS: tuple[str, ...] = (
    "add_setup_in_project",
    "duplicate_setup_in_project",
    "move_setup_to_slot_in_project",
    "create_default_operation_in_setup",
    "create_adaptive_2d_operation_in_setup",
    "duplicate_operation_in_setup",
    "delete_operation_in_setup",
    "move_operation_to_slot",
)

RE_SEMVER_TAG = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")

# Pre-Phase-53 direct GUI `ProjectDocument` mutations (`&mut tab.project`, `&mut self.project`,
# or direct field assignments / mutating method calls on `tab.project` / `self.project`).
# Drops cleanly to 0 once `ProjectTab.doc_session: ProjectSession` lands in v0.53.0.
RE_PRE_SESSION_GUI_DIRECT_MUT = re.compile(
    r"&mut\s+(?:self\.)?tab\.project\b"
    r"|&mut\s+self\.project\b"
    r"|\b(?:tab|self)\.project(?:\.[A-Za-z0-9_]+|\[[^\]]+\])*\s*"
    r"(?:=[^=]|\.(?:push|remove|clear|retain|insert|swap|sort|truncate|"
    r"ensure_|mark_|set_|apply_|update_|toggle_|add_|delete_|duplicate_|move_|rename_)\w*\s*\()"
)

# BDD direct `world.project` writes/mutating calls.
RE_BDD_WORLD_PROJECT_MUT = re.compile(
    r"&mut\s+world\.project\b"
    r"|\bworld\.project(?:\.[A-Za-z0-9_]+|\[[^\]]+\])*\s*"
    r"(?:=[^=]|\.(?:push|remove|clear|retain|insert|swap|sort|truncate|"
    r"ensure_|mark_|set_|apply_|update_|toggle_|add_|delete_|duplicate_|move_|rename_)\w*\s*\()"
)

# BDD internal-peeking geometric & simulation bypasses targeted by Phase 54 migration.
RE_BDD_INTERNAL_PEEK = re.compile(
    r"\bworld\.sim_results\b"
    r"|\bfinal_stock\.sample_stock_z\b|\bsample_stock_z\s*\("
    r"|\bfinal_stock\.ray_intersect\b|\bray_intersect\s*\("
    r"|\bworld\.toolpath_cache\.get_for_operation\b"
    r"|\.segments_wcs\b"
    r"|\bworld\.cad_doc\.aabb_mm\b"
    r"|\.resolve_with_sketches\b"
    r"|\.exact_aabb\s*\("
    r"|\bradius_at_z\s*\("
    r"|\bsim_plan\.(?:probe_rays|verify_tabs|rotary_u_zones)\b"
    r"|\bin_process_verify_tabs\b"
)

# Typed BDD driver query calls (e.g. `driver.query_toolpath_inspection(...)`).
RE_BDD_QUERY_CALL = re.compile(r"\.query_[a-z0-9_]+\s*\(")


def parse_semver_tag(tag: str) -> tuple[int, int, int] | None:
    """Parse `vMAJOR.MINOR.PATCH` into a comparable tuple, or None if not semver."""
    m = RE_SEMVER_TAG.match(tag.strip())
    if not m:
        return None
    return (int(m.group(1)), int(m.group(2)), int(m.group(3)))


def is_test_source_file(path: str | Path) -> bool:
    """Match `command_encapsulation_guard.rs::is_test_source_file` exactly."""
    name = Path(path).name
    return name == "tests.rs" or name.endswith("_tests.rs")


def strip_line_comment(line: str) -> str:
    """Strip trailing `//` comments while ignoring `//` inside double-quoted strings.

    Matches `command_encapsulation_guard.rs::strip_line_comment` identically.
    """
    in_str = False
    escaped = False
    i = 0
    n = len(line)
    while i < n:
        ch = line[i]
        if in_str:
            if escaped:
                escaped = False
            elif ch == "\\":
                escaped = True
            elif ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            i += 1
            continue
        if ch == "/" and i + 1 < n and line[i + 1] == "/":
            return line[:i]
        i += 1
    return line


def production_code_lines(source: str) -> list[tuple[int, str]]:
    """Yield `(1_based_line_no, code_without_line_comments)` outside `#[cfg(test)]`.

    Matches `command_encapsulation_guard.rs::production_code_lines` identically.
    """
    out: list[tuple[int, str]] = []
    pending_cfg_test = False
    in_cfg_test = False
    brace_depth = 0

    for idx, raw_line in enumerate(source.splitlines()):
        code = strip_line_comment(raw_line)
        trimmed = code.strip()

        if not in_cfg_test:
            if trimmed.startswith("#[cfg(test)]"):
                pending_cfg_test = True
                continue
            if pending_cfg_test:
                if not trimmed or trimmed.startswith("#["):
                    continue
                if trimmed.startswith("mod ") and trimmed.endswith(";"):
                    pending_cfg_test = False
                    continue
                in_cfg_test = True
                brace_depth = 0
            else:
                out.append((idx + 1, code))
                continue

        if in_cfg_test:
            opens = code.count("{")
            closes = code.count("}")
            brace_depth += opens - closes
            if brace_depth <= 0 and (opens > 0 or closes > 0 or trimmed.endswith(";")):
                in_cfg_test = False
                pending_cfg_test = False

    return out


def _is_ident_char(ch: str) -> bool:
    return ch.isascii() and (ch.isalnum() or ch == "_")


def count_identifier_occurrences(haystack: str, ident: str) -> int:
    """Count exact ASCII identifier occurrences matching `command_encapsulation_guard.rs`."""
    n_len = len(ident)
    h_len = len(haystack)
    if n_len == 0 or n_len > h_len:
        return 0
    count = 0
    start = 0
    while True:
        pos = haystack.find(ident, start)
        if pos == -1:
            break
        before_ok = pos == 0 or not _is_ident_char(haystack[pos - 1])
        after_idx = pos + n_len
        after_ok = after_idx >= h_len or not _is_ident_char(haystack[after_idx])
        if before_ok and after_ok:
            count += 1
        start = pos + n_len
    return count


def compute_command_pct(command_sites: int, direct_sites: int) -> float:
    """Compute `% Command-Routed` rounded to 1 decimal place."""
    total = command_sites + direct_sites
    if total <= 0:
        return 100.0
    return round(100.0 * command_sites / total, 1)


def measure_surface_sources(surface: str, sources: dict[str, str]) -> dict[str, Any]:
    """Measure command/query sites and direct/non-command sites for a single surface."""
    if surface not in SURFACE_CONFIG:
        raise ValueError(f"Unknown surface {surface!r}")

    if surface in ("gui", "cli", "mcp"):
        project_command = 0
        project_query = 0
        legacy_doc_mut = 0
        legacy_doc_and_history_mut = 0
        mut_project_doc = 0
        let_mut_proj = 0
        locked_lifecycle_helpers = 0
        pre_session_direct_mut = 0

        for path in sorted(sources):
            if is_test_source_file(path):
                continue
            for _, code in production_code_lines(sources[path]):
                project_command += code.count("ProjectCommand::")
                project_query += code.count("ProjectQuery::")
                legacy_doc_mut += count_identifier_occurrences(code, "legacy_doc_mut")
                legacy_doc_and_history_mut += count_identifier_occurrences(
                    code, "legacy_doc_and_history_mut"
                )
                mut_project_doc += code.count("&mut ProjectDocument")
                let_mut_proj += code.count("let mut proj")
                for helper in LOCKED_LIFECYCLE_HELPERS:
                    locked_lifecycle_helpers += count_identifier_occurrences(code, helper)
                if surface == "gui" and RE_PRE_SESSION_GUI_DIRECT_MUT.search(code):
                    pre_session_direct_mut += 1

        breakdown: dict[str, int] = {
            "legacy_doc_mut": legacy_doc_mut,
            "legacy_doc_and_history_mut": legacy_doc_and_history_mut,
            "mut_project_doc": mut_project_doc,
            "let_mut_proj": let_mut_proj,
            "locked_lifecycle_helpers": locked_lifecycle_helpers,
        }
        if surface == "gui":
            breakdown["pre_session_direct_mut"] = pre_session_direct_mut

        command_sites = project_command + project_query
        direct_sites = sum(breakdown.values())
        return {
            "command_sites": command_sites,
            "direct_sites": direct_sites,
            "command_pct": compute_command_pct(command_sites, direct_sites),
            "command_breakdown": {
                "project_command": project_command,
                "project_query": project_query,
            },
            "breakdown": breakdown,
        }

    # BDD Steps (`crates/chip-bdd/src/steps/` + `crates/chip-bdd/src/driver/`)
    project_command = 0
    project_query = 0
    p53_execute = 0
    query_calls = 0
    world_project_mut = 0
    internal_peeks = 0
    locked_lifecycle_helpers = 0

    for path in sorted(sources):
        if is_test_source_file(path):
            continue
        for _, code in production_code_lines(sources[path]):
            project_command += code.count("ProjectCommand::")
            project_query += code.count("ProjectQuery::")
            p53_execute += code.count(".p53_execute(") + code.count(".lifecycle_command_execute(")
            query_calls += len(RE_BDD_QUERY_CALL.findall(code))
            for helper in LOCKED_LIFECYCLE_HELPERS:
                locked_lifecycle_helpers += count_identifier_occurrences(code, helper)
            if RE_BDD_WORLD_PROJECT_MUT.search(code):
                world_project_mut += 1
            if RE_BDD_INTERNAL_PEEK.search(code):
                internal_peeks += 1

    breakdown = {
        "world_project_mut": world_project_mut,
        "internal_peeks": internal_peeks,
        "locked_lifecycle_helpers": locked_lifecycle_helpers,
    }
    command_sites = project_command + project_query + p53_execute + query_calls
    direct_sites = sum(breakdown.values())
    return {
        "command_sites": command_sites,
        "direct_sites": direct_sites,
        "command_pct": compute_command_pct(command_sites, direct_sites),
        "command_breakdown": {
            "project_command": project_command,
            "project_query": project_query,
            "p53_execute": p53_execute,
            "query_calls": query_calls,
        },
        "breakdown": breakdown,
    }


def _git_out(args: list[str], repo_dir: Path) -> str:
    return subprocess.check_output(
        ["git", *args],
        cwd=str(repo_dir),
        text=True,
        stderr=subprocess.DEVNULL,
    )


def _classify_surface(rel_path: str) -> str | None:
    norm = rel_path.replace("\\", "/")
    for surface in SURFACE_ORDER:
        for prefix in SURFACE_CONFIG[surface]["prefixes"]:
            if norm.startswith(prefix + "/"):
                return surface
    return None


def read_git_surface_sources(repo_dir: Path, ref: str) -> dict[str, dict[str, str]]:
    """Read all 4 surfaces' production `.rs` sources at `ref` via `ls-tree` + `cat-file --batch`."""
    all_prefixes: list[str] = []
    for surface in SURFACE_ORDER:
        all_prefixes.extend(SURFACE_CONFIG[surface]["prefixes"])

    by_surface: dict[str, dict[str, str]] = {s: {} for s in SURFACE_ORDER}
    try:
        ls_out = _git_out(["ls-tree", "-r", ref, "--", *all_prefixes], repo_dir)
    except subprocess.CalledProcessError:
        return by_surface

    items: list[tuple[str, str, str]] = []
    for line in ls_out.splitlines():
        if "\t" not in line:
            continue
        meta, path = line.split("\t", 1)
        if not path.endswith(".rs") or is_test_source_file(path):
            continue
        surface = _classify_surface(path)
        if surface is None:
            continue
        parts = meta.split()
        if len(parts) < 3:
            continue
        items.append((surface, path, parts[2]))

    if not items:
        return by_surface

    proc = subprocess.Popen(
        ["git", "cat-file", "--batch"],
        cwd=str(repo_dir),
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
    )
    assert proc.stdin is not None and proc.stdout is not None
    try:
        for _, _, sha in items:
            proc.stdin.write((sha + "\n").encode("ascii"))
        proc.stdin.close()

        for surface, path, _ in items:
            header = proc.stdout.readline().decode("utf-8", errors="replace")
            header_parts = header.split()
            if len(header_parts) < 3 or header_parts[1] == "missing":
                continue
            size = int(header_parts[2])
            body = proc.stdout.read(size).decode("utf-8", errors="replace")
            proc.stdout.read(1)  # trailing newline
            by_surface[surface][path] = body
    finally:
        proc.stdout.close()
        proc.wait()

    return by_surface


def read_worktree_surface_sources(repo_dir: Path) -> dict[str, dict[str, str]]:
    """Read all 4 surfaces' production `.rs` sources directly from the live working tree."""
    by_surface: dict[str, dict[str, str]] = {s: {} for s in SURFACE_ORDER}
    for surface in SURFACE_ORDER:
        for prefix in SURFACE_CONFIG[surface]["prefixes"]:
            base_dir = repo_dir / prefix
            if not base_dir.is_dir():
                continue
            for file_path in sorted(base_dir.rglob("*.rs")):
                if not file_path.is_file() or is_test_source_file(file_path):
                    continue
                rel = file_path.relative_to(repo_dir).as_posix()
                by_surface[surface][rel] = file_path.read_text(encoding="utf-8", errors="replace")
    return by_surface


def measure_all_surfaces(by_surface: dict[str, dict[str, str]]) -> tuple[dict[str, Any], dict[str, Any]]:
    """Compute per-surface metrics and combined total from loaded sources."""
    surfaces_out: dict[str, Any] = {}
    total_cmd = 0
    total_direct = 0
    for surface in SURFACE_ORDER:
        metrics = measure_surface_sources(surface, by_surface.get(surface, {}))
        surfaces_out[surface] = metrics
        total_cmd += metrics["command_sites"]
        total_direct += metrics["direct_sites"]
    total_out = {
        "command_sites": total_cmd,
        "direct_sites": total_direct,
        "command_pct": compute_command_pct(total_cmd, total_direct),
    }
    return surfaces_out, total_out


def measure_ref(repo_dir: Path, ref: str) -> tuple[dict[str, Any], dict[str, Any]]:
    """Measure all 4 surfaces at a given Git ref without checking it out."""
    return measure_all_surfaces(read_git_surface_sources(repo_dir, ref))


def measure_worktree(repo_dir: Path) -> tuple[dict[str, Any], dict[str, Any]]:
    """Measure all 4 surfaces from the live working tree."""
    return measure_all_surfaces(read_worktree_surface_sources(repo_dir))


def _is_ancestor(repo_dir: Path, ancestor_ref: str, descendant_ref: str) -> bool:
    """Return True iff `ancestor_ref` exists in `repo_dir` and is an ancestor of `descendant_ref`."""
    probe = subprocess.run(
        ["git", "merge-base", "--is-ancestor", ancestor_ref, descendant_ref],
        cwd=str(repo_dir),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    return probe.returncode == 0


def list_release_refs_since(
    repo_dir: Path,
    baseline_tag: str = DEFAULT_BASELINE_TAG,
    ref: str = "HEAD",
) -> list[tuple[str, str]]:
    """Return ascending `(label, git_ref)` pairs for releases `>= baseline_tag` reachable from `ref`.

    Uses `git tag --merged <ref>` first, then supplements any intentional
    untagged historical release commits in `UNTAGGED_RELEASE_COMMITS` whose
    commit is an ancestor of `ref`.
    """
    min_ver = parse_semver_tag(baseline_tag)
    if min_ver is None:
        raise ValueError(f"Invalid baseline_tag {baseline_tag!r}; expected vMAJOR.MINOR.PATCH")
    tags_raw = _git_out(["tag", "--merged", ref], repo_dir).splitlines()
    matched: list[tuple[tuple[int, int, int], str, str]] = []
    seen_labels: set[str] = set()
    for raw in tags_raw:
        tag = raw.strip()
        parsed = parse_semver_tag(tag)
        if parsed is not None and parsed >= min_ver and tag not in seen_labels:
            matched.append((parsed, tag, tag))
            seen_labels.add(tag)
    for tag, commit_sha in UNTAGGED_RELEASE_COMMITS.items():
        if tag in seen_labels:
            continue
        parsed = parse_semver_tag(tag)
        if parsed is not None and parsed >= min_ver and _is_ancestor(repo_dir, commit_sha, ref):
            matched.append((parsed, tag, commit_sha))
            seen_labels.add(tag)
    matched.sort(key=lambda item: item[0])
    return [(label, git_ref) for _, label, git_ref in matched]


def list_release_tags_since(
    repo_dir: Path,
    baseline_tag: str = DEFAULT_BASELINE_TAG,
    ref: str = "HEAD",
) -> list[str]:
    """Return ascending semver release labels `>= baseline_tag` reachable from `ref`."""
    return [label for label, _ in list_release_refs_since(repo_dir, baseline_tag=baseline_tag, ref=ref)]


def _resolve_commit_info(repo_dir: Path, ref: str) -> tuple[str, str, int]:
    full_sha = _git_out(["rev-parse", f"{ref}^{{commit}}"], repo_dir).strip()
    ts_str = _git_out(["show", "-s", "--format=%ct", full_sha], repo_dir).strip()
    return full_sha, full_sha[:7], int(ts_str)


def build_command_burndown(
    repo_dir: Path,
    ref: str = "HEAD",
    baseline_tag: str = DEFAULT_BASELINE_TAG,
    *,
    scan_working_tree: bool = True,
) -> dict[str, Any]:
    """Build the complete `DATA.command_burndown` payload across releases and live `HEAD`."""
    release_refs = list_release_refs_since(repo_dir, baseline_tag=baseline_tag, ref=ref)
    ref_full_sha, ref_short_sha, ref_ts = _resolve_commit_info(repo_dir, ref)

    points: list[dict[str, Any]] = []
    last_tag_full_sha: str | None = None
    for label, git_ref in release_refs:
        tag_full_sha, tag_short_sha, tag_ts = _resolve_commit_info(repo_dir, git_ref)
        surfaces_out, total_out = measure_ref(repo_dir, git_ref)
        points.append(
            {
                "label": label,
                "tag": label,
                "sha": tag_short_sha,
                "ts": tag_ts,
                "is_release": True,
                "is_head": False,
                "surfaces": surfaces_out,
                "total": total_out,
            }
        )
        last_tag_full_sha = tag_full_sha

    if scan_working_tree and ref == "HEAD":
        live_surfaces, live_total = measure_worktree(repo_dir)
    else:
        live_surfaces, live_total = measure_ref(repo_dir, ref)

    append_head = (
        not points
        or last_tag_full_sha != ref_full_sha
        or live_surfaces != points[-1]["surfaces"]
    )
    if append_head:
        points.append(
            {
                "label": "HEAD (unreleased)",
                "tag": None,
                "sha": ref_short_sha,
                "ts": ref_ts,
                "is_release": False,
                "is_head": True,
                "surfaces": live_surfaces,
                "total": live_total,
            }
        )
    else:
        points[-1]["is_head"] = True

    surface_meta = {
        s: {
            "label": SURFACE_CONFIG[s]["label"],
            "crate": SURFACE_CONFIG[s]["crate"],
            "scope": SURFACE_CONFIG[s]["scope"],
        }
        for s in SURFACE_ORDER
    }

    return {
        "schema_version": SCHEMA_VERSION,
        "baseline_tag": baseline_tag,
        "goal": 0,
        "surfaces": list(SURFACE_ORDER),
        "surface_meta": surface_meta,
        "points": points,
    }


def validate_command_burndown_schema(payload: Any) -> list[str]:
    """Validate structure & internal arithmetic consistency of `DATA.command_burndown`."""
    errors: list[str] = []
    if not isinstance(payload, dict):
        return ["`DATA.command_burndown` must be a JSON object"]
    if payload.get("schema_version") != SCHEMA_VERSION:
        errors.append(
            f"`command_burndown.schema_version` must be {SCHEMA_VERSION}, got {payload.get('schema_version')!r}"
        )
    if payload.get("goal") != 0:
        errors.append(f"`command_burndown.goal` must be 0, got {payload.get('goal')!r}")
    if payload.get("surfaces") != list(SURFACE_ORDER):
        errors.append(
            f"`command_burndown.surfaces` must be {list(SURFACE_ORDER)!r}, got {payload.get('surfaces')!r}"
        )
    points = payload.get("points")
    if not isinstance(points, list) or not points:
        errors.append("`command_burndown.points` must be a non-empty list")
        return errors

    for idx, pt in enumerate(points):
        if not isinstance(pt, dict):
            errors.append(f"`command_burndown.points[{idx}]` must be an object")
            continue
        label = pt.get("label")
        if not isinstance(label, str) or not label:
            errors.append(f"`command_burndown.points[{idx}].label` must be a non-empty string")
        surfs = pt.get("surfaces")
        if not isinstance(surfs, dict):
            errors.append(f"`command_burndown.points[{idx}].surfaces` must be an object")
            continue
        sum_cmd = 0
        sum_dir = 0
        for s in SURFACE_ORDER:
            sm = surfs.get(s)
            if not isinstance(sm, dict):
                errors.append(f"`command_burndown.points[{idx}].surfaces.{s}` missing or non-object")
                continue
            cmd = sm.get("command_sites")
            direct = sm.get("direct_sites")
            pct = sm.get("command_pct")
            bd = sm.get("breakdown")
            if not isinstance(cmd, int) or cmd < 0:
                errors.append(f"`points[{idx}].surfaces.{s}.command_sites` must be a non-negative int")
                continue
            if not isinstance(direct, int) or direct < 0:
                errors.append(f"`points[{idx}].surfaces.{s}.direct_sites` must be a non-negative int")
                continue
            if not isinstance(bd, dict) or any(not isinstance(v, int) or v < 0 for v in bd.values()):
                errors.append(f"`points[{idx}].surfaces.{s}.breakdown` must map keys to non-negative ints")
            elif sum(bd.values()) != direct:
                errors.append(
                    f"`points[{idx}].surfaces.{s}.direct_sites` ({direct}) != sum(breakdown) ({sum(bd.values())})"
                )
            exp_pct = compute_command_pct(cmd, direct)
            if pct != exp_pct:
                errors.append(
                    f"`points[{idx}].surfaces.{s}.command_pct` ({pct}) != expected {exp_pct}"
                )
            sum_cmd += cmd
            sum_dir += direct

        tot = pt.get("total")
        if not isinstance(tot, dict):
            errors.append(f"`command_burndown.points[{idx}].total` must be an object")
        else:
            if tot.get("command_sites") != sum_cmd:
                errors.append(
                    f"`points[{idx}].total.command_sites` ({tot.get('command_sites')}) != {sum_cmd}"
                )
            if tot.get("direct_sites") != sum_dir:
                errors.append(
                    f"`points[{idx}].total.direct_sites` ({tot.get('direct_sites')}) != {sum_dir}"
                )
            exp_tot_pct = compute_command_pct(sum_cmd, sum_dir)
            if tot.get("command_pct") != exp_tot_pct:
                errors.append(
                    f"`points[{idx}].total.command_pct` ({tot.get('command_pct')}) != {exp_tot_pct}"
                )

    return errors


def _is_shallow_repo(repo_dir: Path) -> bool:
    try:
        return _git_out(["rev-parse", "--is-shallow-repository"], repo_dir).strip() == "true"
    except subprocess.CalledProcessError:
        return False


def _compare_point_metrics(
    embedded_pt: dict[str, Any],
    expected_pt: dict[str, Any],
    label: str,
) -> list[str]:
    """Compare per-surface counts and totals between an embedded and live point."""
    violations: list[str] = []
    if embedded_pt.get("surfaces") != expected_pt["surfaces"]:
        for s in SURFACE_ORDER:
            es = (embedded_pt.get("surfaces") or {}).get(s)
            xs = expected_pt["surfaces"][s]
            if es != xs:
                violations.append(
                    f"Stale `command_burndown` metrics at {label!r} surface `{s}`: "
                    f"embedded={es!r}, expected={xs!r} "
                    "(re-run `python3 scripts/update_progression.py --update-html`)"
                )
    if embedded_pt.get("total") != expected_pt["total"]:
        violations.append(
            f"Stale `command_burndown` total at {label!r}: "
            f"embedded={embedded_pt.get('total')!r}, expected={expected_pt['total']!r}"
        )
    return violations


def _compare_point_pair(
    ep: dict[str, Any],
    xp: dict[str, Any],
    *,
    allow_head_flag_diff: bool = False,
) -> list[str]:
    """Compare metadata and metrics for a matched `(embedded, expected)` timeline point."""
    violations: list[str] = []
    lbl = xp["label"]
    if ep.get("tag") != xp["tag"]:
        violations.append(
            f"Point {lbl!r} tag mismatch: embedded={ep.get('tag')!r}, expected={xp['tag']!r}"
        )
    if ep.get("is_release") != xp["is_release"]:
        violations.append(f"Point {lbl!r} is_release mismatch")
    if not allow_head_flag_diff and ep.get("is_head") != xp["is_head"]:
        violations.append(f"Point {lbl!r} is_head mismatch")
    # Release tags are immutable, so check exact commit SHA on tagged releases.
    # For the live `HEAD (unreleased)` point, commit SHA naturally advances when
    # docs/progression.html itself is committed, so verify exact metric counts instead.
    if xp["is_release"] and ep.get("sha") != xp["sha"]:
        violations.append(
            f"Point {lbl!r} sha mismatch: embedded={ep.get('sha')!r}, expected={xp['sha']!r}"
        )
    violations.extend(_compare_point_metrics(ep, xp, lbl))
    return violations


def check_command_burndown_freshness(
    repo_dir: Path,
    html_path: Path,
    *,
    ref: str = "HEAD",
    baseline_tag: str = DEFAULT_BASELINE_TAG,
    scan_working_tree: bool = True,
) -> list[str]:
    """Verify `docs/progression.html` embeds fresh, exact `DATA.command_burndown` matching live repo."""
    violations: list[str] = []
    if not html_path.is_file():
        return [f"Progression HTML not found at {html_path}"]

    html_text = html_path.read_text(encoding="utf-8")
    static_html = re.sub(r"^const DATA = \{.*\};$", "", html_text, count=1, flags=re.M)
    for token in (
        'id="command-burndown-panel"',
        'id="command-burndown-canvas"',
        'id="command-burndown-table"',
        "renderCommandBurndown",
    ):
        if token not in static_html:
            violations.append(f"Missing required burndown UI token `{token}` in {html_path.name}")

    m = re.search(r"^const DATA = (\{.*\});$", html_text, re.M)
    if not m:
        violations.append("Missing `const DATA = {...};` JSON block in progression HTML")
        return violations
    try:
        data = json.loads(m.group(1))
    except json.JSONDecodeError as exc:
        violations.append(f"Invalid `const DATA` JSON in progression HTML: {exc}")
        return violations

    embedded = data.get("command_burndown")
    schema_errors = validate_command_burndown_schema(embedded)
    if schema_errors:
        violations.extend(schema_errors)
        return violations

    assert isinstance(embedded, dict)
    expected = build_command_burndown(
        repo_dir,
        ref=ref,
        baseline_tag=baseline_tag,
        scan_working_tree=scan_working_tree,
    )

    if embedded.get("baseline_tag") != expected["baseline_tag"]:
        violations.append(
            f"Stale `command_burndown.baseline_tag`: embedded={embedded.get('baseline_tag')!r}, "
            f"expected={expected['baseline_tag']!r}"
        )

    emb_pts: list[dict[str, Any]] = embedded["points"]
    exp_pts: list[dict[str, Any]] = expected["points"]

    emb_labels = [p.get("label") for p in emb_pts]
    exp_labels = [p.get("label") for p in exp_pts]
    emb_has_releases = any(bool(p.get("is_release")) for p in emb_pts)
    exp_has_releases = any(bool(p.get("is_release")) for p in exp_pts)

    # Case 1: Exact timeline match.
    if emb_labels == exp_labels:
        for ep, xp in zip(emb_pts, exp_pts):
            violations.extend(_compare_point_pair(ep, xp))
        return violations

    # Case 2: `HEAD` is ahead of the latest embedded release tag (so live `expected`
    # appends `HEAD (unreleased)` after the exact same release-tag list).
    # Verify all embedded release points, and compare live HEAD counts against the
    # latest embedded release point: non-code commits (e.g. `.gitignore`, docs) with
    # identical counts pass cleanly, while any code drift or tampered HTML fails with
    # the exact surface drift message.
    if (
        len(exp_pts) == len(emb_pts) + 1
        and exp_pts[-1].get("label") == "HEAD (unreleased)"
        and exp_pts[-1].get("is_head")
        and not exp_pts[-1].get("is_release")
        and exp_labels[:-1] == emb_labels
        and bool(emb_pts[-1].get("is_release"))
    ):
        for idx, (ep, xp) in enumerate(zip(emb_pts, exp_pts[:-1])):
            violations.extend(
                _compare_point_pair(
                    ep,
                    xp,
                    allow_head_flag_diff=(idx == len(emb_pts) - 1),
                )
            )
        live_head = exp_pts[-1]
        latest_tag = exp_pts[-2]
        if (
            live_head["surfaces"] != latest_tag["surfaces"]
            or live_head["total"] != latest_tag["total"]
        ):
            violations.extend(_compare_point_metrics(emb_pts[-1], live_head, live_head["label"]))
        return violations

    # Case 3a: Shallow clone (or tagless checkout) where `list_release_refs_since`
    # returned no historical releases even though embedded HTML has release points.
    # Still validate live HEAD surface counts against `emb_pts[-1]`.
    if (
        not exp_has_releases
        and emb_has_releases
        and len(exp_pts) == 1
        and exp_pts[0].get("is_head")
    ):
        violations.extend(_compare_point_metrics(emb_pts[-1], exp_pts[0], exp_pts[0]["label"]))
        return violations

    # Case 3b: Shallow clone that has only a trailing subset of release tags locally.
    if _is_shallow_repo(repo_dir) and emb_has_releases:
        if len(exp_labels) < len(emb_labels) and emb_labels[-len(exp_labels) :] == exp_labels:
            for ep, xp in zip(emb_pts[-len(exp_pts) :], exp_pts):
                violations.extend(_compare_point_pair(ep, xp))
            return violations
        if (
            len(exp_pts) >= 2
            and exp_pts[-1].get("label") == "HEAD (unreleased)"
            and exp_pts[-1].get("is_head")
            and not exp_pts[-1].get("is_release")
            and len(exp_labels) - 1 < len(emb_labels)
            and emb_labels[-(len(exp_labels) - 1) :] == exp_labels[:-1]
            and bool(emb_pts[-1].get("is_release"))
        ):
            matched_emb = emb_pts[-(len(exp_pts) - 1) :]
            matched_exp = exp_pts[:-1]
            for idx, (ep, xp) in enumerate(zip(matched_emb, matched_exp)):
                violations.extend(
                    _compare_point_pair(
                        ep,
                        xp,
                        allow_head_flag_diff=(idx == len(matched_emb) - 1),
                    )
                )
            live_head = exp_pts[-1]
            latest_tag = exp_pts[-2]
            if (
                live_head["surfaces"] != latest_tag["surfaces"]
                or live_head["total"] != latest_tag["total"]
            ):
                violations.extend(_compare_point_metrics(emb_pts[-1], live_head, live_head["label"]))
            return violations

    violations.append(
        f"Stale `command_burndown.points` timeline: embedded={emb_labels!r}, expected={exp_labels!r} "
        "(re-run `python3 scripts/update_progression.py --update-html`)"
    )
    return violations


def format_command_burndown_summary_lines(burndown: dict[str, Any]) -> list[str]:
    """Return human-readable CLI summary lines for `command_burndown`."""
    points = burndown.get("points") or []
    if not points:
        return ["  (no burndown points)"]
    first = points[0]
    latest = points[-1]
    lines = [
        f"  Timeline: {first['label']} -> {latest['label']} ({len(points)} snapshots · goal=0 direct writes/calls)"
    ]
    for s in SURFACE_ORDER:
        meta = (burndown.get("surface_meta") or {}).get(s, {})
        lbl = meta.get("label", s.upper())
        f_m = first["surfaces"][s]
        l_m = latest["surfaces"][s]
        d_dir = l_m["direct_sites"] - f_m["direct_sites"]
        lines.append(
            f"    - {lbl:9s} direct={l_m['direct_sites']:4d} ({d_dir:+4d} vs {first['label']})  "
            f"cmd={l_m['command_sites']:4d}  cmd_routed={l_m['command_pct']:5.1f}%"
        )
    f_t = first["total"]
    l_t = latest["total"]
    d_tot = l_t["direct_sites"] - f_t["direct_sites"]
    lines.append(
        f"    - {'Total':9s} direct={l_t['direct_sites']:4d} ({d_tot:+4d} vs {first['label']})  "
        f"cmd={l_t['command_sites']:4d}  cmd_routed={l_t['command_pct']:5.1f}%"
    )
    return lines


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description="Compute ChipCutter Command Architecture Burndown.")
    parser.add_argument("--repo", default=".", help="Path to git repository (default: .)")
    parser.add_argument("--ref", default="HEAD", help="Git ref (default: HEAD)")
    parser.add_argument("--baseline-tag", default=DEFAULT_BASELINE_TAG, help="Baseline semver tag")
    parser.add_argument("--json", action="store_true", help="Emit JSON payload to stdout")
    args = parser.parse_args()

    payload = build_command_burndown(
        Path(args.repo).resolve(),
        ref=args.ref,
        baseline_tag=args.baseline_tag,
        scan_working_tree=(args.ref == "HEAD"),
    )
    if args.json:
        print(json.dumps(payload, indent=2))
    else:
        print("\n".join(format_command_burndown_summary_lines(payload)))
