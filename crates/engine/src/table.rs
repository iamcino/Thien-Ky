//! Transposition table of a fixed size, shared by several threads without locks.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use tk_protocol::{Move, Promotion, Square};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Bound {
    /// Only the move is of use, for ordering.
    Order,
    Exact,
    /// The true score is at least this.
    Lower,
    /// The true score is at most this.
    Upper,
}

#[derive(Clone, Copy)]
pub(crate) struct Entry {
    /// The search that wrote this row. 0 means empty.
    search: u16,
    pub score: i16,
    pub depth: u8,
    pub bound: Bound,
    /// 0 for none, see [`pack_move`].
    mv: u16,
}

/// Never 0, because a move does not stay on its square.
fn pack_move(mv: Move) -> u16 {
    let promotion = match mv.promotion {
        None => 0,
        Some(Promotion::Queen) => 1,
        Some(Promotion::Rook) => 2,
        Some(Promotion::Bishop) => 3,
        Some(Promotion::Knight) => 4,
    };
    u16::from(mv.from.index()) | u16::from(mv.to.index()) << 6 | promotion << 12
}

fn unpack_move(data: u16) -> Option<Move> {
    let square = |index: u16| Square::new((index % 8) as u8, (index / 8 % 8) as u8);
    let promotion = match data >> 12 {
        1 => Some(Promotion::Queen),
        2 => Some(Promotion::Rook),
        3 => Some(Promotion::Bishop),
        4 => Some(Promotion::Knight),
        _ => None,
    };
    let (from, to) = (square(data & 63)?, square(data >> 6 & 63)?);
    (from != to).then_some(Move {
        from,
        to,
        promotion,
    })
}

impl Entry {
    /// The best move known. Two positions can share a key by chance, so check
    /// that it is legal before playing it.
    pub fn mv(&self) -> Option<Move> {
        unpack_move(self.mv)
    }

    fn pack(self) -> u64 {
        u64::from(self.search)
            | u64::from(self.score as u16) << 16
            | u64::from(self.mv) << 32
            | u64::from(self.depth) << 48
            | (self.bound as u64) << 56
    }

    fn unpack(data: u64) -> Self {
        Self {
            search: data as u16,
            score: (data >> 16) as i16,
            mv: (data >> 32) as u16,
            depth: (data >> 48) as u8,
            bound: match data >> 56 {
                0 => Bound::Order,
                1 => Bound::Exact,
                2 => Bound::Lower,
                _ => Bound::Upper,
            },
        }
    }
}

/// Two threads may write a row at once and leave half of each. The key is mixed
/// with the data, so such a row fits no key and counts as empty.
#[derive(Default)]
struct Slot {
    mixed: AtomicU64,
    data: AtomicU64,
}

impl Slot {
    fn load(&self) -> (u64, Entry) {
        let data = self.data.load(Relaxed);
        (self.mixed.load(Relaxed) ^ data, Entry::unpack(data))
    }

    fn store(&self, key: u64, entry: Entry) {
        let data = entry.pack();
        self.mixed.store(key ^ data, Relaxed);
        self.data.store(data, Relaxed);
    }
}

/// Each pair has one row that prefers deep results and one that is always
/// overwritten. A new result for the same position replaces the old one. Rows of an earlier game count as empty, so a result depends on
/// the input alone.
pub(crate) struct Table {
    pairs: Vec<[Slot; 2]>,
    search: u16,
    /// The first search still in use. Equal to `search` when all else is forgotten.
    since: u16,
}

impl Table {
    /// The largest power of two that fits in `bytes`, or in the memory that the
    /// system grants. 0 turns the table off.
    pub fn new(bytes: usize) -> Self {
        let most = bytes / size_of::<[Slot; 2]>();
        let mut count = if most == 0 { 0 } else { 1 << most.ilog2() };
        let mut pairs = Vec::new();
        while count > 0 && pairs.try_reserve_exact(count).is_err() {
            count /= 2;
        }
        pairs.resize_with(count, Default::default);
        Self {
            pairs,
            search: 0,
            since: 0,
        }
    }

    pub fn bytes(&self) -> usize {
        self.pairs.len() * size_of::<[Slot; 2]>()
    }

    /// `keep` goes on using what earlier searches of the same game found.
    pub fn start_search(&mut self, keep: bool) {
        self.search = self.search.wrapping_add(1);
        if self.search == 0 {
            self.pairs.fill_with(Default::default);
            self.search = 1;
            self.since = 1;
        }
        if !keep {
            self.since = self.search;
        }
    }

