//! The puzzles that can be opened, in the order of the lists.
use std::{
    cell::OnceCell,
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use tk_engine::puzzle::{Difficulty, Puzzle, Solution};

use super::{attempt::info, table::Progress};
use crate::wire::{self, PuzzleItem, PuzzlePage, Source, SourceRef, Which};

/// The puzzles a Host offers. They are not looked at before somebody asks.
pub struct Puzzles {
    from: Box<dyn Fn() -> Vec<Puzzle<'static>> + Send>,
    sorted: OnceCell<Sorted>,
}

struct Sorted {
    /// Easy ones first, then the longest first.
    entries: Vec<(String, Puzzle<'static>)>,
    places: HashMap<String, usize>,
    version: String,
}

/// Why a list cannot go on from a cursor.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BadCursor {
    /// It was never given for this list.
    Invalid,
    /// It was, but the puzzles are not the same any more.
    Stale,
}

/// What a list shows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Filter {
    pub difficulty: Option<Difficulty>,
    pub solved: Which,
    pub page_size: u64,
}

impl Puzzles {
    /// Those that come with the engine.
    pub fn bundled() -> Self {
        Self::new(|| Puzzle::bundled().to_vec())
    }

    /// If two have the same ID, only the first one counts.
    pub fn new(from: impl Fn() -> Vec<Puzzle<'static>> + Send + 'static) -> Self {
        Self {
            from: Box::new(from),
            sorted: OnceCell::new(),
        }
    }

    fn sorted(&self) -> &Sorted {
        self.sorted.get_or_init(|| {
            let mut entries: Vec<_> = (self.from)().into_iter().map(|p| (p.id(), p)).collect();
            let mut seen = HashSet::new();
            entries.retain(|(id, _)| seen.insert(id.clone()));
            entries.sort_by(|(a, p), (b, q)| {
                let key = |p: &Puzzle<'_>| (p.difficulty, Reverse(p.moves));
                key(p).cmp(&key(q)).then_with(|| a.cmp(b))
            });
            let places = entries.iter().map(|(id, _)| id.clone()).zip(0..).collect();
            let words = entries.iter().flat_map(|(id, p)| {
                let about = format!("{} {} {:?}", p.moves, p.fen, sources(p));
                [id.clone(), about]
            });
            let version = format!("c-{:016x}", fnv(words));
            Sorted {
                entries,
                places,
                version,
            }
        })
    }

    /// Changes whenever a list could look otherwise, whatever the player does.
    pub(crate) fn version(&self) -> &str {
        &self.sorted().version
    }

