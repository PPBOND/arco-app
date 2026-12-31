#!/usr/bin/env python3
"""Install Noto Sans SC and subset emoji in a phone package.

Makepad's theme references two resources per Chinese weight. Keep those paths,
but populate them with our static Noto Sans SC subsets, including the original
copyright and SIL Open Font License records. Desktop builds load the same subsets.
The retained characters cover GB2312, Big5 level 1, kana, symbols and the UI.

Usage:
  fonts.py generate <NotoSansSC-VF.ttf>  regenerate both bundled static subsets
  fonts.py latin <Inter web folder>       draw their Latin letters and digits like Inter's
  fonts.py chat <Roboto-Regular.ttf>     generate the chat's static Android Roboto faces
  fonts.py mono <GeistMono-Regular.ttf>   regenerate the code font of the app's resources
  fonts.py apk <input.apk> <output.apk>   replace the fonts inside an unsigned APK
  fonts.py dir <makepad-dir>              replace them in an app bundle's makepad/ folder

Needs fontTools (pip install fonttools==4.60.1) and the Makepad sources from `cargo metadata`.
"""

import io
import json
from pathlib import Path
import struct
import subprocess
import sys
import zipfile

WORKSPACE = Path(__file__).resolve().parent

# One subset per bundled font: (crates and files that Makepad joins, character set).
FONTS = [
    ((("makepad-fonts-chinese-regular", "LXGWWenKaiRegular.ttf"),
      ("makepad-fonts-chinese-regular-2", "LXGWWenKaiRegular.ttf.2")), "chinese"),
    ((("makepad-fonts-chinese-bold", "LXGWWenKaiBold.ttf"),
      ("makepad-fonts-chinese-bold-2", "LXGWWenKaiBold.ttf.2")), "chinese"),
    ((("makepad-fonts-emoji", "NotoColorEmoji.ttf"),), "emoji"),
]

# Latin, punctuation, arrows, technical and box drawing symbols, shapes, dingbats, CJK
# punctuation, kana, bopomofo and full-width forms.
SYMBOL_RANGES = [
    (0x20, 0x7E), (0xA0, 0xFF), (0x2000, 0x206F), (0x2100, 0x218F), (0x2190, 0x21FF),
    (0x2200, 0x22FF), (0x2300, 0x23FF), (0x2460, 0x24FF), (0x2500, 0x259F), (0x25A0, 0x25FF),
    (0x2600, 0x26FF), (0x2700, 0x27BF), (0x3000, 0x303F), (0x3040, 0x30FF), (0x3100, 0x312F),
    (0xFF00, 0xFFEF),
]

# Emoji that agents and people commonly write; variation selectors, joiners and keycaps keep
# sequences of them together.
EMOJI = (
    "😀😃😄😁😆😅🤣😂🙂🙃😉😊😇🥰😍🤩😘😋😛😜🤪😝🤗🤭🤔🤨😐😑😶😏😒🙄😬😌😔😪😴😷🤒🤕🤢🤧🥵🥶😵🤯🤠🥳😎🤓🧐"
    "😕😟🙁☹😮😯😲😳🥺😦😧😨😰😥😢😭😱😖😣😞😓😩😫🥱😤😡😠🤬😈💀☠💩🤡👻👽🤖"
    "👋🤚🖐✋🖖👌🤌🤏✌🤞🤟🤘🤙👈👉👆👇☝👍👎✊👊🤛🤜👏🙌👐🤲🤝🙏✍💪"
    "❤🧡💛💚💙💜🖤🤍🤎💔❣💕💞💓💗💖💘💝"
    "✅☑✔❌❎➕➖➗✖❓❔❗❕⚠🚫⛔🔴🟠🟡🟢🔵🟣⚫⚪🟥🟧🟨🟩🟦🟪⬛⬜🔶🔷🔸🔹🔺🔻💯🔥✨⭐🌟💫⚡💥💡🔔🔕"
    "📌📍🔗🔒🔓🔑🔧🔨🛠⚙🧰🧪🧬🔬🔭📦📁📂🗂📄📃📑📊📈📉📝✏🖊📋📎📏📐🗑🗃💾💿💻🖥⌨🖱📱☎📞📧✉📨📩📤📥🔍🔎"
    "⏰⏱⏳⌛🕐📅📆🗓🚀🛸✈🚗🏠🏢🎉🎊🎈🎁🏆🥇🥈🥉🎯🎮🧩🐛🐞🐍🦀🐳🐧🍎☕🍺🍕🌐🌍🌈☀🌙☁🌧❄"
    "⬆⬇⬅➡↗↘↙↖↕↔🔄🔃🔁🔂▶⏸⏹⏺⏭⏮⏩⏪🔼🔽🆕🆗🆙🆒🆓🆘ℹ"
)
EMOJI_JOINERS = {0xFE0E, 0xFE0F, 0x200D, 0x20E3, 0x23, 0x2A, *range(0x30, 0x3A)}


