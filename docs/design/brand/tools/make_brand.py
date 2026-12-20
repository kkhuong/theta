# Theta brand files from one drawing of the B4 bird (round 5 of the logo canvas): the bird-only files (one set, no
# words, shared by every brand) and the wordmarks of each brand in BRANDS (Theta Solver, Theta Poker).
# Writes SVGs to OUT; PNG, ICO and ICNS come from render.sh / pack_ico.py.
import json, os, sys

OUT = sys.argv[1]
M = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'measure.json')))
os.makedirs(OUT, exist_ok=True)

# Each brand: file prefix, the word after "Theta" (one-line, regular), its capitals (two-line, spread under "Theta").
# Which brand the app shows is chosen in crates/theta-server/web/app/js/brand.js (BRAND).
BRANDS = [('theta-solver', 'Solver'), ('theta-poker', 'Poker')]
MARK_TITLE = 'Theta'                     # the bird-only files carry no product word

NAVY, BLUE = '#00175A', '#006FCF'
FONT = "'Helvetica Neue', Helvetica, Arial, sans-serif"

# The bird in a 40-unit drawing: θ body (ellipse + bar), eye, beak, forked tail.
# Its ink spans x 2.4..36.6, y 9.9..36.6 (BX, BY, BW, BH below).
BX, BY, BW, BH = 2.4, 9.9, 34.2, 26.7


def bird(body=BLUE, accent=NAVY, inner='#FFFFFF', bar=2.6, eye=1.4):
    return (f'<path d="M26.4 13.4 L36.6 14.4 L28.5 16.6 Z" fill="{accent}"/>'
            f'<path d="M9.5 26.4 L2.4 30.4 L7.2 31.6 L5.4 36.6 L13 30.9 Z" fill="{accent}"/>'
            f'<ellipse cx="19" cy="21.5" rx="10.5" ry="11.5" fill="{body}"/>'
            f'<rect x="8.5" y="{21.5 - bar / 2:.2f}" width="21" height="{bar}" fill="{inner}"/>'
            f'<circle cx="24.2" cy="15.4" r="{eye}" fill="{inner}"/>')


def placed(x, y, h, **kw):
    """The bird with its ink box's top-left at (x, y), ink height h."""
    k = h / BH
    return f'<g transform="translate({x:.2f} {y:.2f}) scale({k:.4f}) translate({-BX} {-BY})">{bird(**kw)}</g>'


def svg(w, h, body, title):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.1f} {h:.1f}" width="{w:.0f}" height="{h:.0f}" role="img" aria-label="{title}">'
            f'<title>{title}</title>{body}</svg>\n')


def m(key):
    return M[key]


# "Theta": bold, letter-spacing -0.02em, glyphs placed one by one (no kerning pairs in this word).
def theta_glyphs(x_ink, baseline, s):
    k = s / 100
    adv = [m('ch700_' + c)['w'] * k for c in 'Theta']
    ls = -0.02 * s
    xs, x = [], x_ink - (-m('ch700_T')['l']) * k
    for a in adv:
        xs.append(x)
        x += a + ls
    ink_right = xs[-1] + (m('Theta700')['r'] - (m('Theta700')['w'] - m('ch700_a')['w'])) * k
    t = ''.join(f'<tspan x="{xx:.2f}">{c}</tspan>' for xx, c in zip(xs, 'Theta'))
    return f'<text y="{baseline:.2f}" font-family="{FONT}" font-size="{s}" font-weight="700" fill="{NAVY}">{t}</text>', ink_right


def spread_caps(word, x_left, x_right, baseline, s, weight=600, color=NAVY):
    """Capitals whose ink runs exactly from x_left to x_right with equal gaps between letters."""
    k = s / 100
    ink = [(-m('cap600_' + c)['l'] * k, m('cap600_' + c)['r'] * k) for c in word]
    widths = [r - l for l, r in ink]
    gap = (x_right - x_left - sum(widths)) / (len(word) - 1)
    xs, x = [], x_left
    for (l, r), w in zip(ink, widths):
        xs.append(x - l)
        x += w + gap
    t = ''.join(f'<tspan x="{xx:.2f}">{c}</tspan>' for xx, c in zip(xs, word))
    return f'<text y="{baseline:.2f}" font-family="{FONT}" font-size="{s:.1f}" font-weight="{weight}" fill="{color}">{t}</text>'


CAP = m('capT700')['asc'] / 100        # cap height / font size (0.714)

# 1. The mark alone, tight box (for documents, the README, anywhere with its own spacing).
pad = 0.6
open(f'{OUT}/theta-poker-mark.svg', 'w').write(svg(
    (BW + 2 * pad) * 10, (BH + 2 * pad) * 10, placed(pad * 10, pad * 10, BH * 10), MARK_TITLE))

