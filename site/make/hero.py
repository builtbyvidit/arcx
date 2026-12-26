"""Writes hero.json, the moving picture at the top of the site: python hero.py"""
import json
D = 8
def body(kind, material, fill, x, y, w, lean=-18, spin=360, bob=24, start=0, z=0, roll=0, shadow='0 60 70 #5A0E0088'):
    c = dict(type='model', body=kind, material=material, fill=fill, w=w, h=w, x=x, y=y, z=z, tiltX=lean, rotation=roll, start=0, duration=D, shadow=shadow)
    c['keys'] = {'tiltY': [{'t': 0, 'v': start - spin / 2}, {'t': D, 'v': start + spin / 2, 'ease': 'linear'}],
                 'y': [{'t': 0, 'v': y - bob}, {'t': D / 2, 'v': y + bob, 'ease': 'inOut'}, {'t': D, 'v': y - bob, 'ease': 'inOut'}]}
    return c
clips = [
    body('cylinder', 'plastic', '#F6C324', 2130, 250, 260, 24, 360, -18, 0, -500, 28),
    body('sphere', 'clay', '#FF8A5C', 1240, 1130, 210, 0, 360, 20, 0, -300),
    body('ring', 'metal', '#E9B949', 1660, 620, 900, -28, 360, 16, 20, -100, 12),
    body('sphere', 'chrome', '#FFFFFF', 1660, 620, 330, 0, 360, 16),
    body('cube', 'satin', '#1E1A1B', 2130, 960, 300, -24, 180, 30, 32),
    body('gem', 'glass', '#CFE9FF', 1290, 270, 230, -14, 360, 26),
    body('star', 'plastic', '#FFF3DC', 1130, 720, 190, -10, 360, -30, 30, 100, -14),
    body('cone', 'matte', '#1E1A1B', 1790, 1190, 220, 30, 360, 18, 0, 150, -24),
]
json.dump(dict(arcx=1, width=2400, height=1350, fps=30, background='linear(155, #F0522E, #D8361A)', tracks=[dict(clips=[c]) for c in clips]), open('hero.json', 'w'), indent=1)
