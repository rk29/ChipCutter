#!/usr/bin/env python3
"""Deterministic release icon generator for ChipCutter.

Generates:
  - packaging/icons/chipcutter.svg
  - packaging/icons/chipcutter-256.png
  - packaging/icons/hicolor/{64x64,128x128,256x256,512x512}/apps/chipcutter.png
  - packaging/windows/chipcutter.ico (16, 32, 48, 64, 128, 256 px)
  - docs/images/chipcutter-icon.png (256x256 docs & favicon icon)

Uses only the Python 3 standard library so it runs reproducibly on Linux,
Windows, and macOS with zero external dependencies.
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

# Canonical 512x512 layout:
# The inner endmill glyph matches the 24x24 vector mark from the ChipCutter
# progression dashboard, scaled by 15.5x and centered at (256, 256) (offset 70).
GLYPH_SCALE = 15.5
GLYPH_OFFSET = 256.0 - 12.0 * GLYPH_SCALE  # 70.0

OUTLINE_PTS_24: tuple[tuple[float, float], ...] = (
    (5.0, 4.0),
    (19.0, 4.0),
    (19.0, 7.0),
    (16.5, 9.5),
    (19.0, 12.0),
    (19.0, 15.0),
    (12.0, 20.0),
    (5.0, 15.0),
    (5.0, 12.0),
    (7.5, 9.5),
    (5.0, 7.0),
)

OUTLINE_SEGMENTS: tuple[tuple[float, float, float, float], ...] = tuple(
    (
        GLYPH_OFFSET + OUTLINE_PTS_24[i][0] * GLYPH_SCALE,
        GLYPH_OFFSET + OUTLINE_PTS_24[i][1] * GLYPH_SCALE,
        GLYPH_OFFSET + OUTLINE_PTS_24[(i + 1) % len(OUTLINE_PTS_24)][0] * GLYPH_SCALE,
        GLYPH_OFFSET + OUTLINE_PTS_24[(i + 1) % len(OUTLINE_PTS_24)][1] * GLYPH_SCALE,
    )
    for i in range(len(OUTLINE_PTS_24))
)

FLUTE_SEGMENTS: tuple[tuple[float, float, float, float], ...] = (
    (
        GLYPH_OFFSET + 8.5 * GLYPH_SCALE,
        GLYPH_OFFSET + 7.5 * GLYPH_SCALE,
        GLYPH_OFFSET + 15.5 * GLYPH_SCALE,
        GLYPH_OFFSET + 11.5 * GLYPH_SCALE,
    ),
    (
        GLYPH_OFFSET + 8.5 * GLYPH_SCALE,
        GLYPH_OFFSET + 12.5 * GLYPH_SCALE,
        GLYPH_OFFSET + 15.5 * GLYPH_SCALE,
        GLYPH_OFFSET + 16.0 * GLYPH_SCALE,
    ),
)

TIP_DOT_CX = GLYPH_OFFSET + 12.0 * GLYPH_SCALE  # 256.0
TIP_DOT_CY = GLYPH_OFFSET + 18.5 * GLYPH_SCALE  # 360.0
TIP_DOT_R = 1.4 * GLYPH_SCALE                   # 22.4

OUTLINE_HALF_W = 0.5 * 1.7 * GLYPH_SCALE        # 13.6
FLUTE_HALF_W = 0.5 * 1.6 * GLYPH_SCALE          # 12.8

SVG_SOURCE = """\
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#122F42"/>
      <stop offset="55%" stop-color="#0E2634"/>
      <stop offset="100%" stop-color="#0F2C2B"/>
    </linearGradient>
    <radialGradient id="glow" cx="50%" cy="46%" r="48%">
      <stop offset="0%" stop-color="#38BDF8" stop-opacity="0.16"/>
      <stop offset="65%" stop-color="#34D399" stop-opacity="0.05"/>
      <stop offset="100%" stop-color="#080C13" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="rim" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#38BDF8" stop-opacity="0.58"/>
      <stop offset="100%" stop-color="#34D399" stop-opacity="0.42"/>
    </linearGradient>
  </defs>
  <!-- Rounded square badge with inset cyan-to-emerald rim -->
  <rect x="24" y="24" width="464" height="464" rx="110" fill="url(#bg)"/>
  <rect x="24" y="24" width="464" height="464" rx="110" fill="url(#glow)"/>
  <rect x="30" y="30" width="452" height="452" rx="104" fill="none" stroke="url(#rim)" stroke-width="12"/>
  <!-- Fluted CNC endmill mark (24x24 canonical glyph scaled 15.5x and centered) -->
  <g transform="translate(70 70) scale(15.5)" fill="none">
    <path d="M5 4h14v3l-2.5 2.5L19 12v3l-7 5-7-5v-3l2.5-2.5L5 7V4z" stroke="#38bdf8" stroke-width="1.7" stroke-linejoin="round"/>
    <path d="M8.5 7.5l7 4M8.5 12.5l7 3.5" stroke="#34d399" stroke-width="1.6" stroke-linecap="round"/>
    <circle cx="12" cy="18.5" r="1.4" fill="#38bdf8"/>
  </g>
