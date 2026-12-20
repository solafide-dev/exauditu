#!/usr/bin/env python3
"""Generate crates/exauditu-scripture/src/versification.rs from SIL Global's
libpalaso UBS/Paratext versification tables (MIT License).

Usage:
    python3 scripts/generate-versification.py
    python3 scripts/generate-versification.py --from-dir /path/to/Resources
"""

from __future__ import annotations

import argparse
import pathlib
import re
import shutil
import subprocess
import urllib.request

REPO = "sillsdev/libpalaso"
COMMIT = "f1f70e93a79d55b1769a4e20fb36047f2fa08d99"
BASE_URL = f"https://raw.githubusercontent.com/{REPO}/{COMMIT}/SIL.Scripture/Resources"

TRADITIONS = [
    ("ENGLISH", "eng.vrs.txt"),
    ("ORIGINAL", "org.vrs.txt"),
    ("VULGATE", "vul.vrs.txt"),
    ("SEPTUAGINT", "lxx.vrs.txt"),
]

BOOKS: list[tuple[str, str]] = [
    ("GEN", "Genesis"),
    ("EXO", "Exodus"),
    ("LEV", "Leviticus"),
    ("NUM", "Numbers"),
    ("DEU", "Deuteronomy"),
    ("JOS", "Joshua"),
    ("JDG", "Judges"),
    ("RUT", "Ruth"),
    ("1SA", "1 Samuel"),
    ("2SA", "2 Samuel"),
    ("1KI", "1 Kings"),
    ("2KI", "2 Kings"),
    ("1CH", "1 Chronicles"),
    ("2CH", "2 Chronicles"),
    ("EZR", "Ezra"),
    ("NEH", "Nehemiah"),
    ("EST", "Esther"),
    ("JOB", "Job"),
    ("PSA", "Psalms"),
    ("PRO", "Proverbs"),
    ("ECC", "Ecclesiastes"),
    ("SNG", "Song of Solomon"),
    ("ISA", "Isaiah"),
    ("JER", "Jeremiah"),
    ("LAM", "Lamentations"),
    ("EZK", "Ezekiel"),
    ("DAN", "Daniel"),
    ("HOS", "Hosea"),
    ("JOL", "Joel"),
    ("AMO", "Amos"),
    ("OBA", "Obadiah"),
    ("JON", "Jonah"),
    ("MIC", "Micah"),
    ("NAM", "Nahum"),
    ("HAB", "Habakkuk"),
    ("ZEP", "Zephaniah"),
    ("HAG", "Haggai"),
    ("ZEC", "Zechariah"),
    ("MAL", "Malachi"),
    ("MAT", "Matthew"),
    ("MRK", "Mark"),
    ("LUK", "Luke"),
    ("JHN", "John"),
    ("ACT", "Acts"),
    ("ROM", "Romans"),
    ("1CO", "1 Corinthians"),
    ("2CO", "2 Corinthians"),
    ("GAL", "Galatians"),
    ("EPH", "Ephesians"),
    ("PHP", "Philippians"),
    ("COL", "Colossians"),
    ("1TH", "1 Thessalonians"),
    ("2TH", "2 Thessalonians"),
    ("1TI", "1 Timothy"),
    ("2TI", "2 Timothy"),
    ("TIT", "Titus"),
    ("PHM", "Philemon"),
    ("HEB", "Hebrews"),
    ("JAS", "James"),
    ("1PE", "1 Peter"),
    ("2PE", "2 Peter"),
    ("1JN", "1 John"),
    ("2JN", "2 John"),
    ("3JN", "3 John"),
    ("JUD", "Jude"),
    ("REV", "Revelation"),
]


PROTESTANT_CODES = {code for code, _name in BOOKS} | {"ESG", "DAG"}
LXX_FALLBACK = {"EST": "ESG", "DAN": "DAG"}


def load_vrs(filename: str, from_dir: pathlib.Path | None) -> str:
    if from_dir is not None:
        return (from_dir / filename).read_text(encoding="utf-8-sig")
    url = f"{BASE_URL}/{filename}"
    with urllib.request.urlopen(url, timeout=30) as resp:
        return resp.read().decode("utf-8-sig")


def parse_vrs(text: str) -> dict[str, list[int]]:
    books: dict[str, list[int]] = {}
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or line.startswith("-") or "=" in line:
            continue
        parts = line.split()
        code = parts[0]
        if not re.fullmatch(r"[A-Z0-9]{3}", code):
            continue
        chapters: dict[int, int] = {}
        for part in parts[1:]:
            m = re.fullmatch(r"(\d+):(\d+)", part)
            if m:
                chapters[int(m.group(1))] = int(m.group(2))
        if chapters and code in PROTESTANT_CODES:
            max_ch = max(chapters)
            books[code] = [chapters[c] for c in range(1, max_ch + 1)]
    return books


