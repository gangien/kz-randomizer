"""Build kz_randomizer.wad: placeholder textures for testing KZ Randomizer maps.

AI-written dev tooling (see README: AI is fine for debugging/testing, not for
shipped code or textures). Replace these textures before shipping.

Textures (WAD3 / miptex, readable by CS 1.6, HLCSG and editors):
  KZ_FLOOR   128x128  grey, grid lines every 16 units, stronger every 64
  KZ_WALL    128x128  blue-grey panels, faint 32-unit grid
  KZ_BLOCK    64x64   orange with dark border and faint 16-unit grid
  KZ_BHOP     64x64   the same in blue, for the blocks of BHop rooms
  KZ_LADDER   32x32   wooden rails and a rung every 16 units
  KZ_CHR_XX   16x16   one per printable ASCII character, XX = hex code
                      (e.g. KZ_CHR_41 = 'A'); names are case-insensitive in
                      GoldSrc, so letters can't be named by the character.

Special textures (the compiler/engine acts on the NAME; the picture is only
what the editor shows):
  sky         faces become sky: drawn with the skybox, emit light_environment
              (lowercase, as in halflife.wad and stock CS maps)
  AAATRIGGER  trigger volumes (counter_start/stop areas, teleports, ...)
  CLIP        invisible wall: blocks players, not drawn, no visibility effect
  NULL        face is removed (use on hidden sides of blocks)
  SKIP        ignored face of a HINT brush
  HINT        splits visibility; only the HINT faces count
  ORIGIN      pivot point of rotating brush entities; brush is removed
  BEVEL       affects collision bevelling only (SDHLT/VHLT); not drawn

Skybox: GoldSrc skies are NOT in the WAD. The engine loads six images,
gfx/env/<skyname>{up,dn,lf,rt,ft,bk}.tga, named by worldspawn "skyname".
This script writes a plain gradient sky called "kzdev" to
dev_textures/gfx/env/; copy that gfx folder into cstrike/.

Other textures that are already in the output file, such as the timer's, stay.

Usage:  python make_dev_wad.py [output.wad]     (needs Pillow)
Font:   Pillow's built-in default font (Aileron, CC0 / public domain).
"""

import struct
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

MIPTEX_TYPE = 0x43


# ---------------------------------------------------------------- textures

def grid_texture(size, base, lines):
    """lines: list of (spacing, colour); later entries draw on top."""
    img = Image.new("RGB", (size, size), base)
    px = img.load()
    for spacing, colour in lines:
        for i in range(size):
            for j in range(0, size, spacing):
                px[j, i] = colour
                px[i, j] = colour
    return img


def floor_texture():
    return grid_texture(128, (90, 90, 90), [
        (16, (100, 100, 100)),
        (64, (125, 125, 125)),
        (128, (150, 150, 150)),
    ])


def wall_texture():
    img = grid_texture(128, (74, 85, 100), [
        (32, (82, 94, 110)),
    ])
    d = ImageDraw.Draw(img)
    # 64x64 panels with a dark seam and a light top/left edge
    for o in (0, 64):
        for p in (0, 64):
            d.rectangle([o, p, o + 63, p + 63], outline=(50, 58, 70))
            d.line([o + 1, p + 1, o + 62, p + 1], fill=(100, 112, 128))
            d.line([o + 1, p + 1, o + 1, p + 62], fill=(100, 112, 128))
    return img


def block_texture(base, grid, edge, inner_edge):
    img = grid_texture(64, base, [(16, grid)])
    d = ImageDraw.Draw(img)
    d.rectangle([0, 0, 63, 63], outline=edge)
    d.rectangle([1, 1, 62, 62], outline=inner_edge)
    return img


def ladder_texture():
    img = Image.new("RGB", (32, 32), (45, 38, 32))
    d = ImageDraw.Draw(img)
    for y in (6, 22):
        d.rectangle([0, y, 31, y + 3], fill=(176, 132, 82))
        d.line([0, y + 4, 31, y + 4], fill=(28, 23, 19))
    # half a rail on each edge, so the ones of two tiles make a whole one
    for x in (0, 29):
        d.rectangle([x, 0, x + 2, 31], fill=(140, 100, 58))
    return img


