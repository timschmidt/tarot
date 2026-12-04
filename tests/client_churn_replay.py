#!/usr/bin/env python3
"""Compositor memory must not grow with every window that comes and goes.

Opens and closes many real clients (each with a window and a text field, which
also shows and hides the keyboard) and compares the compositor's private memory
between equally long later phases. Run it through tests/with_xvfb.py.
"""
import argparse
import json
from pathlib import Path
import subprocess
import time

from device_geometry_replay import DEVICES, Session, programs


def private_kib(pid):
    fields = dict(line.split(':', 1) for line in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()[1:])
    return sum(int(fields[name].split()[0]) for name in ('Private_Clean', 'Private_Dirty'))


def descriptors(pid):
    return len(list(Path(f'/proc/{pid}/fd').iterdir()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--clients', type=int, default=40, help='Clients in each of four phases')
    parser.add_argument('--limit-kib', type=float, default=20, help='Allowed growth per client')
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True)
    samples = []
    with Session(out/'compositor.log', DEVICES['unihertz-jellystar'],
                 '--input-method', programs()/'tarot-keyboard', seconds=900) as session:
        env = dict(session.env, WAYLAND_DISPLAY=session.until(lambda s: s['wayland_display'])['wayland_display'])
        commands, report = out/'commands', out/'report'
        commands.write_text('')
        for phase in range(4):
            for _ in range(args.clients):
                client = subprocess.Popen([str(programs()/'examples/text-probe'), '--role', 'app',
                                           '--report', str(report), '--commands', str(commands)], env=env,
                                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                session.until(lambda s: s['cards'] and s['keyboard_visible'])
                client.kill()
                client.wait()
                session.until(lambda s: not s['cards'] and not s['keyboard_visible'])
            session.request('home')
            time.sleep(1.5)
            samples.append(dict(clients=(phase+1)*args.clients, private_kib=private_kib(session.process.pid),
                                descriptors=descriptors(session.process.pid)))
            print(samples[-1], flush=True)
    # The first phase fills caches; compare the later ones.
    growth = (samples[-1]['private_kib']-samples[0]['private_kib'])/(3*args.clients)
    result = dict(samples=samples, growth_kib_per_client=round(growth, 2))
    (out/'result.json').write_text(json.dumps(result, indent=2)+'\n')
    assert samples[-1]['descriptors'] <= samples[0]['descriptors']+2, result
    assert growth <= args.limit_kib, result
    print(f'PASS: {growth:.1f} KiB per client after the first {args.clients}')


if __name__ == '__main__':
    main()
