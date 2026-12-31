//! The chess engine of Thiên Kỳ: hand-written evaluation and alpha-beta search
//! on the CPU. No network, no files, no weights.
//!
//! All rules come from `tk-rules`. [`Searcher`] is the search itself, [`Player`]
//! fits it to the seam in `tk-search-api` that the Host uses.
mod clock;
mod eval;
mod exchange;
mod line;
mod player;
mod review;
mod scoring;
mod search;
mod table;
mod tune;
mod watch;

pub use clock::{Clock, Share};
pub use eval::{evaluate_position, EVAL_VERSION};
pub use line::Line;
pub use player::{score, Player, MODEL};
pub use review::{review, Finding, Note, Review, Tally, Verdict};
pub use scoring::{Grade, SCORING_VERSION};
pub use search::{mate_distance, Finish, Limits, Options, Report, Searcher, MATE, MAX_PLY, STACK};
pub use tune::Tune;
pub use watch::{has_clock, use_clock, Now};
