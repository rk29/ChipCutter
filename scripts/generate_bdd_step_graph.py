#!/usr/bin/env python3
"""Deterministic interactive BDD step-graph explorer generator for ChipCutter.

Consumes the canonical compiled scenario catalog emitted by `bdd-report --catalog-json`
(or an explicit `--catalog-file <path>` snapshot) per `specs/14-bdd-step-graph.md`,
verifies exact prefix-trie scenario conservation and distinct-scenario reuse invariants
across both Exact mode and Canonical-Template Grouped mode, and emits a 100%
self-contained interactive HTML explorer (`docs/bdd-step-graph.html`) with direct
scenario deep-linking (`#scenario=<id>` / `?scenario=<id>`).

Zero external dependencies (Python 3 standard library only).
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass, field
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib
from typing import Any, Mapping, Sequence
from urllib.parse import quote, urlsplit


CATALOG_SCHEMA_VERSION = 2
GRAPH_PAYLOAD_VERSION = 3
DEFAULT_GITHUB_REPO = "https://github.com/rk29/ChipCutter"
DEFAULT_GIT_REF = "main"

KIND_TO_INT: dict[str, int] = {"given": 0, "when": 1, "then": 2}
INT_TO_KIND: tuple[str, ...] = ("given", "when", "then")

MODE_TO_INT: dict[str, int] = {"active": 0, "ignored": 1, "disabled": 2}
INT_TO_MODE: tuple[str, ...] = ("active", "ignored", "disabled")

_SCRIPT_TAG_OPEN_RE = re.compile(r"<(script)", re.IGNORECASE)
_UNSAFE_URL_CHARS = frozenset("'\"<>`\\")
_GIT_REF_RE = re.compile(r"^[A-Za-z0-9._/@+-]+$")


class CatalogLoadError(ValueError):
    """Raised when a `bdd-report --catalog-json` payload is invalid or incomplete."""


@dataclass(frozen=True)
class StepRecord:
    """A single resolved Gherkin step with phase, exact text, Rust template, and source location."""

    kind: str
    text: str
    template: str
    source_file: str | None = None
    source_line: int | None = None


@dataclass(frozen=True)
class ScenarioRecord:
    """A fully expanded executable scenario from `chip_bdd::ALL_SCENARIOS`."""

    scenario_id: str
    file_path: str
    rel_path: str
    domain: str
    feature_name: str
    scenario_name: str
    execution_mode: str
    tags: tuple[str, ...]
    steps: tuple[StepRecord, ...]
    scenario_line: int = 1
    outline_name: str | None = None
    example_row: int | None = None


@dataclass
class TrieNode:
    """Prefix-tree node for a `(kind, label)` step sequence."""

    kind: str
    text: str
    count: int = 0
    terminal_scenarios: list[ScenarioRecord] = field(default_factory=list)
    children: dict[tuple[str, str], TrieNode] = field(default_factory=dict)

    def sorted_children(self) -> list[TrieNode]:
        return sorted(
            self.children.values(),
            key=lambda n: (-n.count, KIND_TO_INT.get(n.kind, 9), n.text),
        )


# ---------------------------------------------------------------------------
# Deterministic GitHub Repository & Source Blob URL Resolution
# ---------------------------------------------------------------------------


def _has_unsafe_url_chars(value: str) -> bool:
    for ch in value:
        if ch.isspace() or ord(ch) < 0x20 or ord(ch) == 0x7F or ch in _UNSAFE_URL_CHARS:
            return True
    return False


def normalize_and_validate_github_repo(url: str) -> str:
    """Validate and normalize an outbound GitHub repository URL (`https://` or `http://`)."""
    if not isinstance(url, str) or not url:
        raise ValueError("GitHub repository URL must be a non-empty string")
    if _has_unsafe_url_chars(url):
        raise ValueError(
            f"GitHub repository URL contains unsafe or whitespace characters: {url!r}"
        )

    parsed = urlsplit(url)
    scheme = parsed.scheme.lower()
    if scheme not in ("https", "http"):
        raise ValueError(
            f"GitHub repository URL must use https:// or http:// scheme, got {url!r}"
        )
    if not parsed.netloc:
        raise ValueError(f"GitHub repository URL is missing host: {url!r}")
    if parsed.query or parsed.fragment:
        raise ValueError(
            f"GitHub repository URL must not include query or fragment: {url!r}"
        )

    path = parsed.path.rstrip("/")
    if path.endswith(".git"):
        path = path[:-4].rstrip("/")
    if not path or path == "/":
        raise ValueError(
            f"GitHub repository URL must include owner/repo path: {url!r}"
        )
    if ".." in path.split("/"):
        raise ValueError(
            f"GitHub repository URL path must not contain '..': {url!r}"
        )

    return f"{scheme}://{parsed.netloc}{path}"


def validate_git_ref(git_ref: str) -> str:
    """Validate a git branch, tag, or commit ref embedded in GitHub blob URLs."""
    if not isinstance(git_ref, str) or not git_ref:
        raise ValueError("git ref must be a non-empty string")
    if _has_unsafe_url_chars(git_ref):
        raise ValueError(f"git ref contains unsafe or whitespace characters: {git_ref!r}")
    if (
        not _GIT_REF_RE.fullmatch(git_ref)
        or ".." in git_ref
        or git_ref.startswith("/")
        or git_ref.endswith("/")
    ):
        raise ValueError(f"Invalid git ref for GitHub blob URL: {git_ref!r}")
    return git_ref


def resolve_default_github_repo(repo_root: Path) -> str:
    """Resolve the canonical GitHub repository URL from workspace `Cargo.toml`.

    Never inspects local `git remote` URLs so `--check` remains 100% deterministic across
    local mirrors, forks, and CI clones.
    """
    cargo_toml = repo_root / "Cargo.toml"
    if cargo_toml.is_file():
        try:
            doc = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError):
            doc = {}
        ws_pkg = doc.get("workspace", {}).get("package", {})
        if isinstance(ws_pkg, Mapping):
            raw_repo = ws_pkg.get("repository")
            if isinstance(raw_repo, str) and raw_repo.strip():
                try:
                    return normalize_and_validate_github_repo(raw_repo.strip())
                except ValueError:
                    pass
    return DEFAULT_GITHUB_REPO


def build_repo_blob_base(
    github_repo: str = DEFAULT_GITHUB_REPO,
    git_ref: str = DEFAULT_GIT_REF,
) -> str:
    """Build `<normalized_repo>/blob/<encoded_ref>` deterministically."""
    repo_url = normalize_and_validate_github_repo(github_repo)
    ref = validate_git_ref(git_ref)
    return f"{repo_url}/blob/{quote(ref, safe='/@._+-')}"


def _validate_rel_posix_path(raw_path: str, *, field_name: str, context: str) -> str:
    if not isinstance(raw_path, str) or not raw_path or raw_path.strip() != raw_path:
        raise CatalogLoadError(
            f"{context} has missing/invalid `{field_name}`: {raw_path!r}"
        )
    if "\\" in raw_path or raw_path.startswith("/"):
        raise CatalogLoadError(
            f"{context} `{field_name}` must be a relative POSIX path: {raw_path!r}"
        )
    if any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in raw_path):
        raise CatalogLoadError(
            f"{context} `{field_name}` contains control characters: {raw_path!r}"
        )
    segments = raw_path.split("/")
    if any(seg in ("", ".", "..") for seg in segments):
        raise CatalogLoadError(
            f"{context} `{field_name}` contains disallowed path segment: {raw_path!r}"
        )
    if ":" in segments[0]:
        raise CatalogLoadError(
            f"{context} `{field_name}` must not start with a drive/scheme prefix: {raw_path!r}"
        )
    return raw_path


def build_github_source_url(
    repo_blob_base: str,
    rel_posix_path: str,
    line: int | None = None,
) -> str:
    """Construct a safely encoded GitHub blob URL with optional `#L<line>` anchor."""
    clean_path = _validate_rel_posix_path(
        rel_posix_path, field_name="path", context="GitHub source URL"
    )
    encoded_path = quote(clean_path, safe="/")
    url = f"{repo_blob_base.rstrip('/')}/{encoded_path}"
    if line is not None:
        if isinstance(line, bool) or not isinstance(line, int) or line < 1:
            raise ValueError(f"Line number must be a positive integer, got {line!r}")
        url = f"{url}#L{line}"
    return url


# ---------------------------------------------------------------------------
# Canonical Rust Catalog Loading (`bdd-report --catalog-json`)
# ---------------------------------------------------------------------------


def _normalize_rel_path(file_path: str) -> str:
    posix = file_path.replace("\\", "/").lstrip("./")
    if posix.startswith("behavior/"):
        return posix[len("behavior/") :]
    return posix


def _extract_domain(rel_path: str) -> str:
    parts = [p for p in rel_path.split("/") if p]
    if len(parts) >= 2:
        return parts[0]
    return "root"


def _normalize_tag(raw_tag: str) -> str:
    t = raw_tag.strip()
    if not t.startswith("@"):
        return "@" + t
    return t


def _dedupe_tags_preserve_order(tags: Sequence[str]) -> tuple[str, ...]:
    seen: set[str] = set()
    out: list[str] = []
    for raw in tags:
        if not isinstance(raw, str):
            raise CatalogLoadError(f"Scenario tag must be a string, got {type(raw).__name__}")
        stripped = raw.strip()
        if not stripped:
            continue
        t = _normalize_tag(stripped)
        if t not in seen:
            seen.add(t)
            out.append(t)
    return tuple(out)


def parse_catalog_data(raw: Any) -> list[ScenarioRecord]:
    """Validate and parse a `bdd-report --catalog-json` document into `ScenarioRecord`s."""
    if not isinstance(raw, Mapping):
        raise CatalogLoadError("Catalog JSON root must be an object")

    schema_version = raw.get("schema_version")
    if schema_version != CATALOG_SCHEMA_VERSION:
        raise CatalogLoadError(
            f"Unsupported catalog schema_version {schema_version!r} (expected {CATALOG_SCHEMA_VERSION})"
        )

    raw_scenarios = raw.get("scenarios")
    if not isinstance(raw_scenarios, list):
        raise CatalogLoadError("Catalog JSON `scenarios` field must be a list")

    scenarios: list[ScenarioRecord] = []
    for idx, entry in enumerate(raw_scenarios):
        if not isinstance(entry, Mapping):
            raise CatalogLoadError(f"Scenario entry #{idx} must be an object")

        sc_id = entry.get("id")
        file_path = entry.get("file_path")
        scenario_line = entry.get("scenario_line")
        feature_name = entry.get("feature_name")
        scenario_name = entry.get("scenario_name")
        mode = entry.get("execution_mode")
        raw_tags = entry.get("tags")
        raw_steps = entry.get("steps")
        outline_name = entry.get("outline_name")
        example_row = entry.get("example_row")

        if not isinstance(sc_id, str) or not sc_id.strip():
            raise CatalogLoadError(f"Scenario #{idx} has missing/empty `id`")
        if not isinstance(file_path, str) or not file_path.strip():
            raise CatalogLoadError(f"Scenario `{sc_id}` has missing/empty `file_path`")
        if (
            isinstance(scenario_line, bool)
            or not isinstance(scenario_line, int)
            or scenario_line < 1
        ):
            raise CatalogLoadError(
                f"Scenario `{sc_id}` `scenario_line` must be a positive integer, got {scenario_line!r}"
            )
        if not isinstance(feature_name, str) or not feature_name.strip():
            raise CatalogLoadError(f"Scenario `{sc_id}` has missing/empty `feature_name`")
        if not isinstance(scenario_name, str) or not scenario_name.strip():
            raise CatalogLoadError(f"Scenario `{sc_id}` has missing/empty `scenario_name`")
        if not isinstance(mode, str) or mode not in MODE_TO_INT:
            raise CatalogLoadError(
                f"Scenario `{sc_id}` has invalid `execution_mode`: {mode!r}"
            )
        if not isinstance(raw_tags, list):
            raise CatalogLoadError(f"Scenario `{sc_id}` `tags` must be a list")
        if not isinstance(raw_steps, list):
            raise CatalogLoadError(f"Scenario `{sc_id}` `steps` must be a list")
        if outline_name is not None and not isinstance(outline_name, str):
            raise CatalogLoadError(f"Scenario `{sc_id}` `outline_name` must be a string or null")
        if example_row is not None and (
            isinstance(example_row, bool) or not isinstance(example_row, int) or example_row < 1
        ):
            raise CatalogLoadError(
                f"Scenario `{sc_id}` `example_row` must be a positive integer or null"
            )

        file_posix = _validate_rel_posix_path(
            file_path.replace("\\", "/"),
            field_name="file_path",
            context=f"Scenario `{sc_id}`",
        )

        steps: list[StepRecord] = []
        for s_idx, raw_step in enumerate(raw_steps):
            if not isinstance(raw_step, Mapping):
                raise CatalogLoadError(
                    f"Scenario `{sc_id}` step #{s_idx} must be an object"
                )
            raw_kind = raw_step.get("kind")
            raw_text = raw_step.get("text")
            raw_template = raw_step.get("template")
            raw_source_file = raw_step.get("source_file")
            raw_source_line = raw_step.get("source_line")
            if not isinstance(raw_kind, str):
                raise CatalogLoadError(
                    f"Scenario `{sc_id}` step #{s_idx} has non-string `kind`"
                )
            kind = raw_kind.strip().lower()
            if kind not in KIND_TO_INT:
                raise CatalogLoadError(
                    f"Scenario `{sc_id}` step #{s_idx} has invalid `kind`: {raw_kind!r}"
                )
            if not isinstance(raw_text, str) or not raw_text.strip():
                raise CatalogLoadError(
                    f"Scenario `{sc_id}` step #{s_idx} has missing/empty `text`"
                )
            if raw_template is None:
                template = raw_text.strip()
            elif isinstance(raw_template, str) and raw_template.strip():
                template = raw_template.strip()
            else:
                raise CatalogLoadError(
                    f"Scenario `{sc_id}` step #{s_idx} has invalid `template`: {raw_template!r}"
                )

            if raw_source_file is None:
                if raw_source_line is not None:
                    raise CatalogLoadError(
                        f"Scenario `{sc_id}` step #{s_idx} has `source_line` ({raw_source_line!r}) without `source_file`"
                    )
                source_file: str | None = None
                source_line: int | None = None
            else:
                source_file = _validate_rel_posix_path(
                    raw_source_file,
                    field_name="source_file",
                    context=f"Scenario `{sc_id}` step #{s_idx}",
                )
                if (
                    isinstance(raw_source_line, bool)
                    or not isinstance(raw_source_line, int)
                    or raw_source_line < 1
                ):
                    raise CatalogLoadError(
                        f"Scenario `{sc_id}` step #{s_idx} has invalid `source_line` for `{source_file}`: {raw_source_line!r}"
                    )
                source_line = raw_source_line

            steps.append(
                StepRecord(
                    kind=kind,
                    text=raw_text.strip(),
                    template=template,
                    source_file=source_file,
                    source_line=source_line,
                )
            )

        rel_path = _normalize_rel_path(file_posix)
        domain = _extract_domain(rel_path)
        tags = _dedupe_tags_preserve_order(raw_tags)

        scenarios.append(
            ScenarioRecord(
                scenario_id=sc_id,
                file_path=file_posix,
                rel_path=rel_path,
                domain=domain,
                feature_name=feature_name,
                scenario_name=scenario_name,
                execution_mode=mode,
                tags=tags,
                steps=tuple(steps),
                scenario_line=scenario_line,
                outline_name=outline_name,
                example_row=example_row,
            )
        )

    return scenarios


def load_catalog_from_file(catalog_file: Path) -> list[ScenarioRecord]:
    """Load and validate a catalog JSON file exported by `bdd-report --catalog-json`."""
    try:
        raw = json.loads(catalog_file.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise CatalogLoadError(f"Failed to read/parse catalog file {catalog_file}: {exc}") from exc
    return parse_catalog_data(raw)


def _latest_bdd_source_mtime(repo_root: Path) -> float:
    """Return latest mtime across `behavior/**/*.feature` and `crates/chip-bdd` sources."""
    latest = 0.0
    watch_roots = (
        repo_root / "behavior",
        repo_root / "crates" / "chip-bdd" / "src",
    )
    for root in watch_roots:
        if not root.is_dir():
            continue
        for dirpath, _dirnames, filenames in os.walk(root):
            for fname in filenames:
                if fname.endswith((".feature", ".rs")):
                    try:
                        mt = os.path.getmtime(os.path.join(dirpath, fname))
                    except OSError:
                        continue
                    if mt > latest:
                        latest = mt
    for single in (
        repo_root / "crates" / "chip-bdd" / "build.rs",
        repo_root / "crates" / "chip-bdd" / "Cargo.toml",
    ):
        if single.is_file():
            try:
                mt = single.stat().st_mtime
            except OSError:
                continue
            if mt > latest:
                latest = mt
    return latest


def find_fresh_bdd_report_binary(repo_root: Path) -> Path | None:
    """Locate a freshly built `bdd-report` executable in `CARGO_TARGET_DIR` or `target/`."""
    exe_name = "bdd-report.exe" if os.name == "nt" else "bdd-report"
    candidates: list[Path] = []
    env_target = os.environ.get("CARGO_TARGET_DIR", "").strip()
    if env_target:
        target_root = Path(env_target)
        candidates.append(target_root / "release" / exe_name)
        candidates.append(target_root / "debug" / exe_name)
    candidates.append(repo_root / "target" / "release" / exe_name)
    candidates.append(repo_root / "target" / "debug" / exe_name)

    existing: list[tuple[float, Path]] = []
    seen: set[Path] = set()
    for cand in candidates:
        try:
            resolved = cand.resolve()
        except OSError:
            continue
        if resolved in seen or not resolved.is_file():
            continue
        seen.add(resolved)
        try:
            mt = resolved.stat().st_mtime
        except OSError:
            continue
        existing.append((mt, resolved))

    if not existing:
        return None

    latest_src_mtime = _latest_bdd_source_mtime(repo_root)
    existing.sort(key=lambda pair: pair[0], reverse=True)
    for mt, path in existing:
        if mt >= latest_src_mtime:
            return path
    return None


def fetch_catalog_from_bdd_report(
    repo_root: Path,
    bdd_report_bin: Path | None = None,
) -> list[ScenarioRecord]:
    """Invoke `bdd-report --catalog-json` and parse its canonical JSON output."""
    if bdd_report_bin is not None:
        proc = subprocess.run(
            [str(bdd_report_bin), "--catalog-json"],
            cwd=str(repo_root),
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            raise CatalogLoadError(
                f"{bdd_report_bin} --catalog-json failed (exit {proc.returncode}):\n"
                f"{proc.stderr.strip()}"
            )
        try:
            raw = json.loads(proc.stdout)
        except json.JSONDecodeError as exc:
            raise CatalogLoadError(
                f"Invalid JSON from {bdd_report_bin} --catalog-json: {exc}"
            ) from exc
        return parse_catalog_data(raw)

    fresh_bin = find_fresh_bdd_report_binary(repo_root)
    if fresh_bin is not None:
        proc = subprocess.run(
            [str(fresh_bin), "--catalog-json"],
            cwd=str(repo_root),
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode == 0:
            try:
                raw = json.loads(proc.stdout)
                return parse_catalog_data(raw)
            except (json.JSONDecodeError, CatalogLoadError):
                # Shared CARGO_TARGET_DIR may hold a binary from another worktree/schema;
                # fall back cleanly to compiling/running from `repo_root`.
                pass

    # Fallback: build/run `bdd-report --catalog-json` via Cargo using the worktree-safe pattern.
    run_env = os.environ.copy()
    shared_target_dir = run_env.get("CARGO_TARGET_DIR", "").strip()
    if shared_target_dir and (repo_root / ".git").is_file():
        with tempfile.TemporaryDirectory(prefix="chip-bdd-catalog-") as tmp_target:
            run_env.setdefault("CARGO_BUILD_BUILD_DIR", shared_target_dir)
            run_env["CARGO_TARGET_DIR"] = tmp_target
            cmd = [
                "cargo",
                "run",
                "--locked",
                "--config",
                'profile.dev.package.chip-bdd.debug="line-tables-only"',
                "-p",
                "chip-bdd",
                "--bin",
                "bdd-report",
                "--",
                "--catalog-json",
            ]
            proc = subprocess.run(
                cmd,
                cwd=str(repo_root),
                env=run_env,
                capture_output=True,
                text=True,
                check=False,
            )
    else:
        cmd = [
            "cargo",
            "run",
            "--locked",
            "-p",
            "chip-bdd",
            "--bin",
            "bdd-report",
            "--",
            "--catalog-json",
        ]
        proc = subprocess.run(
            cmd,
            cwd=str(repo_root),
            env=run_env,
            capture_output=True,
            text=True,
            check=False,
        )

    if proc.returncode != 0:
        raise CatalogLoadError(
            f"bdd-report --catalog-json failed (exit {proc.returncode}):\n{proc.stderr.strip()}"
        )
    try:
        raw = json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        raise CatalogLoadError(
            f"Invalid JSON from bdd-report --catalog-json: {exc}"
        ) from exc
    return parse_catalog_data(raw)


# ---------------------------------------------------------------------------
# Prefix Trie Construction & Conservation Verification
# ---------------------------------------------------------------------------


def build_step_trie(
    scenarios: Sequence[ScenarioRecord], group_by_template: bool = False
) -> TrieNode:
    """Build a deterministic prefix trie over scenario step sequences."""
    root = TrieNode(kind="root", text="")
    for sc in scenarios:
        if not sc.steps:
            continue
        root.count += 1
        node = root
        for step in sc.steps:
            label = step.template if group_by_template else step.text
            key = (step.kind, label)
            child = node.children.get(key)
            if child is None:
                child = TrieNode(kind=step.kind, text=label)
                node.children[key] = child
            child.count += 1
            node = child
        node.terminal_scenarios.append(sc)
    return root


def compute_step_global_scenario_counts(
    scenarios: Sequence[ScenarioRecord], group_by_template: bool = False
) -> dict[tuple[str, str], int]:
    """Count distinct scenarios containing each `(kind, label)` step anywhere."""
    counts: dict[tuple[str, str], int] = {}
    for sc in scenarios:
        seen_in_scenario: set[tuple[str, str]] = set()
        for step in sc.steps:
            label = step.template if group_by_template else step.text
            key = (step.kind, label)
            if key not in seen_in_scenario:
                seen_in_scenario.add(key)
                counts[key] = counts.get(key, 0) + 1
    return counts


def compute_node_other_count(
    node: TrieNode, global_counts: Mapping[tuple[str, str], int]
) -> int:
    """Return how many distinct scenarios outside `node`'s branch use the same step."""
    global_count = global_counts.get((node.kind, node.text), node.count)
    return max(0, global_count - node.count)


