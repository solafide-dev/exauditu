//! exauditu-eval: run the Bible reference detector over transcripts.

mod early;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use exauditu_scripture::{BibleText, Detector, Kind, Options, Reference, TimedSegment};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "exauditu-eval",
    version,
    about = "Run the ExAuditu Bible reference detector over transcripts or text"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Detect references in text given on the command line, and print them as JSON.
    Detect {
        /// The text to scan.
        text: Vec<String>,
    },
    /// Print the references in transcript files as JSON, one line for each file.
    Transcript {
        /// Transcript JSON files.
        files: Vec<PathBuf>,
        /// Do not listen for passages being read aloud.
        #[arg(long)]
        no_bible: bool,
    },
    /// Run the detector over ChurchKit transcripts in one or more church folders.
    Run {
        /// Church folders (each with data/transcripts/*.json), or folders of transcript JSON files.
        inputs: Vec<PathBuf>,
        /// Folder for the output files.
        #[arg(short, long, default_value = "eval-out")]
        out: PathBuf,
        /// Do not listen for passages being read aloud.
        #[arg(long)]
        no_bible: bool,
        /// Seconds a side passage stays in play after it was last used.
        #[arg(long, default_value_t = 600.0)]
        window_secs: f64,
        /// Number of detections to sample for hand-labeling precision.
        #[arg(long, default_value_t = 240)]
        sample: usize,
        /// Number of transcript windows around book names to sample for recall.
        #[arg(long, default_value_t = 60)]
        windows: usize,
        /// Random seed for the samples.
        #[arg(long, default_value_t = 20261220)]
        seed: u64,
    },
    /// Count how often an early reading ("John three") was what was settled on. The chances
    /// in crates/exauditu-scripture/src/early.rs come from this.
    Early {
        /// What "exauditu listen --json" wrote, one file for each recording.
        files: Vec<PathBuf>,
    },
    /// Score hand labels: precision from a labeled detection sample, recall from labeled windows.
    Score {
        /// The output folder of "run", holding precision-sample.json and recall-windows.json with labels filled in.
        dir: PathBuf,
    },
}