def fonttools():
    try:
        from fontTools import subset
        from fontTools.ttLib import TTFont, newTable
        from fontTools.ttLib.tables._c_m_a_p import CmapSubtable
    except ImportError:
        sys.exit("fonts.py needs fontTools: pip install fonttools==4.60.1")
    return subset, TTFont, newTable, CmapSubtable


def gb2312():
    codes = set()
    for high in range(0xA1, 0xF8):
        for low in range(0xA1, 0xFF):
            try:
                codes.add(ord(bytes([high, low]).decode("gb2312")))
            except UnicodeDecodeError:
                pass
    return codes


def big5_level1():
    """The 5,401 frequently used characters of Big5, A440 to C67E."""
    codes = set()
    for code in range(0xA440, 0xC67F):
        high, low = code >> 8, code & 0xFF
        if not (0x40 <= low <= 0x7E or 0xA1 <= low <= 0xFE):
            continue
        try:
            codes.add(ord(bytes([high, low]).decode("big5")))
        except UnicodeDecodeError:
            pass
    return codes


def own_text():
    """Every non-ASCII character of the app's sources, so its own interface always renders."""
    codes = set()
    for folder in ("core/src", "app/src"):
        for path in (WORKSPACE / folder).rglob("*.rs"):
            codes.update(ord(ch) for ch in path.read_text(encoding="utf-8") if ord(ch) > 0x7F)
    return codes


def character_sets():
    symbols = {code for start, end in SYMBOL_RANGES for code in range(start, end + 1)}
    chinese = symbols | gb2312() | big5_level1() | own_text()
    emoji = {ord(ch) for ch in EMOJI} | EMOJI_JOINERS
    return {"chinese": chinese, "emoji": emoji}


def crate_dirs():
    metadata = json.loads(subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1"],
        cwd=WORKSPACE, check=True, text=True, stdout=subprocess.PIPE,
    ).stdout)
    return {entry["name"]: Path(entry["manifest_path"]).parent for entry in metadata["packages"]}


def load(data):
    """Opens a font. LXGW WenKai's format 4 cmap is longer than its 16-bit length field can say,
    so its mapping is rebuilt from the complete format 12 table, as renderers read it."""
    _, TTFont, newTable, CmapSubtable = fonttools()
    font = TTFont(io.BytesIO(data), lazy=True, recalcTimestamp=False)
    try:
        font["cmap"].getBestCmap()
        return font
    except (IndexError, struct.error):
        pass
    raw = font.reader["cmap"]
    order = font.getGlyphOrder()
    mapping = None
    for index in range(struct.unpack(">H", raw[2:4])[0]):
        offset = struct.unpack(">I", raw[8 + 8 * index:12 + 8 * index])[0]
        if struct.unpack(">H", raw[offset:offset + 2])[0] != 12:
            continue
        mapping = {}
        for group in range(struct.unpack(">I", raw[offset + 12:offset + 16])[0]):
            start, end, glyph = struct.unpack(
                ">III", raw[offset + 16 + 12 * group:offset + 28 + 12 * group])
            for step, code in enumerate(range(start, end + 1)):
                mapping[code] = order[glyph + step]
        break
    if mapping is not None:
        table = newTable("cmap")
        table.tableVersion = 0
        table.tables = []
        bmp = {code: name for code, name in mapping.items() if code <= 0xFFFF}
        for platform, encoding, fmt, cmap in (
            (0, 3, 4, bmp), (3, 1, 4, bmp), (0, 4, 12, mapping), (3, 10, 12, mapping)
        ):
            sub = CmapSubtable.newSubtable(fmt)
            sub.platformID, sub.platEncID, sub.language, sub.cmap = platform, encoding, 0, dict(cmap)
            table.tables.append(sub)
        font["cmap"] = table
    return font


