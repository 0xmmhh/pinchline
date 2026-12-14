#!/usr/bin/env python3
"""Turn a raw window recording into a README clip with zoom and keycaps.

    python3 scripts/demo/render.py <clip.json> <recording-dir> <out-dir>

<recording-dir> is what record.sh wrote (clip.mov, rec.out, script.log).
<clip.json> places the camera and the keycaps against the script's steps:

    {"start": ["mark keep", 0, 0], "end": ["mark end", 0, 0.4],
     "cams": [{"at": ["keys j", 0, -0.4], "to": [720, 370, 1.5], "dur": 0.8}, ...],
     "keys": {"j": "Move", "⌘j": "Next step"},
     "extra": [{"at": ["submit", 0, 0], "keys": "↵", "label": "Ask"}]}

An event is [step text, which occurrence, seconds after it]. Camera targets
are [x, y, zoom] in window points (1440 x 870); "full" shows the whole window.
"crop": [x, y, w, h] shows only that part of the recording (points), and
"captions": [{"at": event, "dur": 2.0, "text": "...", "pos": "top"}] adds
subtitles (at the bottom unless "pos" is "top").
"fast": [[from-event, to-event, rate]] speeds a stretch up (a "N× speed"
badge shows up to 10×; above that it is a cut).
Writes <name>.mp4 (1920 x 1200, 60 fps) and <name>.gif (960 wide, 15 fps).
"""

import json
import math
import os
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

FPS = 60
OUT_W, OUT_H = 1920, 1200
SRC_SCALE = 2.0  # recorded pixels per point
MARGIN = 64
RADIUS = 14
CROP = (0, 0, 1440, 870)  # the part of the recording shown, in points


def set_window(crop):
    """Size and place the shown part of the recording on the canvas."""
    global CROP, WIN_W, WIN_H, S, WX, WY, FULL
    CROP = crop
    WIN_W, WIN_H = crop[2], crop[3]
    S = min((OUT_W - 2 * MARGIN) / WIN_W, (OUT_H - 2 * MARGIN) / WIN_H)
    WX, WY = (OUT_W - WIN_W * S) / 2, (OUT_H - WIN_H * S) / 2
    FULL = [WIN_W / 2, WIN_H / 2, 1.0]


set_window(CROP)
HERE = os.path.dirname(os.path.abspath(__file__))
FONTS = os.path.join(HERE, "..", "..", "assets", "fonts")


def load_events(rec):
    first = int(open(os.path.join(rec, "rec.out")).read().split("first-frame ")[1].split()[0])
    events = []
    for line in open(os.path.join(rec, "script.log")):
        parts = line.rstrip("\n").split("\t")
        events.append((" ".join(p for p in parts[1:3] if p).strip(), (int(parts[0]) - first) / 1000))
    return events


def at(events, spec):
    name, n, dt = spec
    hits = [t for e, t in events if e == name]
    if not hits:  # "type" matches "type Some text"
        hits = [t for e, t in events if e.startswith(name + " ")]
    if len(hits) <= n:
        sys.exit(f"no event {name!r} #{n}")
    return hits[n] + dt


def clamp_view(center, size, lo, hi):
    if hi - lo <= size:
        return (lo + hi) / 2 - size / 2
    return min(max(center - size / 2, lo), hi - size)


def ease(x):
    x = min(max(x, 0.0), 1.0)
    return 4 * x**3 if x < 0.5 else 1 - (-2 * x + 2) ** 3 / 2


class Camera:
    def __init__(self, moves):
        self.moves = sorted(moves, key=lambda m: m[0])  # (start, dur, target)
        self.froms = []
        for i, (t, _, _) in enumerate(self.moves):
            self.froms.append(self._at(t, i))

    def _at(self, t, upto):
        cur = FULL
        for i in range(upto):
            start, dur, to = self.moves[i]
            if t < start:
                break
            k = ease((t - start) / dur) if dur > 0 else 1
            a = self.froms[i]
            cur = [
                a[0] + (to[0] - a[0]) * k,
                a[1] + (to[1] - a[1]) * k,
                math.exp(math.log(a[2]) + (math.log(to[2]) - math.log(a[2])) * k),
            ]
        return cur

    def at(self, t):
        return self._at(t, len(self.moves))


