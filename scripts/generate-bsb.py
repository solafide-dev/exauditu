#!/usr/bin/env python3
"""Write crates/exauditu-scripture/data/bsb.txt, the Berean Standard Bible as plain text:
one verse a line, "Genesis 1:1<TAB>In the beginning ...".

The BSB is in the public domain (https://berean.bible/terms.htm).

    python3 scripts/generate-bsb.py                  # from the publisher, bereanbible.com
    python3 scripts/generate-bsb.py --from-json FILE # from a ChurchKit bsb.json, {book: [[verse, ...], ...]}
"""

import argparse
import json
import re
import urllib.request
from pathlib import Path

URL = "https://bereanbible.com/bsb.txt"
OUT = Path(__file__).resolve().parent.parent / "crates/exauditu-scripture/data/bsb.txt"


def from_publisher():
    req = urllib.request.Request(URL, headers={"User-Agent": "exauditu"})
    with urllib.request.urlopen(req, timeout=120) as resp:
        text = resp.read().decode("utf-8-sig")
    for line in text.splitlines():
        m = re.match(r"(.+) (\d+):(\d+)\t(.*)", line)
        if m:
            book = "Psalms" if m[1] == "Psalm" else m[1]
            yield book, m[2], m[3], m[4]


def from_json(path):
    for book, chapters in json.loads(Path(path).read_text(encoding="utf-8")).items():
        for c, verses in enumerate(chapters, 1):
            for v, text in enumerate(verses, 1):
                yield book, c, v, text


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--from-json")
    args = ap.parse_args()
    rows = from_json(args.from_json) if args.from_json else from_publisher()
    lines = [
        f"{b} {c}:{v}\t{' '.join(t.split())}" for b, c, v, t in rows if t.strip()
    ]
    assert len(lines) > 31000, len(lines)
    OUT.parent.mkdir(exist_ok=True)
    OUT.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(f"{OUT}: {len(lines)} verses")


if __name__ == "__main__":
    main()
