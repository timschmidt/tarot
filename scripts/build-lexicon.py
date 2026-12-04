#!/usr/bin/env python3
"""Build the gesture-typing word list from Android's English dictionary.

Usage: build-lexicon.py en_US_wordlist.combined.gz crates/tarot-swipe/assets/en_US.txt

The source is dictionaries/en_US_wordlist.combined.gz from the Android Open
Source Project's LatinIME (Apache-2.0). Words outside a-z and the apostrophe,
rare words, and entries Android marks as offensive or not a word are left out.
Each output line is the frequency class (0-255, logarithmic) and the word.
"""
import argparse
import gzip
import hashlib
from pathlib import Path
import re

SOURCE_SHA256 = '0f78dd455b532be169a23f233227b811fabced4b5bd7fc9c40cc05839793bcbd'
RAREST = 70
WORD = re.compile(r"[A-Za-z][A-Za-z']{0,30}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('source', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    data = args.source.read_bytes()
    assert hashlib.sha256(data).hexdigest() == SOURCE_SHA256, 'Unexpected dictionary version'
    words = {}
    for line in gzip.decompress(data).decode().splitlines():
        if not line.startswith(' word='):
            continue
        fields = dict(part.split('=', 1) for part in line.strip().split(',') if '=' in part)
        word, frequency = fields['word'], int(fields['f'])
        if (frequency >= RAREST and WORD.fullmatch(word) and 'possibly_offensive' not in fields
                and 'not_a_word' not in fields):
            words[word] = max(frequency, words.get(word, 0))
    lines = [f'{words[word]} {word}\n' for word in sorted(words, key=lambda word: (-words[word], word))]
    args.output.write_text(''.join(lines))
    print(f'{len(lines)} words, {args.output.stat().st_size} bytes')


if __name__ == '__main__':
    main()
