"""Generate the Tauri icon set (PNG / ICO / ICNS) without any image library.

Tauri's `generate_context!` looks for a PNG window icon on Linux and macOS, and
`tauri build` additionally wants an .icns on macOS and an .ico on Windows.
"""
import math
import struct
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "icons"
OUT.mkdir(parents=True, exist_ok=True)

BG = (17, 21, 28)
DISC = (43, 108, 176)
RING = (176, 90, 43)
HIGHLIGHT = (96, 160, 214)


def sample(x: float, y: float) -> tuple[int, int, int, int]:
    """Colour at normalised coordinates (-1..1) with 1px-ish anti-aliasing."""
    radius = math.hypot(x, y)
    edge = 0.92
    if radius > edge + 0.06:
        return (0, 0, 0, 0)

    alpha = 1.0 if radius <= edge - 0.04 else max(0.0, (edge + 0.06 - radius) / 0.10)

    if 0.72 <= radius <= 0.86:
        red, green, blue = RING
    else:
        red, green, blue = DISC
        # A soft diagonal highlight, like the sheen on a platter.
        if -0.55 <= x + y <= -0.05 and abs(x - y) < 0.42:
            red, green, blue = HIGHLIGHT

    return (red, green, blue, int(round(alpha * 255)))


def render(size: int, supersample: int = 2) -> list[bytes]:
    rows = []
    for py in range(size):
        row = bytearray()
        for px in range(size):
            r = g = b = a = 0
            for sy in range(supersample):
                for sx in range(supersample):
                    fx = (px + (sx + 0.5) / supersample) / size * 2 - 1
                    fy = (py + (sy + 0.5) / supersample) / size * 2 - 1
                    sr, sg, sb, sa = sample(fx, fy)
                    r += sr * sa
                    g += sg * sa
                    b += sb * sa
                    a += sa
            samples = supersample * supersample
            if a == 0:
                row += bytes((0, 0, 0, 0))
            else:
                row += bytes((r // a, g // a, b // a, a // samples))
        rows.append(bytes(row))
    return rows


def png_bytes(size: int) -> bytes:
    rows = render(size)
    raw = b"".join(b"\x00" + row for row in rows)

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico_bytes(sizes: list[int]) -> bytes:
    images = []
    for size in sizes:
        rows = render(size)
        pixels = bytearray()
        for y in range(size - 1, -1, -1):
            row = rows[y]
            for x in range(size):
                b, g, r, a = row[x * 4 : x * 4 + 4]
                pixels += bytes((b, g, r, a))
        mask = bytes(((size + 31) // 32) * 4 * size)
        header = struct.pack(
            "<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, len(pixels) + len(mask), 0, 0, 0, 0
        )
        images.append(header + bytes(pixels) + mask)

    directory = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries = b""
    for size, image in zip(sizes, images):
        entries += struct.pack(
            "<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(image), offset
        )
        offset += len(image)
    return directory + entries + b"".join(images)


def icns_bytes() -> bytes:
    entries = [
        (b"ic11", png_bytes(32)),
        (b"ic12", png_bytes(64)),
        (b"ic07", png_bytes(128)),
        (b"ic08", png_bytes(256)),
        (b"ic09", png_bytes(512)),
    ]
    body = b"".join(tag + struct.pack(">I", len(data) + 8) + data for tag, data in entries)
    return b"icns" + struct.pack(">I", len(body) + 8) + body


(OUT / "32x32.png").write_bytes(png_bytes(32))
(OUT / "64x64.png").write_bytes(png_bytes(64))
(OUT / "128x128.png").write_bytes(png_bytes(128))
(OUT / "128x128@2x.png").write_bytes(png_bytes(256))
(OUT / "icon.png").write_bytes(png_bytes(512))
(OUT / "icon.ico").write_bytes(ico_bytes([16, 32, 48, 256]))
(OUT / "icon.icns").write_bytes(icns_bytes())

for path in sorted(OUT.iterdir()):
    print(f"{path.name:16} {path.stat().st_size:>8} bytes")
