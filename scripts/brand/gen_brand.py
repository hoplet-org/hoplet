"""Usage: pip install fonttools pillow && python scripts/brand/gen_brand.py (needs resvg).
Then: pnpm --dir apps/desktop tauri icon <TMP>/desktop-1024.png -o src-tauri/icons

Generate Rig brand assets from the corner-mark grid (arm 8, stroke 1, gap 1, square 2)."""
import io, os, subprocess, sys
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
TMP = __import__('tempfile').mkdtemp()
FONT = ROOT + '/docs/node_modules/.pnpm/@fontsource+barlow@5.3.1/node_modules/@fontsource/barlow/files/barlow-latin-600-normal.woff'
BASALT, PORCELAIN, MULBERRY = '#12151C', '#EDF1F6', '#C45D86'
BRAND = ROOT + '/docs/public/brand'
os.makedirs(BRAND, exist_ok=True)


def mark(x, y, u, bar, sq):
    """Corner mark at (x, y) with grid unit u (arm = 8u)."""
    f = lambda v: f'{v:g}'
    return (f'<path d="M{f(x)} {f(y)}H{f(x+8*u)}V{f(y+u)}H{f(x+u)}V{f(y+8*u)}H{f(x)}Z" fill="{bar}"/>'
            f'<rect x="{f(x+2*u)}" y="{f(y+2*u)}" width="{f(2*u)}" height="{f(2*u)}" fill="{sq}"/>')


def svg(w, h, body, title='Rig'):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:g} {h:g}" width="{w:g}" height="{h:g}" '
            f'role="img" aria-label="{title}"><title>{title}</title>{body}</svg>\n')


def write(path, text):
    with open(path, 'w') as fh:
        fh.write(text)
    print('wrote', os.path.relpath(path, ROOT))


def png(src, out, w, h=None):
    h = h or w
    subprocess.run(['resvg', '-w', str(w), '-h', str(h), src, out], check=True)
    print('wrote', os.path.relpath(out, ROOT), f'{w}x{h}')


# --- marks: 64-unit canvas, no padding beyond the mark itself ---------------
marks = {
    'rig-mark.svg': (BASALT, MULBERRY),           # on light backgrounds
    'rig-mark-inverse.svg': (PORCELAIN, MULBERRY),  # on dark backgrounds
    'rig-mark-mono-dark.svg': (BASALT, BASALT),
    'rig-mark-mono-light.svg': (PORCELAIN, PORCELAIN),
}
for name, (bar, sq) in marks.items():
    write(f'{BRAND}/{name}', svg(64, 64, mark(0, 0, 8, bar, sq)))

# --- icons: 32-unit grid so 16/32/48 px land on whole pixels -----------------
APP_ICON = svg(32, 32, f'<rect width="32" height="32" rx="7" fill="{BASALT}"/>' + mark(8, 8, 2, PORCELAIN, MULBERRY))
write(f'{BRAND}/rig-app-icon.svg', APP_ICON)
write(f'{BRAND}/rig-icon-mulberry.svg', svg(32, 32, f'<rect width="32" height="32" fill="{MULBERRY}"/>' + mark(8, 8, 2, PORCELAIN, PORCELAIN)))
FULL_BLEED = svg(32, 32, f'<rect width="32" height="32" fill="{BASALT}"/>' + mark(8, 8, 2, PORCELAIN, MULBERRY))
write(f'{BRAND}/rig-icon-square.svg', FULL_BLEED)

# --- lockups: mark + "rig" in Barlow 600 as outlines -------------------------
font = TTFont(FONT)
gs, cmap = font.getGlyphSet(), font.getBestCmap()
upm = font['head'].unitsPerEm
xh = font['OS/2'].sxHeight
H = 64                        # mark height
size = 0.56 * H / xh * upm    # x-height ~0.56 of the mark, as in the reference
s = size / upm
GAP = 12                      # 1.5 grid units: the open arm end already reads as space
baseline = 0.8 * H              # descender of g lands near the mark's foot


from fontTools.pens.boundsPen import BoundsPen


def word(color, x0):
    """Outline "rig"; returns (svg path, tight bounds)."""
    lsb = font['hmtx'][cmap[ord('r')]][1] * s
    out, x, bp = [], x0 - lsb, BoundsPen(gs)
    for ch in 'rig':
        g = cmap[ord(ch)]
        pen = SVGPathPen(gs)
        t = (s, 0, 0, -s, x, baseline)
        gs[g].draw(TransformPen(pen, t))
        gs[g].draw(TransformPen(bp, t))
        out.append(pen.getCommands())
        x += gs[g].width * s
    return f'<path d="{" ".join(out)}" fill="{color}"/>', bp.bounds


for name, (bar, sq, ink) in {
    'rig-lockup.svg': (BASALT, MULBERRY, BASALT),
    'rig-lockup-inverse.svg': (PORCELAIN, MULBERRY, PORCELAIN),
}.items():
    text, (bx0, by0, bx1, by1) = word(ink, H + GAP)
    w, h = round(bx1 + 0.5), max(H, round(by1 + 0.5))
    write(f'{BRAND}/{name}', svg(w, h, mark(0, 0, 8, bar, sq) + text))

# --- rasters ----------------------------------------------------------------
for n in (256, 512, 1024):
    png(f'{BRAND}/rig-app-icon.svg', f'{BRAND}/rig-app-icon-{n}.png', n)
for name in ('rig-lockup', 'rig-lockup-inverse'):
    subprocess.run(['resvg', '-z', '4', f'{BRAND}/{name}.svg', f'{BRAND}/{name}.png'], check=True)
    print('wrote', f'docs/public/brand/{name}.png')

# Next.js app-dir conventions (docs site)
write(ROOT + '/docs/app/icon.svg', APP_ICON)
png(f'{BRAND}/rig-icon-square.svg', ROOT + '/docs/app/apple-icon.png', 180)
pub = ROOT + '/docs/public'
png(f'{BRAND}/rig-app-icon.svg', f'{pub}/icon-192.png', 192)
png(f'{BRAND}/rig-app-icon.svg', f'{pub}/icon-512.png', 512)
# maskable: full bleed, mark already inside the 80% safe zone
png(f'{BRAND}/rig-icon-square.svg', f'{pub}/icon-maskable-512.png', 512)

# favicon.ico with pixel-exact 16/32/48 frames
frames = []
for n in (16, 32, 48):
    tmp = f'{TMP}/fav-{n}.png'
    subprocess.run(['resvg', '-w', str(n), '-h', str(n), f'{BRAND}/rig-app-icon.svg', tmp], check=True)
    frames.append(Image.open(tmp).convert('RGBA'))
for target in (ROOT + '/docs/app/favicon.ico', ROOT + '/apps/web/public/favicon.ico'):
    frames[-1].save(target, format='ICO', sizes=[(16, 16), (32, 32), (48, 48)], append_images=frames[:-1])
    print('wrote', os.path.relpath(target, ROOT))

# web dashboard
write(ROOT + '/apps/web/public/favicon.svg', APP_ICON)
png(f'{BRAND}/rig-icon-square.svg', ROOT + '/apps/web/public/apple-touch-icon.png', 180)

# desktop source icon for `tauri icon`
png(f'{BRAND}/rig-app-icon.svg', TMP + '/desktop-1024.png', 1024)
print('desktop source icon:', TMP + '/desktop-1024.png')
