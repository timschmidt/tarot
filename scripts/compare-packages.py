#!/usr/bin/env python3
"""Whether two sets of packages hold the same: files, contents, modes, owners, times,
order and package data. Only the signatures may differ.

    scripts/compare-packages.py FOLDER FOLDER
"""
import argparse
import gzip
import hashlib
from pathlib import Path
import sys
import tarfile


def entries(package):
    """Everything in an apk, in its order. It is three tar archives, one after the other."""
    found = []
    with gzip.open(package) as stream, tarfile.open(fileobj=stream, mode='r|', ignore_zeros=True) as archive:
        for entry in archive:
            if entry.name.startswith('.SIGN.'):
                continue
            data = archive.extractfile(entry).read() if entry.isreg() else b''
            about = dict(kind=entry.type.decode(), mode=oct(entry.mode), owner=f'{entry.uname}:{entry.gname}',
                         time=entry.mtime, link=entry.linkname, size=len(data), sha256=hashlib.sha256(data).hexdigest())
            if entry.name == '.PKGINFO':
                about['text'] = data.decode()
            found.append((entry.name, about))
    return found


def differences(one, other):
    one, other = entries(one), entries(other)
    if [name for name, _ in one] != [name for name, _ in other]:
        yield 'other files, or in another order: ' + ', '.join(sorted({n for n, _ in one} ^ {n for n, _ in other})[:10])
        return
    for (name, first), (_, second) in zip(one, other):
        if name == '.PKGINFO':
            changed = set(first.pop('text').splitlines()) ^ set(second.pop('text').splitlines())
            for line in sorted(changed):
                yield f'{name}: {line}'
        for key in first:
            if first[key] != second[key] and name != '.PKGINFO':
                yield f'{name}: {key} {first[key]} and {second[key]}'


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('folders', type=Path, nargs=2)
    folders = parser.parse_args().folders
    names = [sorted(path.name for path in folder.glob('*.apk')) for folder in folders]
    if not names[0] or names[0] != names[1]:
        sys.exit(f'Not the same packages: {names[0]} and {names[1]}')
    wrong = False
    for name in names[0]:
        found = list(differences(folders[0]/name, folders[1]/name))
        wrong |= bool(found)
        print(f'{name}: {"the same" if not found else f"{len(found)} differences"}')
        for line in found[:20]:
            print('   ', line)
    sys.exit(wrong)


if __name__ == '__main__':
    main()
