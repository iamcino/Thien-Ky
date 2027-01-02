//! The chess engine of Thiên Kỳ: hand-written evaluation and alpha-beta search
//! on the CPU. No network, no weights, and no files but a small opening book and a
//! list of puzzles that are compiled in.
//!
//! All rules come from `tk-rules`. [`Searcher`] is the search itself, [`Player`]
//! fits it to the seam in `tk-search-api` that the Host uses.
mod book;
mod clock;
mod eval;
mod exchange;
mod judge;
mod level;
mod line;
mod player;
pub mod puzzle;
mod review;
mod scoring;
mod search;
mod sight;
mod strength;
mod style;
mod table;
mod tune;
mod watch;

pub use book::Book;
pub use clock::{Clock, Share};
pub use eval::{evaluate_position, EVAL_VERSION};
pub use judge::{Judge, Slip};
pub use level::{Level, Rating};
pub use line::Line;
pub use player::{score, Machine, Player, MODEL};
pub use review::{review, Finding, Note, Review, Tally, Verdict};
pub use scoring::{Grade, SCORING_VERSION};
pub use search::{mate_distance, Finish, Limits, Options, Report, Searcher, MATE, MAX_PLY, STACK};
pub use strength::{Manner, Rival, Strength};
pub use style::{Advice, Style};
pub use tune::Tune;
pub use watch::{has_clock, use_clock, Now};