def subset_font(data, codes):
    subset, _, _, _ = fonttools()
    font = load(data)
    options = subset.Options()
    # Keep every name record: copyright, license and license URL travel with the font.
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.name_legacy = True
    options.notdef_outline = True
    options.glyph_names = False
    options.hinting = False
    options.layout_features = ["*"]
    # Apple layout and vertical metrics: Makepad shapes horizontal text with OpenType tables.
    options.drop_tables += ["morx", "feat", "prop", "bsln", "FFTM", "vhea", "vmtx", "VORG"]
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(unicodes=codes)
    subsetter.subset(font)
    out = io.BytesIO()
    font.save(out)
    return out.getvalue()


def generate(source):
    """Pin both weights before shipping. Makepad needs static TrueType outlines."""
    from fontTools.varLib.instancer import instantiateVariableFont
    from fontTools.ttLib import TTFont

    target = WORKSPACE / "fonts"
    target.mkdir(exist_ok=True)
    codes = character_sets()["chinese"]
    data = subset_font(Path(source).read_bytes(), codes)
    for weight, style in [(400, "Regular"), (600, "SemiBold")]:
        font = TTFont(io.BytesIO(data), recalcTimestamp=False)
        instantiateVariableFont(font, {"wght": weight}, inplace=True)
        # Give each static face its own name. Retain copyright and license fields.
        for name_id, value in [(1, "Arco Sans SC"), (2, style), (3, "ArcoSansSC-" + style),
                               (4, "Arco Sans SC " + style), (6, "ArcoSansSC-" + style),
                               (16, "Arco Sans SC"), (17, style)]:
            font["name"].removeNames(nameID=name_id)
            font["name"].setName(value, name_id, 3, 1, 1033)
        font.save(target / f"ArcoSansSC-{style}.ttf")


# What `latin` draws like Inter: letters, digits and their punctuation. Quotation marks, dashes
# and the ellipsis stay Noto's, because Chinese text shares those code points and sets them wide.
LATIN = [*range(0x20, 0x7F), *range(0xA0, 0x180), 0x2013, 0x20AC, 0x2122, 0x2212]


def kerning(font, names):
    """Inter's kerning between the glyphs `names`, in font units, by glyph pair."""
    gpos = font["GPOS"].table
    lookups = {index for record in gpos.FeatureList.FeatureRecord if record.FeatureTag == "kern"
               for index in record.Feature.LookupListIndex}
    pairs = {}
    for index in sorted(lookups):
        for table in gpos.LookupList.Lookup[index].SubTable:
            table = getattr(table, "ExtSubTable", table)
            if table.LookupType != 2:
                continue
            for first, name in enumerate(table.Coverage.glyphs):
                if name not in names:
                    continue
                if table.Format == 1:
                    for record in table.PairSet[first].PairValueRecord:
                        if record.SecondGlyph in names:
                            pairs.setdefault((name, record.SecondGlyph),
                                             getattr(record.Value1, "XAdvance", 0))
                    continue
                row = table.Class1Record[table.ClassDef1.classDefs.get(name, 0)]
                for second in names:
                    cell = row.Class2Record[table.ClassDef2.classDefs.get(second, 0)]
                    pairs.setdefault((name, second), getattr(cell.Value1, "XAdvance", 0))
    return {pair: value for pair, value in pairs.items() if value}


