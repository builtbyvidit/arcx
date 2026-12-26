"""Fills page.html with measured results and facts: python build.py  ->  ../index.html

words.json  steady wording          facts.py   what each tool can do
final.json  figures and the sentences around them (NUMBERS.md says what to change)
Race times and memory are read from out/bench/tools/race.log, never typed.
In the texts, [arcx.time] is replaced by a measured figure. An unknown one stops the build."""
import json, html, pathlib, re, base64, datetime
from facts import TOOLS, FEATURES, ALL
HERE = pathlib.Path(__file__).parent; e = html.escape
read = lambda f: json.loads((HERE / f).read_text(encoding='utf8'))
words, final = read('words.json'), read('final.json')
final = {**words, **final, 'text': {**words['text'], **final['text']}}

# The race: best time and highest memory of the finished runs of each tool.
log = [json.loads(l[l.index('{'):]) for l in open(HERE.parent.parent / 'out/bench/tools/race.log', encoding='utf8') if '{' in l]
names, kind = {a[5]: a[0] for a in ALL if a[5]}, {a[5]: a[2] for a in ALL if a[5]}
runs = {}
for r in log[final['first_race_line']:]:
    if r['tool'] not in names: continue   # ArcX's runs under its old name
    if r['made'] and r['code'] == 0: runs.setdefault(r['tool'], []).append(r)
best = {k: dict(s=min(r['seconds'] for r in v), mb=max(r['peak_mb'] for r in v), n=len(v)) for k, v in runs.items()}
order = sorted(best, key=lambda k: best[k]['s'])
gb = lambda mb: f'{mb / 1024:.1f} GB'

# Figures that sentences may use.
known = {}
for k, v in best.items():
    known |= {f'{k}.time': f"{v['s']:.1f}", f'{k}.memory': gb(v['mb']), f'{k}.ratio': f"{v['s'] / best['arcx']['s']:.1f}"}
for k, v in final['heavy'].items():
    known |= {f'heavy.{k}.time': f"{v['seconds']:.0f}", f'heavy.{k}.memory': gb(v['mb']), f'heavy.{k}.ratio': f"{v['seconds'] / final['heavy']['arcx']['seconds']:.1f}"}
counts = sorted({v['n'] for v in best.values()})
times = {1: 'once', 2: 'twice', 3: 'three times', 4: 'four times'}
listed = lambda l: l[0] if len(l) == 1 else ', '.join(l[:-1]) + ' and ' + l[-1]
if len(counts) == 1: known['runs'] = f'Each tool ran {times.get(counts[0], f"{counts[0]} times")}.'
else: known['runs'] = ' '.join(f"{listed([names.get(k, k) for k in order if best[k]['n'] == n])} ran {times.get(n, f'{n} times')}." for n in reversed(counts))
for k, v in best.items(): known[f'{k}.place'] = 'was faster' if v['s'] < best['arcx']['s'] else 'was slower'
known['tools'], known['others'] = str(len(ALL)), str(len(ALL) - 1)
used = set()
def say(text):
    def put(m):
        if m[1] not in known: raise SystemExit(f'no figure for [{m[1]}] in: {text}')
        used.add(m[1]); return known[m[1]]
    return e(re.sub(r'\[([a-z][a-z0-9.-]*)\]', put, text))
link = lambda s: re.sub(r'\((https://[^ )]+)\)', r'(<a href="\1">licence</a>)', s)

# Stress: rows typed in final.json, or the output of stress.py pasted into stress.log.
pasted = {}
if (HERE / 'stress.log').exists():
    for m in re.finditer(r'\bok +(\S+) +([\d.]+) s +(\d+) MB', (HERE / 'stress.log').read_text(encoding='utf8')): pasted[m[1]] = [f'{float(m[2]):.1f} s', f'{m[3]} MB']
hard = [[what, *pasted.get(key, [t, m])] for what, t, m, key in final['stress']]
waiting = [w for w, t, m in hard if not t]
hard = [r for r in hard if r[1]]

bars = ''.join(f'<div class="bar{" us" if k == "arcx" else ""}"><span>{e(names.get(k, k))}{"<small>library</small>" if kind.get(k) == "library" else ""}</span>'
               f'<div style="--w:{best[k]["s"] / best[order[-1]]["s"]:.4f}"><i></i><em><b>{best[k]["s"]:.1f} s</b>, {gb(best[k]["mb"])}</em></div></div>' for k in order)