def verify_other_scenario_invariants(
    root: TrieNode,
    scenarios: Sequence[ScenarioRecord],
    group_by_template: bool = False,
) -> dict[tuple[str, str], int]:
    """Verify `global_count >= node.count` and exact `other_count` across the trie."""
    global_counts = compute_step_global_scenario_counts(
        scenarios, group_by_template=group_by_template
    )

    def _walk(node: TrieNode) -> None:
        key = (node.kind, node.text)
        g_cnt = global_counts.get(key, 0)
        if g_cnt < node.count:
            raise AssertionError(
                f"Global scenario count {g_cnt} < branch count {node.count} for {key!r}"
            )
        other_cnt = compute_node_other_count(node, global_counts)
        if other_cnt + node.count != g_cnt:
            raise AssertionError(
                f"Other-count conservation failed for {key!r}: "
                f"other({other_cnt}) + branch({node.count}) != global({g_cnt})"
            )
        for child in node.children.values():
            _walk(child)

    for start_node in root.children.values():
        _walk(start_node)
    return global_counts


def verify_trie_invariants(root: TrieNode, expected_total: int) -> None:
    """Verify strict scenario-count conservation across every node in the trie."""
    root_child_sum = sum(c.count for c in root.children.values())
    if root.count != expected_total:
        raise AssertionError(
            f"Root count mismatch: root.count={root.count}, expected={expected_total}"
        )
    if root_child_sum != expected_total:
        raise AssertionError(
            f"Starting step sum mismatch: sum(root.children)={root_child_sum}, expected={expected_total}"
        )

    def _check(node: TrieNode, depth: int) -> int:
        child_sum = sum(c.count for c in node.children.values())
        terminal_count = len(node.terminal_scenarios)
        if node.count != terminal_count + child_sum:
            raise AssertionError(
                f"Conservation violated at depth {depth} ({node.kind}: {node.text!r}): "
                f"count={node.count} != terminal({terminal_count}) + children({child_sum})"
            )
        total_terminals = terminal_count
        for child in node.children.values():
            total_terminals += _check(child, depth + 1)
        return total_terminals

    all_terminals = sum(_check(c, 0) for c in root.children.values())
    if all_terminals != expected_total:
        raise AssertionError(
            f"Terminal scenario sum mismatch: {all_terminals} != {expected_total}"
        )


# ---------------------------------------------------------------------------
# Compact Deduplicated JSON Payload
# ---------------------------------------------------------------------------


def build_graph_payload(
    scenarios: Sequence[ScenarioRecord],
    *,
    github_repo: str = DEFAULT_GITHUB_REPO,
    git_ref: str = DEFAULT_GIT_REF,
) -> dict[str, Any]:
    """Build a compact, deterministic deduplicated JSON payload for the HTML app.

    Payload schema `version = 3`:
    - `repoBlobBase`: validated `<github_repo>/blob/<git_ref>` prefix for outbound source links
    - `sourceFiles`: sorted deduplicated repo-relative Rust step implementation paths
    - `steps`: `[kind_int, text, template_idx, source_file_idx, source_line]`
      (`-1, 0` for unbound steps without Rust registration provenance)
    - `scenarios`: `[id, feature_idx, title, mode_int, tag_idxs, step_idxs, scenario_line]`
      with optional trailing `example_row` (index 7) when expanded from `Scenario Outline:`
    """
    repo_blob_base = build_repo_blob_base(github_repo, git_ref)

    domains_sorted = sorted({sc.domain for sc in scenarios})
    domain_idx = {d: i for i, d in enumerate(domains_sorted)}

    features_map: dict[str, tuple[str, int]] = {}
    for sc in scenarios:
        if sc.file_path not in features_map:
            features_map[sc.file_path] = (sc.feature_name, domain_idx[sc.domain])
    feature_paths_sorted = sorted(features_map.keys())
    feature_idx = {fp: i for i, fp in enumerate(feature_paths_sorted)}
    features_table = [
        [fp, features_map[fp][0], features_map[fp][1]]
        for fp in feature_paths_sorted
    ]

    tags_sorted = sorted({t for sc in scenarios for t in sc.tags})
    tag_idx = {t: i for i, t in enumerate(tags_sorted)}

    templates_sorted = sorted({st.template for sc in scenarios for st in sc.steps})
    template_idx = {tpl: i for i, tpl in enumerate(templates_sorted)}

    source_files_sorted = sorted(
        {
            st.source_file
            for sc in scenarios
            for st in sc.steps
            if st.source_file is not None
        }
    )
    source_file_idx = {sf: i for i, sf in enumerate(source_files_sorted)}

    steps_set: set[tuple[int, str, int, int, int]] = set()
    for sc in scenarios:
        for st in sc.steps:
            sf_i = source_file_idx[st.source_file] if st.source_file is not None else -1
            sl = st.source_line if st.source_line is not None else 0
            steps_set.add((KIND_TO_INT[st.kind], st.text, template_idx[st.template], sf_i, sl))
    steps_sorted = sorted(
        steps_set, key=lambda tup: (tup[0], tup[1], tup[2], tup[3], tup[4])
    )
    step_idx = {tup: i for i, tup in enumerate(steps_sorted)}
    steps_table: list[list[Any]] = [
        [k_int, txt, tpl_i, sf_i, sl] for (k_int, txt, tpl_i, sf_i, sl) in steps_sorted
    ]

    scenarios_table: list[list[Any]] = []
    for sc in scenarios:
        row: list[Any] = [
            sc.scenario_id,
            feature_idx[sc.file_path],
            sc.scenario_name,
            MODE_TO_INT[sc.execution_mode],
            [tag_idx[t] for t in sc.tags],
            [
                step_idx[
                    (
                        KIND_TO_INT[st.kind],
                        st.text,
                        template_idx[st.template],
                        source_file_idx[st.source_file] if st.source_file is not None else -1,
                        st.source_line if st.source_line is not None else 0,
                    )
                ]
                for st in sc.steps
            ],
            sc.scenario_line,
        ]
        if sc.example_row is not None:
            row.append(sc.example_row)
        scenarios_table.append(row)

    active_count = sum(1 for sc in scenarios if sc.execution_mode == "active")
    ignored_count = sum(1 for sc in scenarios if sc.execution_mode == "ignored")
    disabled_count = sum(
        1 for sc in scenarios if sc.execution_mode == "disabled"
    )
    total_step_instances = sum(len(sc.steps) for sc in scenarios)
    unique_template_pairs = {
        (KIND_TO_INT[st.kind], st.template) for sc in scenarios for st in sc.steps
    }

    return {
        "version": GRAPH_PAYLOAD_VERSION,
        "repoBlobBase": repo_blob_base,
        "summary": {
            "featureFiles": len(feature_paths_sorted),
            "totalScenarios": len(scenarios),
            "activeScenarios": active_count,
            "ignoredScenarios": ignored_count,
            "disabledScenarios": disabled_count,
            "totalStepInstances": total_step_instances,
            "uniqueSteps": len(steps_table),
            "uniqueTemplates": len(unique_template_pairs),
            "uniqueSourceFiles": len(source_files_sorted),
        },
        "domains": domains_sorted,
        "features": features_table,
        "tags": tags_sorted,
        "templates": templates_sorted,
        "sourceFiles": source_files_sorted,
        "steps": steps_table,
        "scenarios": scenarios_table,
    }


def _safe_inline_json(payload: dict[str, Any]) -> str:
    raw = json.dumps(payload, separators=(",", ":"), ensure_ascii=False)
    escaped = (
        raw.replace("</", "\\u003c/")
        .replace("<!--", "\\u003c!--")
        .replace("\u2028", "\\u2028")
        .replace("\u2029", "\\u2029")
    )
    return _SCRIPT_TAG_OPEN_RE.sub(lambda m: "\\u003c" + m.group(1), escaped)


# ---------------------------------------------------------------------------
# Self-Contained Interactive HTML Template
# ---------------------------------------------------------------------------