# 2. Square icon, transparent (favicon, Windows icon): the bird centred in a square.
side = 36.0
cx, cy = BX + BW / 2, BY + BH / 2
icon_body = f'<g transform="translate({(side / 2 - cx) * 10:.2f} {(side / 2 - cy) * 10:.2f}) scale(10)">{bird()}</g>'
open(f'{OUT}/theta-poker-icon.svg', 'w').write(svg(side * 10, side * 10, icon_body, MARK_TITLE))
# The same for 16 to 32 px: a thicker bar and a bigger eye so they survive the pixel grid.
icon_small = f'<g transform="translate({(side / 2 - cx) * 10:.2f} {(side / 2 - cy) * 10:.2f}) scale(10)">{bird(bar=3.6, eye=1.9)}</g>'
open(f'{OUT}/theta-poker-icon-small.svg', 'w').write(svg(side * 10, side * 10, icon_small, MARK_TITLE))

# 3. App icon (macOS layout: 1024 canvas, 824 tile, shadow), the bird on a light tile.
app = (
    '<defs><linearGradient id="tile" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFFFFF"/><stop offset="1" stop-color="#E8EFF9"/></linearGradient>'
    '<filter id="shadow" x="-10%" y="-10%" width="120%" height="130%"><feDropShadow dx="0" dy="10" stdDeviation="12" flood-color="#00103F" flood-opacity="0.3"/></filter></defs>'
    '<rect x="100" y="100" width="824" height="824" rx="185" fill="url(#tile)" filter="url(#shadow)"/>'
    '<rect x="102" y="102" width="820" height="820" rx="183" fill="none" stroke="#00175A" stroke-opacity="0.07" stroke-width="4"/>'
    + placed(512 - 570 / 2, 512 - (570 * BH / BW) / 2, 570 * BH / BW)
)
open(f'{OUT}/theta-poker-app-icon.svg', 'w').write(svg(1024, 1024, app, MARK_TITLE))

# 4. Two-line wordmark (B4): bird, then "Theta" over the brand's word in capitals spread to the width of "Theta".
# Units: "Theta" is 100 px.
s = 100
bird_h = 139.7
bird_w = bird_h * BW / BH
x_text = 3 + bird_w + 45
caps_s = 0.42 * s
theta_ink_h = CAP * s
gap_lines = 0.356 * s                   # Theta baseline to the capitals' top
caps_h = CAP * caps_s
block_h = theta_ink_h + gap_lines + caps_h
H = max(bird_h, block_h) + 4
cyy = H / 2
base_theta = cyy - block_h / 2 + theta_ink_h
t_svg, t_right = theta_glyphs(x_text, base_theta, s)
base_caps = base_theta + gap_lines + caps_h
caps = {word: spread_caps(word.upper(), x_text, t_right, base_caps, caps_s) for _, word in BRANDS}
W = t_right + 3
for prefix, word in BRANDS:
    two = placed(3, cyy - bird_h / 2, bird_h) + t_svg + caps[word]
    open(f'{OUT}/{prefix}-two-line.svg', 'w').write(svg(W, H, two, f'Theta {word}'))

# 5. One-line wordmark: bird, "Theta" bold, the brand's word regular, on one line.
bird_h1 = 1.4 * CAP * s
bird_w1 = bird_h1 * BW / BH
H1 = bird_h1 + 4
cy1 = H1 / 2
base1 = cy1 + CAP * s / 2
x1 = 3 + bird_w1 + 0.34 * s
t1, r1 = theta_glyphs(x1, base1, s)
theta_box_end = r1 + (m('ch700_a')['w'] - m('ch700_a')['r']) * s / 100 - 0.02 * s
x_word = theta_box_end + m('space400')['w'] * s / 100
sizes = {'two_line': [round(W, 1), round(H, 1)]}
for prefix, word in BRANDS:
    w_svg = f'<text x="{x_word:.2f}" y="{base1:.2f}" font-family="{FONT}" font-size="{s}" font-weight="400" fill="{NAVY}">{word}</text>'
    W1 = x_word + m(f'{word}400')['r'] * s / 100 + 3
    open(f'{OUT}/{prefix}-one-line.svg', 'w').write(svg(W1, H1, placed(3, cy1 - bird_h1 / 2, bird_h1) + t1 + w_svg, f'Theta {word}'))
    sizes[f'{prefix}-one-line'] = [round(W1, 1), round(H1, 1)]

print(json.dumps(sizes))