    fn slot(&self, key: u64) -> Option<usize> {
        (!self.pairs.is_empty()).then(|| key as usize & (self.pairs.len() - 1))
    }

    fn live(&self, entry: &Entry) -> bool {
        entry.search >= self.since && entry.search != 0
    }

    pub fn get(&self, key: u64) -> Option<Entry> {
        let pair = &self.pairs[self.slot(key)?];
        pair.iter()
            .map(Slot::load)
            .find(|(k, e)| *k == key && self.live(e))
            .map(|(_, e)| e)
    }

    pub fn put(&self, key: u64, depth: u8, bound: Bound, score: i16, mv: Option<Move>) {
        let Some(slot) = self.slot(key) else {
            return;
        };
        let search = self.search;
        let pair = &self.pairs[slot];
        let known = [pair[0].load(), pair[1].load()];
        let same = |(k, e): &(u64, Entry)| *k == key && self.live(e);
        // A mere hint must not erase a usable score of this very position.
        if bound == Bound::Order && known.iter().any(|e| same(e) && e.1.bound != Bound::Order) {
            return;
        }
        let deep = &known[0];
        let index = usize::from(!(same(deep) || deep.1.search != search || deep.1.depth <= depth));
        let old = known.iter().find(|e| same(e)).map_or(0, |e| e.1.mv);
        if index == 0 && !same(deep) {
            pair[1].store(deep.0, deep.1);
        }
        pair[index].store(
            key,
            Entry {
                search,
                score,
                depth,
                bound,
                mv: mv.map_or(old, pack_move),
            },
        );
    }

    /// Used rows of this search, in thousandths, from a sample.
    pub fn full(&self) -> usize {
        let sample = &self.pairs[..self.pairs.len().min(500)];
        let used = sample
            .iter()
            .flatten()
            .filter(|slot| slot.load().1.search == self.search)
            .count();
        used * 1000 / (2 * sample.len()).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_within_the_memory_limit() {
        for bytes in [0, 1, 47, 1 << 20, (64 << 20) - 1, 64 << 20] {
            let table = Table::new(bytes);
            assert!(table.bytes() <= bytes);
            assert!(bytes < 1024 || table.bytes() > bytes / 2);
        }
        let mut off = Table::new(0);
        off.start_search(false);
        off.put(1, 1, Bound::Exact, 5, None);
        assert!(off.get(1).is_none());
        assert_eq!(off.full(), 0);
    }

    #[test]
    fn every_move_survives_packing() {
        for from in 0..64u8 {
            for to in (0..64u8).filter(|&to| to != from) {
                for promotion in [
                    None,
                    Some(Promotion::Queen),
                    Some(Promotion::Rook),
                    Some(Promotion::Bishop),
                    Some(Promotion::Knight),
                ] {
                    let square = |i: u8| Square::new(i % 8, i / 8).unwrap();
                    let mv = Move {
                        from: square(from),
                        to: square(to),
                        promotion,
                    };
                    assert_eq!(unpack_move(pack_move(mv)), Some(mv));
                }
            }
        }
        assert_eq!(unpack_move(0), None);
    }

    /// The search number comes round after 65,535 searches.
    #[test]
    fn an_old_row_never_comes_back_to_life() {
        let mut table = Table::new(size_of::<[Slot; 2]>());
        table.start_search(false);
        table.put(1, 9, Bound::Exact, 50, None);
        for _ in 0..70_000 {
            table.start_search(false);
            assert!(table.get(1).is_none());
        }
        table.put(1, 9, Bound::Exact, 50, None);
        for _ in 0..70_000 {
            table.start_search(true);
        }
        table.put(2, 1, Bound::Exact, 7, None);
        assert_eq!(table.get(2).unwrap().score, 7);
    }

    #[test]
    fn keeps_the_deepest_and_forgets_the_previous_game() {
        let mut table = Table::new(size_of::<[Slot; 2]>());
        table.start_search(false);
        let mv = "e7e8n".parse().ok();
        table.put(1, 9, Bound::Exact, 50, mv);
        table.put(2, 3, Bound::Lower, 20, None);
        table.put(3, 2, Bound::Upper, -7, None);
        let deep = table.get(1).unwrap();
        assert_eq!((deep.score, deep.depth, deep.mv()), (50, 9, mv));
        assert!(table.get(2).is_none());
        assert_eq!(table.get(3).unwrap().bound, Bound::Upper);
        table.put(1, 0, Bound::Order, 0, None);
        assert_eq!(table.get(1).unwrap().score, 50);
        table.start_search(true);
        assert_eq!(table.get(1).unwrap().score, 50);
        table.start_search(false);
        assert!(table.get(1).is_none());
    }
}