_HTML_TEMPLATE = r"""<!DOCTYPE html>
<html lang="en" data-theme="dark">
<head>
<meta charset="UTF-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<title>ChipCutter — Behavior Test Step Graph Explorer</title>
<style>
  :root {
    --bg: #080c13;
    --bg-elev: #0f1622;
    --bg-panel: #101826;
    --bg-card: #121b29;
    --bg-card-hover: #172336;
    --bg-input: #0b111c;
    --border: rgba(148, 163, 184, 0.16);
    --border-strong: rgba(148, 163, 184, 0.30);
    --text: #e6edf7;
    --text-muted: #93a4bd;
    --text-dim: #647690;
    --dot-grid: rgba(148, 163, 184, 0.13);
    --shadow: 0 10px 28px rgba(2, 6, 15, 0.45);
    --node-shadow: 0 4px 14px rgba(2, 6, 15, 0.36);

    /* Phase Palette */
    --given: #38bdf8;
    --given-strong: #0284c7;
    --given-bg: rgba(56, 189, 248, 0.13);
    --given-border: rgba(56, 189, 248, 0.42);

    --when: #f59e0b;
    --when-strong: #d97706;
    --when-bg: rgba(245, 158, 11, 0.14);
    --when-border: rgba(245, 158, 11, 0.44);

    --then: #10b981;
    --then-strong: #059669;
    --then-bg: rgba(16, 185, 129, 0.14);
    --then-border: rgba(16, 185, 129, 0.44);

    --end: #a78bfa;
    --end-strong: #7c3aed;
    --end-bg: rgba(167, 139, 250, 0.14);
    --end-border: rgba(167, 139, 250, 0.44);

    --other: #cbd5e1;
    --other-bg: rgba(148, 163, 184, 0.14);
    --other-border: rgba(148, 163, 184, 0.44);

    --trace: #f472b6;
    --search-hit: #fde047;

    --mono: "JetBrains Mono", "Fira Code", ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    --sans: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  }

  html[data-theme="light"] {
    --bg: #f4f7fb;
    --bg-elev: #ffffff;
    --bg-panel: #ffffff;
    --bg-card: #ffffff;
    --bg-card-hover: #f0f6ff;
    --bg-input: #f8fafc;
    --border: rgba(15, 23, 42, 0.12);
    --border-strong: rgba(15, 23, 42, 0.24);
    --text: #0f172a;
    --text-muted: #475569;
    --text-dim: #64748b;
    --dot-grid: rgba(15, 23, 42, 0.10);
    --shadow: 0 10px 28px rgba(15, 23, 42, 0.12);
    --node-shadow: 0 3px 10px rgba(15, 23, 42, 0.08);

    --given: #0284c7;
    --given-strong: #0369a1;
    --given-bg: rgba(2, 132, 199, 0.10);
    --given-border: rgba(2, 132, 199, 0.36);

    --when: #d97706;
    --when-strong: #b45309;
    --when-bg: rgba(217, 119, 6, 0.11);
    --when-border: rgba(217, 119, 6, 0.38);

    --then: #059669;
    --then-strong: #047857;
    --then-bg: rgba(5, 150, 105, 0.10);
    --then-border: rgba(5, 150, 105, 0.36);

    --end: #7c3aed;
    --end-strong: #6d28d9;
    --end-bg: rgba(124, 58, 237, 0.10);
    --end-border: rgba(124, 58, 237, 0.36);

    --other: #334155;
    --other-bg: rgba(71, 85, 105, 0.10);
    --other-border: rgba(71, 85, 105, 0.36);

    --trace: #db2777;
    --search-hit: #ca8a04;
  }

  * { box-sizing: border-box; }

  html, body {
    margin: 0;
    padding: 0;
    height: 100%;
    width: 100%;
    overflow: hidden;
    background: var(--bg);
    color: var(--text);
    font-family: var(--sans);
    font-size: 13.5px;
    line-height: 1.45;
    -webkit-font-smoothing: antialiased;
  }

  .app-shell {
    display: flex;
    flex-direction: column;
    height: 100vh;
    width: 100vw;
    overflow: hidden;
  }

  /* Header / Toolbar */
  .topbar {
    flex-shrink: 0;
    background: var(--bg-elev);
    border-bottom: 1px solid var(--border);
    z-index: 30;
  }

  .topbar-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 16px;
    flex-wrap: wrap;
  }

  .topbar-row + .topbar-row {
    border-top: 1px solid var(--border);
    padding-top: 7px;
    padding-bottom: 7px;
    background: rgba(148, 163, 184, 0.03);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .nav-back {
    text-decoration: none;
    color: var(--text-muted);
    font-weight: 600;
  }

  .nav-back:hover {
    color: var(--given);
    border-color: var(--given-border);
  }

  .brand-mark {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    background: linear-gradient(135deg, var(--given-bg), var(--then-bg));
    border: 1px solid var(--given-border);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .brand h1 {
    margin: 0;
    font-size: 15.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    white-space: nowrap;
  }

  .stats-pill {
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--text-muted);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 3px 10px;
    white-space: nowrap;
  }

  .stats-pill strong {
    color: var(--text);
    font-weight: 600;
  }

  /* Color Legend */
  .legend {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .legend-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-weight: 600;
    padding: 3px 9px;
    border-radius: 999px;
    border: 1px solid transparent;
    letter-spacing: 0.01em;
    user-select: none;
  }

  .legend-chip .dot {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .legend-chip.given { color: var(--given); background: var(--given-bg); border-color: var(--given-border); }
  .legend-chip.given .dot { background: var(--given); }
  .legend-chip.when { color: var(--when); background: var(--when-bg); border-color: var(--when-border); }
  .legend-chip.when .dot { background: var(--when); }
  .legend-chip.then { color: var(--then); background: var(--then-bg); border-color: var(--then-border); }
  .legend-chip.then .dot { background: var(--then); }
  .legend-chip.end { color: var(--end); background: var(--end-bg); border-color: var(--end-border); }
  .legend-chip.end .dot { background: var(--end); }
  .legend-chip.other {
    color: var(--other);
    background: var(--other-bg);
    border: 1px dashed var(--other-border);
    font-family: var(--mono);
    font-size: 11px;
  }

  /* Controls & Buttons */
  .toolbar-group {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .btn {
    appearance: none;
    border: 1px solid var(--border);
    background: var(--bg-card);
    color: var(--text);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 500;
    padding: 5px 10px;
    border-radius: 7px;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
    white-space: nowrap;
  }

  .btn:hover {
    background: var(--bg-card-hover);
    border-color: var(--border-strong);
  }

  .btn:active {
    transform: translateY(0.5px);
  }

  .btn.primary {
    background: var(--given-bg);
    border-color: var(--given-border);
    color: var(--given);
    font-weight: 600;
  }

  .btn.primary:hover {
    filter: brightness(1.12);
  }

  .btn.active-toggle {
    background: var(--given-bg);
    border-color: var(--given-border);
    color: var(--given);
  }

  .btn.icon-btn {
    padding: 5px 8px;
    font-family: var(--mono);
  }

  .zoom-group {
    display: inline-flex;
    align-items: center;
    border: 1px solid var(--border);
    border-radius: 7px;
    overflow: hidden;
    background: var(--bg-card);
  }

  .zoom-group button {
    appearance: none;
    border: none;
    background: transparent;
    color: var(--text);
    font-family: var(--mono);
    font-size: 12px;
    padding: 5px 8px;
    cursor: pointer;
  }

  .zoom-group button:hover {
    background: var(--bg-card-hover);
  }

  .zoom-group button + button {
    border-left: 1px solid var(--border);
  }

  .zoom-label {
    min-width: 50px;
    text-align: center;
  }

  /* Filter Inputs */
  .search-wrap {
    position: relative;
    display: flex;
    align-items: center;
    min-width: 240px;
    flex: 1 1 260px;
    max-width: 420px;
  }

  .search-wrap svg {
    position: absolute;
    left: 9px;
    width: 14px;
    height: 14px;
    color: var(--text-dim);
    pointer-events: none;
  }

  .search-input {
    width: 100%;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 7px;
    color: var(--text);
    font-family: var(--sans);
    font-size: 12.5px;
    padding: 5px 28px 5px 30px;
    outline: none;
    transition: border-color 0.14s ease, box-shadow 0.14s ease;
  }

  .search-input:focus {
    border-color: var(--given);
    box-shadow: 0 0 0 2px var(--given-bg);
  }

  .search-clear {
    position: absolute;
    right: 6px;
    border: none;
    background: transparent;
    color: var(--text-dim);
    cursor: pointer;
    font-size: 14px;
    line-height: 1;
    padding: 2px 4px;
    display: none;
  }

  .search-clear.visible { display: block; }
  .search-clear:hover { color: var(--text); }

  .filter-select {
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 7px;
    color: var(--text);
    font-family: var(--sans);
    font-size: 12px;
    padding: 5px 8px;
    outline: none;
    cursor: pointer;
  }

  .filter-select:focus {
    border-color: var(--given);
  }

  .toggle-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-muted);
    cursor: pointer;
    user-select: none;
    padding: 4px 8px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-card);
  }

  .toggle-label:hover {
    color: var(--text);
    border-color: var(--border-strong);
  }

  .toggle-label input {
    accent-color: var(--given);
    margin: 0;
    cursor: pointer;
  }

  .tag-chips {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .tag-chip {
    font-family: var(--mono);
    font-size: 11px;
    padding: 3px 7px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-card);
    color: var(--text-muted);
    cursor: pointer;
    transition: all 0.12s ease;
  }

  .tag-chip:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }

  .tag-chip.active {
    background: var(--given-bg);
    border-color: var(--given-border);
    color: var(--given);
    font-weight: 600;
  }

  /* Main Workspace */
  .workspace {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    position: relative;
    overflow: hidden;
  }

  .canvas-pane {
    flex: 1 1 auto;
    min-width: 0;
    position: relative;
    overflow: hidden;
    background-color: var(--bg);
    background-image: radial-gradient(circle, var(--dot-grid) 1.2px, transparent 1.2px);
    background-size: 22px 22px;
    cursor: grab;
    user-select: none;
  }

  .canvas-pane.panning {
    cursor: grabbing;
  }

  #graph-svg {
    width: 100%;
    height: 100%;
    display: block;
  }

  /* SVG Graph Elements */
  .col-header-bg {
    fill: var(--bg-elev);
    stroke: var(--border);
    stroke-width: 1;
  }

  .col-header-text {
    fill: var(--text-muted);
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 600;
  }

  .edge-path {
    fill: none;
    stroke-linecap: round;
    opacity: 0.62;
    transition: opacity 0.14s ease, stroke-width 0.14s ease;
  }

  .edge-path.kind-given { stroke: var(--given); }
  .edge-path.kind-when { stroke: var(--when); }
  .edge-path.kind-then { stroke: var(--then); }
  .edge-path.kind-end { stroke: var(--end); stroke-dasharray: 5 4; }

  .edge-path.dimmed { opacity: 0.14; }
  .edge-path.traced {
    stroke: var(--trace);
    opacity: 0.96;
    stroke-dasharray: none;
  }
  .edge-path.ancestor {
    opacity: 0.92;
  }

  .edge-badge-rect {
    fill: var(--bg-elev);
    stroke-width: 1.2;
  }

  .edge-badge-rect.kind-given { stroke: var(--given-border); }
  .edge-badge-rect.kind-when { stroke: var(--when-border); }
  .edge-badge-rect.kind-then { stroke: var(--then-border); }
  .edge-badge-rect.kind-end { stroke: var(--end-border); }
  .edge-badge-rect.traced { stroke: var(--trace); }

  .edge-badge-text {
    font-family: var(--mono);
    font-size: 10.5px;
    font-weight: 700;
    text-anchor: middle;
    dominant-baseline: central;
  }

  .edge-badge-text.kind-given { fill: var(--given); }
  .edge-badge-text.kind-when { fill: var(--when); }
  .edge-badge-text.kind-then { fill: var(--then); }
  .edge-badge-text.kind-end { fill: var(--end); }
  .edge-badge-text.traced { fill: var(--trace); }

  .node-g {
    cursor: pointer;
  }

  .node-g.dimmed {
    opacity: 0.25;
  }

  .node-card {
    fill: var(--bg-card);
    stroke: var(--border);
    stroke-width: 1.2;
    transition: fill 0.12s ease, stroke 0.12s ease, stroke-width 0.12s ease;
  }

  .node-g:hover .node-card {
    fill: var(--bg-card-hover);
    stroke: var(--border-strong);
  }

  .node-g.expanded .node-card {
    stroke-width: 1.6;
  }

  .node-g.expanded.kind-given .node-card { stroke: var(--given-border); }
  .node-g.expanded.kind-when .node-card { stroke: var(--when-border); }
  .node-g.expanded.kind-then .node-card { stroke: var(--then-border); }

  .node-g.selected .node-card {
    stroke-width: 2.3;
  }
  .node-g.selected.kind-given .node-card { stroke: var(--given); }
  .node-g.selected.kind-when .node-card { stroke: var(--when); }
  .node-g.selected.kind-then .node-card { stroke: var(--then); }
  .node-g.selected.kind-end .node-card { stroke: var(--end); }

  .node-g.traced .node-card {
    stroke: var(--trace);
    stroke-width: 2.4;
  }

  .node-g.search-match .node-card {
    stroke: var(--search-hit);
    stroke-width: 2.2;
  }

  .node-stripe.kind-given { fill: var(--given); }
  .node-stripe.kind-when { fill: var(--when); }
  .node-stripe.kind-then { fill: var(--then); }
  .node-stripe.kind-end { fill: var(--end); }

  .node-phase-pill.kind-given { fill: var(--given-bg); stroke: var(--given-border); }
  .node-phase-pill.kind-when { fill: var(--when-bg); stroke: var(--when-border); }
  .node-phase-pill.kind-then { fill: var(--then-bg); stroke: var(--then-border); }
  .node-phase-pill.kind-end { fill: var(--end-bg); stroke: var(--end-border); }

  .node-phase-text {
    font-family: var(--mono);
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.05em;
  }

  .node-phase-text.kind-given { fill: var(--given); }
  .node-phase-text.kind-when { fill: var(--when); }
  .node-phase-text.kind-then { fill: var(--then); }
  .node-phase-text.kind-end { fill: var(--end); }

  .node-step-text {
    fill: var(--text);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 500;
  }

  .node-meta-text {
    fill: var(--text-dim);
    font-family: var(--mono);
    font-size: 10px;
  }

  .node-count-pill {
    stroke-width: 1;
  }
  .node-count-pill.kind-given { fill: var(--given-bg); stroke: var(--given-border); }
  .node-count-pill.kind-when { fill: var(--when-bg); stroke: var(--when-border); }
  .node-count-pill.kind-then { fill: var(--then-bg); stroke: var(--then-border); }
  .node-count-pill.kind-end { fill: var(--end-bg); stroke: var(--end-border); }

  .node-count-text {
    font-family: var(--mono);
    font-size: 11.5px;
    font-weight: 700;
    text-anchor: middle;
    dominant-baseline: central;
  }
  .node-count-text.kind-given { fill: var(--given); }
  .node-count-text.kind-when { fill: var(--when); }
  .node-count-text.kind-then { fill: var(--then); }
  .node-count-text.kind-end { fill: var(--end); }

  .node-end-pill {
    fill: var(--end-bg);
    stroke: var(--end-border);
    stroke-width: 1;
  }

  .node-end-text {
    fill: var(--end);
    font-family: var(--mono);
    font-size: 9.5px;
    font-weight: 600;
  }

  .node-other-pill {
    fill: var(--other-bg);
    stroke: var(--other-border);
    stroke-width: 1;
    stroke-dasharray: 3 2;
  }

  .node-other-text {
    fill: var(--other);
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    text-anchor: middle;
    dominant-baseline: central;
  }

  .node-chevron {
    fill: var(--text-muted);
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 700;
    text-anchor: middle;
    dominant-baseline: central;
  }

  /* Floating Overlays inside Canvas */
  .banner-stack {
    position: absolute;
    top: 12px;
    left: 14px;
    z-index: 15;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: calc(100% - 28px);
    pointer-events: none;
  }

  .trace-banner,
  .notice-banner {
    pointer-events: auto;
    display: none;
    align-items: center;
    gap: 10px;
    background: var(--bg-elev);
    border-radius: 9px;
    padding: 7px 12px;
    box-shadow: var(--shadow);
    max-width: 100%;
  }

  .trace-banner {
    border: 1px solid var(--trace);
  }

  .notice-banner {
    border: 1px solid var(--when-border);
    color: var(--when);
    font-size: 12px;
    font-weight: 500;
  }

  .trace-banner.visible,
  .notice-banner.visible { display: flex; }

  .trace-banner .trace-dot {
    width: 9px;
    height: 9px;
    border-radius: 999px;
    background: var(--trace);
    flex-shrink: 0;
  }

  .trace-banner .trace-title {
    font-size: 12px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .canvas-hud {
    position: absolute;
    bottom: 12px;
    left: 14px;
    right: 14px;
    z-index: 12;
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px;
    pointer-events: none;
  }

  .hud-card {
    pointer-events: auto;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: 11.5px;
    color: var(--text-muted);
    box-shadow: var(--shadow);
    max-width: 72%;
  }

  .breadcrumbs-bar {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .crumb-btn {
    appearance: none;
    border: 1px solid var(--border);
    background: var(--bg-card);
    color: var(--text);
    font-size: 11px;
    padding: 2px 7px;
    border-radius: 5px;
    cursor: pointer;
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .crumb-btn.kind-given { border-color: var(--given-border); color: var(--given); }
  .crumb-btn.kind-when { border-color: var(--when-border); color: var(--when); }
  .crumb-btn.kind-then { border-color: var(--then-border); color: var(--then); }

  .crumb-sep {
    color: var(--text-dim);
    font-family: var(--mono);
  }

  .empty-state {
    position: absolute;
    inset: 0;
    display: none;
    place-items: center;
    pointer-events: none;
    text-align: center;
    padding: 24px;
  }

  .empty-state.visible { display: grid; }

  .empty-box {
    pointer-events: auto;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 24px 28px;
    max-width: 420px;
    box-shadow: var(--shadow);
  }

  .empty-box h3 { margin: 0 0 6px; font-size: 15px; }
  .empty-box p { margin: 0 0 14px; color: var(--text-muted); font-size: 13px; }

  /* Hover Tooltip */
  .tooltip {
    position: fixed;
    z-index: 100;
    pointer-events: none;
    display: none;
    max-width: 400px;
    background: var(--bg-elev);
    border: 1px solid var(--border-strong);
    border-radius: 9px;
    padding: 9px 12px;
    box-shadow: var(--shadow);
    font-size: 12px;
  }

  .tooltip.visible { display: block; }
  .tooltip-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 5px;
  }
  .tooltip-text {
    color: var(--text);
    font-weight: 500;
    word-break: break-word;
    margin-bottom: 6px;
  }
  .tooltip-stats {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text-muted);
  }
  .tooltip-source {
    margin-top: 6px;
    padding-top: 5px;
    border-top: 1px solid var(--border);
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--given);
    word-break: break-all;
  }
  .tooltip-source.unbound {
    color: var(--text-dim);
    font-style: italic;
  }

  /* Right Detail Inspector */
  .inspector {
    width: 400px;
    flex-shrink: 0;
    background: var(--bg-panel);
    border-left: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    min-height: 0;
    transition: width 0.16s ease;
    z-index: 20;
  }

  .inspector.collapsed {
    width: 0;
    border-left: none;
    overflow: hidden;
  }

  .inspector-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }

  .inspector-head h2 {
    margin: 0;
    font-size: 13px;
    font-weight: 700;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .inspector-body {
    flex: 1 1 auto;
    overflow-y: auto;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .panel-card {
    background: var(--bg-card);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 12px;
  }

  .panel-card h3 {
    margin: 0 0 8px;
    font-size: 11.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .kpi-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .kpi {
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 8px 10px;
  }

  .kpi-val {
    font-family: var(--mono);
    font-size: 18px;
    font-weight: 700;
    color: var(--text);
    line-height: 1.2;
  }

  .kpi-lbl {
    font-size: 11px;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .phase-bar {
    display: flex;
    height: 10px;
    border-radius: 999px;
    overflow: hidden;
    background: var(--bg-input);
    margin: 8px 0;
  }

  .phase-seg.given { background: var(--given); }
  .phase-seg.when { background: var(--when); }
  .phase-seg.then { background: var(--then); }

  .phase-legend-row {
    display: flex;
    justify-content: space-between;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text-muted);
    gap: 6px;
  }

  .step-badge {
    display: inline-flex;
    align-items: center;
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    padding: 2px 6px;
    border-radius: 5px;
    border: 1px solid transparent;
    letter-spacing: 0.04em;
    flex-shrink: 0;
  }

  .step-badge.given { color: var(--given); background: var(--given-bg); border-color: var(--given-border); }
  .step-badge.when { color: var(--when); background: var(--when-bg); border-color: var(--when-border); }
  .step-badge.then { color: var(--then); background: var(--then-bg); border-color: var(--then-border); }
  .step-badge.end { color: var(--end); background: var(--end-bg); border-color: var(--end-border); }

  .selected-step-title {
    font-size: 13.5px;
    font-weight: 600;
    line-height: 1.45;
    margin: 8px 0 8px;
    word-break: break-word;
    user-select: text;
  }

  .template-hint {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text-muted);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 5px 8px;
    margin-bottom: 10px;
    word-break: break-word;
    user-select: text;
  }

  .template-hint strong {
    color: var(--given);
    font-weight: 600;
  }

  .source-link-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 7px;
    padding: 6px 8px;
    margin-bottom: 10px;
  }

  .source-link-label {
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-dim);
    flex-shrink: 0;
  }

  .ext-link-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    text-decoration: none;
    color: var(--given);
    background: var(--given-bg);
    border: 1px solid var(--given-border);
    border-radius: 6px;
    padding: 3px 8px;
    font-size: 11.5px;
    font-weight: 600;
    max-width: 100%;
    min-width: 0;
    transition: filter 0.12s ease, border-color 0.12s ease;
  }

  .ext-link-pill:hover {
    filter: brightness(1.12);
    border-color: var(--given);
  }

  .ext-link-pill code {
    font-family: var(--mono);
    font-size: 10.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 210px;
  }

  .source-unbound-note {
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--text-dim);
    font-style: italic;
  }

  .rs-badge-link {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    text-decoration: none;
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 4px;
    border: 1px solid var(--border);
    background: var(--bg-card);
    color: var(--text-muted);
    flex-shrink: 0;
    line-height: 1.3;
    transition: border-color 0.12s ease, color 0.12s ease, background 0.12s ease;
  }

  .rs-badge-link:hover {
    border-color: var(--given-border);
    color: var(--given);
    background: var(--given-bg);
  }

  .branch-item-right {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .ext-link-anchor {
    text-decoration: none;
    color: var(--then);
    border-color: var(--then-border);
    background: var(--then-bg);
    font-weight: 600;
  }

  .ext-link-anchor:hover {
    filter: brightness(1.12);
    border-color: var(--then);
  }

  .scenario-card-actions {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .ext-link-btn {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    text-decoration: none;
    border: 1px solid var(--then-border);
    background: var(--then-bg);
    color: var(--then);
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    padding: 2px 6px;
    border-radius: 5px;
    cursor: pointer;
    flex-shrink: 0;
    white-space: nowrap;
    transition: filter 0.12s ease, border-color 0.12s ease;
  }

  .ext-link-btn:hover {
    filter: brightness(1.14);
    border-color: var(--then);
  }

  .feature-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-input);
  }

  .feature-row-meta {
    min-width: 0;
    flex: 1 1 auto;
  }

  .feature-row-path {
    font-family: var(--mono);
    font-size: 10.8px;
    color: var(--text);
    word-break: break-all;
  }

  .feature-row-sub {
    font-size: 10.5px;
    color: var(--text-dim);
    margin-top: 1px;
  }

  .trail-list, .branch-list, .scenario-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .trail-item {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    cursor: pointer;
    text-align: left;
    color: var(--text);
    font-size: 12px;
  }

  .trail-item:hover {
    border-color: var(--border-strong);
    background: var(--bg-card-hover);
  }

  .trail-item.current {
    border-color: var(--given-border);
  }

  .trail-text {
    flex: 1 1 auto;
    min-width: 0;
    word-break: break-word;
  }

  .count-mini {
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 700;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .branch-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 7px 9px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    cursor: pointer;
    text-align: left;
    color: var(--text);
  }

  .branch-item:hover {
    border-color: var(--border-strong);
    background: var(--bg-card-hover);
  }

  .branch-item-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .branch-bar-track {
    height: 4px;
    border-radius: 999px;
    background: rgba(148, 163, 184, 0.14);
    overflow: hidden;
  }

  .branch-bar-fill {
    height: 100%;
    border-radius: 999px;
  }

  .branch-bar-fill.given { background: var(--given); }
  .branch-bar-fill.when { background: var(--when); }
  .branch-bar-fill.then { background: var(--then); }

  .tab-bar {
    display: flex;
    gap: 6px;
    margin-bottom: 8px;
  }

  .tab-btn {
    flex: 1;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 600;
    padding: 5px 8px;
    border-radius: 6px;
    cursor: pointer;
  }

  .tab-btn.active {
    background: var(--given-bg);
    border-color: var(--given-border);
    color: var(--given);
  }

  .scenario-card {
    border: 1px solid var(--border);
    background: var(--bg-input);
    border-radius: 8px;
    padding: 8px 10px;
    cursor: pointer;
    text-align: left;
    color: var(--text);
    transition: border-color 0.12s ease, background 0.12s ease;
  }

  .scenario-card:hover {
    border-color: var(--trace);
    background: var(--bg-card-hover);
  }

  .scenario-card.active-trace {
    border-color: var(--trace);
    box-shadow: 0 0 0 1px var(--trace);
  }

  .scenario-card-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 4px;
  }

  .scenario-title {
    font-size: 12.2px;
    font-weight: 600;
    line-height: 1.35;
    word-break: break-word;
    flex: 1 1 auto;
    min-width: 0;
  }

  .copy-link-btn {
    appearance: none;
    border: 1px solid var(--border);
    background: var(--bg-card);
    color: var(--text-muted);
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    padding: 2px 6px;
    border-radius: 5px;
    cursor: pointer;
    flex-shrink: 0;
    transition: border-color 0.12s ease, color 0.12s ease, background 0.12s ease;
  }

  .copy-link-btn:hover {
    border-color: var(--given-border);
    color: var(--given);
    background: var(--given-bg);
  }

  .copy-link-btn.copied {
    border-color: var(--then-border);
    color: var(--then);
    background: var(--then-bg);
  }

  .scenario-meta {
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--text-dim);
    margin-bottom: 5px;
    word-break: break-all;
  }

  .scenario-tags {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }

  .mini-tag {
    font-family: var(--mono);
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(148, 163, 184, 0.12);
    color: var(--text-muted);
  }

  .mini-tag.ignore-tag {
    background: rgba(245, 158, 11, 0.16);
    color: var(--when);
  }

  @media (max-width: 960px) {
    .inspector {
      position: absolute;
      right: 0;
      top: 0;
      bottom: 0;
      width: min(92vw, 390px);
      box-shadow: var(--shadow);
    }
  }
</style>
</head>
<body>
<div class="app-shell">
  <header class="topbar">
    <div class="topbar-row">
      <div class="brand">
        <a class="btn nav-back" id="link-progression" href="./progression.html" title="Return to ChipCutter Engineering Progression dashboard">← Progression</a>
        <div class="brand-mark" aria-hidden="true">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="color: var(--given);">
            <circle cx="5" cy="12" r="2.5"></circle>
            <circle cx="19" cy="6" r="2.5"></circle>
            <circle cx="19" cy="18" r="2.5"></circle>
            <path d="M7.5 11.2C12 11.2 12 6 16.5 6" stroke="var(--when)"></path>
            <path d="M7.5 12.8C12 12.8 12 18 16.5 18" stroke="var(--then)"></path>
          </svg>
        </div>
        <h1>ChipCutter · BDD Step Graph</h1>
        <span class="stats-pill" id="live-stats-pill">Loading...</span>
      </div>

      <div class="legend" aria-label="Step phase color legend">
        <span class="legend-chip given"><span class="dot"></span>Given</span>
        <span class="legend-chip when"><span class="dot"></span>When</span>
        <span class="legend-chip then"><span class="dot"></span>Then</span>
        <span class="legend-chip end"><span class="dot"></span>Scenario End</span>
        <span class="legend-chip other" title="Number of other scenarios outside this branch that also use the same step">+N other</span>
      </div>

      <div class="toolbar-group">
        <button class="btn primary" id="btn-expand-top" title="Expand the highest-count scenario path from start to finish">Expand top path</button>
        <button class="btn" id="btn-collapse-all" title="Collapse back to starting steps only">Collapse all</button>
        <button class="btn" id="btn-fit" title="Fit expanded graph or top starting steps in view">Fit view</button>
        <div class="zoom-group" aria-label="Zoom controls">
          <button id="btn-zoom-out" title="Zoom out">−</button>
          <button id="btn-zoom-reset" class="zoom-label" title="Reset zoom to 100%">100%</button>
          <button id="btn-zoom-in" title="Zoom in">+</button>
        </div>
        <button class="btn" id="btn-wheel-mode" title="Toggle mouse wheel between Zoom and Vertical Scroll">Wheel: Zoom</button>
        <button class="btn" id="btn-theme" title="Toggle Light / Dark theme">Light</button>
        <button class="btn active-toggle" id="btn-inspector" title="Show or hide the Detail Inspector panel">Inspector</button>
      </div>
    </div>

    <div class="topbar-row">
      <div class="toolbar-group" style="flex: 1 1 auto;">
        <div class="search-wrap">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="11" cy="11" r="8"></circle>
            <path d="m21 21-4.3-4.3"></path>
          </svg>
          <input id="search-input" class="search-input" type="text" placeholder="Search steps, scenarios, or features (press /)" autocomplete="off" />
          <button id="search-clear" class="search-clear" title="Clear search" aria-label="Clear search">×</button>
        </div>

        <select id="domain-select" class="filter-select" title="Filter by feature folder / domain"></select>
        <select id="tag-select" class="filter-select" title="Filter by Gherkin tag"></select>
        <select id="min-count-select" class="filter-select" title="Minimum scenarios per starting step">
          <option value="1">Starts: All (≥1)</option>
          <option value="2">Starts: ≥2 scenarios</option>
          <option value="5">Starts: ≥5 scenarios</option>
          <option value="10">Starts: ≥10 scenarios</option>
          <option value="25">Starts: ≥25 scenarios</option>
        </select>

        <label class="toggle-label" title="Group concrete steps by their canonical Rust StepRegistry typed template">
          <input type="checkbox" id="chk-normalize" />
          <span>Group by step template</span>
        </label>

        <label class="toggle-label" title="Include scenarios tagged @ignore (excluded by default)">
          <input type="checkbox" id="chk-ignore" />
          <span id="ignore-label">Include @ignore</span>
        </label>

        <button class="btn" id="btn-expand-search" style="display:none;" title="Expand branches containing search matches">Expand matches</button>
      </div>

      <div class="tag-chips" id="quick-tag-chips" aria-label="Popular tag filters"></div>
    </div>
  </header>

  <main class="workspace">
    <section class="canvas-pane" id="canvas-pane" aria-label="Interactive behavior test step graph">
      <div class="banner-stack">
        <div class="notice-banner" id="notice-banner" role="status" aria-live="polite">
          <span id="notice-banner-text"></span>
          <button class="btn icon-btn" id="btn-dismiss-notice" title="Dismiss notice" style="padding: 2px 6px;">×</button>
        </div>
        <div class="trace-banner" id="trace-banner">
          <span class="trace-dot"></span>
          <span class="trace-title" id="trace-banner-title"></span>
          <a class="btn ext-link-anchor" id="link-trace-feature" target="_blank" rel="noopener noreferrer" style="padding: 3px 8px; display: none;" title="Open traced scenario .feature line on GitHub">View .feature ↗</a>
          <button class="btn" id="btn-copy-trace-link" style="padding: 3px 8px;" title="Copy direct shareable URL for this scenario">Copy link</button>
          <button class="btn" id="btn-clear-trace" style="padding: 3px 8px;">Clear trace</button>
        </div>
      </div>

      <svg id="graph-svg" xmlns="http://www.w3.org/2000/svg">
        <g id="viewport-g">
          <g id="headers-layer"></g>
          <g id="edges-layer"></g>
          <g id="nodes-layer"></g>
        </g>
      </svg>

      <div class="empty-state" id="empty-state">
        <div class="empty-box">
          <h3>No matching scenarios</h3>
          <p>No behavior test scenarios match the current filter combination. Clear filters or lower the minimum scenario threshold.</p>
          <button class="btn primary" id="btn-reset-filters">Reset all filters</button>
        </div>
      </div>

      <div class="canvas-hud">
        <div class="hud-card" id="hud-breadcrumbs" style="display:none;"></div>
        <div class="hud-card" id="hud-hint">
          Click any step to expand/collapse its branches · Drag to pan · Scroll to zoom · Shift+Scroll to pan
        </div>
      </div>
    </section>

    <aside class="inspector" id="inspector" aria-label="Step and scenario detail inspector">
      <div class="inspector-head">
        <h2 id="inspector-heading">Overview</h2>
        <button class="btn icon-btn" id="btn-close-inspector" title="Hide inspector">×</button>
      </div>
      <div class="inspector-body" id="inspector-body"></div>
    </aside>
  </main>
</div>

<div class="tooltip" id="tooltip" role="tooltip"></div>

<script id="bdd-graph-data" type="application/json">__GRAPH_JSON__</script>
<script>
(() => {
  "use strict";

  const DATA = JSON.parse(document.getElementById("bdd-graph-data").textContent);
  const KIND_NAMES = ["given", "when", "then"];
  const KIND_LABELS = ["GIVEN", "WHEN", "THEN"];
  const SVG_NS = "http://www.w3.org/2000/svg";
  const REPO_BLOB_BASE = typeof DATA.repoBlobBase === "string" ? DATA.repoBlobBase : "";
  const SOURCE_FILES = Array.isArray(DATA.sourceFiles) ? DATA.sourceFiles : [];

  // Layout geometry constants
  const NODE_W = 344;
  const NODE_H = 56;
  const END_NODE_W = 200;
  const END_NODE_H = 40;
  const COL_GAP = 104;
  const ROW_GAP = 12;
  const SUBTREE_EXTRA_GAP = 8;
  const PAD_X = 36;
  const PAD_Y = 58;

  // Hydrate scenario lookup helpers from compact Rust-backed payload (v3):
  // scenarios[i] = [id, feat_idx, title, mode, tag_idxs, step_idxs, scenario_line, optional_example_row]
  const ALL_SCENARIOS = DATA.scenarios.map((row, idx) => {
    const id = row[0];
    const feat = DATA.features[row[1]];
    const domain = DATA.domains[feat[2]];
    const tags = row[4].map(ti => DATA.tags[ti]);
    const scenarioLine = typeof row[6] === "number" && row[6] >= 1 ? row[6] : 1;
    const exampleRow = row.length > 7 ? row[7] : null;
    return {
      idx,
      id,
      featurePath: feat[0],
      featureName: feat[1],
      domain,
      title: row[2],
      mode: row[3], // 0 active, 1 ignored, 2 disabled
      tagIndices: row[4],
      tags,
      stepIndices: row[5],
      scenarioLine,
      exampleRow,
      searchBlob: (
        id + "\n" + row[2] + "\n" + feat[0] + "\n" + feat[1] + "\n" + tags.join(" ")
      ).toLowerCase(),
    };
  });

  // Fast deep-link lookup tables (exact id, file_path::scenario_name, lowercase fallbacks)
  const SCENARIO_BY_ID = new Map();
  const SCENARIO_BY_PATH_TITLE = new Map();
  const SCENARIO_BY_LOWER = new Map();
  for (let i = 0; i < ALL_SCENARIOS.length; i++) {
    const sc = ALL_SCENARIOS[i];
    SCENARIO_BY_ID.set(sc.id, sc);
    const pathTitle = `${sc.featurePath}::${sc.title}`;
    if (!SCENARIO_BY_PATH_TITLE.has(pathTitle)) {
      SCENARIO_BY_PATH_TITLE.set(pathTitle, sc);
    }
    const lowerId = sc.id.toLowerCase();
    if (!SCENARIO_BY_LOWER.has(lowerId)) {
      SCENARIO_BY_LOWER.set(lowerId, sc);
    }
    const lowerPathTitle = pathTitle.toLowerCase();
    if (!SCENARIO_BY_LOWER.has(lowerPathTitle)) {
      SCENARIO_BY_LOWER.set(lowerPathTitle, sc);
    }
  }

  // Precompute lowercase step texts and canonical Rust templates for fast search
  const STEP_LOWER = DATA.steps.map(s => s[1].toLowerCase());
  const STEP_TEMPLATE_LOWER = DATA.steps.map(s => DATA.templates[s[2]].toLowerCase());

  // State
  const state = {
    domain: "all",
    tag: "all",
    search: "",
    minCount: 1,
    groupByTemplate: false,
    includeIgnored: false,
    forcedScenarioIdx: null, // Allows deep-linking even to @disabled scenarios
    wheelMode: "zoom", // "zoom" | "scroll"
    theme: "dark",
    inspectorOpen: true,
    inspectorTab: "ending", // "ending" | "all" | "other"
    expanded: new Set(), // node path ids
    selectedId: null,
    tracedScenarioIdx: null,
    // Viewport transform
    tx: 24,
    ty: 14,
    scale: 1,
    // Computed graph
    filteredScenarios: [],
    stepGlobalScenarios: new Map(),
    root: null,
    nodeById: new Map(),
    layoutNodes: [],
    layoutEdges: [],
    maxDepth: 0,
    totalHeight: 0,
    totalWidth: 0,
  };

  // DOM refs
  const svgEl = document.getElementById("graph-svg");
  const viewportG = document.getElementById("viewport-g");
  const headersLayer = document.getElementById("headers-layer");
  const edgesLayer = document.getElementById("edges-layer");
  const nodesLayer = document.getElementById("nodes-layer");
  const canvasPane = document.getElementById("canvas-pane");
  const tooltipEl = document.getElementById("tooltip");
  const emptyStateEl = document.getElementById("empty-state");
  const liveStatsPill = document.getElementById("live-stats-pill");
  const searchInput = document.getElementById("search-input");
  const searchClear = document.getElementById("search-clear");
  const domainSelect = document.getElementById("domain-select");
  const tagSelect = document.getElementById("tag-select");
  const minCountSelect = document.getElementById("min-count-select");
  const chkNormalize = document.getElementById("chk-normalize");
  const chkIgnore = document.getElementById("chk-ignore");
  const ignoreLabel = document.getElementById("ignore-label");
  const quickTagChips = document.getElementById("quick-tag-chips");
  const btnExpandSearch = document.getElementById("btn-expand-search");
  const btnZoomReset = document.getElementById("btn-zoom-reset");
  const btnWheelMode = document.getElementById("btn-wheel-mode");
  const btnTheme = document.getElementById("btn-theme");
  const btnInspector = document.getElementById("btn-inspector");
  const inspectorEl = document.getElementById("inspector");
  const inspectorHeading = document.getElementById("inspector-heading");
  const inspectorBody = document.getElementById("inspector-body");
  const hudBreadcrumbs = document.getElementById("hud-breadcrumbs");
  const hudHint = document.getElementById("hud-hint");
  const traceBanner = document.getElementById("trace-banner");
  const traceBannerTitle = document.getElementById("trace-banner-title");
  const linkTraceFeature = document.getElementById("link-trace-feature");
  const btnCopyTraceLink = document.getElementById("btn-copy-trace-link");
  const noticeBanner = document.getElementById("notice-banner");
  const noticeBannerText = document.getElementById("notice-banner-text");

  // -------------------------------------------------------------------------
  // Helpers
  // -------------------------------------------------------------------------

  function escapeHtml(str) {
    return String(str)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function encodeRepoPath(relPath) {
    return String(relPath)
      .split("/")
      .map(seg => encodeURIComponent(seg))
      .join("/");
  }

  function buildGithubBlobUrl(relPath, line) {
    if (!REPO_BLOB_BASE || !relPath) return null;
    const baseUrl = `${REPO_BLOB_BASE}/${encodeRepoPath(relPath)}`;
    if (typeof line === "number" && Number.isInteger(line) && line >= 1) {
      return `${baseUrl}#L${line}`;
    }
    return baseUrl;
  }

  function formatShortRustPath(sourceFile, sourceLine) {
    if (!sourceFile) return "";
    const stripped = sourceFile.startsWith("crates/chip-bdd/src/")
      ? sourceFile.slice("crates/chip-bdd/src/".length)
      : sourceFile;
    return typeof sourceLine === "number" && sourceLine >= 1
      ? `${stripped}:${sourceLine}`
      : stripped;
  }

  function getNodeSourceLocation(node) {
    if (!node || node.isEndMarker || node.sourceConflict) return null;
    if (
      typeof node.sourceFileIdx !== "number" ||
      node.sourceFileIdx < 0 ||
      node.sourceFileIdx >= SOURCE_FILES.length
    ) {
      return null;
    }
    if (typeof node.sourceLine !== "number" || node.sourceLine < 1) {
      return null;
    }
    return {
      file: SOURCE_FILES[node.sourceFileIdx],
      line: node.sourceLine,
    };
  }

  function svgElCreate(tag, attrs) {
    const el = document.createElementNS(SVG_NS, tag);
    if (attrs) {
      for (const k in attrs) {
        el.setAttribute(k, attrs[k]);
      }
    }
    return el;
  }

  function wrapLines(text, maxCharsPerLine, maxLines) {
    if (text.length <= maxCharsPerLine) return [text];
    const words = text.split(/\s+/);
    const lines = [];
    let cur = "";
    for (let i = 0; i < words.length; i++) {
      const w = words[i];
      if (!cur) {
        cur = w;
      } else if (cur.length + 1 + w.length <= maxCharsPerLine) {
        cur += " " + w;
      } else {
        lines.push(cur);
        cur = w;
        if (lines.length === maxLines - 1) {
          const rest = [cur, ...words.slice(i + 1)].join(" ");
          if (rest.length > maxCharsPerLine) {
            lines.push(rest.slice(0, maxCharsPerLine - 1).trimEnd() + "…");
          } else {
            lines.push(rest);
          }
          return lines;
        }
      }
    }
    if (cur) {
      if (cur.length > maxCharsPerLine) {
        lines.push(cur.slice(0, maxCharsPerLine - 1).trimEnd() + "…");
      } else {
        lines.push(cur);
      }
    }
    return lines.slice(0, maxLines);
  }

  function stepTemplateFor(stepIdx) {
    return DATA.templates[DATA.steps[stepIdx][2]];
  }

  function stepTextFor(stepIdx, groupByTemplate) {
    const st = DATA.steps[stepIdx];
    return groupByTemplate ? DATA.templates[st[2]] : st[1];
  }

  function stepKeyFor(stepIdx, groupByTemplate) {
    const st = DATA.steps[stepIdx];
    return st[0] + "|" + (groupByTemplate ? DATA.templates[st[2]] : st[1]);
  }

  // -------------------------------------------------------------------------
  // Deep-Linking & Clipboard Helpers (specs/14-bdd-step-graph.md §6)
  // -------------------------------------------------------------------------

  function showNotice(msg) {
    noticeBannerText.textContent = msg;
    noticeBanner.classList.add("visible");
  }

  function hideNotice() {
    noticeBanner.classList.remove("visible");
    noticeBannerText.textContent = "";
  }

  function extractUrlParam(raw, key) {
    if (!raw) return null;
    const cleaned = raw.replace(/^[#?]/, "");
    if (!cleaned) return null;
    const parts = cleaned.split("&");
    for (let i = 0; i < parts.length; i++) {
      const eq = parts[i].indexOf("=");
      if (eq === -1) continue;
      if (parts[i].slice(0, eq) === key) {
        const val = parts[i].slice(eq + 1);
        try {
          return decodeURIComponent(val);
        } catch (_err) {
          return val;
        }
      }
    }
    return null;
  }

  function readScenarioParamFromUrl() {
    // Hash takes precedence over query string so offline file:// links work cleanly.
    const fromHash = extractUrlParam(window.location.hash, "scenario");
    if (fromHash !== null && fromHash.trim() !== "") {
      return { value: fromHash, source: "hash" };
    }
    const fromQuery = extractUrlParam(window.location.search, "scenario");
    if (fromQuery !== null && fromQuery.trim() !== "") {
      return { value: fromQuery, source: "search" };
    }
    return null;
  }

  function lookupScenarioCandidate(candidate) {
    if (!candidate) return null;
    const exact = SCENARIO_BY_ID.get(candidate);
    if (exact) return exact;
    const byPathTitle = SCENARIO_BY_PATH_TITLE.get(candidate);
    if (byPathTitle) return byPathTitle;
    const stripped = candidate.startsWith("behavior/")
      ? candidate.slice("behavior/".length)
      : `behavior/${candidate}`;
    const exactStripped = SCENARIO_BY_ID.get(stripped) || SCENARIO_BY_PATH_TITLE.get(stripped);
    if (exactStripped) return exactStripped;
    return (
      SCENARIO_BY_LOWER.get(candidate.toLowerCase()) ||
      SCENARIO_BY_LOWER.get(stripped.toLowerCase()) ||
      null
    );
  }

  function findScenarioByTarget(rawTarget, source) {
    const trimmed = String(rawTarget || "").trim();
    if (!trimmed) return null;
    const direct = lookupScenarioCandidate(trimmed);
    if (direct) return direct;
    if (source === "search" && trimmed.includes("+")) {
      const plusDecoded = lookupScenarioCandidate(trimmed.replace(/\+/g, " "));
      if (plusDecoded) return plusDecoded;
    }
    return null;
  }

  function buildScenarioShareUrl(sc) {
    const base = window.location.href.split("#")[0];
    return `${base}#scenario=${encodeURIComponent(sc.id)}`;
  }

  function syncUrlHashForScenario(sc) {
    try {
      const nextHash = `#scenario=${encodeURIComponent(sc.id)}`;
      if (window.location.hash !== nextHash) {
        history.replaceState(null, "", nextHash);
      }
    } catch (_err) {
      // Ignore restricted history API contexts.
    }
  }

  function clearScenarioUrlHash() {
    try {
      if (extractUrlParam(window.location.hash, "scenario") !== null) {
        history.replaceState(null, "", window.location.pathname + window.location.search);
      }
    } catch (_err) {
      // Ignore restricted history API contexts.
    }
  }

  function copyTextToClipboard(text, onDone) {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
      navigator.clipboard.writeText(text).then(
        () => onDone(true),
        () => onDone(fallbackExecCommandCopy(text))
      );
      return;
    }
    onDone(fallbackExecCommandCopy(text));
  }

  function fallbackExecCommandCopy(text) {
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.setAttribute("readonly", "");
      ta.style.position = "fixed";
      ta.style.top = "-1000px";
      ta.style.left = "-1000px";
      document.body.appendChild(ta);
      ta.select();
      ta.setSelectionRange(0, text.length);
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      return Boolean(ok);
    } catch (_err) {
      return false;
    }
  }

  function flashCopyFeedback(btn, ok) {
    if (!btn) return;
    const prev = btn.dataset.origLabel || btn.textContent;
    btn.dataset.origLabel = prev;
    btn.textContent = ok ? "Copied" : "Copy failed";
    btn.classList.toggle("copied", ok);
    clearTimeout(btn._copyTimer);
    btn._copyTimer = setTimeout(() => {
      btn.textContent = prev;
      btn.classList.remove("copied");
    }, 1600);
  }

  function openDeepLinkedScenario(rawTarget, source) {
    const sc = findScenarioByTarget(rawTarget, source);
    if (!sc) {
      showNotice(`Scenario not found: ${rawTarget}`);
      return false;
    }
    hideNotice();

    // Ensure the requested scenario is reachable regardless of lifecycle or active filters.
    if (sc.mode === 1 && !state.includeIgnored) {
      state.includeIgnored = true;
      chkIgnore.checked = true;
    }
    if (sc.mode === 2) {
      state.forcedScenarioIdx = sc.idx;
    }
    if (state.domain !== "all" && sc.domain !== state.domain) {
      state.domain = "all";
      domainSelect.value = "all";
    }
    if (state.tag !== "all" && !sc.tags.includes(state.tag)) {
      state.tag = "all";
      tagSelect.value = "all";
      syncQuickTagChips();
    }
    const q = state.search.trim().toLowerCase();
    if (q && !scenarioMatchesSearch(sc, q)) {
      state.search = "";
      searchInput.value = "";
      searchClear.classList.remove("visible");
    }
    if (state.minCount > 1) {
      state.minCount = 1;
      minCountSelect.value = "1";
    }

    rebuildTrie();
    setInspectorOpen(true);
    state.inspectorTab = "ending";
    traceScenario(sc.idx, { updateUrl: false });
    return true;
  }

  // -------------------------------------------------------------------------
  // Populate Filter Dropdowns & Quick Tag Pills
  // -------------------------------------------------------------------------

  function initFilters() {
    ignoreLabel.textContent =
      `Include @ignore (${DATA.summary.ignoredScenarios})`;

    // Domains with active counts
    const domainCounts = new Map();
    for (const sc of ALL_SCENARIOS) {
      if (sc.mode === 0) {
        domainCounts.set(sc.domain, (domainCounts.get(sc.domain) || 0) + 1);
      }
    }
    domainSelect.innerHTML = "";
    const optAllD = document.createElement("option");
    optAllD.value = "all";
    optAllD.textContent = `All domains (${DATA.domains.length})`;
    domainSelect.appendChild(optAllD);
    for (const d of DATA.domains) {
      const opt = document.createElement("option");
      opt.value = d;
      opt.textContent = `${d} (${domainCounts.get(d) || 0})`;
      domainSelect.appendChild(opt);
    }

    // Tags sorted by scenario frequency
    const tagCounts = new Map();
    for (const sc of ALL_SCENARIOS) {
      if (sc.mode !== 0) continue;
      for (const t of sc.tags) {
        tagCounts.set(t, (tagCounts.get(t) || 0) + 1);
      }
    }
    const tagsByFreq = [...DATA.tags].sort(
      (a, b) => (tagCounts.get(b) || 0) - (tagCounts.get(a) || 0) || a.localeCompare(b)
    );
    tagSelect.innerHTML = "";
    const optAllT = document.createElement("option");
    optAllT.value = "all";
    optAllT.textContent = `All tags (${DATA.tags.length})`;
    tagSelect.appendChild(optAllT);
    for (const t of tagsByFreq) {
      const c = tagCounts.get(t) || 0;
      const opt = document.createElement("option");
      opt.value = t;
      opt.textContent = `${t} (${c})`;
      tagSelect.appendChild(opt);
    }

    // Top 7 quick tag chips (excluding @ignore / @disabled)
    const quickTags = tagsByFreq.filter(t => t !== "@ignore" && t !== "@disabled").slice(0, 7);
    quickTagChips.innerHTML = "";
    for (const t of quickTags) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "tag-chip";
      btn.dataset.tag = t;
      btn.textContent = t;
      btn.title = `Filter by ${t} (${tagCounts.get(t) || 0} active scenarios)`;
      btn.addEventListener("click", () => {
        state.tag = state.tag === t ? "all" : t;
        tagSelect.value = state.tag;
        syncQuickTagChips();
        rebuildAndRender({ preserveAnchor: false, resetView: true });
      });
      quickTagChips.appendChild(btn);
    }
  }

  function syncQuickTagChips() {
    for (const el of quickTagChips.querySelectorAll(".tag-chip")) {
      el.classList.toggle("active", el.dataset.tag === state.tag);
    }
  }

  // -------------------------------------------------------------------------
  // Live Trie Construction from Filtered Scenarios
  // -------------------------------------------------------------------------

  function scenarioMatchesSearch(sc, queryLower) {
    if (!queryLower) return true;
    if (sc.searchBlob.includes(queryLower)) return true;
    const stepLookup = state.groupByTemplate ? STEP_TEMPLATE_LOWER : STEP_LOWER;
    for (let i = 0; i < sc.stepIndices.length; i++) {
      if (stepLookup[sc.stepIndices[i]].includes(queryLower)) return true;
    }
    return false;
  }

  function rebuildTrie() {
    const q = state.search.trim().toLowerCase();
    const filtered = [];
    for (let i = 0; i < ALL_SCENARIOS.length; i++) {
      const sc = ALL_SCENARIOS[i];
      if (sc.mode === 2 && state.forcedScenarioIdx !== sc.idx) continue; // disabled excluded unless deep-linked
      if (sc.mode === 1 && !state.includeIgnored) continue;
      if (state.domain !== "all" && sc.domain !== state.domain) continue;
      if (state.tag !== "all" && !sc.tags.includes(state.tag)) continue;
      if (q && !scenarioMatchesSearch(sc, q)) continue;
      if (sc.stepIndices.length === 0) continue;
      filtered.push(sc);
    }

    const root = {
      id: "root",
      parent: null,
      depth: -1,
      kind: -1,
      text: "",
      template: "",
      count: 0,
      childrenMap: new Map(),
      children: [],
      terminalScenarios: [],
      scenarioIndices: [],
      searchMatch: false,
    };

    const nodeById = new Map();
    nodeById.set("root", root);

    // Count distinct scenarios across the active filtered set using each step key anywhere
    const stepGlobalScenarios = new Map();
    for (let i = 0; i < filtered.length; i++) {
      const sc = filtered[i];
      const seenKeys = new Set();
      for (let d = 0; d < sc.stepIndices.length; d++) {
        const key = stepKeyFor(sc.stepIndices[d], state.groupByTemplate);
        if (!seenKeys.has(key)) {
          seenKeys.add(key);
          let list = stepGlobalScenarios.get(key);
          if (!list) {
            list = [];
            stepGlobalScenarios.set(key, list);
          }
          list.push(sc.idx);
        }
      }
    }

    for (let i = 0; i < filtered.length; i++) {
      const sc = filtered[i];
      root.count++;
      root.scenarioIndices.push(sc.idx);
      let node = root;
      for (let d = 0; d < sc.stepIndices.length; d++) {
        const sIdx = sc.stepIndices[d];
        const st = DATA.steps[sIdx];
        const kind = st[0];
        const tpl = DATA.templates[st[2]];
        const srcFileIdx = st.length > 3 ? st[3] : -1;
        const srcLine = st.length > 4 ? st[4] : 0;
        const text = state.groupByTemplate ? tpl : st[1];
        const key = kind + "|" + text;
        let child = node.childrenMap.get(key);
        if (!child) {
          const id = node.id === "root" ? `0:${key}` : `${node.id}\x1f${key}`;
          child = {
            id,
            parent: node,
            depth: d,
            kind,
            text,
            template: tpl,
            sourceFileIdx: srcFileIdx,
            sourceLine: srcLine,
            sourceConflict: false,
            stepKey: key,
            count: 0,
            globalCount: 0,
            otherCount: 0,
            childrenMap: new Map(),
            children: [],
            terminalScenarios: [],
            scenarioIndices: [],
            searchMatch: Boolean(q && text.toLowerCase().includes(q)),
          };
          node.childrenMap.set(key, child);
          nodeById.set(id, child);
        } else if (srcFileIdx >= 0 && srcLine >= 1) {
          if (child.sourceFileIdx < 0) {
            child.sourceFileIdx = srcFileIdx;
            child.sourceLine = srcLine;
          } else if (child.sourceFileIdx !== srcFileIdx || child.sourceLine !== srcLine) {
            child.sourceConflict = true;
          }
        }
        child.count++;
        child.scenarioIndices.push(sc.idx);
        node = child;
      }
      node.terminalScenarios.push(sc.idx);
    }

    // Sort children by count descending, then phase order, then text; attach global/other counts
    function finalize(node) {
      if (node.id !== "root") {
        const allForStep = stepGlobalScenarios.get(node.stepKey);
        node.globalCount = allForStep ? allForStep.length : node.count;
        node.otherCount = Math.max(0, node.globalCount - node.count);
      }
      node.children = [...node.childrenMap.values()].sort(
        (a, b) => b.count - a.count || a.kind - b.kind || a.text.localeCompare(b.text)
      );
      for (let i = 0; i < node.children.length; i++) {
        finalize(node.children[i]);
      }
    }
    finalize(root);

    // Apply minCount filter to starting steps (depth 0)
    if (state.minCount > 1) {
      root.children = root.children.filter(c => c.count >= state.minCount);
    }

    state.filteredScenarios = filtered;
    state.stepGlobalScenarios = stepGlobalScenarios;
    state.root = root;
    state.nodeById = nodeById;

    // Prune expanded & selected IDs that no longer exist
    for (const id of [...state.expanded]) {
      const n = nodeById.get(id);
      if (!n || (n.depth === 0 && !root.children.includes(n))) {
        state.expanded.delete(id);
      }
    }
    if (state.selectedId && !nodeById.has(state.selectedId)) {
      state.selectedId = null;
    }
    if (
      state.tracedScenarioIdx !== null &&
      !filtered.some(sc => sc.idx === state.tracedScenarioIdx)
    ) {
      state.tracedScenarioIdx = null;
    }
  }

  // -------------------------------------------------------------------------
  // Hierarchical Left-to-Right Tree Layout
  // -------------------------------------------------------------------------

  function computeLayout() {
    const layoutNodes = [];
    const layoutEdges = [];
    let maxDepth = 0;

    function getVisualChildren(node) {
      if (!state.expanded.has(node.id)) return [];
      const kids = node.children.slice();
      // When a node has BOTH continuing branches AND scenarios ending directly here,
      // show a compact violet terminal leaf so branch counts visibly sum to node.count.
      if (node.terminalScenarios.length > 0 && kids.length > 0) {
        kids.push({
          id: `${node.id}\x1f__END__`,
          parent: node,
          depth: node.depth + 1,
          kind: 3, // end marker
          isEndMarker: true,
          text: `${node.terminalScenarios.length} scenario${node.terminalScenarios.length === 1 ? "" : "s"} end here`,
          count: node.terminalScenarios.length,
          children: [],
          terminalScenarios: node.terminalScenarios,
          scenarioIndices: node.terminalScenarios,
          searchMatch: false,
        });
      }
      return kids;
    }

    // Pass 1: measure vertical span needed for each visible subtree
    const spanCache = new Map();
    function measureSpan(node) {
      const baseH = node.isEndMarker ? END_NODE_H : NODE_H;
      const kids = getVisualChildren(node);
      if (kids.length === 0) {
        spanCache.set(node.id, baseH);
        return baseH;
      }
      let sum = 0;
      for (let i = 0; i < kids.length; i++) {
        sum += measureSpan(kids[i]);
        if (i > 0) sum += ROW_GAP;
      }
      const total = Math.max(baseH, sum);
      spanCache.set(node.id, total);
      return total;
    }

    const roots = state.root ? state.root.children : [];
    for (let i = 0; i < roots.length; i++) {
      measureSpan(roots[i]);
    }

    // Pass 2: assign (x, y) coordinates.
    // For small fan-outs (<= 6 children), center parent vertically against its children.
    // For large fan-outs (> 6 children), top-align parent with its highest-count child
    // so clicking a high-traffic step immediately reveals its top branches right beside it.
    function placeNode(node, topY) {
      const w = node.isEndMarker ? END_NODE_W : NODE_W;
      const h = node.isEndMarker ? END_NODE_H : NODE_H;
      const x = PAD_X + node.depth * (NODE_W + COL_GAP);
      if (node.depth > maxDepth) maxDepth = node.depth;

      const kids = getVisualChildren(node);
      let y;
      if (kids.length === 0) {
        y = topY;
      } else {
        let curY = topY;
        const childPositions = [];
        for (let i = 0; i < kids.length; i++) {
          const child = kids[i];
          const cSpan = spanCache.get(child.id);
          const placed = placeNode(child, curY);
          childPositions.push(placed);
          curY += cSpan + ROW_GAP;
        }
        if (kids.length <= 6) {
          const firstCy = childPositions[0].y + childPositions[0].h / 2;
          const last = childPositions[childPositions.length - 1];
          const lastCy = last.y + last.h / 2;
          y = (firstCy + lastCy) / 2 - h / 2;
        } else {
          y = childPositions[0].y;
        }

        const parentObj = { node, x, y, w, h };
        layoutNodes.push(parentObj);
        for (let i = 0; i < childPositions.length; i++) {
          layoutEdges.push({
            from: parentObj,
            to: childPositions[i],
            count: childPositions[i].node.count,
            parentCount: node.count,
            kind: childPositions[i].node.kind,
          });
        }
        return parentObj;
      }

      const obj = { node, x, y, w, h };
      layoutNodes.push(obj);
      return obj;
    }

    let cursorY = PAD_Y;
    for (let i = 0; i < roots.length; i++) {
      const r = roots[i];
      const rSpan = spanCache.get(r.id);
      placeNode(r, cursorY);
      cursorY += rSpan + ROW_GAP + (state.expanded.has(r.id) ? SUBTREE_EXTRA_GAP : 0);
    }

    state.layoutNodes = layoutNodes;
    state.layoutEdges = layoutEdges;
    state.maxDepth = maxDepth;
    state.totalHeight = Math.max(cursorY + 40, 300);
    state.totalWidth = PAD_X * 2 + (maxDepth + 1) * NODE_W + maxDepth * COL_GAP;
  }

  // -------------------------------------------------------------------------
  // Trace & Ancestor Sets for Highlighting
  // -------------------------------------------------------------------------

  function computeHighlightSets() {
    const tracedNodeIds = new Set();
    const tracedEdgeKeys = new Set();
    if (state.tracedScenarioIdx !== null) {
      const sc = ALL_SCENARIOS[state.tracedScenarioIdx];
      let cur = state.root;
      for (let d = 0; d < sc.stepIndices.length; d++) {
        const key = stepKeyFor(sc.stepIndices[d], state.groupByTemplate);
        const nxt = cur ? cur.childrenMap.get(key) : null;
        if (!nxt) break;
        tracedNodeIds.add(nxt.id);
        if (cur.id !== "root") {
          tracedEdgeKeys.add(cur.id + "->" + nxt.id);
        }
        cur = nxt;
      }
      if (cur && cur.id !== "root" && state.expanded.has(cur.id) && cur.children.length > 0) {
        const endId = `${cur.id}\x1f__END__`;
        tracedNodeIds.add(endId);
        tracedEdgeKeys.add(cur.id + "->" + endId);
      }
    }

    const ancestorIds = new Set();
    const ancestorEdgeKeys = new Set();
    if (state.selectedId) {
      let cur = state.nodeById.get(state.selectedId);
      while (cur && cur.id !== "root") {
        ancestorIds.add(cur.id);
        if (cur.parent && cur.parent.id !== "root") {
          ancestorEdgeKeys.add(cur.parent.id + "->" + cur.id);
        }
        cur = cur.parent;
      }
    }

    return { tracedNodeIds, tracedEdgeKeys, ancestorIds, ancestorEdgeKeys };
  }

  // -------------------------------------------------------------------------
  // SVG Rendering
  // -------------------------------------------------------------------------

  function applyViewportTransform() {
    viewportG.setAttribute(
      "transform",
      `translate(${state.tx.toFixed(1)}, ${state.ty.toFixed(1)}) scale(${state.scale.toFixed(4)})`
    );
    btnZoomReset.textContent = `${Math.round(state.scale * 100)}%`;
  }

  function renderGraph() {
    headersLayer.innerHTML = "";
    edgesLayer.innerHTML = "";
    nodesLayer.innerHTML = "";

    const hasNodes = state.layoutNodes.length > 0;
    emptyStateEl.classList.toggle("visible", !hasNodes);

    // Update top stats pill
    const visibleStarts = state.root ? state.root.children.length : 0;
    const shownScenarios = state.root
      ? state.root.children.reduce((acc, c) => acc + c.count, 0)
      : 0;
    liveStatsPill.innerHTML =
      `<strong>${shownScenarios.toLocaleString()}</strong> scenarios · ` +
      `<strong>${visibleStarts.toLocaleString()}</strong> start step${visibleStarts === 1 ? "" : "s"} · ` +
      `${state.expanded.size} expanded`;

    // Show "Expand matches" button when searching and there are deep matches
    const hasQuery = state.search.trim().length > 0;
    btnExpandSearch.style.display = hasQuery && hasNodes ? "inline-flex" : "none";

    // Trace banner
    if (state.tracedScenarioIdx !== null) {
      const sc = ALL_SCENARIOS[state.tracedScenarioIdx];
      traceBannerTitle.textContent = `Tracing (${sc.stepIndices.length} steps): ${sc.title}`;
      const traceFeatureUrl = buildGithubBlobUrl(sc.featurePath, sc.scenarioLine);
      if (traceFeatureUrl) {
        linkTraceFeature.href = traceFeatureUrl;
        linkTraceFeature.title = `Open ${sc.featurePath}:${sc.scenarioLine} on GitHub`;
        linkTraceFeature.style.display = "inline-flex";
      } else {
        linkTraceFeature.removeAttribute("href");
        linkTraceFeature.style.display = "none";
      }
      traceBanner.classList.add("visible");
    } else {
      linkTraceFeature.removeAttribute("href");
      linkTraceFeature.style.display = "none";
      traceBanner.classList.remove("visible");
    }

    if (!hasNodes) {
      renderBreadcrumbs();
      renderInspector();
      return;
    }

    const { tracedNodeIds, tracedEdgeKeys, ancestorIds, ancestorEdgeKeys } =
      computeHighlightSets();
    const isTracing = tracedNodeIds.size > 0;

    // 1. Render column headers
    const headersFrag = document.createDocumentFragment();
    for (let col = 0; col <= state.maxDepth; col++) {
      const cx = PAD_X + col * (NODE_W + COL_GAP);
      const g = svgElCreate("g", { transform: `translate(${cx}, 14)` });
      g.appendChild(
        svgElCreate("rect", {
          class: "col-header-bg",
          x: 0,
          y: 0,
          width: NODE_W,
          height: 28,
          rx: 7,
        })
      );
      const label = svgElCreate("text", {
        class: "col-header-text",
        x: 12,
        y: 18,
      });
      label.textContent =
        col === 0
          ? `STEP 1 · STARTING STEPS (${visibleStarts})`
          : `STEP ${col + 1}`;
      g.appendChild(label);
      headersFrag.appendChild(g);
    }
    headersLayer.appendChild(headersFrag);

    // 2. Render cubic Bézier edges with flow-weighted stroke and count pill
    const edgesFrag = document.createDocumentFragment();
    for (let i = 0; i < state.layoutEdges.length; i++) {
      const e = state.layoutEdges[i];
      const x1 = e.from.x + e.from.w;
      const y1 = e.from.y + e.from.h / 2;
      const x2 = e.to.x;
      const y2 = e.to.y + e.to.h / 2;
      const dx = Math.max(42, (x2 - x1) * 0.52);
      const dPath = `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;

      const kindClass = e.kind === 3 ? "kind-end" : `kind-${KIND_NAMES[e.kind]}`;
      const edgeKey = e.from.node.id + "->" + e.to.node.id;
      const isTraced = tracedEdgeKeys.has(edgeKey);
      const isAnc = ancestorEdgeKeys.has(edgeKey);

      const ratio = e.parentCount > 0 ? e.count / e.parentCount : 0;
      const strokeW = isTraced
        ? Math.max(3.2, 2 + ratio * 4.5)
        : Math.max(1.5, 1.3 + Math.sqrt(ratio) * 4.2);

      let pathClass = `edge-path ${kindClass}`;
      if (isTraced) pathClass += " traced";
      else if (isTracing) pathClass += " dimmed";
      else if (isAnc) pathClass += " ancestor";

      edgesFrag.appendChild(
        svgElCreate("path", {
          class: pathClass,
          d: dPath,
          "stroke-width": strokeW.toFixed(2),
        })
      );

      // Edge count pill positioned along curve near target (t = 0.72)
      const t = 0.72;
      const mt = 1 - t;
      const bx =
        mt * mt * mt * x1 +
        3 * mt * mt * t * (x1 + dx) +
        3 * mt * t * t * (x2 - dx) +
        t * t * t * x2;
      const by =
        mt * mt * mt * y1 +
        3 * mt * mt * t * y1 +
        3 * mt * t * t * y2 +
        t * t * t * y2;

      const countStr = String(e.count);
      const pillW = Math.max(24, countStr.length * 7 + 12);
      const pillH = 18;
      const badgeG = svgElCreate("g", {
        opacity: isTracing && !isTraced ? "0.22" : "1",
      });
      badgeG.appendChild(
        svgElCreate("rect", {
          class: `edge-badge-rect ${kindClass}${isTraced ? " traced" : ""}`,
          x: (bx - pillW / 2).toFixed(1),
          y: (by - pillH / 2).toFixed(1),
          width: pillW,
          height: pillH,
          rx: 9,
        })
      );
      const badgeText = svgElCreate("text", {
        class: `edge-badge-text ${kindClass}${isTraced ? " traced" : ""}`,
        x: bx.toFixed(1),
        y: by.toFixed(1),
      });
      badgeText.textContent = countStr;
      badgeG.appendChild(badgeText);
      edgesFrag.appendChild(badgeG);
    }
    edgesLayer.appendChild(edgesFrag);

    // 3. Render step nodes
    const nodesFrag = document.createDocumentFragment();
    for (let i = 0; i < state.layoutNodes.length; i++) {
      const item = state.layoutNodes[i];
      const node = item.node;
      const kindClass = node.isEndMarker
        ? "kind-end"
        : `kind-${KIND_NAMES[node.kind]}`;
      const isExpanded = state.expanded.has(node.id);
      const isSelected = state.selectedId === node.id;
      const isTraced = tracedNodeIds.has(node.id);

      let cls = `node-g ${kindClass}`;
      if (isExpanded) cls += " expanded";
      if (isSelected) cls += " selected";
      if (isTraced) cls += " traced";
      else if (isTracing) cls += " dimmed";
      if (node.searchMatch && !isTraced) cls += " search-match";

      const g = svgElCreate("g", {
        class: cls,
        transform: `translate(${item.x}, ${item.y})`,
        "data-node-id": node.id,
      });

      // Card background
      g.appendChild(
        svgElCreate("rect", {
          class: "node-card",
          x: 0,
          y: 0,
          width: item.w,
          height: item.h,
          rx: 9,
        })
      );

      // Left phase color stripe
      g.appendChild(
        svgElCreate("rect", {
          class: `node-stripe ${kindClass}`,
          x: 0,
          y: 0,
          width: 5,
          height: item.h,
          rx: 2.5,
        })
      );

      if (node.isEndMarker) {
        // Compact violet terminal marker card
        g.appendChild(
          svgElCreate("rect", {
            class: "node-phase-pill kind-end",
            x: 13,
            y: 11,
            width: 34,
            height: 18,
            rx: 5,
          })
        );
        const endLbl = svgElCreate("text", {
          class: "node-phase-text kind-end",
          x: 20,
          y: 23,
        });
        endLbl.textContent = "END";
        g.appendChild(endLbl);

        const endTxt = svgElCreate("text", {
          class: "node-step-text",
          x: 55,
          y: 24,
        });
        endTxt.textContent = node.text;
        g.appendChild(endTxt);
      } else {
        // Phase pill (GIVEN / WHEN / THEN)
        const hasKids = node.children.length > 0;
        const phaseW = node.kind === 0 ? 40 : 38;
        g.appendChild(
          svgElCreate("rect", {
            class: `node-phase-pill ${kindClass}`,
            x: 13,
            y: 8,
            width: phaseW,
            height: 16,
            rx: 4,
          })
        );
        const phaseTxt = svgElCreate("text", {
          class: `node-phase-text ${kindClass}`,
          x: 18,
          y: 19,
        });
        phaseTxt.textContent = KIND_LABELS[node.kind];
        g.appendChild(phaseTxt);

        // Prominent scenario count pill on top-right
        const countStr = String(node.count);
        const cPillW = Math.max(34, countStr.length * 7.8 + 14);
        const cPillX = item.w - cPillW - (hasKids ? 22 : 10);

        // Next branches metadata next to phase pill
        const endCnt = node.terminalScenarios.length;
        const otherCnt = node.otherCount || 0;
        let metaX = 13 + phaseW + 8;

        if (hasKids) {
          const metaStr = `${isExpanded ? "▾" : "▸"} ${node.children.length} next`;
          const metaTxt = svgElCreate("text", {
            class: "node-meta-text",
            x: metaX,
            y: 19,
          });
          metaTxt.textContent = metaStr;
          g.appendChild(metaTxt);
          metaX += Math.round(metaStr.length * 6.0) + 8;
        }

        // Secondary "+N other" pill right next to the primary branch count pill
        let rightLimitX = cPillX;
        if (otherCnt > 0) {
          let otherStr = `+${otherCnt} other`;
          let opW = Math.max(54, Math.round(otherStr.length * 6.2) + 12);
          if (cPillX - 6 - opW < metaX + 4) {
            otherStr = `+${otherCnt}`;
            opW = Math.max(30, Math.round(otherStr.length * 6.5) + 10);
          }
          const opX = cPillX - 6 - opW;
          if (opX >= metaX + 2) {
            const otherG = svgElCreate("g");
            const otherTitle = svgElCreate("title");
            otherTitle.textContent =
              `Used in ${otherCnt} other scenario${otherCnt === 1 ? "" : "s"} outside this branch ` +
              `(total ${node.globalCount} across filtered suite)`;
            otherG.appendChild(otherTitle);
            otherG.appendChild(
              svgElCreate("rect", {
                class: "node-other-pill",
                x: opX,
                y: 8,
                width: opW,
                height: 18,
                rx: 9,
              })
            );
            const opTxt = svgElCreate("text", {
              class: "node-other-text",
              x: opX + opW / 2,
              y: 17,
            });
            opTxt.textContent = otherStr;
            otherG.appendChild(opTxt);
            g.appendChild(otherG);
            rightLimitX = opX;
          }
        }

        if (endCnt > 0) {
          const endStr = `✓ ${endCnt} end`;
          const epW = Math.max(44, Math.round(endStr.length * 6.1) + 10);
          if (metaX + epW < rightLimitX - 6) {
            g.appendChild(
              svgElCreate("rect", {
                class: "node-end-pill",
                x: metaX,
                y: 8,
                width: epW,
                height: 16,
                rx: 4,
              })
            );
            const epTxt = svgElCreate("text", {
              class: "node-end-text",
              x: metaX + 5,
              y: 19,
            });
            epTxt.textContent = endStr;
            g.appendChild(epTxt);
          }
        }

        g.appendChild(
          svgElCreate("rect", {
            class: `node-count-pill ${kindClass}`,
            x: cPillX,
            y: 7,
            width: cPillW,
            height: 20,
            rx: 10,
          })
        );
        const cTxt = svgElCreate("text", {
          class: `node-count-text ${kindClass}`,
          x: cPillX + cPillW / 2,
          y: 17,
        });
        cTxt.textContent = countStr;
        g.appendChild(cTxt);

        // Expand/collapse indicator glyph on right edge
        if (hasKids) {
          const chev = svgElCreate("text", {
            class: "node-chevron",
            x: item.w - 12,
            y: item.h / 2,
          });
          chev.textContent = isExpanded ? "▾" : "▸";
          g.appendChild(chev);
        }

        // Step text (1 or 2 crisp lines)
        const lines = wrapLines(node.text, 45, 2);
        if (lines.length === 1) {
          const t1 = svgElCreate("text", {
            class: "node-step-text",
            x: 13,
            y: 41,
          });
          t1.textContent = lines[0];
          g.appendChild(t1);
        } else {
          const t1 = svgElCreate("text", {
            class: "node-step-text",
            x: 13,
            y: 36,
          });
          t1.textContent = lines[0];
          g.appendChild(t1);
          const t2 = svgElCreate("text", {
            class: "node-step-text",
            x: 13,
            y: 49.5,
          });
          t2.textContent = lines[1];
          g.appendChild(t2);
        }
      }

      // Events
      g.addEventListener("mouseenter", ev => showTooltip(ev, node));
      g.addEventListener("mousemove", moveTooltip);
      g.addEventListener("mouseleave", hideTooltip);
      g.addEventListener("click", ev => {
        ev.stopPropagation();
        if (didDrag) return;
        handleNodeClick(node);
      });

      nodesFrag.appendChild(g);
    }
    nodesLayer.appendChild(nodesFrag);

    applyViewportTransform();
    renderBreadcrumbs();
    renderInspector();
  }

  // -------------------------------------------------------------------------
  // Node Click, Expansion & Smooth Anchor Preservation
  // -------------------------------------------------------------------------

  function findLayoutItem(nodeId) {
    for (let i = 0; i < state.layoutNodes.length; i++) {
      if (state.layoutNodes[i].node.id === nodeId) return state.layoutNodes[i];
    }
    return null;
  }

  function handleNodeClick(node) {
    if (node.isEndMarker) {
      state.selectedId = node.parent.id;
      state.inspectorTab = "ending";
      renderGraph();
      return;
    }

    const oldItem = findLayoutItem(node.id);
    const oldX = oldItem ? oldItem.x : 0;
    const oldY = oldItem ? oldItem.y : 0;

    state.selectedId = node.id;
    let justExpanded = false;

    if (node.children.length > 0) {
      if (state.expanded.has(node.id)) {
        state.expanded.delete(node.id);
        const prefix = node.id + "\x1f";
        for (const eid of [...state.expanded]) {
          if (eid.startsWith(prefix)) state.expanded.delete(eid);
        }
      } else {
        state.expanded.add(node.id);
        justExpanded = true;
      }
    }

    computeLayout();

    // Keep clicked node anchored at its exact screen position so layout shifts never disorient!
    const newItem = findLayoutItem(node.id);
    if (oldItem && newItem) {
      state.tx += (oldX - newItem.x) * state.scale;
      state.ty += (oldY - newItem.y) * state.scale;

      // If we just expanded and the next column extends past the right edge, gently pan horizontally
      if (justExpanded) {
        const rect = canvasPane.getBoundingClientRect();
        const nextColRightWorld = newItem.x + NODE_W + COL_GAP + NODE_W + 40;
        const nextColRightScreen = nextColRightWorld * state.scale + state.tx;
        if (nextColRightScreen > rect.width) {
          const shift = Math.min(
            nextColRightScreen - rect.width,
            Math.max(0, newItem.x * state.scale + state.tx - 40)
          );
          state.tx -= shift;
        }
      }
    }

    renderGraph();
  }

  function focusNode(nodeId, autoExpand) {
    const node = state.nodeById.get(nodeId);
    if (!node) return;
    // Expand all ancestors so node is visible
    let anc = node.parent;
    while (anc && anc.id !== "root") {
      state.expanded.add(anc.id);
      anc = anc.parent;
    }
    if (autoExpand && node.children.length > 0) {
      state.expanded.add(node.id);
    }
    state.selectedId = node.id;
    computeLayout();

    const item = findLayoutItem(node.id);
    if (item) {
      const rect = canvasPane.getBoundingClientRect();
      const targetScreenX = Math.min(rect.width * 0.28, 220);
      const targetScreenY = rect.height * 0.34;
      state.tx = targetScreenX - item.x * state.scale;
      state.ty = targetScreenY - item.y * state.scale;
    }
    renderGraph();
  }

  function traceScenario(scIdx, opts) {
    const options = opts || {};
    const updateUrl = options.updateUrl !== false;
    const sc = ALL_SCENARIOS[scIdx];
    if (!sc) return;

    // If the traced scenario's starting step was hidden by minCount, relax minCount so its path is visible
    if (state.root && sc.stepIndices.length > 0) {
      const startKey = stepKeyFor(sc.stepIndices[0], state.groupByTemplate);
      const startNode = state.root.childrenMap.get(startKey);
      if (startNode && !state.root.children.includes(startNode)) {
        state.minCount = 1;
        minCountSelect.value = "1";
        rebuildTrie();
      }
    }
    state.tracedScenarioIdx = scIdx;
    if (updateUrl) {
      syncUrlHashForScenario(sc);
    }

    // Expand every step along this scenario's path
    let cur = state.root;
    let lastNode = null;
    for (let d = 0; d < sc.stepIndices.length; d++) {
      const key = stepKeyFor(sc.stepIndices[d], state.groupByTemplate);
      const nxt = cur ? cur.childrenMap.get(key) : null;
      if (!nxt) break;
      if (d < sc.stepIndices.length - 1 || nxt.children.length > 0) {
        state.expanded.add(nxt.id);
      }
      lastNode = nxt;
      cur = nxt;
    }
    if (lastNode) {
      state.selectedId = lastNode.id;
      state.inspectorTab = "ending";
    }
    computeLayout();

    // Fit bounding box of the traced nodes
    const tracedItems = [];
    let walk = state.root;
    for (let d = 0; d < sc.stepIndices.length; d++) {
      const key = stepKeyFor(sc.stepIndices[d], state.groupByTemplate);
      const nxt = walk ? walk.childrenMap.get(key) : null;
      if (!nxt) break;
      const it = findLayoutItem(nxt.id);
      if (it) tracedItems.push(it);
      walk = nxt;
    }
    if (tracedItems.length > 0) {
      fitItemsInView(tracedItems, 0.35, 1.05);
    }
    renderGraph();
  }

  function expandTopPath() {
    if (!state.root || state.root.children.length === 0) return;
    state.expanded.clear();
    state.tracedScenarioIdx = null;
    clearScenarioUrlHash();
    let cur = state.root.children[0];
    const pathIds = [];
    while (cur) {
      pathIds.push(cur.id);
      if (cur.children.length > 0) {
        state.expanded.add(cur.id);
        cur = cur.children[0];
      } else {
        break;
      }
    }
    state.selectedId = pathIds[0] || null;
    computeLayout();
    const items = pathIds.map(findLayoutItem).filter(Boolean);
    if (items.length > 0) {
      fitItemsInView(items, 0.45, 1.0);
    }
    renderGraph();
  }

  function expandSearchMatches() {
    const q = state.search.trim().toLowerCase();
    if (!q || !state.root) return;
    let expandedCount = 0;
    const MAX_EXPAND = 80;

    function visit(node) {
      let hasMatchBelow = node.searchMatch;
      for (let i = 0; i < node.children.length; i++) {
        if (visit(node.children[i])) {
          hasMatchBelow = true;
        }
      }
      if (hasMatchBelow && node.id !== "root" && node.children.length > 0) {
        if (expandedCount < MAX_EXPAND) {
          state.expanded.add(node.id);
          expandedCount++;
        }
      }
      return hasMatchBelow;
    }

    visit(state.root);
    // If search matched scenario titles or feature paths rather than step text,
    // expand the top matching starting paths so the user still sees branches.
    if (expandedCount === 0) {
      const topRoots = state.root.children.slice(0, 3);
      for (let i = 0; i < topRoots.length; i++) {
        let cur = topRoots[i];
        while (cur && cur.children.length > 0 && expandedCount < MAX_EXPAND) {
          state.expanded.add(cur.id);
          expandedCount++;
          cur = cur.children[0];
        }
      }
    }
    computeLayout();
    fitView();
    renderGraph();
  }

  function fitItemsInView(items, minScale, maxScale) {
    if (!items || items.length === 0) return;
    const rect = canvasPane.getBoundingClientRect();
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    for (let i = 0; i < items.length; i++) {
      const it = items[i];
      if (it.x < minX) minX = it.x;
      if (it.y < minY) minY = it.y;
      if (it.x + it.w > maxX) maxX = it.x + it.w;
      if (it.y + it.h > maxY) maxY = it.y + it.h;
    }
    const pad = 48;
    const bw = Math.max(1, maxX - minX + pad * 2);
    const bh = Math.max(1, maxY - minY + pad * 2);
    const s = Math.max(minScale, Math.min(maxScale, rect.width / bw, rect.height / bh));
    state.scale = s;
    state.tx = (rect.width - (maxX - minX) * s) / 2 - minX * s;
    state.ty = (rect.height - (maxY - minY) * s) / 2 - minY * s;
  }

  function fitView() {
    if (state.layoutNodes.length === 0) return;
    // If branches are expanded, fit the expanded items; if only starting steps and <= 16, fit all;
    // otherwise position cleanly at 100% zoom showing the top starting steps legibly.
    if (state.expanded.size > 0) {
      const expandedItems = state.layoutNodes.filter(
        it =>
          it.node.depth > 0 ||
          state.expanded.has(it.node.id)
      );
      if (expandedItems.length > 0 && expandedItems.length <= 120) {
        fitItemsInView(expandedItems, 0.35, 1.05);
        applyViewportTransform();
        return;
      }
    }
    if (state.layoutNodes.length <= 16) {
      fitItemsInView(state.layoutNodes, 0.5, 1.05);
    } else {
      state.scale = 1.0;
      state.tx = 20;
      state.ty = 12;
    }
    applyViewportTransform();
  }

  // -------------------------------------------------------------------------
  // Tooltip
  // -------------------------------------------------------------------------

  function showTooltip(ev, node) {
    const total = state.filteredScenarios.length || 1;
    const pctTotal = ((node.count / total) * 100).toFixed(1);
    const parentCount =
      node.parent && node.parent.id !== "root" ? node.parent.count : total;
    const pctParent = ((node.count / parentCount) * 100).toFixed(1);
    const kindKey = node.isEndMarker ? "end" : KIND_NAMES[node.kind];
    const kindLbl = node.isEndMarker ? "END" : KIND_LABELS[node.kind];

    const continuing = node.count - node.terminalScenarios.length;
    const otherCnt = !node.isEndMarker ? (node.otherCount || 0) : 0;
    const globalCnt = !node.isEndMarker ? (node.globalCount || node.count) : node.count;
    const srcLoc = !node.isEndMarker ? getNodeSourceLocation(node) : null;
    const implHtml = !node.isEndMarker
      ? srcLoc
        ? `<div class="tooltip-source">Impl: ${escapeHtml(srcLoc.file)}:${srcLoc.line}</div>`
        : `<div class="tooltip-source unbound">${
            node.sourceConflict
              ? "Impl: Multiple Rust bindings"
              : "Impl: Unbound (@ignore)"
          }</div>`
      : "";
    tooltipEl.innerHTML =
      `<div class="tooltip-head">` +
        `<span class="step-badge ${kindKey}">${kindLbl}</span>` +
        `<span class="count-mini">${node.count} on branch (${pctTotal}%)</span>` +
      `</div>` +
      `<div class="tooltip-text">${escapeHtml(node.text)}</div>` +
      `<div class="tooltip-stats">` +
        `<span>Step #${node.depth + 1}</span>` +
        (node.depth > 0 ? `<span>${pctParent}% of parent</span>` : "") +
        (!node.isEndMarker
          ? `<span>${continuing} continuing · ${node.terminalScenarios.length} ending</span>`
          : "") +
      `</div>` +
      (otherCnt > 0
        ? `<div class="tooltip-stats" style="margin-top:4px;color:var(--other);">` +
            `<span>Used in +${otherCnt} other scenario${otherCnt === 1 ? "" : "s"} outside this branch (${globalCnt} total across filtered suite)</span>` +
          `</div>`
        : "") +
      implHtml;
    tooltipEl.classList.add("visible");
    moveTooltip(ev);
  }

  function moveTooltip(ev) {
    const pad = 14;
    const w = tooltipEl.offsetWidth || 320;
    const h = tooltipEl.offsetHeight || 100;
    let left = ev.clientX + pad;
    let top = ev.clientY + pad;
    if (left + w > window.innerWidth - 10) left = ev.clientX - w - pad;
    if (top + h > window.innerHeight - 10) top = ev.clientY - h - pad;
    tooltipEl.style.left = Math.max(8, left) + "px";
    tooltipEl.style.top = Math.max(8, top) + "px";
  }

  function hideTooltip() {
    tooltipEl.classList.remove("visible");
  }

  // -------------------------------------------------------------------------
  // Breadcrumbs & Detail Inspector
  // -------------------------------------------------------------------------

  function getPathToNode(node) {
    const path = [];
    let cur = node;
    while (cur && cur.id !== "root") {
      path.push(cur);
      cur = cur.parent;
    }
    path.reverse();
    return path;
  }

  function renderBreadcrumbs() {
    if (!state.selectedId) {
      hudBreadcrumbs.style.display = "none";
      return;
    }
    const node = state.nodeById.get(state.selectedId);
    if (!node || node.id === "root") {
      hudBreadcrumbs.style.display = "none";
      return;
    }
    const path = getPathToNode(node);
    hudBreadcrumbs.style.display = "block";
    hudBreadcrumbs.innerHTML = `<div class="breadcrumbs-bar">${path
      .map((n, idx) => {
        const k = KIND_NAMES[n.kind];
        const shortTxt = n.text.length > 34 ? n.text.slice(0, 33) + "…" : n.text;
        return (
          (idx > 0 ? `<span class="crumb-sep">›</span>` : "") +
          `<button type="button" class="crumb-btn kind-${k}" data-crumb-id="${escapeHtml(n.id)}" title="${escapeHtml(KIND_LABELS[n.kind] + " " + n.text)}">${escapeHtml(shortTxt)} (${n.count})</button>`
        );
      })
      .join("")}</div>`;

    for (const btn of hudBreadcrumbs.querySelectorAll(".crumb-btn")) {
      btn.addEventListener("click", () => {
        focusNode(btn.dataset.crumbId, false);
      });
    }
  }

  function getOtherScenarioIndices(node) {
    if (!node || !node.stepKey) return [];
    const allForStep = state.stepGlobalScenarios.get(node.stepKey);
    if (!allForStep || allForStep.length <= node.count) return [];
    const onBranch = new Set(node.scenarioIndices);
    const others = [];
    for (let i = 0; i < allForStep.length; i++) {
      if (!onBranch.has(allForStep[i])) {
        others.push(allForStep[i]);
      }
    }
    return others;
  }

  function renderInspector() {
    const selected = state.selectedId ? state.nodeById.get(state.selectedId) : null;
    if (!selected || selected.id === "root") {
      renderOverviewInspector();
      return;
    }

    inspectorHeading.textContent = `Step #${selected.depth + 1} Inspector`;
    const totalFiltered = state.filteredScenarios.length || 1;
    const pct = ((selected.count / totalFiltered) * 100).toFixed(1);
    const endCount = selected.terminalScenarios.length;
    const contCount = selected.count - endCount;
    const otherScenarioIds = getOtherScenarioIndices(selected);
    const otherCount = otherScenarioIds.length;
    const globalCount = selected.globalCount || selected.count;
    const kindKey = KIND_NAMES[selected.kind];
    const kindLbl = KIND_LABELS[selected.kind];
    const isExpanded = state.expanded.has(selected.id);
    const path = getPathToNode(selected);

    if (endCount === 0 && state.inspectorTab === "ending") {
      state.inspectorTab = "all";
    } else if (otherCount === 0 && state.inspectorTab === "other") {
      state.inspectorTab = endCount > 0 ? "ending" : "all";
    }

    const activeScenarioIds =
      state.inspectorTab === "other" && otherCount > 0
        ? otherScenarioIds
        : state.inspectorTab === "ending" && endCount > 0
          ? selected.terminalScenarios
          : selected.scenarioIndices;
    const MAX_SCENARIOS_SHOWN = 60;
    const shownScenarios = activeScenarioIds.slice(0, MAX_SCENARIOS_SHOWN);

    let html = "";

    // Selected Step Header Card
    const selectedSrc = getNodeSourceLocation(selected);
    const selectedRustUrl = selectedSrc
      ? buildGithubBlobUrl(selectedSrc.file, selectedSrc.line)
      : null;
    html += `<div class="panel-card">`;
    html += `<div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">`;
    html += `<span class="step-badge ${kindKey}">${kindLbl} · STEP ${selected.depth + 1}</span>`;
    html += `<div style="display:flex;gap:6px;">`;
    if (selected.children.length > 0) {
      html += `<button class="btn" id="insp-toggle-expand">${isExpanded ? "Collapse" : "Expand"}</button>`;
    }
    html += `<button class="btn" id="insp-focus-node">Focus</button>`;
    html += `</div></div>`;
    html += `<div class="selected-step-title">${escapeHtml(selected.text)}</div>`;
    if (state.groupByTemplate) {
      html += `<div class="template-hint"><strong>Canonical Rust template</strong> (grouped across parameter values)</div>`;
    } else if (selected.template && selected.template !== selected.text) {
      html += `<div class="template-hint"><strong>Rust template:</strong> ${escapeHtml(selected.template)}</div>`;
    }
    if (selectedSrc && selectedRustUrl) {
      html +=
        `<div class="source-link-row">` +
          `<span class="source-link-label">Rust step</span>` +
          `<a class="ext-link-pill" href="${escapeHtml(selectedRustUrl)}" target="_blank" rel="noopener noreferrer" title="Open ${escapeHtml(selectedSrc.file)}:${selectedSrc.line} on GitHub">` +
            `<span>View Rust step</span>` +
            `<code>${escapeHtml(formatShortRustPath(selectedSrc.file, selectedSrc.line))}</code>` +
            `<span aria-hidden="true">↗</span>` +
          `</a>` +
        `</div>`;
    } else {
      html +=
        `<div class="source-link-row">` +
          `<span class="source-link-label">Rust step</span>` +
          `<span class="source-unbound-note">${
            selected.sourceConflict
              ? "Multiple Rust bindings matched"
              : "Unbound step (@ignore / @disabled)"
          }</span>` +
        `</div>`;
    }
    html += `<div class="kpi-grid">`;
    html += `<div class="kpi"><div class="kpi-val">${selected.count}</div><div class="kpi-lbl">On this branch (${pct}%)</div></div>`;
    html += `<div class="kpi"><div class="kpi-val" style="color:var(--other);">${otherCount > 0 ? "+" + otherCount : "0"}</div><div class="kpi-lbl">Elsewhere (${globalCount} total)</div></div>`;
    html += `<div class="kpi"><div class="kpi-val">${contCount}</div><div class="kpi-lbl">Continuing (${selected.children.length} branch${selected.children.length === 1 ? "" : "es"})</div></div>`;
    html += `<div class="kpi"><div class="kpi-val" style="color:var(--end);">${endCount}</div><div class="kpi-lbl">Ending directly here</div></div>`;
    html += `</div></div>`;

    // Breadcrumb Path Trail
    html += `<div class="panel-card">`;
    html += `<h3>Path from Start <span>${path.length} step${path.length === 1 ? "" : "s"}</span></h3>`;
    html += `<div class="trail-list">`;
    for (let i = 0; i < path.length; i++) {
      const pNode = path[i];
      const pk = KIND_NAMES[pNode.kind];
      const pSrc = getNodeSourceLocation(pNode);
      const pUrl = pSrc ? buildGithubBlobUrl(pSrc.file, pSrc.line) : null;
      const pRsBadge = pSrc && pUrl
        ? `<a class="rs-badge-link" href="${escapeHtml(pUrl)}" target="_blank" rel="noopener noreferrer" data-ext-link="1" title="View Rust step: ${escapeHtml(pSrc.file)}:${pSrc.line}">rs ↗</a>`
        : "";
      html +=
        `<div class="trail-item${pNode.id === selected.id ? " current" : ""}" role="button" tabindex="0" data-focus-id="${escapeHtml(pNode.id)}">` +
          `<span class="step-badge ${pk}">${KIND_LABELS[pNode.kind]}</span>` +
          `<span class="trail-text">${escapeHtml(pNode.text)}</span>` +
          pRsBadge +
          `<span class="count-mini">${pNode.count}</span>` +
        `</div>`;
    }
    html += `</div></div>`;

    // Outgoing Next Branches
    if (selected.children.length > 0) {
      html += `<div class="panel-card">`;
      html += `<h3>Next Steps <span>${selected.children.length} branch${selected.children.length === 1 ? "" : "es"}</span></h3>`;
      html += `<div class="branch-list">`;
      const topKids = selected.children.slice(0, 25);
      for (let i = 0; i < topKids.length; i++) {
        const kid = topKids[i];
        const kk = KIND_NAMES[kid.kind];
        const share = selected.count > 0 ? (kid.count / selected.count) * 100 : 0;
        const kSrc = getNodeSourceLocation(kid);
        const kUrl = kSrc ? buildGithubBlobUrl(kSrc.file, kSrc.line) : null;
        const kRsBadge = kSrc && kUrl
          ? `<a class="rs-badge-link" href="${escapeHtml(kUrl)}" target="_blank" rel="noopener noreferrer" data-ext-link="1" title="View Rust step: ${escapeHtml(kSrc.file)}:${kSrc.line}">rs ↗</a>`
          : "";
        html +=
          `<div class="branch-item" role="button" tabindex="0" data-branch-id="${escapeHtml(kid.id)}">` +
            `<div class="branch-item-top">` +
              `<span class="step-badge ${kk}">${KIND_LABELS[kid.kind]}</span>` +
              `<span class="branch-item-right">` +
                kRsBadge +
                `<span class="count-mini">${kid.count} (${share.toFixed(0)}%)${kid.otherCount > 0 ? " · +" + kid.otherCount + " other" : ""}</span>` +
              `</span>` +
            `</div>` +
            `<div class="trail-text" style="font-size:12px;">${escapeHtml(kid.text)}</div>` +
            `<div class="branch-bar-track"><div class="branch-bar-fill ${kk}" style="width:${Math.max(3, share).toFixed(1)}%;"></div></div>` +
          `</div>`;
      }
      if (selected.children.length > 25) {
        html += `<div style="font-size:11.5px;color:var(--text-dim);text-align:center;">+ ${selected.children.length - 25} more branches in graph</div>`;
      }
      html += `</div></div>`;
    }

    // Matching Scenarios List (clickable to trace full path + View .feature + Copy link)
    html += `<div class="panel-card">`;
    html += `<h3>Scenarios <span>Click to trace path</span></h3>`;
    html += `<div class="tab-bar">`;
    html += `<button type="button" class="tab-btn${state.inspectorTab === "ending" ? " active" : ""}" data-tab="ending">Ending (${endCount})</button>`;
    html += `<button type="button" class="tab-btn${state.inspectorTab === "all" ? " active" : ""}" data-tab="all">On branch (${selected.scenarioIndices.length})</button>`;
    html += `<button type="button" class="tab-btn${state.inspectorTab === "other" ? " active" : ""}" data-tab="other" title="Distinct scenarios outside this branch that also use this step">Other (${otherCount})</button>`;
    html += `</div>`;

    if (shownScenarios.length === 0) {
      if (state.inspectorTab === "other") {
        html += `<div style="font-size:12px;color:var(--text-muted);padding:6px 2px;">No other scenarios outside this branch use this step.</div>`;
      } else {
        html += `<div style="font-size:12px;color:var(--text-muted);padding:6px 2px;">No scenarios terminate directly at this step — switch to <strong>On branch</strong>${otherCount > 0 ? " or <strong>Other</strong>" : ""} to trace scenarios.</div>`;
      }
    } else {
      html += `<div class="scenario-list">`;
      for (let i = 0; i < shownScenarios.length; i++) {
        const sc = ALL_SCENARIOS[shownScenarios[i]];
        const isTraced = state.tracedScenarioIdx === sc.idx;
        const rowBadge = sc.exampleRow !== null ? ` · Row #${sc.exampleRow}` : "";
        const featureUrl = buildGithubBlobUrl(sc.featurePath, sc.scenarioLine);
        const viewFeatureHtml = featureUrl
          ? `<a class="ext-link-btn" href="${escapeHtml(featureUrl)}" target="_blank" rel="noopener noreferrer" data-ext-link="1" title="Open ${escapeHtml(sc.featurePath)}:${sc.scenarioLine} on GitHub">View .feature ↗</a>`
          : "";
        html +=
          `<div class="scenario-card${isTraced ? " active-trace" : ""}" role="button" tabindex="0" data-trace-idx="${sc.idx}">` +
            `<div class="scenario-card-head">` +
              `<div class="scenario-title">${escapeHtml(sc.title)}</div>` +
              `<div class="scenario-card-actions">` +
                viewFeatureHtml +
                `<button type="button" class="copy-link-btn" data-copy-sc-idx="${sc.idx}" title="Copy direct link to this scenario">Copy link</button>` +
              `</div>` +
            `</div>` +
            `<div class="scenario-meta">${escapeHtml(sc.featurePath)}:${sc.scenarioLine}${rowBadge} · ${sc.stepIndices.length} steps</div>` +
            `<div class="scenario-tags">${sc.tags
              .map(t => `<span class="mini-tag${t === "@ignore" ? " ignore-tag" : ""}">${escapeHtml(t)}</span>`)
              .join("")}</div>` +
          `</div>`;
      }
      if (activeScenarioIds.length > MAX_SCENARIOS_SHOWN) {
        html += `<div style="font-size:11.5px;color:var(--text-dim);text-align:center;padding-top:4px;">Showing first ${MAX_SCENARIOS_SHOWN} of ${activeScenarioIds.length} scenarios. Narrow filters to view specific cases.</div>`;
      }
      html += `</div>`;
    }
    html += `</div>`;

    inspectorBody.innerHTML = html;

    // Bind Inspector controls
    for (const el of inspectorBody.querySelectorAll("[data-ext-link]")) {
      el.addEventListener("click", ev => {
        ev.stopPropagation();
      });
      el.addEventListener("keydown", ev => {
        ev.stopPropagation();
      });
    }
    const btnToggle = document.getElementById("insp-toggle-expand");
    if (btnToggle) {
      btnToggle.addEventListener("click", () => handleNodeClick(selected));
    }
    const btnFocus = document.getElementById("insp-focus-node");
    if (btnFocus) {
      btnFocus.addEventListener("click", () => focusNode(selected.id, false));
    }
    for (const el of inspectorBody.querySelectorAll("[data-focus-id]")) {
      el.addEventListener("click", ev => {
        if (ev.target.closest("a, button")) return;
        focusNode(el.dataset.focusId, false);
      });
      el.addEventListener("keydown", ev => {
        if (ev.target.closest("a, button")) return;
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          focusNode(el.dataset.focusId, false);
        }
      });
    }
    for (const el of inspectorBody.querySelectorAll("[data-branch-id]")) {
      el.addEventListener("click", ev => {
        if (ev.target.closest("a, button")) return;
        state.expanded.add(selected.id);
        focusNode(el.dataset.branchId, true);
      });
      el.addEventListener("keydown", ev => {
        if (ev.target.closest("a, button")) return;
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          state.expanded.add(selected.id);
          focusNode(el.dataset.branchId, true);
        }
      });
    }
    for (const el of inspectorBody.querySelectorAll("[data-tab]")) {
      el.addEventListener("click", () => {
        state.inspectorTab = el.dataset.tab;
        renderInspector();
      });
    }
    for (const el of inspectorBody.querySelectorAll("[data-copy-sc-idx]")) {
      el.addEventListener("click", ev => {
        ev.stopPropagation();
        const sc = ALL_SCENARIOS[Number(el.dataset.copyScIdx)];
        if (!sc) return;
        const url = buildScenarioShareUrl(sc);
        copyTextToClipboard(url, ok => flashCopyFeedback(el, ok));
      });
    }
    for (const el of inspectorBody.querySelectorAll("[data-trace-idx]")) {
      el.addEventListener("click", ev => {
        if (ev.target.closest("a, button")) return;
        traceScenario(Number(el.dataset.traceIdx), { updateUrl: true });
      });
      el.addEventListener("keydown", ev => {
        if (ev.target.closest("a, button")) return;
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          traceScenario(Number(el.dataset.traceIdx), { updateUrl: true });
        }
      });
    }
  }

  function renderOverviewInspector() {
    inspectorHeading.textContent = "Suite Overview";
    const starts = state.root ? state.root.children : [];
    const scs = [];
    for (let i = 0; i < starts.length; i++) {
      const ids = starts[i].scenarioIndices;
      for (let j = 0; j < ids.length; j++) {
        scs.push(ALL_SCENARIOS[ids[j]]);
      }
    }
    let gCnt = 0, wCnt = 0, tCnt = 0, totalSteps = 0, maxLen = 0;
    for (let i = 0; i < scs.length; i++) {
      const steps = scs[i].stepIndices;
      totalSteps += steps.length;
      if (steps.length > maxLen) maxLen = steps.length;
      for (let j = 0; j < steps.length; j++) {
        const k = DATA.steps[steps[j]][0];
        if (k === 0) gCnt++;
        else if (k === 1) wCnt++;
        else tCnt++;
      }
    }
    const avgLen = scs.length ? (totalSteps / scs.length).toFixed(1) : "0.0";
    const stepDenom = totalSteps || 1;
    const gPct = ((gCnt / stepDenom) * 100).toFixed(1);
    const wPct = ((wCnt / stepDenom) * 100).toFixed(1);
    const tPct = ((tCnt / stepDenom) * 100).toFixed(1);

    let html = "";
    html += `<div class="panel-card">`;
    html += `<h3>Active Graph Metrics</h3>`;
    html += `<div class="kpi-grid">`;
    html += `<div class="kpi"><div class="kpi-val">${scs.length.toLocaleString()}</div><div class="kpi-lbl">Filtered scenarios</div></div>`;
    html += `<div class="kpi"><div class="kpi-val">${starts.length.toLocaleString()}</div><div class="kpi-lbl">Starting steps</div></div>`;
    html += `<div class="kpi"><div class="kpi-val">${avgLen}</div><div class="kpi-lbl">Avg steps / scenario</div></div>`;
    html += `<div class="kpi"><div class="kpi-val">${maxLen}</div><div class="kpi-lbl">Max scenario depth</div></div>`;
    html += `</div>`;

    html += `<div style="margin-top:12px;">`;
    html += `<div style="font-size:11.5px;color:var(--text-muted);font-weight:600;">Step Phase Breakdown (${totalSteps.toLocaleString()} total steps)</div>`;
    html += `<div class="phase-bar">` +
      `<div class="phase-seg given" style="width:${gPct}%;"></div>` +
      `<div class="phase-seg when" style="width:${wPct}%;"></div>` +
      `<div class="phase-seg then" style="width:${tPct}%;"></div>` +
    `</div>`;
    html += `<div class="phase-legend-row">` +
      `<span style="color:var(--given);">Given ${gPct}%</span>` +
      `<span style="color:var(--when);">When ${wPct}%</span>` +
      `<span style="color:var(--then);">Then ${tPct}%</span>` +
    `</div></div></div>`;

    // Top Starting Steps Quick Jump
    html += `<div class="panel-card">`;
    html += `<h3>Top Starting Steps <span>Click to expand</span></h3>`;
    html += `<div class="branch-list">`;
    const topStarts = starts.slice(0, 12);
    const maxStartCount = topStarts.length ? topStarts[0].count : 1;
    for (let i = 0; i < topStarts.length; i++) {
      const node = topStarts[i];
      const kk = KIND_NAMES[node.kind];
      const barW = (node.count / maxStartCount) * 100;
      const nSrc = getNodeSourceLocation(node);
      const nUrl = nSrc ? buildGithubBlobUrl(nSrc.file, nSrc.line) : null;
      const nRsBadge = nSrc && nUrl
        ? `<a class="rs-badge-link" href="${escapeHtml(nUrl)}" target="_blank" rel="noopener noreferrer" data-ext-link="1" title="View Rust step: ${escapeHtml(nSrc.file)}:${nSrc.line}">rs ↗</a>`
        : "";
      html +=
        `<div class="branch-item" role="button" tabindex="0" data-jump-id="${escapeHtml(node.id)}">` +
          `<div class="branch-item-top">` +
            `<span class="step-badge ${kk}">${KIND_LABELS[node.kind]}</span>` +
            `<span class="branch-item-right">` +
              nRsBadge +
              `<span class="count-mini">${node.count} scenarios</span>` +
            `</span>` +
          `</div>` +
          `<div class="trail-text" style="font-size:12px;">${escapeHtml(node.text)}</div>` +
          `<div class="branch-bar-track"><div class="branch-bar-fill ${kk}" style="width:${Math.max(4, barW).toFixed(1)}%;"></div></div>` +
        `</div>`;
    }
    html += `</div></div>`;

    // Top Feature Files with direct GitHub links
    const featureCounts = new Map();
    for (let i = 0; i < scs.length; i++) {
      const fp = scs[i].featurePath;
      const rec = featureCounts.get(fp);
      if (rec) {
        rec.count++;
      } else {
        featureCounts.set(fp, { path: fp, name: scs[i].featureName, count: 1 });
      }
    }
    const topFeatures = [...featureCounts.values()]
      .sort((a, b) => b.count - a.count || a.path.localeCompare(b.path))
      .slice(0, 10);
    if (topFeatures.length > 0) {
      html += `<div class="panel-card">`;
      html += `<h3>Top Feature Files <span>${featureCounts.size} matched</span></h3>`;
      html += `<div class="branch-list">`;
      for (let i = 0; i < topFeatures.length; i++) {
        const feat = topFeatures[i];
        const featUrl = buildGithubBlobUrl(feat.path, null);
        const featLink = featUrl
          ? `<a class="ext-link-btn" href="${escapeHtml(featUrl)}" target="_blank" rel="noopener noreferrer" data-ext-link="1" title="Open ${escapeHtml(feat.path)} on GitHub">View .feature ↗</a>`
          : "";
        html +=
          `<div class="feature-row">` +
            `<div class="feature-row-meta">` +
              `<div class="feature-row-path">${escapeHtml(feat.path)}</div>` +
              `<div class="feature-row-sub">${feat.count} scenario${feat.count === 1 ? "" : "s"}</div>` +
            `</div>` +
            featLink +
          `</div>`;
      }
      html += `</div></div>`;
    }

    inspectorBody.innerHTML = html;
    for (const el of inspectorBody.querySelectorAll("[data-ext-link]")) {
      el.addEventListener("click", ev => ev.stopPropagation());
      el.addEventListener("keydown", ev => ev.stopPropagation());
    }
    for (const el of inspectorBody.querySelectorAll("[data-jump-id]")) {
      el.addEventListener("click", ev => {
        if (ev.target.closest("a, button")) return;
        focusNode(el.dataset.jumpId, true);
      });
      el.addEventListener("keydown", ev => {
        if (ev.target.closest("a, button")) return;
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          focusNode(el.dataset.jumpId, true);
        }
      });
    }
  }

  // -------------------------------------------------------------------------
  // Pan & Zoom Interaction
  // -------------------------------------------------------------------------

  let isPanning = false;
  let didDrag = false;
  let panStartX = 0;
  let panStartY = 0;
  let panOrigTx = 0;
  let panOrigTy = 0;

  canvasPane.addEventListener("pointerdown", ev => {
    if (ev.button !== 0) return;
    isPanning = true;
    didDrag = false;
    panStartX = ev.clientX;
    panStartY = ev.clientY;
    panOrigTx = state.tx;
    panOrigTy = state.ty;
  });

  window.addEventListener("pointermove", ev => {
    if (!isPanning) return;
    const dx = ev.clientX - panStartX;
    const dy = ev.clientY - panStartY;
    if (!didDrag && Math.hypot(dx, dy) > 4) {
      didDrag = true;
      canvasPane.classList.add("panning");
      hideTooltip();
    }
    if (didDrag) {
      state.tx = panOrigTx + dx;
      state.ty = panOrigTy + dy;
      applyViewportTransform();
    }
  });

  window.addEventListener("pointerup", () => {
    if (!isPanning) return;
    isPanning = false;
    canvasPane.classList.remove("panning");
    setTimeout(() => { didDrag = false; }, 0);
  });

  canvasPane.addEventListener("click", ev => {
    if (didDrag) return;
    if (ev.target === svgEl || ev.target === canvasPane) {
      state.selectedId = null;
      renderGraph();
    }
  });

  canvasPane.addEventListener("dblclick", ev => {
    if (ev.target === svgEl || ev.target === canvasPane) {
      fitView();
    }
  });

  function zoomAtPoint(factor, clientX, clientY) {
    const rect = canvasPane.getBoundingClientRect();
    const sx = clientX - rect.left;
    const sy = clientY - rect.top;
    const prevScale = state.scale;
    const nextScale = Math.max(0.18, Math.min(2.4, prevScale * factor));
    const ratio = nextScale / prevScale;
    state.tx = sx - (sx - state.tx) * ratio;
    state.ty = sy - (sy - state.ty) * ratio;
    state.scale = nextScale;
    applyViewportTransform();
  }

  canvasPane.addEventListener(
    "wheel",
    ev => {
      ev.preventDefault();
      const wantsZoom =
        ev.ctrlKey ||
        ev.metaKey ||
        (state.wheelMode === "zoom" && !ev.shiftKey);

      if (wantsZoom) {
        const factor = ev.deltaY < 0 ? 1.12 : 1 / 1.12;
        zoomAtPoint(factor, ev.clientX, ev.clientY);
      } else {
        // Smooth vertical / horizontal panning
        const dx = ev.shiftKey && ev.deltaX === 0 ? ev.deltaY : ev.deltaX;
        const dy = ev.shiftKey && ev.deltaX === 0 ? 0 : ev.deltaY;
        state.tx -= dx;
        state.ty -= dy;
        applyViewportTransform();
      }
    },
    { passive: false }
  );

  // -------------------------------------------------------------------------
  // Toolbar & Keyboard Wiring
  // -------------------------------------------------------------------------

  function rebuildAndRender(opts) {
    const options = opts || {};
    rebuildTrie();
    computeLayout();
    if (options.resetView) {
      fitView();
    }
    renderGraph();
  }

  let searchTimer = null;
  searchInput.addEventListener("input", () => {
    state.search = searchInput.value;
    searchClear.classList.toggle("visible", state.search.length > 0);
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      rebuildAndRender({ resetView: true });
    }, 110);
  });

  searchClear.addEventListener("click", () => {
    searchInput.value = "";
    state.search = "";
    searchClear.classList.remove("visible");
    rebuildAndRender({ resetView: true });
  });

  domainSelect.addEventListener("change", () => {
    state.domain = domainSelect.value;
    rebuildAndRender({ resetView: true });
  });

  tagSelect.addEventListener("change", () => {
    state.tag = tagSelect.value;
    syncQuickTagChips();
    rebuildAndRender({ resetView: true });
  });

  minCountSelect.addEventListener("change", () => {
    state.minCount = Number(minCountSelect.value) || 1;
    rebuildAndRender({ resetView: true });
  });

  chkNormalize.addEventListener("change", () => {
    state.groupByTemplate = chkNormalize.checked;
    state.expanded.clear();
    state.selectedId = null;
    if (state.tracedScenarioIdx !== null) {
      const scIdx = state.tracedScenarioIdx;
      rebuildTrie();
      traceScenario(scIdx, { updateUrl: false });
    } else {
      rebuildAndRender({ resetView: true });
    }
  });

  chkIgnore.addEventListener("change", () => {
    state.includeIgnored = chkIgnore.checked;
    rebuildAndRender({ resetView: false });
  });

  document.getElementById("btn-expand-top").addEventListener("click", expandTopPath);
  document.getElementById("btn-expand-search").addEventListener("click", expandSearchMatches);

  document.getElementById("btn-collapse-all").addEventListener("click", () => {
    state.expanded.clear();
    state.tracedScenarioIdx = null;
    clearScenarioUrlHash();
    computeLayout();
    fitView();
    renderGraph();
  });

  document.getElementById("btn-fit").addEventListener("click", fitView);

  document.getElementById("btn-zoom-in").addEventListener("click", () => {
    const rect = canvasPane.getBoundingClientRect();
    zoomAtPoint(1.2, rect.left + rect.width / 2, rect.top + rect.height / 2);
  });

  document.getElementById("btn-zoom-out").addEventListener("click", () => {
    const rect = canvasPane.getBoundingClientRect();
    zoomAtPoint(1 / 1.2, rect.left + rect.width / 2, rect.top + rect.height / 2);
  });

  btnZoomReset.addEventListener("click", () => {
    state.scale = 1.0;
    state.tx = 20;
    state.ty = 12;
    applyViewportTransform();
  });

  btnWheelMode.addEventListener("click", () => {
    state.wheelMode = state.wheelMode === "zoom" ? "scroll" : "zoom";
    btnWheelMode.textContent =
      state.wheelMode === "zoom" ? "Wheel: Zoom" : "Wheel: Scroll";
    hudHint.textContent =
      state.wheelMode === "zoom"
        ? "Click any step to expand/collapse its branches · Drag to pan · Scroll to zoom · Shift+Scroll to pan"
        : "Click any step to expand/collapse its branches · Drag or Scroll to pan · Ctrl+Scroll to zoom";
  });

  btnTheme.addEventListener("click", () => {
    state.theme = state.theme === "dark" ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", state.theme);
    btnTheme.textContent = state.theme === "dark" ? "Light" : "Dark";
  });

  function setInspectorOpen(open) {
    state.inspectorOpen = open;
    inspectorEl.classList.toggle("collapsed", !open);
    btnInspector.classList.toggle("active-toggle", open);
  }

  btnInspector.addEventListener("click", () => setInspectorOpen(!state.inspectorOpen));
  document.getElementById("btn-close-inspector").addEventListener("click", () => setInspectorOpen(false));
  document.getElementById("btn-dismiss-notice").addEventListener("click", hideNotice);

  btnCopyTraceLink.addEventListener("click", () => {
    if (state.tracedScenarioIdx === null) return;
    const sc = ALL_SCENARIOS[state.tracedScenarioIdx];
    if (!sc) return;
    copyTextToClipboard(buildScenarioShareUrl(sc), ok => flashCopyFeedback(btnCopyTraceLink, ok));
  });

  document.getElementById("btn-clear-trace").addEventListener("click", () => {
    state.tracedScenarioIdx = null;
    clearScenarioUrlHash();
    renderGraph();
  });

  document.getElementById("btn-reset-filters").addEventListener("click", () => {
    state.domain = "all";
    state.tag = "all";
    state.search = "";
    state.minCount = 1;
    domainSelect.value = "all";
    tagSelect.value = "all";
    searchInput.value = "";
    searchClear.classList.remove("visible");
    minCountSelect.value = "1";
    syncQuickTagChips();
    rebuildAndRender({ resetView: true });
  });

  window.addEventListener("keydown", ev => {
    if (ev.key === "/" && document.activeElement !== searchInput) {
      ev.preventDefault();
      searchInput.focus();
      searchInput.select();
    } else if (ev.key === "Escape") {
      if (state.tracedScenarioIdx !== null) {
        state.tracedScenarioIdx = null;
        clearScenarioUrlHash();
        renderGraph();
      } else if (document.activeElement === searchInput) {
        searchInput.blur();
      }
    }
  });

  window.addEventListener("hashchange", () => {
    const target = readScenarioParamFromUrl();
    if (target) {
      openDeepLinkedScenario(target.value, target.source);
    }
  });

  // Boot
  initFilters();
  rebuildTrie();
  computeLayout();
  fitView();
  renderGraph();

  const initialDeepLink = readScenarioParamFromUrl();
  if (initialDeepLink) {
    openDeepLinkedScenario(initialDeepLink.value, initialDeepLink.source);
  }
})();
</script>
</body>
</html>
"""


