"""Draws the website's pictures with ArcX: python pictures.py ARCX.EXE

The film frames are from Big Buck Bunny (Blender Foundation, CC BY 3.0). Everything else is drawn."""
import json, pathlib, subprocess, sys
HERE = pathlib.Path(__file__).parent.absolute(); OUT = HERE.parent; K = str(pathlib.Path(sys.argv[1]).absolute())
clip = lambda **k: {'type': 'video', 'src': 'media/bunny.webm', 'start': 0, 'duration': 6, 'trim': 1, 'volume': 0, 'fit': 'cover', **k}
fx = lambda id, amount, **k: {'type': id, 'amount': amount, **k}
STRIP = [
    [clip(filter='moonlit', effects=[fx('spotlight', .5), fx('motes', .8)])],
    [clip(effects=[fx('duotone', 1, color='#FF6B2C'), fx('halftone', .5)])],
    [clip(blur=36, brightness=-.25, scale=1.2), clip(w=1180, h=664, tiltY=-32, tiltX=8, radius=26, shadow='0 40 80 #000000B0')],
    [clip(filter='candle', effects=[fx('glow', .8), fx('leak', .7)])],
    [clip(effects=[fx('chroma', 1), fx('glitch', .9), fx('scanlines', .4)])],
    [clip(filter='arcade', contrast=.15, effects=[fx('kaleidoscope', 1)])],
]
def project(tracks, **k):
    return {'arcx': 1, 'width': 1920, 'height': 1080, 'fps': 30, 'background': '#000000', 'tracks': [{'clips': [c]} for c in tracks], **k}
def picture(file, t, name, width):
    subprocess.run([K, 'frame', file, str(t), '-o', 'one.png', '--width', str(width)], cwd=HERE, check=True, stdout=subprocess.DEVNULL)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', 'one.png', '-q:v', '4', str(OUT / name)], cwd=HERE, check=True); (HERE / 'one.png').unlink()
for n, tracks in enumerate(STRIP, 1):
    (HERE / 'one.json').write_text(json.dumps(project(tracks))); picture('one.json', 1.5, f'strip{n}.jpg', 800)
(HERE / 'one.json').unlink()
picture('hero.json', 5, 'hero.jpg', 1600); picture('solids.json', 1.2, 'solids.jpg', 1600)
