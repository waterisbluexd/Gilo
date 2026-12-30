#!/usr/bin/env python3
"""Generate grass_stamps.png atlas: clump stamps + flower stamps.

Layout (32 x 32 pixels, RGBA):
- Clump stamps: 4 variants, each 16x16, at y=0..15
  - Variant 0: x=0..15   (dense clump)
  - Variant 1: x=16..31  (sparse clump)
- Flower stamps: 4 variants, each 8x8, at y=16..23
  - Variant 0: x=0..7    (yellow flower)
  - Variant 1: x=8..15   (white flower)
  - Variant 2: x=16..23  (red flower)
  - Variant 3: x=24..31  (blue flower)
- Rest: transparent

Colors use the 7-color meadow palette (sRGB):
  6d7531, 808f33, 909823, a5a31c, beb230, d3c544, e9e3b0
"""

import struct
import zlib


def write_png(path, width, height, pixels):
    """Write a PNG file. pixels is a flat list of (R,G,B,A) tuples."""
    raw = b""
    for y in range(height):
        raw += b"\x00"
        for x in range(width):
            r, g, b, a = pixels[y * width + x]
            raw += bytes([r, g, b, a])
    comp = zlib.compress(raw, 6)
    sig = b"\x89PNG\r\n\x1a\n"

    def chunk(ctype, data):
        crc = zlib.crc32(ctype + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + ctype + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)

    with open(path, "wb") as f:
        f.write(sig)
        f.write(chunk(b"IHDR", ihdr))
        f.write(chunk(b"IDAT", comp))
        f.write(chunk(b"IEND", b""))


# 7-color meadow palette (sRGB)
C0 = (0x6D, 0x75, 0x31, 0xFF)  # dark olive
C1 = (0x80, 0x8F, 0x33, 0xFF)  # medium olive
C2 = (0x90, 0x98, 0x23, 0xFF)  # yellow-green
C3 = (0xA5, 0xA3, 0x1C, 0xFF)  # golden
C4 = (0xBE, 0xB2, 0x30, 0xFF)  # light golden
C5 = (0xD3, 0xC5, 0x44, 0xFF)  # brighter golden
C6 = (0xE9, 0xE3, 0xB0, 0xFF)  # pale cream

TRANS = (0x00, 0x00, 0x00, 0x00)

W = 32  # atlas width
H = 32  # atlas height
pixels = [TRANS] * (W * H)


def put_at(x, y, color):
    if 0 <= x < W and 0 <= y < H:
        pixels[y * W + x] = color


def clamp(v):
    return max(0, min(255, v))


def draw_round_clump(cx, cy, r, colors):
    """Draw a round grass clump centered at (cx,cy) with radius r."""
    for dy in range(-r, r + 1):
        for dx in range(-r, r + 1):
            if dx * dx + dy * dy <= r * r:
                # Vary color slightly within clump
                dist = (dx * dx + dy * dy) ** 0.5
                t = dist / r
                if t < 0.3:
                    c = colors[0]  # center darkest
                elif t < 0.6:
                    c = colors[1]  # mid
                else:
                    c = colors[2]  # edge lightest
                put_at(cx + dx, cy + dy, c)


def draw_sparse_clump(cx, cy, r, colors):
    """Draw a sparse grass clump."""
    for dy in range(-r, r + 1):
        for dx in range(-r, r + 1):
            if dx * dx + dy * dy <= r * r:
                # Only fill some pixels
                import hashlib
                h = int(hashlib.md5(f"{cx+dx},{cy+dy}".encode()).hexdigest()[:2], 16) / 255.0
                if h > 0.5:
                    dist = (dx * dx + dy * dy) ** 0.5
                    t = dist / r
                    if t < 0.4:
                        c = colors[0]
                    elif t < 0.7:
                        c = colors[1]
                    else:
                        c = colors[2]
                    put_at(cx + dx, cy + dy, c)


def draw_flower(cx, cy, petal_color, center_color, r=3):
    """Draw a simple 4-petal flower."""
    # Center
    put_at(cx, cy, center_color)
    # Petals in 4 directions
    for dx, dy in [(-r, 0), (r, 0), (0, -r), (0, r)]:
        put_at(cx + dx, cy + dy, petal_color)
    # Diagonal petals (lighter)
    for dx, dy in [(-1, -1), (1, -1), (-1, 1), (1, 1)]:
        if cx + dx >= 0 and cx + dx < W and cy + dy >= 0 and cy + dy < H:
            put_at(cx + dx, cy + dy, (min(255, petal_color[0] + 20),
                                       min(255, petal_color[1] + 20),
                                       min(255, petal_color[2] + 20), 0xFF))


# --- Clump Variant 0: dense round clump at (8, 8) ---
draw_round_clump(8, 8, 6, [C0, C1, C2])

# --- Clump Variant 1: sparse clump at (24, 8) ---
draw_sparse_clump(24, 8, 6, [C1, C2, C3])

# --- Flower stamps at y=16..23 ---
# Variant 0: yellow flower at (4, 20)
draw_flower(4, 20, C4, C6)
# Variant 1: white/pale flower at (12, 20)
draw_flower(12, 20, C6, C5)
# Variant 2: redder flower at (20, 20)
draw_flower(20, 20, (0xA0, 0x60, 0x40, 0xFF), C0)
# Variant 3: bluish flower at (28, 20)
draw_flower(28, 20, (0x60, 0x70, 0x90, 0xFF), C0)


write_png("/home/waterisblue/Projects/gilo/godot/assets/textures/grass_stamps.png",
          W, H, pixels)
print(f"Written grass_stamps.png: {W}x{H}")