def char_textures():
    font = ImageFont.load_default(13)
    # One shared baseline for every character, so '_' sits low, '-' in the
    # middle and lowercase letters line up; centre each one horizontally only.
    # Fit the tallest ('|', '(', 'j') and lowest ('g', '_') ink into 16 rows.
    ink = [font.getbbox(chr(c), anchor="ls") for c in range(0x21, 0x7F)]
    above = -min(b[1] for b in ink)   # rows above the baseline
    below = max(b[3] for b in ink)    # rows below it
    baseline = (16 - (above + below)) // 2 + above
    out = []
    for code in range(0x20, 0x7F):
        ch = chr(code)
        img = Image.new("RGB", (16, 16), (32, 32, 32))
        if ch != " ":
            d = ImageDraw.Draw(img)
            left, _, right, _ = font.getbbox(ch, anchor="ls")
            x = (16 - (right - left)) / 2 - left
            d.text((round(x), baseline), ch, font=font, anchor="ls", fill=(235, 235, 235))
        out.append((f"KZ_CHR_{code:02X}", img))
    return out


def label_texture(label, base, stripe, text=(255, 255, 255), size=64):
    """Diagonal stripes with the texture's name written across the middle."""
    img = Image.new("RGB", (size, size), base)
    px = img.load()
    for y in range(size):
        for x in range(size):
            if (x + y) % 16 < 4:
                px[x, y] = stripe
    d = ImageDraw.Draw(img)
    font = ImageFont.load_default(11)
    lines = label.split("\n")
    heights = [font.getbbox(s)[3] - font.getbbox(s)[1] for s in lines]
    y = (size - (sum(heights) + 3 * (len(lines) - 1))) / 2
    for s, h in zip(lines, heights):
        left, top, right, _ = font.getbbox(s)
        x = (size - (right - left)) / 2 - left
        d.rectangle([x + left - 2, y - 1, x + right + 1, y + h + 1], fill=base)
        d.text((round(x), round(y - top)), s, font=font, fill=text)
        y += h + 3
    return img


def special_textures():
    return [
        # lowercase on purpose: the engine only draws a skybox on faces whose
        # texture name in the .bsp is "sky", and HLCSG copies the WAD's name.
        ("sky", label_texture("SKY", (110, 160, 215), (130, 178, 228))),
        ("AAATRIGGER", label_texture("AAA\nTRIGGER", (150, 90, 20), (175, 110, 35))),
        ("CLIP", label_texture("CLIP", (110, 50, 150), (130, 70, 170))),
        ("NULL", label_texture("NULL", (30, 30, 120), (45, 45, 145))),
        ("SKIP", label_texture("SKIP", (170, 60, 120), (190, 80, 140))),
        ("HINT", label_texture("HINT", (170, 30, 30), (195, 50, 50))),
        ("ORIGIN", label_texture("ORIGIN", (200, 120, 0), (220, 145, 20), text=(20, 20, 20))),
        ("BEVEL", label_texture("BEVEL", (90, 90, 90), (110, 110, 110))),
    ]


# ---------------------------------------------------------------- skybox

SKY_TOP = (70, 120, 190)
SKY_HORIZON = (185, 210, 235)
SKY_GROUND = (60, 62, 66)