def latin(folder):
    """Gives both static subsets the Latin of Inter, in the same file: text that mixes Chinese and
    English is then shaped once, with one font. The Chinese glyphs and the line height stay."""
    from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
    from fontTools.misc.transform import Transform
    from fontTools.pens.recordingPen import DecomposingRecordingPen
    from fontTools.pens.transformPen import TransformPen
    from fontTools.pens.ttGlyphPen import TTGlyphPen
    from fontTools.ttLib import TTFont

    for style in ("Regular", "SemiBold"):
        target = WORKSPACE / "fonts" / f"ArcoSansSC-{style}.ttf"
        font = TTFont(target, recalcTimestamp=False)
        inter = TTFont(Path(folder) / f"Inter-{style}.woff2")
        scale = font["head"].unitsPerEm / inter["head"].unitsPerEm
        source, glyphs = inter.getBestCmap(), inter.getGlyphSet()
        added = {}
        for code in LATIN:
            name = source.get(code)
            if name is None:
                continue
            drawn = DecomposingRecordingPen(glyphs)
            glyphs[name].draw(drawn)
            pen = TTGlyphPen(None)
            drawn.replay(TransformPen(pen, Transform(scale, 0, 0, scale, 0, 0)))
            new = f"inter{code:04X}"
            glyph = pen.glyph()
            font["glyf"][new] = glyph
            glyph.recalcBounds(font["glyf"])
            font["hmtx"][new] = (round(inter["hmtx"][name][0] * scale), getattr(glyph, "xMin", 0))
            added.setdefault(name, new)
            for table in font["cmap"].tables:
                if table.isUnicode() and (code <= 0xFFFF or table.format == 12):
                    table.cmap[code] = new
        # The ellipsis of a line that is cut (see `ELLIPSIS` in third_party/makepad-draw).
        drawn = DecomposingRecordingPen(glyphs)
        glyphs[source[0x2026]].draw(drawn)
        pen = TTGlyphPen(None)
        drawn.replay(TransformPen(pen, Transform(scale, 0, 0, scale, 0, 0)))
        font["glyf"]["interE000"] = pen.glyph()
        font["glyf"]["interE000"].recalcBounds(font["glyf"])
        font["hmtx"]["interE000"] = (round(inter["hmtx"][source[0x2026]][0] * scale), font["glyf"]["interE000"].xMin)
        for table in font["cmap"].tables:
            if table.isUnicode():
                table.cmap[0xE000] = "interE000"
        # Pairs of ASCII only: enough for text, and the shaper looks through a short table.
        ascii_names = {source[code] for code in range(0x21, 0x7F) if code in source}
        pairs = kerning(inter, ascii_names)
        rules = "\n".join(f"  pos {added[a]} {added[b]} {round(value * scale)};"
                          for (a, b), value in sorted(pairs.items()) if round(value * scale))
        addOpenTypeFeaturesFromString(
            font, f"languagesystem DFLT dflt;\nlanguagesystem latn dflt;\nlanguagesystem hani dflt;\n"
                  f"feature kern {{\n{rules}\n}} kern;\n", tables=["GPOS"])
        for record in font["name"].names:
            text = record.toUnicode()
            if record.nameID == 0 and "Inter" not in text:
                record.string = f"{text} Latin: Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter)."
        # Leave out what the new letters replaced.
        out = io.BytesIO()
        font.save(out)
        target.write_bytes(subset_font(out.getvalue(), set(TTFont(io.BytesIO(out.getvalue())).getBestCmap())))
        print(f"{target.name}: {len(added)} Latin glyphs, {len(pairs)} kerning pairs", file=sys.stderr)


def mono(source):
    """The code font: Geist Mono's Latin, box drawing and arrows. Other scripts come from the
    fonts behind it."""
    codes = set(LATIN) | {code for start, end in ((0x2010, 0x2027), (0x2190, 0x21FF), (0x2200, 0x22FF),
                                                  (0x2500, 0x259F), (0x25A0, 0x25FF)) for code in range(start, end + 1)}
    target = WORKSPACE / "app" / "resources" / "fonts" / "GeistMono-Regular.ttf"
    target.parent.mkdir(exist_ok=True)
    target.write_bytes(subset_font(Path(source).read_bytes(), codes))
    print(f"{target.name}: {target.stat().st_size / 1e3:.0f} kB", file=sys.stderr)


