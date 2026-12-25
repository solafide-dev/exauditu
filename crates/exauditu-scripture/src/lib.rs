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
//! A bare "verse 17" or "chapter 4" goes to the sermon's main passage, worked out from
//! what has been named and read most so far, or to a side passage in use moments ago;
//! the other one is given in [`Reference::alternatives`]. [`Session`] does this live, as
//! each piece of a transcript arrives, and never uses later speech.
//!
//! ```
//! use exauditu_scripture::Detector;
//!
//! let mut session = Detector::default().session();
//! session.push_text("Turn with me to Romans 8.");
//! let found = session.push_text("Look at verse 28.");
//! assert_eq!(found[0].reference, "Romans 8:28");
//! ```
//!
//! With a [`BibleText`] the detector also hears when a passage already named is being
//! read aloud. The text comes from [Scriptorium](https://github.com/solafide-dev/scriptorium),
//! which reads Bible files of many formats; the `bsb` feature builds in the one it carries.
//!
//! TODO: quote matching. Noticing a verse that is read aloud when its passage has not
//! been named (a search of the whole Bible) is not done yet.

mod books;
mod detect;
mod early;
mod session;
mod text;
pub mod versification;

pub use books::{book_count, book_index, book_name, chapter_count, verse_count};
pub use detect::{Alternative, Detector, Kind, Options, Point, Reference, TimedSegment};
pub use session::Session;
pub use text::BibleText;
pub use versification::Versification;