word = {'y': 'Yes', 'p': 'Partly', 'n': 'No', '?': 'Not found'}
table = '<thead><tr><th scope="col">Feature</th>' + ''.join(f'<th scope="col">{e(t)}</th>' for t in TOOLS) + '</tr></thead><tbody>'
for group, rows in FEATURES:
    table += f'<tr class="g"><td>{e(group)}</td>' + '<td></td>' * len(TOOLS) + '</tr>'
    for name, marks, note in rows:
        table += f'<tr><td>{e(name)}{f"<small>{e(note)}</small>" if note else ""}</td>' + ''.join(f'<td class="{"q" if m == "?" else m}">{word[m]}</td>' for m in marks.split()) + '</tr>'
table += '</tbody>'
def took(key):
    if key in best: return f"{best[key]['s']:.1f} s"
    return final['not_measured'].get(key, 'Not run, from its documents')
heads = ['Tool', 'What it is', 'Draws with', 'For an AI agent', 'Licence', '10 s test film']
everything = '<thead><tr>' + ''.join(f'<th>{h}</th>' for h in heads) + '</tr></thead><tbody>' + ''.join('<tr>' + ''.join(f'<td data-l="{h}">{e(c)}</td>' for h, c in zip(heads, [*a[:5], took(a[5])])) + '</tr>' for a in ALL) + '</tbody>'
stress = '<thead><tr><th>Test</th><th>Time</th><th>Memory</th></tr></thead><tbody>' + ''.join(f'<tr><td>{e(what)}</td><td>{e(t)}</td><td>{e(m)}</td></tr>' for what, t, m in hard) + '</tbody>'
two = lambda items: ''.join(f'<div><span class="big">{say(a)}</span><p>{say(b)}</p></div>' for a, b in items)
cards = lambda items: ''.join(f'<div><h3>{e(a)}</h3><p>{e(b)}</p></div>' for a, b in items)
fill = {**{k: link(say(v)) for k, v in final['text'].items()},
        'font': base64.b64encode((HERE / 'epilogue.woff2').read_bytes()).decode(),
        'race': bars, 'features': table, 'all': everything, 'stress': stress, 'speed_facts': two(final['speed_facts']), 'heavy_facts': two(final['heavy_facts']),
        'why': ''.join(f'<div><h3>{e(a)}</h3><p>{say(t)}</p></div>' for a, t in final['why']), 'others_list': ''.join(f'<div><dt>{e(a)}</dt><dd>{e(t)}</dd></div>' for a, t in final['others']),
        'agents': cards(final['agents']), 'limits': ''.join(f'<li>{e(l)}</li>' for l in final['limits']), 'method': ''.join(f'<p>{link(say(l))}</p>' for l in final['method']),
        'strip': ''.join(f'<img src="strip{n}.jpg" width="800" height="450" alt="{e(a)}" loading="lazy">' for n, a in enumerate(final['strip'], 1))}
# Blocks between <!--if name--> and <!--end--> stay only when final.json has a value for that name.
fill |= {k: e(final[k]) for k in ('github_arcx', 'github_mica') if final.get(k)} | {'others': known['others']}
source = re.sub(r'<!--if ([a-z_]+)-->(.*?)<!--end-->', lambda m: m[2] if final.get(m[1]) else '', (HERE / 'page.html').read_text(encoding='utf8'), flags=re.S)
page = re.sub(r'\{\{([a-z_]+)\}\}', lambda m: fill[m[1]] if m[1] in fill else m[0], source)
(HERE.parent / 'index.html').write_text(page, encoding='utf8', newline='\n')
(HERE.parent / 'robots.txt').write_text('User-agent: *\nAllow: /\n\nSitemap: https://arcx.live/sitemap.xml\n', encoding='utf8', newline='\n')
(HERE.parent / 'sitemap.xml').write_text(f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n <url><loc>https://arcx.live/</loc><lastmod>{datetime.date.today()}</lastmod></url>\n</urlset>\n', encoding='utf8', newline='\n')

# What to look at before publishing.
for k in order: print(f"{k:16} {best[k]['s']:6.1f} s  {best[k]['mb']:5} MB  {best[k]['n']} runs")
print('figures used in sentences:', ', '.join(sorted(used)))
for a, b in final['must_be_faster']:
    if a not in best or b not in best or best[a]['s'] >= best[b]['s']: print(f'WARNING: a sentence says {a} is faster than {b}, and the log does not')
for a, b in final['must_use_less_memory']:
    if a not in best or b not in best or best[a]['mb'] >= best[b]['mb']: print(f'WARNING: a sentence says {a} uses less memory than {b}, and the log does not')
if waiting: print('stress tests without a result, left off the page:', '; '.join(waiting))
missing = [k for k in names if k not in best and k not in final['not_measured']]
if missing: print('WARNING: no result and no words for', missing)
stale = [k for k in final['not_measured'] if k in best]
if stale: print('now measured, so their not_measured words are unused:', stale)
left = [m for m in re.findall(r'\{\{([a-z_]+)\}\}', page) if m != 'city']
if left: print('WARNING: unfilled', left)