</svg>
"""


def clamp(v: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return lo if v < lo else (hi if v > hi else v)


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def mix_rgba(
    dst: tuple[float, float, float, float],
    src: tuple[float, float, float, float],
    alpha: float,
) -> tuple[float, float, float, float]:
    a = clamp(alpha) * src[3]
    if a <= 0.0:
        return dst
    out_a = a + dst[3] * (1.0 - a)
    if out_a <= 1e-6:
        return (0.0, 0.0, 0.0, 0.0)
    inv = 1.0 / out_a
    return (
        (src[0] * a + dst[0] * dst[3] * (1.0 - a)) * inv,
        (src[1] * a + dst[1] * dst[3] * (1.0 - a)) * inv,
        (src[2] * a + dst[2] * dst[3] * (1.0 - a)) * inv,
        out_a,
    )


def sdf_rounded_box(px: float, py: float, cx: float, cy: float, hx: float, hy: float, r: float) -> float:
    qx = abs(px - cx) - hx + r
    qy = abs(py - cy) - hy + r
    return math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - r


def sdf_segment(px: float, py: float, ax: float, ay: float, bx: float, by: float) -> float:
    pax, pay = px - ax, py - ay
    bax, bay = bx - ax, by - ay
    denom = bax * bax + bay * bay
    h = clamp((pax * bax + pay * bay) / denom) if denom > 1e-9 else 0.0
    return math.hypot(pax - bax * h, pay - bay * h)


def sample_icon(x: float, y: float, aa: float) -> tuple[float, float, float, float]:
    """Evaluate icon RGBA at canonical 512x512 coordinates (x, y)."""
    col = (0.0, 0.0, 0.0, 0.0)

    # 1. Rounded square badge background + subtle diagonal cyan->emerald tint
    d_badge = sdf_rounded_box(x, y, 256.0, 256.0, 232.0, 232.0, 110.0)
    if d_badge < aa * 1.5:
        t_diag = clamp((x + y - 48.0) / 928.0)
        if t_diag < 0.55:
            u = t_diag / 0.55
            bg = (
                lerp(0x12 / 255.0, 0x0E / 255.0, u),
                lerp(0x2F / 255.0, 0x26 / 255.0, u),
                lerp(0x42 / 255.0, 0x34 / 255.0, u),
                1.0,
            )
        else:
            u = (t_diag - 0.55) / 0.45
            bg = (
                lerp(0x0E / 255.0, 0x0F / 255.0, u),
                lerp(0x26 / 255.0, 0x2C / 255.0, u),
                lerp(0x34 / 255.0, 0x2B / 255.0, u),
                1.0,
            )
        badge_cov = clamp(0.5 - d_badge / aa)
        col = mix_rgba(col, bg, badge_cov)

        # Subtle centered cyan/emerald radial glow inside badge
        r_glow = math.hypot(x - 256.0, y - 236.0) / 224.0
        if r_glow < 1.0:
            if r_glow < 0.65:
                u = r_glow / 0.65
                glow_col = (
                    lerp(0x38 / 255.0, 0x34 / 255.0, u),
                    lerp(0xBD / 255.0, 0xD3 / 255.0, u),
                    lerp(0xF8 / 255.0, 0x99 / 255.0, u),
                    lerp(0.16, 0.05, u),
                )
            else:
                u = (r_glow - 0.65) / 0.35
                glow_col = (
                    0x34 / 255.0,
                    0xD3 / 255.0,
                    0x99 / 255.0,
                    lerp(0.05, 0.0, u),
                )
            col = mix_rgba(col, glow_col, badge_cov)

        # Inset glowing cyan-to-emerald rim border (12px stroke inside badge edge)
        d_rim = max(d_badge, -12.0 - d_badge)
        if d_rim < aa:
            rim = (
                lerp(0x38 / 255.0, 0x34 / 255.0, t_diag),
                lerp(0xBD / 255.0, 0xD3 / 255.0, t_diag),
                lerp(0xF8 / 255.0, 0x99 / 255.0, t_diag),
                lerp(0.58, 0.42, t_diag),
            )
            col = mix_rgba(col, rim, clamp(0.5 - d_rim / aa))

    if d_badge > aa:
        return col

    # 2. Sky-cyan (#38bdf8) notched fluted endmill silhouette with round joins
    d_outline = 1e9
    for ax, ay, bx, by in OUTLINE_SEGMENTS:
        d = sdf_segment(x, y, ax, ay, bx, by)
        if d < d_outline:
            d_outline = d
    d_outline -= OUTLINE_HALF_W
    if d_outline < aa:
        cyan = (0x38 / 255.0, 0xBD / 255.0, 0xF8 / 255.0, 1.0)
        col = mix_rgba(col, cyan, clamp(0.5 - d_outline / aa))

    # 3. Emerald (#34d399) diagonal helical flute strokes with round caps
    d_flute = 1e9
    for ax, ay, bx, by in FLUTE_SEGMENTS:
        d = sdf_segment(x, y, ax, ay, bx, by)
        if d < d_flute:
            d_flute = d
    d_flute -= FLUTE_HALF_W
    if d_flute < aa:
        emerald = (0x34 / 255.0, 0xD3 / 255.0, 0x99 / 255.0, 1.0)
        col = mix_rgba(col, emerald, clamp(0.5 - d_flute / aa))

    # 4. Sky-cyan (#38bdf8) tip dot
    d_dot = math.hypot(x - TIP_DOT_CX, y - TIP_DOT_CY) - TIP_DOT_R
    if d_dot < aa:
        cyan = (0x38 / 255.0, 0xBD / 255.0, 0xF8 / 255.0, 1.0)
        col = mix_rgba(col, cyan, clamp(0.5 - d_dot / aa))

    return col


def render_rgba(size: int) -> bytes:
    """Render size x size RGBA8 image with 2x2 supersampling."""
    scale = 512.0 / float(size)
    aa = max(1.0, scale * 1.15)
    out = bytearray(size * size * 4)
    offsets = (0.25, 0.75)
    idx = 0
    for py in range(size):
        for px in range(size):
            r = g = b = a = 0.0
            for oy in offsets:
                sy = (py + oy) * scale
                for ox in offsets:
                    sx = (px + ox) * scale
                    sr, sg, sb, sa = sample_icon(sx, sy, aa)
                    r += sr * sa
                    g += sg * sa
                    b += sb * sa
                    a += sa
            a *= 0.25
            if a > 1e-6:
                inv_a = 0.25 / a
                r = clamp(r * inv_a)
                g = clamp(g * inv_a)
                b = clamp(b * inv_a)
            else:
                r = g = b = 0.0
            out[idx] = int(round(r * 255.0))
            out[idx + 1] = int(round(g * 255.0))
            out[idx + 2] = int(round(b * 255.0))
            out[idx + 3] = int(round(clamp(a) * 255.0))
            idx += 4
    return bytes(out)


def encode_png(size: int, rgba: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    stride = size * 4
    raw = bytearray()
    for row in range(size):
        raw.append(0)  # filter type 0 (None)
        start = row * stride
        raw.extend(rgba[start : start + stride])

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), level=9))
        + chunk(b"IEND", b"")
    )


def encode_ico_bmp_frame(size: int, rgba: bytes) -> bytes:
    """Encode a 32-bit BGRA bottom-up DIB + 1-bit AND mask for Windows ICO."""
    # BITMAPINFOHEADER (40 bytes): biHeight is 2 * size (XOR + AND masks)
    header = struct.pack(
        "<IiiHHIIiiII",
        40,
        size,
        size * 2,
        1,
        32,
        0,
        size * size * 4,
        0,
        0,
        0,
        0,
    )
    xor_buf = bytearray(size * size * 4)
    dst = 0
    for row in range(size - 1, -1, -1):
        base = row * size * 4
        for col in range(size):
            p = base + col * 4
            xor_buf[dst] = rgba[p + 2]      # B
            xor_buf[dst + 1] = rgba[p + 1]  # G
            xor_buf[dst + 2] = rgba[p]      # R
            xor_buf[dst + 3] = rgba[p + 3]  # A
            dst += 4

    # 1-bit AND mask rows padded to 32-bit boundaries (all zeros; alpha channel controls transparency)
    and_row_bytes = ((size + 31) // 32) * 4
    and_mask = bytes(and_row_bytes * size)
    return header + bytes(xor_buf) + and_mask


def encode_ico(frames: list[tuple[int, bytes]]) -> bytes:
    """Pack multiple icon resolutions into a single Windows .ico file."""
    count = len(frames)
    ico_header = struct.pack("<HHH", 0, 1, count)
    entries = bytearray()
    payloads: list[bytes] = []
    offset = 6 + count * 16

    for size, rgba in frames:
        if size >= 256:
            data = encode_png(size, rgba)
        else:
            data = encode_ico_bmp_frame(size, rgba)
        dim_byte = 0 if size >= 256 else size
        entries.extend(
            struct.pack(
                "<BBBBHHII",
                dim_byte,
                dim_byte,
                0,
                0,
                1,
                32,
                len(data),
                offset,
            )
        )
        payloads.append(data)
        offset += len(data)

    return ico_header + bytes(entries) + b"".join(payloads)


def main() -> None:
    icons_dir = REPO_ROOT / "packaging" / "icons"
    win_dir = REPO_ROOT / "packaging" / "windows"
    docs_img_dir = REPO_ROOT / "docs" / "images"
    icons_dir.mkdir(parents=True, exist_ok=True)
    win_dir.mkdir(parents=True, exist_ok=True)
    docs_img_dir.mkdir(parents=True, exist_ok=True)

    svg_path = icons_dir / "chipcutter.svg"
    svg_path.write_text(SVG_SOURCE, encoding="utf-8")
    print(f"Wrote {svg_path.relative_to(REPO_ROOT)}")

    rendered: dict[int, bytes] = {}
    for size in (16, 32, 48, 64, 128, 256, 512):
        rendered[size] = render_rgba(size)

    for size in (64, 128, 256, 512):
        out_dir = icons_dir / "hicolor" / f"{size}x{size}" / "apps"
        out_dir.mkdir(parents=True, exist_ok=True)
        out_path = out_dir / "chipcutter.png"
        out_path.write_bytes(encode_png(size, rendered[size]))
        print(f"Wrote {out_path.relative_to(REPO_ROOT)} ({out_path.stat().st_size} bytes)")

    png_256 = encode_png(256, rendered[256])

    embedded_256 = icons_dir / "chipcutter-256.png"
    embedded_256.write_bytes(png_256)
    print(f"Wrote {embedded_256.relative_to(REPO_ROOT)} ({embedded_256.stat().st_size} bytes)")

    docs_icon = docs_img_dir / "chipcutter-icon.png"
    docs_icon.write_bytes(png_256)
    print(f"Wrote {docs_icon.relative_to(REPO_ROOT)} ({docs_icon.stat().st_size} bytes)")

    ico_frames = [(s, rendered[s]) for s in (16, 32, 48, 64, 128, 256)]
    ico_path = win_dir / "chipcutter.ico"
    ico_path.write_bytes(encode_ico(ico_frames))
    print(f"Wrote {ico_path.relative_to(REPO_ROOT)} ({ico_path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