def render_html(payload: dict[str, Any]) -> str:
    """Render the self-contained interactive HTML explorer from a graph payload."""
    inline_json = _safe_inline_json(payload)
    return _HTML_TEMPLATE.replace("__GRAPH_JSON__", inline_json, 1)


# ---------------------------------------------------------------------------
# CLI Entry Point
# ---------------------------------------------------------------------------


def default_repo_root() -> Path:
    return Path(__file__).resolve().parent.parent


def generate_step_graph(
    output_html: Path,
    repo_root: Path | None = None,
    catalog_file: Path | None = None,
    bdd_report_bin: Path | None = None,
    json_output: Path | None = None,
    check_only: bool = False,
    github_repo: str | None = None,
    git_ref: str = DEFAULT_GIT_REF,
) -> tuple[dict[str, Any], str]:
    """Load canonical Rust catalog, verify invariants, render HTML, and write outputs."""
    root = repo_root if repo_root is not None else default_repo_root()
    resolved_github_repo = (
        normalize_and_validate_github_repo(github_repo)
        if github_repo is not None
        else resolve_default_github_repo(root)
    )
    resolved_git_ref = validate_git_ref(git_ref)

    if catalog_file is not None:
        scenarios = load_catalog_from_file(catalog_file)
    else:
        scenarios = fetch_catalog_from_bdd_report(root, bdd_report_bin=bdd_report_bin)

    # Verify conservation & reuse invariants for all scenarios AND active-only scenarios,
    # in both Exact mode and Canonical-Template Grouped mode.
    active_scenarios = [
        sc for sc in scenarios if sc.execution_mode == "active"
    ]
    all_exact_trie = build_step_trie(scenarios, group_by_template=False)
    all_tpl_trie = build_step_trie(scenarios, group_by_template=True)
    active_exact_trie = build_step_trie(active_scenarios, group_by_template=False)
    active_tpl_trie = build_step_trie(active_scenarios, group_by_template=True)

    verify_trie_invariants(all_exact_trie, len(scenarios))
    verify_trie_invariants(all_tpl_trie, len(scenarios))
    verify_trie_invariants(active_exact_trie, len(active_scenarios))
    verify_trie_invariants(active_tpl_trie, len(active_scenarios))

    verify_other_scenario_invariants(all_exact_trie, scenarios, group_by_template=False)
    verify_other_scenario_invariants(all_tpl_trie, scenarios, group_by_template=True)
    verify_other_scenario_invariants(
        active_exact_trie, active_scenarios, group_by_template=False
    )
    verify_other_scenario_invariants(
        active_tpl_trie, active_scenarios, group_by_template=True
    )

    payload = build_graph_payload(
        scenarios,
        github_repo=resolved_github_repo,
        git_ref=resolved_git_ref,
    )
    html = render_html(payload)

    if check_only:
        existing = (
            output_html.read_text(encoding="utf-8")
            if output_html.exists()
            else None
        )
        if existing != html:
            raise SystemExit(
                f"ERROR: {output_html} is out of date. Run scripts/generate_bdd_step_graph.py to regenerate."
            )
    else:
        output_html.parent.mkdir(parents=True, exist_ok=True)
        output_html.write_text(html, encoding="utf-8")
        if json_output is not None:
            json_output.parent.mkdir(parents=True, exist_ok=True)
            json_output.write_text(
                json.dumps(payload, indent=2, ensure_ascii=False) + "\n",
                encoding="utf-8",
            )

    return payload, html


