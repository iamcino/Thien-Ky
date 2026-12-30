//! Fixed Zobrist keys from our own seed, generated with SplitMix64.
use tk_protocol::Side;

/// One SplitMix64 step (public domain algorithm by Sebastiano Vigna).
pub(crate) const fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub(crate) struct Keys {
    /// side, kind, square
    pub piece: [[[u64; 64]; 6]; 2],
    /// Indexed by the four-bit set of castling rights.
    pub castling: [u64; 16],
    /// File of an en passant capture that is legal right now.
    pub en_passant: [u64; 8],
    pub black_to_move: u64,
}

const fn build() -> Keys {
    let mut state = 0x5468_6965_6e4b_7931; // "ThienKy1"
    let mut keys = Keys {
        piece: [[[0; 64]; 6]; 2],
        castling: [0; 16],
        en_passant: [0; 8],
        black_to_move: 0,
    };
    let mut i = 0;
    while i < 2 * 6 * 64 {
        keys.piece[i / 384][i / 64 % 6][i % 64] = next(&mut state);
        i += 1;
    }
    i = 0;
    while i < 16 {
        keys.castling[i] = next(&mut state);
        i += 1;
    }
    i = 0;
    while i < 8 {
        keys.en_passant[i] = next(&mut state);
        i += 1;
    }
    keys.black_to_move = next(&mut state);
    keys
}

pub(crate) static KEYS: Keys = build();

pub(crate) const fn side_index(side: Side) -> usize {
    match side {
        Side::White => 0,
        Side::Black => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_are_distinct_and_non_zero() {
        let mut all: Vec<u64> = KEYS.piece.iter().flatten().flatten().copied().collect();
        all.extend(KEYS.castling);
        all.extend(KEYS.en_passant);
        all.push(KEYS.black_to_move);
        assert_eq!(all.len(), 768 + 16 + 8 + 1);
        assert!(!all.contains(&0));
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
    }
}