def subsets():
    """The replacement files: relative path below makepad/ -> bytes."""
    dirs = crate_dirs()
    sets = character_sets()
    files = {}
    for parts, charset in FONTS:
        paths = [dirs[crate] / "resources" / name for crate, name in parts]
        if charset == "chinese":
            weight = "SemiBold" if "bold" in parts[0][0] else "Regular"
            data = (WORKSPACE / "fonts" / f"ArcoSansSC-{weight}.ttf").read_bytes()
        else:
            data = subset_font(b"".join(path.read_bytes() for path in paths), sets[charset])
        # Written back in as many parts as Makepad joins: the tail goes to the later parts.
        tails = [path.stat().st_size for path in paths[1:]]
        cut = len(data) - sum(tails)
        pieces = [data[:cut]]
        for size in tails:
            pieces.append(data[cut:cut + size])
            cut += size
        for (crate, name), piece in zip(parts, pieces):
            files[f"{crate.replace('-', '_')}/resources/{name}"] = piece
        sizes = sum(path.stat().st_size for path in paths)
        print(f"{parts[0][1]}: {sizes / 1e6:.1f} MB -> {len(data) / 1e6:.1f} MB", file=sys.stderr)
    return files


def chat(source):
    """Keep the Android system sans outlines for Latin and let the bundled CJK face fill in."""
    from fontTools.varLib.instancer import instantiateVariableFont
    from fontTools.ttLib import TTFont

    original = TTFont(source, recalcTimestamp=False)
    axes = {axis.axisTag: axis.defaultValue for axis in original["fvar"].axes}
    codes = set(range(0x20, 0x250)) | set(range(0x1E00, 0x1F00))
    folder = WORKSPACE / "app" / "resources" / "fonts"
    for weight, style in [(400, "Regular"), (600, "SemiBold")]:
        font = instantiateVariableFont(original, {**axes, "wght": weight})
        for name_id, text in [(2, style), (4, f"Roboto {style}"), (6, f"Roboto-{style}")]:
            font["name"].removeNames(nameID=name_id)
            font["name"].setName(text, name_id, 3, 1, 1033)
        buffer = io.BytesIO()
        font.save(buffer)
        (folder / f"RobotoChat-{style}.ttf").write_bytes(subset_font(buffer.getvalue(), codes))


def rewrite_apk(source, target):
    files = {f"assets/makepad/{path}": data for path, data in subsets().items()}
    with zipfile.ZipFile(source) as old, zipfile.ZipFile(target, "w") as new:
        missing = set(files) - set(old.namelist())
        if missing:
            sys.exit(f"{source} has no {sorted(missing)}")
        for info in old.infolist():
            data = files.get(info.filename, None)
            if data is None:
                new.writestr(info, old.read(info.filename))
            else:
                replaced = zipfile.ZipInfo(info.filename, date_time=info.date_time)
                replaced.compress_type = zipfile.ZIP_DEFLATED
                replaced.external_attr = info.external_attr
                new.writestr(replaced, data)


def rewrite_dir(makepad):
    for path, data in subsets().items():
        file = Path(makepad) / path
        if not file.is_file():
            sys.exit(f"{file} is missing")
        file.write_bytes(data)


def main(arguments):
    if len(arguments) == 2 and arguments[0] == "generate":
        generate(arguments[1])
    elif len(arguments) == 2 and arguments[0] == "latin":
        latin(arguments[1])
    elif len(arguments) == 2 and arguments[0] == "mono":
        mono(arguments[1])
    elif len(arguments) == 2 and arguments[0] == "chat":
        chat(arguments[1])
    elif len(arguments) == 3 and arguments[0] == "apk":
        rewrite_apk(arguments[1], arguments[2])
    elif len(arguments) == 2 and arguments[0] == "dir":
        rewrite_dir(arguments[1])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
