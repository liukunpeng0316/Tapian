"""Summarize the isolated x64 probe. Only complete paired rounds are valid."""
import csv
import json
import math
import sys
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median

root = Path(sys.argv[1])
cfg = json.loads((root / 'inputs.json').read_text(encoding='utf-8-sig'))
runs = defaultdict(lambda: defaultdict(list))
totals = defaultdict(lambda: defaultdict(list))
memory = []
pixels = defaultdict(set)
counts = Counter()
rounds = cfg['rounds'] if cfg['phase'] in ('all', 'compare', 'copy') else 0
widths = (1920,) if cfg['phase'] == 'copy' else (1920, 3840)
modes = ('bench',) if cfg['phase'] == 'copy' else ('paint', 'bench', 'hotkey')
stress = cfg['stress'] if cfg['phase'] in ('all', 'stress') else 0


def percentile(values, p=0.95):
    return sorted(values)[math.ceil(len(values) * p) - 1]


def record(label, version, width, mode, expected):
    file = root / f'{label}-{version}-{width}-{mode}.csv'
    with file.open(encoding='utf-8-sig', newline='') as stream:
        rows = list(csv.DictReader(stream))
    ids = [int(row['cycle']) for row in rows if row['metric'] == 'idle']
    if ids != list(range(expected + 1)):
        raise ValueError(f'Incomplete cycles {file}: {len(ids)}')
    idle = [row for row in rows if row['metric'] == 'idle']
    rec = [label, version, width, mode, expected]
    for key in ('privateBytes', 'handles', 'gdi', 'user'):
        series = [int(row[key]) for row in idle]
        rec.extend([series[0], series[len(series)//2], series[-1], max(series)])
    rec.append(max(int(row['peakCommitBytes']) for row in rows))
    memory.append(rec)
    occurrences = Counter()
    for row in rows:
        metric, cycle = row['metric'], int(row['cycle'])
        if row['pixels']:
            pixels[width].add(row['pixels'])
        if not cycle or metric in ('startup', 'idle', 'copyPixels', 'pngPixels'):
            continue
        counts[version, mode, metric] += 1
        occurrences[cycle, metric] += 1
        if label == 'long':
            continue
        if mode == 'bench' and metric not in ('copy', 'markedCopy'):
            continue
        if mode == 'hotkey' and not metric.startswith('save'):
            continue
        if metric == 'hotkeyPaint' and occurrences[cycle, metric] == 2:
            metric = 'reopen'
        if metric.startswith('pen'):
            if cycle != 1:
                metric += 'Short'
            elif occurrences[cycle, metric] > 1024:
                # Keep all samples in the main result and report the last 256 separately.
                runs[label, width, metric + 'Tail'][version].append(float(row['ms']))
                totals[width, metric + 'Tail'][version].append(float(row['ms']))
        runs[label, width, metric][version].append(float(row['ms']))
        totals[width, metric][version].append(float(row['ms']))


for i in range(1, rounds + 1):
    for w in widths:
        for m in modes:
            for v in ('old', 'new'):
                record('r' + str(i), v, w, m, cfg['cycles'])
if stress:
    for m in ('burst', 'stress'):
        for v in ('old', 'new'):
            record('long', v, 1920, m, stress)
if rounds and (set(pixels) != set(widths) or any(len(val) != 1 for val in pixels.values())):
    raise ValueError(f'Pixel mismatch: {pixels}')
if cfg['phase'] in ('all', 'checks'):
    checks = []
    for name in ('old-1920-integrity', 'new-1920-integrity', 'new-1920-outside'):
        with (root / f'checks-{name}.csv').open(encoding='utf-8-sig') as stream:
            checks.extend(row['pixels'] for row in csv.DictReader(stream) if row['pixels'])
    if len(checks) != 3 or len(set(checks)) != 1:
        raise ValueError('Pen / redaction / history checksum mismatch')


def timing(key, pair):
    a, b = pair['old'], pair['new']
    if not a or len(a) != len(b):
        raise ValueError(f'Unpaired data: {key}')
    vals = [median(a), percentile(a), median(b), percentile(b), median(a) / median(b)]
    return [*key, len(a), *(round(x, 5) for x in vals)]


def write(name, header, data):
    with (root / name).open('w', encoding='utf-8-sig', newline='') as out:
        table = csv.writer(out)
        table.writerow(header.split())
        table.writerows(data)


columns = 'width metric nPerBuild oldMedian oldP95 newMedian newP95 medianRatio'
write('timings.csv', columns, (timing(k, v) for k, v in sorted(totals.items())))
write('rounds.csv', 'round ' + columns, (timing(k, v) for k, v in sorted(runs.items())))
write('resources.csv', 'round build width mode n private0 privateHalf privateEnd privateMax '
      'handles0 handlesHalf handlesEnd handlesMax gdi0 gdiHalf gdiEnd gdiMax '
      'user0 userHalf userEnd userMax peakCommit', memory)
write('counts.csv', 'build mode metric n', ([*k, n] for k, n in sorted(counts.items())))
print('Checked', len(memory), 'paired-run files. Pixel hashes:', dict(pixels))