def format_table(const_name: str, data: dict[str, list[int]]) -> str:
    lines = [f"const {const_name}: [&[u16]; 66] = ["]
    for code, name in BOOKS:
        src_code = code
        if src_code not in data and const_name == "SEPTUAGINT" and src_code in LXX_FALLBACK:
            src_code = LXX_FALLBACK[src_code]
        if src_code not in data:
            if (const_name, code) == ("SEPTUAGINT", "NEH"):
                # In LXX, Ezra-Nehemiah is combined under EZR (ch 11-23 = Neh 1-13).
                lines.append(f"    // {name} ({code}: combined into EZR ch 11-23 in LXX)")
                lines.append("    &[],")
                continue
            raise ValueError(f"Missing book {code} ({name}) in {const_name}")
        counts = ", ".join(str(v) for v in data[src_code])
        lines.append(f"    // {name} ({code})")
        lines.append(f"    &[{counts}],")
    lines.append("];")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--from-dir",
        type=pathlib.Path,
        default=None,
        help="Read *.vrs.txt files from a local directory instead of fetching from GitHub.",
    )
    args = parser.parse_args()

    repo_root = pathlib.Path(__file__).resolve().parent.parent
    out_path = repo_root / "crates" / "exauditu-scripture" / "src" / "versification.rs"

    parsed: dict[str, dict[str, list[int]]] = {}
    for const_name, filename in TRADITIONS:
        raw = load_vrs(filename, args.from_dir)
        parsed[const_name] = parse_vrs(raw)

    book_names_rs = ", ".join(f'"{name}"' for _code, name in BOOKS)
    tables_rs = "\n\n".join(
        format_table(const_name, parsed[const_name]) for const_name, _filename in TRADITIONS
    )

    source = f"""//! Bible versification tables (chapter and verse counts per book).
//!
//! Generated by `scripts/generate-versification.py` from SIL Global's `libpalaso`
//! UBS/Paratext versification tables:
//! - Source: https://github.com/{REPO}/tree/{COMMIT}/SIL.Scripture/Resources
//! - Files: `eng.vrs.txt`, `org.vrs.txt`, `vul.vrs.txt`, `lxx.vrs.txt`
//! - License: MIT License (Copyright (c) 2007-2026 SIL Global). See `NOTICE`.
//!
//! Do not edit by hand; re-run `python3 scripts/generate-versification.py`.

use serde::{{Deserialize, Serialize}};

/// A Bible versification tradition (chapter and verse counts per book).
///
/// Defaults to [`Versification::English`], matching modern English Bibles
/// (ESV, NIV, NASB, RSV, NRSV, CSB) and FreeShow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Versification {{
    /// Standard English versification (`eng.vrs`), used by modern English Bibles and FreeShow.
    #[default]
    English,
    /// Original-language versification (`org.vrs`: Hebrew Masoretic/BHS OT and Greek NT).
    Original,
    /// Latin Vulgate versification (`vul.vrs`).
    Vulgate,
    /// Septuagint versification (`lxx.vrs`).
    Septuagint,
}}

/// Canonical English display names of the 66 Protestant books.
pub const BOOK_NAMES: [&str; 66] = [{book_names_rs}];

impl Versification {{
    fn table(self) -> &'static [&'static [u16]; 66] {{
        match self {{
            Versification::English => &ENGLISH,
            Versification::Original => &ORIGINAL,
            Versification::Vulgate => &VULGATE,
            Versification::Septuagint => &SEPTUAGINT,
        }}
    }}

    pub fn book_count(self) -> usize {{
        BOOK_NAMES.len()
    }}

    pub fn book_name(self, book: usize) -> &'static str {{
        BOOK_NAMES[book]
    }}

    pub fn chapters(self, book: usize) -> &'static [u16] {{
        self.table()[book]
    }}

    pub fn chapter_count(self, book: usize) -> usize {{
        self.chapters(book).len()
    }}

    /// Maximum verse number in a chapter (1-based chapter), or 0 if the chapter does not exist.
    pub fn verse_count(self, book: usize, chapter: u16) -> u16 {{
        let ch = self.chapters(book);
        if chapter == 0 || chapter as usize > ch.len() {{
            0
        }} else {{
            ch[chapter as usize - 1]
        }}
    }}

    pub fn is_single_chapter(self, book: usize) -> bool {{
        self.chapter_count(book) == 1
    }}

    pub fn book_index(self, name: &str) -> Option<usize> {{
        let n = name.trim().to_lowercase();
        BOOK_NAMES
            .iter()
            .position(|b| b.to_lowercase() == n)
            .or_else(|| if n == "psalm" {{ Some(18) }} else {{ None }})
    }}
}}

{tables_rs}
"""

    out_path.write_text(source, encoding="utf-8")
    rustfmt = shutil.which("rustfmt") or str(pathlib.Path.home() / ".cargo" / "bin" / "rustfmt")
    if pathlib.Path(rustfmt).exists():
        subprocess.run([rustfmt, str(out_path)], check=True)
    print(f"Wrote {out_path}")


if __name__ == "__main__":
    main()