def write_skybox(folder, name="kzdev", size=256):
    """Six TGA files: plain gradient sides, solid top and bottom.

    The sides' top row matches the 'up' image and their bottom row the 'dn'
    image, so there are no visible seams whichever way the engine rotates
    them. Below the horizon (lower 40% of each side) fades to the ground.
    """
    folder.mkdir(parents=True, exist_ok=True)
    horizon = int(size * 0.6)
    side = Image.new("RGB", (size, size))
    px = side.load()
    for y in range(size):
        if y < horizon:
            t = y / (horizon - 1)
            a, b = SKY_TOP, SKY_HORIZON
        else:
            t = (y - horizon) / (size - 1 - horizon)
            a, b = SKY_HORIZON, SKY_GROUND
        colour = tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))
        for x in range(size):
            px[x, y] = colour
    images = {
        "up": Image.new("RGB", (size, size), SKY_TOP),
        "dn": Image.new("RGB", (size, size), SKY_GROUND),
        "lf": side, "rt": side, "ft": side, "bk": side,
    }
    paths = []
    for suffix, img in images.items():
        path = folder / f"{name}{suffix}.tga"
        # uncompressed 32-bit, bottom-left origin: same as the stock CS skies
        img.convert("RGBA").save(path)
        paths.append(path)
    return paths


# ---------------------------------------------------------------- WAD3

def miptex(name, img):
    w, h = img.size
    if w % 16 or h % 16:
        raise ValueError(f"{name}: {w}x{h} is not a multiple of 16")
    if len(name) > 15:
        raise ValueError(f"{name}: name longer than 15 characters")

    # One 256-colour palette per texture, taken from the full-size image.
    base = img.quantize(colors=256, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    palette = (base.getpalette() or [])[: 256 * 3]
    palette += [0] * (256 * 3 - len(palette))

    levels = [base.tobytes()]
    for level in (1, 2, 3):
        small = img.resize((w >> level, h >> level), Image.Resampling.BOX)
        levels.append(small.quantize(palette=base, dither=Image.Dither.NONE).tobytes())

    header_size = 40
    offsets, pos = [], header_size
    for data in levels:
        offsets.append(pos)
        pos += len(data)

    out = bytearray()
    out += struct.pack("<16sII4I", name.encode("ascii"), w, h, *offsets)
    for data in levels:
        out += data
    out += struct.pack("<H", 256)
    out += bytes(palette)
    out += b"\0\0"  # pad to a multiple of 4, as Valve's tools do
    return bytes(out)


def read_wad(path):
    data = Path(path).read_bytes()
    magic, count, directory = struct.unpack_from("<4sii", data)
    if magic != b"WAD3":
        raise ValueError(f"{path} is not a WAD3 file")
    lumps = []
    for i in range(count):
        pos, size, _, _, _, _, name = struct.unpack_from("<iiiBBh16s", data, directory + i * 32)
        lumps.append((name.split(b"\0")[0].decode("ascii"), data[pos:pos + size]))
    return lumps


def write_wad(path, textures):
    lumps = [(name, miptex(name, img)) for name, img in textures]
    if Path(path).exists():
        made = {name.lower() for name, _ in lumps}
        lumps += [(name, data) for name, data in read_wad(path) if name.lower() not in made]
    body, entries = bytearray(), []
    pos = 12
    for name, data in lumps:
        entries.append(struct.pack("<iiiBBh16s", pos, len(data), len(data),
                                   MIPTEX_TYPE, 0, 0, name.encode("ascii")))
        body += data
        pos += len(data)
    with open(path, "wb") as f:
        f.write(struct.pack("<4sii", b"WAD3", len(lumps), pos))
        f.write(body)
        for e in entries:
            f.write(e)


def main():
    here = Path(__file__).resolve().parent
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else here.parent / "crates" / "targets" / "assets" / "kz_randomizer.wad"
    textures = [
        ("KZ_FLOOR", floor_texture()),
        ("KZ_WALL", wall_texture()),
        ("KZ_BLOCK", block_texture((200, 120, 42), (212, 134, 58), (110, 60, 16), (140, 80, 26))),
        ("KZ_BHOP", block_texture((40, 135, 200), (58, 150, 214), (14, 62, 108), (24, 86, 140))),
        ("KZ_LADDER", ladder_texture()),
        *special_textures(),
        *char_textures(),
    ]
    write_wad(out, textures)
    print(f"wrote {len(textures)} textures to {out}")

    for path in write_skybox(here / "gfx" / "env"):
        print(f"wrote {path}")


if __name__ == "__main__":
    main()
