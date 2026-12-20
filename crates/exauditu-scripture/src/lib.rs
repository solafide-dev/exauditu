//! ExAuditu: finding Bible references in spoken or written text.
//!
//! The detector finds explicit references ("John 3:16", "first Corinthians
//! thirteen four", "Romans 8", "verses 8 through 13" after a book) and
//! continuations that carry the book and chapter from the reference last
//! named ("verse 17", "the next verse", "chapter 4"). Every match is checked
//! against UBS/Paratext versification tables (defaulting to English, matching
//! modern English Bibles and FreeShow), with ranges that run past the end of a
//! chapter or book clamped to the last valid verse or chapter.
//!
//! TODO: quote matching. Noticing a verse that is read aloud without its citation
//! (for example by comparing the words with a Bible text) is not done yet.

mod books;
mod detect;
pub mod versification;

pub use books::{book_count, book_index, book_name, chapter_count, verse_count};
pub use detect::{Detector, Kind, Options, Point, Reference, TimedSegment};
pub use versification::Versification;
