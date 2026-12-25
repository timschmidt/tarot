#!/usr/bin/env python3
"""The licences of everything compiled into Tarot's programs.

    python3 scripts/licences.py            write the two files below
    python3 scripts/licences.py --check    fail if they are out of date (used by CI)

docs/LICENCES.md is the list for people. third-party/crate-licences.txt holds the licence
texts, each once, and is installed with the package, because most of these licences ask
for their text to travel with the program.

A licence that is not in ALLOWED stops the script: somebody has to read it first.
"""
import argparse
import collections
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
TARGET = 'aarch64-unknown-linux-musl'
PROGRAMS = ('tarot', 'tarot-apps', 'tarot-keyboard', 'tarot-lock', 'tarot-android', 'tarot-portal')
# None of these asks anything of Tarot's own source. MPL-2.0 covers its own files only:
# they are used unchanged, and crates.io has them.
ALLOWED = {'MIT', 'Apache-2.0', 'Apache-2.0 WITH LLVM-exception', 'Zlib', 'ISC', 'BSD-2-Clause', 'BSD-3-Clause',
           'BSL-1.0', 'Unlicense', '0BSD', 'CC0-1.0', 'Unicode-3.0', 'CDLA-Permissive-2.0', 'MPL-2.0',
           'OFL-1.1', 'Ubuntu-font-1.0'}


def allowed(expression):
    """An SPDX expression all of whose AND parts leave an allowed choice."""
    words = re.findall(r'\(|\)|[^\s()]+', expression.replace('/', ' OR '))
    words = ' '.join(words).replace(' WITH ', '~WITH~').split()

    def either(at):
        value, at = both(at)
        while at < len(words) and words[at] == 'OR':
            other, at = both(at+1)
            value = value or other
        return value, at

    def both(at):
        value, at = one(at)
        while at < len(words) and words[at] == 'AND':
            other, at = one(at+1)
            value = value and other
        return value, at

    def one(at):
        if words[at] == '(':
            value, at = either(at+1)
            return value, at+1
        return words[at].replace('~', ' ') in ALLOWED, at+1
    return either(0)[0]


def packages():
    metadata = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--format-version', '1', '--locked', '--filter-platform', TARGET], cwd=ROOT))
    found = {package['id']: package for package in metadata['packages']}
    nodes = {node['id']: node for node in metadata['resolve']['nodes']}
    waiting = [i for i in metadata['workspace_members'] if found[i]['name'] in PROGRAMS]
    seen = set()
    while waiting:
        identifier = waiting.pop()
        if identifier in seen:
            continue
        seen.add(identifier)
        for dependency in nodes[identifier]['deps']:
            # Programs that only build or test Tarot are not in it.
            if any(kind['kind'] is None for kind in dependency['dep_kinds']):
                waiting.append(dependency['pkg'])
    own = set(metadata['workspace_members'])
    return sorted((found[i] for i in seen-own), key=lambda p: (p['name'], p['version']))


def texts(package):
    folder = Path(package['manifest_path']).parent
    names = re.compile(r'(licen[cs]e|copying|notice|unlicense|copyright)', re.I)
    files = [path for path in sorted(folder.iterdir()) if path.is_file() and names.match(path.name)
             and path.suffix.lower() in ('', '.txt', '.md', '.mit', '.apache', '.bsd', '.zlib', '.apache2')]
    return [path.read_text(errors='replace').replace('\r\n', '\n').strip() for path in files]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--check', action='store_true')
    check = parser.parse_args().check
    found = packages()
    unread = [f"{p['name']} {p['version']}: {p['license']}" for p in found if not allowed(p['license'] or 'none')]
    if unread:
        sys.exit('Licences that nobody has read yet:\n  '+'\n  '.join(unread))

    holders, without = collections.OrderedDict(), []
    for package in found:
        name = f"{package['name']} {package['version']}"
        own = texts(package)
        if not own:
            without.append(package)
        for text in own:
            # The same text with other line breaks is the same text.
            holders.setdefault(' '.join(text.split()), (text, []))[1].append(name)
    parts = ['The programs of Tarot contain these Rust packages. Each licence text is given once,\n'
             'under the names of the packages that came with it. Made by scripts/licences.py.\n']
    for text, names in holders.values():
        parts.append('='*80+'\n'+'\n'.join(names)+'\n'+'-'*80+'\n'+text+'\n')
    if without:
        parts.append('='*80+'\nThese name their licence but came without its text; the texts are above.\n'
                     + '\n'.join(f"{p['name']} {p['version']}: {p['license']}, by {re.sub(' <[^>]*>', '', ', '.join(p['authors'])) or 'its authors'}"
                                 f"{', '+p['repository'] if p['repository'] else ''}" for p in without)+'\n')

    kinds = collections.Counter(p['license'].replace('/', ' OR ').replace('  ', ' ') for p in found)
    page = ['# Licences', '',
            'Tarot\'s own code is MIT or Apache 2.0, at your option. Its programs also contain the work of others, '
            'listed here. `scripts/licences.py` writes this page and stops at a licence nobody has read; CI runs it.', '',
            'The package installs the texts in `/usr/share/licenses/tarot`.', '',
            '## Not from crates.io', '',
            '| What | Where | Licence |', '| --- | --- | --- |',
            '| Smithay, changed | [third-party/smithay](../third-party/smithay) | [MIT](../third-party/Smithay-MIT.txt) |',
            '| A GTK protocol description | [third-party/gtk](../third-party/gtk) | [LGPL-2.0-or-later](../third-party/gtk/COPYING) |',
            '| Lato and Instrument Serif | [fonts](../crates/tarot-ui/assets/fonts) | OFL-1.1, texts beside them |',
            '| Remote control codes | [remotes.txt.gz](../crates/tarot-apps/assets), from Flipper-IRDB | CC0-1.0 |',
            '| English word list | [tarot-swipe](../crates/tarot-swipe/assets/README.md) | See there |',
            '| Artwork | [provenance](../crates/tarot-ui/assets/README.md) | Tarot\'s own unless noted there |', '',
            f'## {len(found)} Rust packages', '',
            '| Licence | Packages |', '| --- | ---: |', *[f'| {name} | {count} |' for name, count in sorted(kinds.items())], '',
            '| Package | Version | Licence |', '| --- | --- | --- |',
            *[f"| [{p['name']}](https://crates.io/crates/{p['name']}) | {p['version']} | {p['license']} |" for p in found], '']
    stale = []
    for path, text in ((ROOT/'third-party/crate-licences.txt', '\n'.join(parts)), (ROOT/'docs/LICENCES.md', '\n'.join(page))):
        if not check:
            path.write_text(text)
        elif not path.exists() or path.read_text() != text:
            stale.append(str(path.relative_to(ROOT)))
    if stale:
        sys.exit('Out of date, run scripts/licences.py: '+', '.join(stale))
    print(f'{len(found)} packages, {len(holders)} licence texts, {len(without)} packages without a text')


if __name__ == '__main__':
    main()
