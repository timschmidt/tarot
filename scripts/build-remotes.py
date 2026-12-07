#!/usr/bin/env python3
"""Build the Remote app's device list from a checkout of Flipper-IRDB (CC0):

    git clone https://github.com/Lucaslhm/Flipper-IRDB
    scripts/build-remotes.py Flipper-IRDB

Devices missing from Flipper-IRDB live in crates/tarot-apps/assets/remotes-extra, in the
same layout and format, and are added to the list (--extra).
The folder _Converted_ is left out. Its automatic conversion lost parts of many codes.
The list is text: a line "@kind<TAB>brand<TAB>model" starts a device, and each button
follows as "name<TAB>protocol<TAB>address<TAB>command" or, for a recorded signal, as
"name<TAB>raw<TAB>carrier in Hz<TAB>durations in µs<TAB>one digit per pulse or pause".
"""
import argparse
import gzip
from pathlib import Path
import re
import subprocess

KINDS = {
    'TVs': 'TV', 'Universal_TV_Remotes': 'TV', 'Audio_and_Video_Receivers': 'Receiver', 'SoundBars': 'Soundbar',
    'Projectors': 'Projector', 'ACs': 'Air conditioner', 'Fans': 'Fan', 'Heaters': 'Heater', 'Fireplaces': 'Heater',
    'Air_Purifiers': 'Air purifier', 'Humidifiers': 'Humidifier', 'LED_Lighting': 'Light', 'Cable_Boxes': 'Set-top box',
    'DVB-T': 'Set-top box', 'TV_Tuner': 'Set-top box', 'Streaming_Devices': 'Streaming box', 'Multimedia': 'Streaming box',
    'Blu-Ray': 'Disc player', 'DVD_Players': 'Disc player', 'CD_Players': 'Disc player', 'Laserdisc': 'Disc player',
    'MiniDisc': 'Disc player', 'VCR': 'Video recorder', 'Speakers': 'Speaker', 'Cameras': 'Camera shutter',
    'Monitors': 'Monitor', 'Digital_Signs': 'Monitor', 'Touchscreen_Displays': 'Monitor', 'Whiteboards': 'Monitor',
    'Picture_Frames': 'Monitor', 'Vacuum_Cleaners': 'Vacuum cleaner', 'Window_cleaners': 'Vacuum cleaner',
    'Consoles': 'Game console', 'Car_Multimedia': 'Car stereo', 'Head_Units': 'Car stereo',
    'Converters': 'Switch or converter', 'KVM': 'Switch or converter', 'Videoconferencing': 'Conference system',
}
PROTOCOLS = {'NEC', 'NECext', 'NEC42', 'NEC42ext', 'Samsung32', 'RC5', 'RC5X', 'RC6', 'SIRC', 'SIRC15', 'SIRC20',
             'Kaseikyo', 'RCA', 'Pioneer'}
DIGITS = '0123456789abcdefghijklmnopqrstuvwxyz'


def levels(data):
    """The few durations that a signal is made of, and the order they come in."""
    groups = []
    for value in sorted(set(data)):
        if groups and value <= groups[-1][0]*1.18+30:
            groups[-1].append(value)
        else:
            groups.append([value])
    if len(groups) > len(DIGITS):
        return None
    index = {value: at for at, group in enumerate(groups) for value in group}
    means = []
    for at in range(len(groups)):
        members = [value for value in data if index[value] == at]
        means.append(round(sum(members)/len(members)))
    return ' '.join(map(str, means)), ''.join(DIGITS[index[value]] for value in data)


def button(fields):
    name = re.sub(r'\s+', ' ', fields.get('name', '')).strip()
    if not name or len(name) > 60:
        return None
    if fields.get('type') == 'parsed' and fields.get('protocol') in PROTOCOLS:
        def number(key):
            return f"{int.from_bytes(bytes.fromhex(fields[key]), 'little'):x}"
        return '\t'.join((name, fields['protocol'], number('address'), number('command')))
    if fields.get('type') == 'raw':
        data = [int(value) for value in fields.get('data', '').split()]
        carrier = int(fields.get('frequency', 38000))
        if not 3 <= len(data) <= 1500 or max(data) > 500000 or min(data) < 1 or not 20000 <= carrier <= 60000:
            return None
        coded = levels(data[:len(data)-1+len(data) % 2])
        return coded and '\t'.join((name, 'raw', str(carrier), *coded))
    return None


def device(path):
    buttons, fields, seen = [], {}, set()
    for line in [*path.read_text(errors='replace').splitlines(), 'name: ']:
        key, found, value = line.partition(':')
        if line.startswith('#') or not found:
            continue
        if key.strip() == 'name' and fields:
            try:
                made = button(fields)
            except (KeyError, ValueError):
                made = None
            if made and made.split('\t', 1)[0].lower() not in seen:
                seen.add(made.split('\t', 1)[0].lower())
                buttons.append(made)
            fields = {}
        fields[key.strip()] = value.strip()
    return buttons


def words(text):
    return re.sub(r'\s+', ' ', text.replace('_', ' ')).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('source', type=Path)
    parser.add_argument('--extra', type=Path,
                        default=Path(__file__).resolve().parent.parent/'crates/tarot-apps/assets/remotes-extra')
    parser.add_argument('--output', type=Path,
                        default=Path(__file__).resolve().parent.parent/'crates/tarot-apps/assets/remotes.txt.gz')
    args = parser.parse_args()
    revision = subprocess.check_output(['git', '-C', args.source, 'rev-parse', 'HEAD'], text=True).strip()
    devices = []
    sources = [args.source, *([args.extra] if args.extra.is_dir() else [])]
    for root, path in ((root, path) for root in sources for path in root.rglob('*.ir')):
        top, *between, file = path.relative_to(root).parts
        if top not in KINDS:
            continue
        brand = words(between[0]) if between else 'Other'
        model = words(path.stem)
        # "Samsung_BN59" under Samsung is the BN59.
        if model.lower().startswith(brand.lower()+' '):
            model = model[len(brand)+1:]
        buttons = device(path)
        if buttons:
            devices.append(((KINDS[top], brand, model or brand), buttons))
    devices.sort(key=lambda entry: ([part.lower() for part in entry[0]], entry[1]))
    lines, seen = [f'# Flipper-IRDB {revision}, CC0 1.0, and Tarot\'s additions'], set()
    for title, buttons in devices:
        if (title[:2], tuple(buttons)) not in seen:
            seen.add((title[:2], tuple(buttons)))
            lines += ['@'+'\t'.join(title), *buttons]
    data = ('\n'.join(lines)+'\n').encode()
    args.output.write_bytes(gzip.compress(data, 9, mtime=0))
    print(f'{len(seen)} devices, {len(lines)-len(seen)-1} buttons, {len(data)} bytes, {args.output.stat().st_size} compressed')


if __name__ == '__main__':
    main()