def main(argv: Sequence[str] | None = None) -> int:
    repo_root = default_repo_root()
    parser = argparse.ArgumentParser(
        description=(
            "Generate ChipCutter's interactive BDD step-graph HTML explorer "
            "from `bdd-report --catalog-json`."
        )
    )
    parser.add_argument(
        "--catalog-file",
        type=Path,
        default=None,
        help="Optional pre-exported JSON catalog from `bdd-report --catalog-json`.",
    )
    parser.add_argument(
        "--bdd-report",
        type=Path,
        default=None,
        help="Optional explicit path to a compiled `bdd-report` binary.",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=repo_root / "docs" / "bdd-step-graph.html",
        help="Destination HTML path.",
    )
    parser.add_argument(
        "--json-output",
        type=Path,
        default=None,
        help="Optional path to also write the deduplicated JSON graph payload.",
    )
    parser.add_argument(
        "--github-repo",
        type=str,
        default=None,
        help=(
            "GitHub repository base URL for outbound source links "
            "(default: workspace Cargo.toml repository, falling back to "
            f"{DEFAULT_GITHUB_REPO})."
        ),
    )
    parser.add_argument(
        "--git-ref",
        type=str,
        default=DEFAULT_GIT_REF,
        help=f"Git ref (branch, tag, or SHA) for GitHub blob links (default: {DEFAULT_GIT_REF}).",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Exit non-zero if --output does not match freshly generated HTML.",
    )
    args = parser.parse_args(argv)

    payload, html = generate_step_graph(
        output_html=args.output,
        repo_root=repo_root,
        catalog_file=args.catalog_file,
        bdd_report_bin=args.bdd_report,
        json_output=args.json_output,
        check_only=args.check,
        github_repo=args.github_repo,
        git_ref=args.git_ref,
    )
    summary = payload["summary"]
    action = "Verified" if args.check else "Generated"
    print(
        f"{action} {args.output} ({len(html.encode('utf-8')):,} bytes) — "
        f"{summary['featureFiles']} feature files, "
        f"{summary['activeScenarios']} active + {summary['ignoredScenarios']} @ignore + "
        f"{summary['disabledScenarios']} @disabled = {summary['totalScenarios']} scenarios, "
        f"{summary['uniqueSteps']} unique steps, {summary['uniqueTemplates']} unique templates, "
        f"{summary['uniqueSourceFiles']} Rust step files "
        f"({summary['totalStepInstances']} total step instances)."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