#[derive(Deserialize)]
struct Transcript {
    #[serde(default)]
    segments: Vec<(f64, f64, String)>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Det {
    id: String,
    church: String,
    sermon: String,
    time: f64,
    reference: String,
    kind: String,
    confidence: f32,
    note: String,
    /// The other passages suggested, the likeliest first.
    #[serde(default)]
    alternatives: Vec<String>,
    text: String,
    context: String,
    /// Fill in: "ok", "second" (wrong, but the first alternative is right), "wrong",
    /// or "partial" (right place, wrong span or range).
    #[serde(default)]
    label: String,
    #[serde(default)]
    comment: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Gold {
    reference: String,
    kind: String,
    text: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Window {
    id: String,
    church: String,
    sermon: String,
    start_time: f64,
    text: String,
    /// Index of the first segment of the window within its sermon, and the number of segments.
    #[serde(default)]
    seg_lo: usize,
    #[serde(default)]
    seg_hi: usize,
    detected: Vec<Det>,
    /// Fill in with every reference actually spoken in the window (explicit and continuation).
    #[serde(default)]
    gold: Vec<Gold>,
    #[serde(default)]
    labeled: bool,
}

fn timed(t: &Transcript) -> Vec<TimedSegment> {
    t.segments
        .iter()
        .map(|s| TimedSegment {
            start: s.0,
            text: s.2.clone(),
        })
        .collect()
}

fn others(r: &Reference) -> Vec<String> {
    r.alternatives.iter().map(|a| a.reference.clone()).collect()
}

fn detector(opts: Options, no_bible: bool) -> Detector {
    let d = Detector::new(opts);
    if no_bible {
        d
    } else {
        d.with_bible(BibleText::bsb())
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

fn transcript_files(input: &Path) -> Result<Vec<PathBuf>> {
    let dir = if input.join("data/transcripts").is_dir() {
        input.join("data/transcripts")
    } else {
        input.to_path_buf()
    };
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|e| e == "json").unwrap_or(false))
        .collect();
    v.sort();
    Ok(v)
}

fn church_name(input: &Path) -> String {
    input
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn fmt_time(t: f64) -> String {
    let t = t as u64;
    format!("{}:{:02}:{:02}", t / 3600, (t / 60) % 60, t % 60)
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Detect { text } => {
            let d = detector(Options::default(), false);
            let refs = d.detect(&text.join(" "));
            println!("{}", serde_json::to_string_pretty(&refs)?);
        }
        Cmd::Transcript { files, no_bible } => {
            let d = detector(Options::default(), no_bible);
            for f in files {
                let t: Transcript = serde_json::from_str(&std::fs::read_to_string(&f)?)?;
                let (_, refs) = d.detect_segments(&timed(&t));
                println!("{}", serde_json::json!({"file": f, "references": refs}));
            }
        }
        Cmd::Run {
            inputs,
            out,
            no_bible,
            window_secs,
            sample,
            windows,
            seed,
        } => run(inputs, out, no_bible, window_secs, sample, windows, seed)?,
        Cmd::Early { files } => early::run(&files)?,
        Cmd::Score { dir } => score(&dir)?,
    }
    Ok(())
}

fn run(
    inputs: Vec<PathBuf>,
    out: PathBuf,
    no_bible: bool,
    window_secs: f64,
    sample_n: usize,
    windows_n: usize,
    seed: u64,
) -> Result<()> {
    if inputs.is_empty() {
        bail!("give at least one church folder");
    }
    std::fs::create_dir_all(&out)?;
    let opts = Options {
        continuation_window_secs: window_secs,
        ..Options::default()
    };
    let det = detector(opts, no_bible);
    let mut all: Vec<Det> = Vec::new();
    let mut summary = String::new();
    summary.push_str("# Detector run\n\n");
    summary.push_str(&format!("Side passages fade after {} s.\n\n", window_secs));
    summary.push_str("| Church | Transcripts | Hours | Explicit | Continuations |\n| --- | --- | --- | --- | --- |\n");
    let mut top: BTreeMap<String, usize> = BTreeMap::new();
    let mut all_windows: Vec<Window> = Vec::new();
    let mut sermons: std::collections::HashMap<(String, String), Vec<TimedSegment>> =
        std::collections::HashMap::new();
    let mut passage_total = 0;
    let mut passage_found = 0;

    for input in &inputs {
        let church = church_name(input);
        let files = transcript_files(input)?;
        let mut hours = 0.0;
        let mut n_exp = 0;
        let mut n_cont = 0;
        for f in &files {
            let t: Transcript = serde_json::from_str(&std::fs::read_to_string(f)?)?;
            let sermon = f.file_stem().unwrap().to_string_lossy().to_string();
            let segs = timed(&t);
            if let Some(last) = t.segments.last() {
                hours += last.1 / 3600.0;
            }
            let (text, refs) = det.detect_segments(&segs);
            sermons.insert((church.clone(), sermon.clone()), segs.clone());
            // Weak check: is the sermon's passage among the explicit references?
            let sermon_file = input.join("data/sermons").join(format!("{}.json", sermon));
            if let Ok(s) = std::fs::read_to_string(&sermon_file) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
                    if let Some(p) = v.get("passage").and_then(|p| p.as_str()) {
                        if !p.trim().is_empty() {
                            let want = Detector::default().detect(p);
                            if let Some(w) = want.first() {
                                passage_total += 1;
                                let wb = w.book_number;
                                let wc = w.start_point.chapter;
                                if refs.iter().any(|r| {
                                    r.kind == Kind::Explicit
                                        && r.book_number == wb
                                        && r.start_point.chapter == wc
                                }) {
                                    passage_found += 1;
                                }
                            }
                        }
                    }
                }
            }
            for (k, r) in refs.iter().enumerate() {
                let kind = match r.kind {
                    Kind::Explicit => "explicit",
                    Kind::Continuation => "continuation",
                };
                if r.kind == Kind::Explicit {
                    n_exp += 1;
                    *top.entry(r.reference.clone()).or_default() += 1;
                } else {
                    n_cont += 1;
                }
                let a = floor_boundary(&text, r.start.saturating_sub(110));
                let b = ceil_boundary(&text, (r.end + 110).min(text.len()));
                let context = format!(
                    "{}[[{}]]{}",
                    &text[a..r.start],
                    &text[r.start..r.end],
                    &text[r.end..b]
                )
                .replace('\n', " / ");
                all.push(Det {
                    id: format!("{}|{}|{}", church, sermon, k),
                    church: church.clone(),
                    sermon: sermon.clone(),
                    time: r.time.unwrap_or(0.0),
                    reference: r.reference.clone(),
                    kind: kind.into(),
                    confidence: r.confidence,
                    note: r.note.clone(),
                    alternatives: others(r),
                    text: r.text.clone(),
                    context,
                    label: String::new(),
                    comment: String::new(),
                });
            }
            // Windows for recall: a segment that names a book or says "verse"/"chapter", with neighbours.
            for (si, _s) in segs.iter().enumerate() {
                let lo = si.saturating_sub(2);
                let hi = (si + 3).min(segs.len());
                let wtext: Vec<String> = segs[lo..hi].iter().map(|x| x.text.clone()).collect();
                let joined = wtext.join("\n");
                all_windows.push(Window {
                    id: format!("{}|{}|{}", church, sermon, si),
                    church: church.clone(),
                    sermon: sermon.clone(),
                    start_time: segs[lo].start,
                    text: joined,
                    seg_lo: lo,
                    seg_hi: hi,
                    detected: vec![],
                    gold: vec![],
                    labeled: false,
                });
            }
        }
        summary.push_str(&format!(
            "| {} | {} | {:.1} | {} | {} |\n",
            church,
            files.len(),
            hours,
            n_exp,
            n_cont
        ));
    }

    // Top references
    let mut topv: Vec<_> = top.into_iter().collect();
    topv.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    summary.push_str("\n## Top explicit references\n\n");
    for (r, n) in topv.iter().take(30) {
        summary.push_str(&format!("- {}: {}\n", r, n));
    }
    if passage_total > 0 {
        summary.push_str(&format!(
            "\n## Weak check against the sermon's passage\n\n{} of {} sermons with a passage have that book and chapter as an explicit reference ({:.1}%).\n",
            passage_found,
            passage_total,
            100.0 * passage_found as f64 / passage_total as f64
        ));
    }

    // Samples
    let mut rng = Rng(seed | 1);
    let mut idx: Vec<usize> = (0..all.len()).collect();
    rng.shuffle(&mut idx);
    // Stratify: half explicit, half continuation, as far as available.
    let exp: Vec<usize> = idx
        .iter()
        .copied()
        .filter(|&i| all[i].kind == "explicit")
        .collect();
    let cont: Vec<usize> = idx
        .iter()
        .copied()
        .filter(|&i| all[i].kind == "continuation")
        .collect();
    let half = sample_n / 2;
    let mut chosen: Vec<usize> = exp
        .iter()
        .take(half)
        .chain(cont.iter().take(sample_n - half))
        .copied()
        .collect();
    chosen.sort();
    let psample: Vec<Det> = chosen.iter().map(|&i| all[i].clone()).collect();
    std::fs::write(
        out.join("precision-sample.json"),
        serde_json::to_string_pretty(&psample)?,
    )?;

    // recall windows: prefer windows mentioning a book name, a chapter or a verse
    let mut widx: Vec<usize> = (0..all_windows.len()).collect();
    rng.shuffle(&mut widx);
    let mut picked: Vec<usize> = Vec::new();
    for &i in &widx {
        let w = &all_windows[i];
        if !mentions_reference_word(&w.text) {
            continue;
        }
        // No overlapping windows from the same sermon.
        let overlaps = picked.iter().any(|&j| {
            let o = &all_windows[j];
            o.church == w.church
                && o.sermon == w.sermon
                && !(w.seg_hi + 2 < o.seg_lo || o.seg_hi + 2 < w.seg_lo)
        });
        if overlaps {
            continue;
        }
        picked.push(i);
        if picked.len() >= windows_n {
            break;
        }
    }
    let mut rw = Vec::new();
    for &i in &picked {
        let mut w = all_windows[i].clone();
        // Run the detector over the sermon from its start through the end of the window,
        // so continuations see the passage named earlier, then keep matches inside the window.
        let segs = &sermons[&(w.church.clone(), w.sermon.clone())];
        let upto = &segs[..w.seg_hi];
        let (full, refs) = det.detect_segments(upto);
        let win_start = {
            let mut off = 0;
            for s in &segs[..w.seg_lo] {
                off += s.text.len() + 1;
            }
            off
        };
        let _ = &full;
        w.detected = refs
            .iter()
            .filter(|r| r.start >= win_start)
            .enumerate()
            .map(|(k, r)| Det {
                id: format!("{}#{}", w.id, k),
                church: w.church.clone(),
                sermon: w.sermon.clone(),
                time: r.time.unwrap_or(0.0),
                reference: r.reference.clone(),
                kind: if r.kind == Kind::Explicit {
                    "explicit".into()
                } else {
                    "continuation".into()
                },
                confidence: r.confidence,
                note: r.note.clone(),
                alternatives: others(r),
                text: r.text.clone(),
                context: String::new(),
                label: String::new(),
                comment: String::new(),
            })
            .collect();
        rw.push(w);
    }
    std::fs::write(
        out.join("recall-windows.json"),
        serde_json::to_string_pretty(&rw)?,
    )?;
    std::fs::write(
        out.join("detections.json"),
        serde_json::to_string_pretty(&all)?,
    )?;

    // Readable versions for labeling.
    let mut md =
        String::from("# Precision sample\n\nLabel each: ok / second / wrong / partial.\n\n");
    for (n, d) in psample.iter().enumerate() {
        md.push_str(&format!(
            "{}. [{}] **{}**{} ({}, {:.2}) {}\n   {} {}\n\n",
            n + 1,
            d.kind,
            d.reference,
            if d.alternatives.is_empty() {
                String::new()
            } else {
                format!(", or {}", d.alternatives.join(", or "))
            },
            d.church,
            d.confidence,
            d.note,
            fmt_time(d.time),
            d.context
        ));
    }
    std::fs::write(out.join("precision-sample.md"), md)?;
    let mut md = String::from("# Recall windows\n\n");
    for (n, w) in rw.iter().enumerate() {
        md.push_str(&format!(
            "## Window {} ({}, {}, {})\n\n{}\n\nDetected: {}\n\n",
            n + 1,
            w.church,
            w.sermon,
            fmt_time(w.start_time),
            w.text,
            w.detected
                .iter()
                .map(|d| format!("{} [{}: \"{}\"]", d.reference, d.kind, d.text))
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    std::fs::write(out.join("recall-windows.md"), md)?;
    std::fs::write(out.join("summary.md"), &summary)?;
    print!("{}", summary);
    println!("\nWrote {}", out.display());
    Ok(())
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}
fn ceil_boundary(s: &str, mut i: usize) -> usize {
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

const BOOKS: &[&str] = &[
    "genesis",
    "exodus",
    "leviticus",
    "numbers",
    "deuteronomy",
    "joshua",
    "judges",
    "ruth",
    "samuel",
    "kings",
    "chronicles",
    "ezra",
    "nehemiah",
    "esther",
    "job",
    "psalm",
    "proverbs",
    "ecclesiastes",
    "song of",
    "isaiah",
    "jeremiah",
    "lamentations",
    "ezekiel",
    "daniel",
    "hosea",
    "joel",
    "amos",
    "obadiah",
    "jonah",
    "micah",
    "nahum",
    "habakkuk",
    "zephaniah",
    "haggai",
    "zechariah",
    "malachi",
    "matthew",
    "mark",
    "luke",
    "john",
    "acts",
    "romans",
    "corinthians",
    "galatians",
    "ephesians",
    "philippians",
    "colossians",
    "thessalonians",
    "timothy",
    "titus",
    "philemon",
    "hebrews",
    "james",
    "peter",
    "jude",
    "revelation",
];

fn mentions_reference_word(text: &str) -> bool {
    let l = text.to_lowercase();
    let words: Vec<&str> = l
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    for (i, w) in words.iter().enumerate() {
        if BOOKS.iter().any(|b| !b.contains(' ') && b == w) {
            return true;
        }
        if (*w == "verse" || *w == "verses" || *w == "chapter" || *w == "chapters")
            && words
                .get(i + 1)
                .map(|n| {
                    n.chars()
                        .next()
                        .map(|c| c.is_ascii_digit())
                        .unwrap_or(false)
                        || NUMBER_WORDS.contains(n)
                })
                .unwrap_or(false)
        {
            return true;
        }
    }
    l.contains("song of")
}

const NUMBER_WORDS: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
];

fn score(dir: &Path) -> Result<()> {
    let ps: Vec<Det> =
        serde_json::from_str(&std::fs::read_to_string(dir.join("precision-sample.json"))?)?;
    let mut out = String::from("# Scores\n\n## Precision\n\n| Kind | Labeled | OK | Partial | Second | Wrong | Precision (ok) | OK or partial | OK, partial or second |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for kind in ["explicit", "continuation", "all"] {
        let l: Vec<&Det> = ps
            .iter()
            .filter(|d| !d.label.is_empty() && (kind == "all" || d.kind == kind))
            .collect();
        let ok = l.iter().filter(|d| d.label == "ok").count();
        let part = l.iter().filter(|d| d.label == "partial").count();
        let wrong = l.iter().filter(|d| d.label == "wrong").count();
        let second = l.iter().filter(|d| d.label == "second").count();
        let n = ok + part + second + wrong;
        if n > 0 {
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {:.1}% | {:.1}% | {:.1}% |\n",
                kind,
                n,
                ok,
                part,
                second,
                wrong,
                100.0 * ok as f64 / n as f64,
                100.0 * (ok + part) as f64 / n as f64,
                100.0 * (ok + part + second) as f64 / n as f64
            ));
        }
    }
    let rw: Vec<Window> =
        serde_json::from_str(&std::fs::read_to_string(dir.join("recall-windows.json"))?)?;
    out.push_str("\n## Recall (labeled windows)\n\n| Kind | Spoken | Found | Missed | Recall |\n| --- | --- | --- | --- | --- |\n");
    let mut tot = BTreeMap::<String, (usize, usize)>::new();
    for w in rw.iter().filter(|w| w.labeled) {
        let mut used = vec![false; w.detected.len()];
        for g in &w.gold {
            let hit = w
                .detected
                .iter()
                .enumerate()
                .position(|(i, d)| !used[i] && d.reference == g.reference && d.kind == g.kind);
            let e = tot.entry(g.kind.clone()).or_default();
            e.1 += 1;
            if let Some(i) = hit {
                used[i] = true;
                e.0 += 1;
            }
        }
    }
    let (mut f, mut n) = (0, 0);
    for (k, (found, total)) in &tot {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {:.1}% |\n",
            k,
            total,
            found,
            total - found,
            100.0 * *found as f64 / *total as f64
        ));
        f += found;
        n += total;
    }
    if n > 0 {
        out.push_str(&format!(
            "| all | {} | {} | {} | {:.1}% |\n",
            n,
            f,
            n - f,
            100.0 * f as f64 / n as f64
        ));
    }
    std::fs::write(dir.join("scores.md"), &out)?;
    print!("{}", out);
    Ok(())
}