def backdrop():
    bg = Image.new("RGB", (OUT_W, OUT_H))
    px = bg.load()
    for y in range(OUT_H):
        for x in range(0, OUT_W):
            dx, dy = (x - OUT_W * 0.3) / OUT_W, (y - OUT_H * 0.1) / OUT_H
            d = min(math.hypot(dx, dy) / 1.1, 1)
            px[x, y] = (int(36 - 24 * d), int(42 - 28 * d), int(58 - 38 * d))
    shadow = Image.new("L", (OUT_W, OUT_H), 0)
    ImageDraw.Draw(shadow).rounded_rectangle(
        [WX, WY + 14, WX + WIN_W * S, WY + WIN_H * S + 14], RADIUS, fill=150
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(28))
    bg.paste((0, 0, 0), (0, 0), shadow)
    return bg


def keycap_image(keys, label):
    bold = ImageFont.truetype(os.path.join(FONTS, "OpenMono-Bold.ttf"), 30)
    reg = ImageFont.truetype(os.path.join(FONTS, "OpenMono-Regular.ttf"), 27)
    caps = []
    for k in keys:
        w = max(52, int(bold.getlength(k)) + 30)
        caps.append((k, w))
    lw = int(reg.getlength(label)) if label else 0
    pad, gap, h = 14, 8, 52
    width = pad * 2 + sum(w for _, w in caps) + gap * (len(caps) - 1) + (lw + 20 if label else 0)
    im = Image.new("RGBA", (width + 8, h + pad * 2 + 8), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([4, 4, width + 4, h + pad * 2 + 4], 18, fill=(18, 20, 26, 235),
                        outline=(255, 255, 255, 34), width=2)
    x = pad + 4
    for k, w in caps:
        d.rounded_rectangle([x, pad + 4, x + w, pad + 4 + h], 10, fill=(44, 48, 58, 255),
                            outline=(92, 100, 116, 255), width=2)
        d.rounded_rectangle([x + 2, pad + 4 + h - 6, x + w - 2, pad + 4 + h - 2], 4,
                            fill=(30, 33, 40, 255))
        tw = bold.getlength(k)
        d.text((x + (w - tw) / 2, pad + 4 + 7), k, font=bold, fill=(236, 239, 244, 255))
        x += w + gap
    if label:
        d.text((x + 10 - gap, pad + 4 + 11), label, font=reg, fill=(196, 202, 214, 255))
    return im


def caption_image(text):
    font = ImageFont.truetype(os.path.join(FONTS, "OpenMono-Bold.ttf"), 34)
    w = int(font.getlength(text)) + 56
    im = Image.new("RGBA", (w + 8, 76), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([4, 4, w + 4, 72], 18, fill=(12, 14, 18, 230), outline=(255, 255, 255, 40), width=2)
    d.text((32, 18), text, font=font, fill=(244, 246, 250, 255))
    return im


def key_tokens(raw):
    raw = raw.replace("\\n", "↵").replace("\\e", "esc").replace("\\t", "⇥")
    out, i = [], 0
    while i < len(raw):
        c = raw[i]
        if c in "⌘⌥^" and i + 1 < len(raw):
            out.append(c if c != "^" else "⌃")
            i += 1
            continue
        if raw.startswith("esc", i):
            out.append("esc")
            i += 3
            continue
        if c.isalpha() and c.isupper():
            out += ["⇧", c]
        elif out and out[-1] in "⌘⌥⌃":
            out.append(c.upper())
        else:
            out.append(c)
        i += 1
    return out


def main():
    cfg_path, rec, out_dir = sys.argv[1:4]
    cfg = json.load(open(cfg_path))
    if "crop" in cfg:
        set_window(tuple(cfg["crop"]))
    name = os.path.splitext(os.path.basename(cfg_path))[0]
    events = load_events(rec)
    t0, t1 = at(events, cfg["start"]), at(events, cfg["end"])
    moves = []
    for m in cfg.get("cams", []):
        to = FULL if m["to"] == "full" else m["to"]
        moves.append((at(events, m["at"]) - t0, m.get("dur", 0.35), to))
    # "fast": [[from-event, to-event, rate], ...] plays those stretches faster.
    fast = sorted((at(events, f[0]) - t0, at(events, f[1]) - t0, f[2]) for f in cfg.get("fast", []))
    quiet = {round(at(events, f[0]) - t0, 3) for f in cfg.get("fast", []) if len(f) > 3 and not f[3]}

    def out_len():
        return (t1 - t0) - sum((b - a) * (1 - 1 / r) for a, b, r in fast)

    def src_time(t):
        """Source seconds (from t0) shown at output second t."""
        s, o = 0.0, 0.0
        for a, b, r in fast:
            if t <= o + (a - s):
                return s + (t - o)
            o += a - s
            s = a
            if t <= o + (b - a) / r:
                return s + (t - o) * r
            o += (b - a) / r
            s = b
        return s + (t - o)

    def out_time(ts):
        o, s = 0.0, 0.0
        for a, b, r in fast:
            if ts <= a:
                break
            o += a - s
            s = a
            if ts <= b:
                return o + (ts - a) / r
            o += (b - a) / r
            s = b
        return o + (ts - s)

    moves = [(out_time(t), d, to) for t, d, to in moves]
    cam = Camera(moves)

    shows = []  # (start, end, image)
    counts = {}
    for e, t in events:
        if e.startswith("hold "):
            parts = e.split()
            e = "keys " + parts[1]
            reps = int(parts[2]) if len(parts) > 2 else 1
        else:
            reps = 1
        if not e.startswith("keys "):
            continue
        raw = e[5:]
        n = counts.get(raw, 0)
        counts[raw] = n + 1
        label = cfg.get("keys", {}).get(raw, "")
        if isinstance(label, list):
            label = label[min(n, len(label) - 1)]
        if label is None:
            continue
        start = out_time(t - t0)
        if shows and shows[-1][3] == raw and start - shows[-1][0] < 1.0:
            s0, _, _, _, rep = shows[-1]
            shows[-1] = (s0, start + 1.0, keycap_image(key_tokens(raw), f"{label}  ×{rep + 1}"), raw, rep + 1)
            continue
        text = f"{label}  ×{reps}" if reps > 1 else label
        shows.append((start, start + 1.0, keycap_image(key_tokens(raw), text), raw, reps))
    for x in cfg.get("extra", []):
        start = out_time(at(events, x["at"]) - t0)
        shows.append((start, start + 1.0, keycap_image(key_tokens(x["keys"]), x.get("label", "")), x["keys"], 1))

    caps = []
    for c in cfg.get("captions", []):
        start = out_time(at(events, c["at"]) - t0)
        caps.append((start, start + c.get("dur", 2.2), caption_image(c["text"]), c.get("pos") == "top"))

    bg = backdrop()
    os.makedirs(out_dir, exist_ok=True)
    mp4 = os.path.join(out_dir, f"{name}.mp4")
    probe = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height",
         "-of", "csv=p=0", os.path.join(rec, "clip.mov")], capture_output=True, text=True).stdout
    sw, sh = (int(v) for v in probe.strip().split(","))
    dec = subprocess.Popen(
        ["ffmpeg", "-v", "error", "-ss", f"{t0:.3f}", "-i", os.path.join(rec, "clip.mov"),
         "-t", f"{t1 - t0:.3f}", "-vf", f"fps={FPS},scale={sw}:{sh}", "-f", "rawvideo",
         "-pix_fmt", "rgb24", "-"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    enc = subprocess.Popen(
        ["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s",
         f"{OUT_W}x{OUT_H}", "-r", str(FPS), "-i", "-", "-c:v", "libx264", "-preset", "slow",
         "-crf", "20", "-pix_fmt", "yuv420p", "-movflags", "+faststart", mp4],
        stdin=subprocess.PIPE)
    i, read, buf = 0, -1, None
    total = int(out_len() * FPS)
    while i < total:
        t = i / FPS
        want = int(round(src_time(t) * FPS))
        while read < want:
            nxt = dec.stdout.read(sw * sh * 3)
            if len(nxt) < sw * sh * 3:
                break
            buf, read = nxt, read + 1
        if buf is None:
            break
        src = Image.frombuffer("RGB", (sw, sh), buf, "raw", "RGB", 0, 1)
        cx, cy, z = cam.at(t)
        vw, vh = OUT_W / z, OUT_H / z
        ccx, ccy = WX + cx * S, WY + cy * S
        # Zoomed in, the view stays inside the window; at full view it may
        # show the backdrop. The bounds move smoothly between the two.
        f = min(max((z - 1.0) / 0.2, 0.0), 1.0)
        rx = clamp_view(ccx, vw, f * WX, OUT_W - f * (OUT_W - WX - WIN_W * S))
        ry = clamp_view(ccy, vh, f * WY, OUT_H - f * (OUT_H - WY - WIN_H * S))
        frame = bg.resize((OUT_W, OUT_H), Image.BILINEAR, box=(rx, ry, rx + vw, ry + vh))
        # The window's part of the view, cut from the full-resolution recording.
        ix0, iy0 = max(WX, rx), max(WY, ry)
        ix1, iy1 = min(WX + WIN_W * S, rx + vw), min(WY + WIN_H * S, ry + vh)
        ox0, oy0 = round((ix0 - rx) * z), round((iy0 - ry) * z)
        ox1, oy1 = round((ix1 - rx) * z), round((iy1 - ry) * z)
        box = (
            ((ix0 - WX) / S + CROP[0]) * SRC_SCALE, ((iy0 - WY) / S + CROP[1]) * SRC_SCALE,
            ((ix1 - WX) / S + CROP[0]) * SRC_SCALE, ((iy1 - WY) / S + CROP[1]) * SRC_SCALE)
        part = src.resize((ox1 - ox0, oy1 - oy0), Image.LANCZOS, box=box, reducing_gap=2.0)
        mask = Image.new("L", (ox1 - ox0, oy1 - oy0), 0)
        wx0, wy0 = (WX - rx) * z - ox0, (WY - ry) * z - oy0
        ImageDraw.Draw(mask).rounded_rectangle(
            [wx0, wy0, wx0 + WIN_W * S * z - 1, wy0 + WIN_H * S * z - 1], RADIUS * z, fill=255)
        frame.paste(part, (ox0, oy0), mask)
        frame = frame.convert("RGBA")
        for start, end, im, _, _ in shows:
            if start - 0.05 <= t <= end + 0.25:
                a = min(ease((t - start + 0.05) / 0.18), ease((end + 0.25 - t) / 0.25))
                lift = int((1 - a) * 14)
                layer = im.copy()
                layer.putalpha(layer.getchannel("A").point(lambda v: int(v * a)))
                frame.alpha_composite(layer, (OUT_W - im.width - 28, OUT_H - im.height - 28 + lift))
        for start, end, im, top in caps:
            if start - 0.15 <= t <= end + 0.15:
                a = min(ease((t - start + 0.15) / 0.15), ease((end + 0.15 - t) / 0.15))
                layer = im.copy()
                layer.putalpha(layer.getchannel("A").point(lambda v: int(v * a)))
                y = 30 - int((1 - a) * 10) if top else OUT_H - im.height - 30 + int((1 - a) * 10)
                frame.alpha_composite(layer, ((OUT_W - im.width) // 2, y))
        for a, b, r in fast:
            oa, ob = out_time(a), out_time(b)
            if r <= 10 and round(a, 3) not in quiet and oa - 0.2 <= t <= ob + 0.2:
                al = min(ease((t - oa + 0.2) / 0.2), ease((ob + 0.2 - t) / 0.2))
                layer = keycap_image([f"{r:g}×"], "speed")
                layer.putalpha(layer.getchannel("A").point(lambda v: int(v * al)))
                frame.alpha_composite(layer, (OUT_W - layer.width - 28, 24))
        enc.stdin.write(frame.convert("RGB").tobytes())
        i += 1
    enc.stdin.close()
    enc.wait()
    dec.stdout.close()
    dec.wait()
    if cfg.get("gif") is False:
        print(f"{mp4} ({i} frames, {i / FPS:.1f} s)")
        return
    gif = os.path.join(out_dir, f"{name}.gif")
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-i", mp4, "-vf",
         "fps=15,scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=256:stats_mode=diff[p];"
         "[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle", gif], check=True)
    print(f"{mp4} ({i} frames, {i / FPS:.1f} s)\n{gif}")


if __name__ == "__main__":
    main()