    pub(crate) fn get(&self, id: &str) -> Option<&Puzzle<'static>> {
        let sorted = self.sorted();
        sorted.places.get(id).map(|&n| &sorted.entries[n].1)
    }

    /// The solution of a puzzle, as long as the catalogue still has this very one.
    pub(crate) fn proof(
        &self,
        id: &str,
        fen: &str,
        mate_in: u32,
        difficulty: Difficulty,
    ) -> Option<(Solution, Vec<SourceRef>)> {
        let puzzle = self.get(id)?;
        let same = (puzzle.fen, puzzle.moves, puzzle.difficulty) == (fen, mate_in, difficulty);
        let solution = puzzle.solution().filter(|_| same)?;
        Some((solution, refs(puzzle)))
    }

    /// One page of a list. `progress` is everything that `actor` has opened.
    pub(crate) fn page(
        &self,
        actor: &str,
        filter: Filter,
        cursor: Option<&str>,
        progress: &[Progress],
    ) -> Result<PuzzlePage, BadCursor> {
        let sorted = self.sorted();
        let after = match cursor {
            None => 0,
            Some(cursor) => self.after(actor, filter, cursor)?,
        };
        let known: HashMap<&str, &Progress> =
            progress.iter().map(|p| (p.puzzle_id.as_str(), p)).collect();
        let matching = sorted.entries.iter().enumerate().filter(|(_, (id, p))| {
            let solved = known.get(id.as_str()).is_some_and(|p| p.solved);
            filter.difficulty.is_none_or(|d| d == p.difficulty)
                && match filter.solved {
                    Which::All => true,
                    Which::Solved => solved,
                    Which::Unsolved => !solved,
                }
        });
        let total_matching = matching.clone().count() as u64;
        let mut rest = matching.skip_while(|(place, _)| *place < after);
        let items: Vec<PuzzleItem> = rest
            .by_ref()
            .take(filter.page_size as usize)
            .map(|(_, (id, puzzle))| item(id, puzzle, known.get(id.as_str()).copied()))
            .collect();
        let next_cursor = items
            .last()
            .filter(|_| rest.next().is_some())
            .map(|last| cursor_after(&sorted.version, actor, filter, &last.puzzle.puzzle_id));
        Ok(PuzzlePage {
            catalog_version: sorted.version.clone(),
            progress_rev: progress.iter().map(|p| p.rev + 1).sum(),
            items,
            next_cursor,
            total_matching,
            solved_count: progress.iter().filter(|p| p.solved).count() as u64,
            total_points: progress.iter().map(|p| u64::from(p.best_points)).sum(),
        })
    }

    /// The place from which the list goes on.
    fn after(&self, actor: &str, filter: Filter, cursor: &str) -> Result<usize, BadCursor> {
        let (version, last) = cursor.split_once('.').ok_or(BadCursor::Invalid)?;
        let last = last.rsplit_once('.').ok_or(BadCursor::Invalid)?.1;
        if cursor != cursor_after(version, actor, filter, last) {
            return Err(BadCursor::Invalid);
        }
        let sorted = self.sorted();
        if version != sorted.version {
            return Err(BadCursor::Stale);
        }
        let place = sorted.places.get(last).ok_or(BadCursor::Invalid)?;
        Ok(place + 1)
    }
}

/// Holds the last puzzle shown, and for which list and player that was. The IDs of
/// puzzles have no dot, see [`Puzzle::id`].
fn cursor_after(version: &str, actor: &str, filter: Filter, last: &str) -> String {
    let difficulty = filter.difficulty.map_or("all", wire::difficulty);
    let solved = match filter.solved {
        Which::All => "all",
        Which::Solved => "solved",
        Which::Unsolved => "unsolved",
    };
    let size = filter.page_size.to_string();
    let list = [version, actor, difficulty, solved, &size, last];
    let list = fnv(list.map(str::to_owned));
    format!("{version}.{list:016x}.{last}")
}

fn item(id: &str, puzzle: &Puzzle<'_>, progress: Option<&Progress>) -> PuzzleItem {
    PuzzleItem {
        puzzle: info(id, puzzle),
        match_id: progress.map(|p| p.match_id.clone()),
        attempts: progress.map_or(0, |p| p.attempts),
        solved: progress.is_some_and(|p| p.solved),
        best_points: progress.map_or(0, |p| p.best_points),
        revealed_ever: progress.is_some_and(|p| p.revealed),
    }
}

/// Who found it. This much anyone may know.
pub(crate) fn sources(puzzle: &Puzzle<'_>) -> Vec<Source> {
    refs(puzzle).into_iter().map(|r| r.kind).collect()
}

fn refs(puzzle: &Puzzle<'_>) -> Vec<SourceRef> {
    let own = puzzle.source.own.then_some(SourceRef {
        kind: Source::TkEngine,
        upstream_id: None,
    });
    let lichess = puzzle.source.lichess.map(|name| SourceRef {
        kind: Source::Lichess,
        upstream_id: Some(name.to_owned()),
    });
    own.into_iter().chain(lichess).collect()
}

/// FNV-1a, with an end after each word.
fn fnv(words: impl IntoIterator<Item = String>) -> u64 {
    let bytes = words
        .into_iter()
        .flat_map(|word| word.into_bytes().into_iter().chain([0xff]));
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}
