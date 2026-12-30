//! Slow second opinion for move generation. It shares nothing with `tk-rules`:
//! an 8x8 array of FEN letters, pseudo-legal moves, a full copy for each move,
//! and "can the enemy take the king next?" as the only legality test.

#[derive(Clone)]
pub struct Reference {
    /// `grid[rank][file]`, `b'.'` when empty.
    grid: [[u8; 8]; 8],
    white: bool,
    castling: String,
    en_passant: Option<(i32, i32)>,
}

/// From (file, rank), to (file, rank), promotion letter or 0.
type PseudoMove = ((i32, i32), (i32, i32), u8);

const ORTHOGONAL: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const DIAGONAL: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

impl Reference {
    pub fn new(fen: &str) -> Self {
        let mut fields = fen.split_whitespace();
        let mut grid = [[b'.'; 8]; 8];
        for (i, row) in fields.next().unwrap().split('/').enumerate() {
            let mut file = 0;
            for c in row.bytes() {
                if c.is_ascii_digit() {
                    file += usize::from(c - b'0');
                } else {
                    grid[7 - i][file] = c;
                    file += 1;
                }
            }
        }
        let white = fields.next().unwrap() == "w";
        let castling = fields.next().unwrap().to_owned();
        let en_passant = match fields.next().unwrap().as_bytes() {
            [f, r] => Some((i32::from(f - b'a'), i32::from(r - b'1'))),
            _ => None,
        };
        Self {
            grid,
            white,
            castling,
            en_passant,
        }
    }

    fn get(&self, f: i32, r: i32) -> Option<u8> {
        ((0..8).contains(&f) && (0..8).contains(&r)).then(|| self.grid[r as usize][f as usize])
    }

    fn enemy_or_empty(&self, piece: u8) -> bool {
        piece == b'.' || piece.is_ascii_uppercase() != self.white
    }

    fn pseudo(&self) -> Vec<PseudoMove> {
        let mut out = Vec::new();
        for r in 0..8 {
            for f in 0..8 {
                let piece = self.grid[r as usize][f as usize];
                if piece == b'.' || piece.is_ascii_uppercase() != self.white {
                    continue;
                }
                let mut slide = |dirs: &[(i32, i32)], reach: i32| {
                    for (df, dr) in dirs {
                        for n in 1..=reach {
                            let to = (f + df * n, r + dr * n);
                            match self.get(to.0, to.1) {
                                Some(p) if self.enemy_or_empty(p) => {
                                    out.push(((f, r), to, 0));
                                    if p != b'.' {
                                        break;
                                    }
                                }
                                _ => break,
                            }
                        }
                    }
                };
                match piece.to_ascii_lowercase() {
                    b'r' => slide(&ORTHOGONAL, 7),
                    b'b' => slide(&DIAGONAL, 7),
                    b'q' => {
                        slide(&ORTHOGONAL, 7);
                        slide(&DIAGONAL, 7);
                    }
                    b'k' => {
                        slide(&ORTHOGONAL, 1);
                        slide(&DIAGONAL, 1);
                    }
                    b'n' => {
                        for df in -2..=2_i32 {
                            for dr in -2..=2_i32 {
                                if df.abs() + dr.abs() == 3 {
                                    slide(&[(df, dr)], 1);
                                }
                            }
                        }
                    }
                    _ => {
                        let up = if self.white { 1 } else { -1 };
                        let home = if self.white { 1 } else { 6 };
                        let mut targets = Vec::new();
                        if self.get(f, r + up) == Some(b'.') {
                            targets.push((f, r + up));
                            if r == home && self.get(f, r + 2 * up) == Some(b'.') {
                                targets.push((f, r + 2 * up));
                            }
                        }
                        for df in [-1, 1] {
                            let to = (f + df, r + up);
                            if let Some(p) = self.get(to.0, to.1) {
                                if (p != b'.' && self.enemy_or_empty(p))
                                    || self.en_passant == Some(to)
                                {
                                    targets.push(to);
                                }
                            }
                        }
                        for to in targets {
                            if to.1 == 0 || to.1 == 7 {
                                out.extend(b"qrbn".map(|p| ((f, r), to, p)));
                            } else {
                                out.push(((f, r), to, 0));
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn after(&self, from: (i32, i32), to: (i32, i32), promotion: u8) -> Self {
        let mut next = self.clone();
        let piece = self.grid[from.1 as usize][from.0 as usize];
        next.grid[from.1 as usize][from.0 as usize] = b'.';
        if piece.eq_ignore_ascii_case(&b'p') && self.en_passant == Some(to) && from.0 != to.0 {
            next.grid[from.1 as usize][to.0 as usize] = b'.';
        }
        next.grid[to.1 as usize][to.0 as usize] = match promotion {
            0 => piece,
            p if self.white => p.to_ascii_uppercase(),
            p => p,
        };
        if piece.eq_ignore_ascii_case(&b'k') && (to.0 - from.0).abs() == 2 {
            let row = &mut next.grid[from.1 as usize];
            let (corner, beside) = if to.0 == 6 { (7, 5) } else { (0, 3) };
            row[beside] = row[corner];
            row[corner] = b'.';
        }
        next.en_passant = (piece.eq_ignore_ascii_case(&b'p') && (to.1 - from.1).abs() == 2)
            .then_some((from.0, (from.1 + to.1) / 2));
        for square in [from, to] {
            let gone = match square {
                (4, 0) => "KQ",
                (0, 0) => "Q",
                (7, 0) => "K",
                (4, 7) => "kq",
                (0, 7) => "q",
                (7, 7) => "k",
                _ => "",
            };
            next.castling.retain(|c| !gone.contains(c));
        }
        next.white = !self.white;
        next
    }

    /// Whether the side to move could take the enemy king, or land on `square`.
    fn hits(&self, square: Option<(i32, i32)>) -> bool {
        let king = if self.white { b'k' } else { b'K' };
        self.pseudo().iter().any(|(_, to, _)| match square {
            Some(s) => *to == s,
            None => self.grid[to.1 as usize][to.0 as usize] == king,
        })
    }

    pub fn in_check(&self) -> bool {
        let mut flipped = self.clone();
        flipped.white = !self.white;
        flipped.hits(None)
    }

    /// Legal moves in UCI notation, sorted.
    pub fn legal(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .pseudo()
            .into_iter()
            .filter(|&(from, to, p)| !self.after(from, to, p).hits(None))
            .map(|(from, to, p)| uci(from, to, p))
            .collect();
        let (row, king, rook) = if self.white {
            (0, b'K', b'R')
        } else {
            (7, b'k', b'r')
        };
        for (letter, to, corner, empty) in [('k', 6, 7, vec![5, 6]), ('q', 2, 0, vec![1, 2, 3])] {
            let letter = if self.white {
                letter.to_ascii_uppercase()
            } else {
                letter
            };
            let line = self.grid[row as usize];
            if !self.castling.contains(letter)
                || line[4] != king
                || line[corner] != rook
                || empty.iter().any(|&f: &usize| line[f] != b'.')
            {
                continue;
            }
            // Walk the king across; it may not be capturable on any square.
            let safe = [4, (4 + to) / 2, to].into_iter().all(|f| {
                let mut stand = self.clone();
                stand.grid[row as usize][4] = b'.';
                stand.grid[row as usize][f as usize] = king;
                !stand.in_check()
            });
            if safe {
                out.push(uci((4, row), (to, row), 0));
            }
        }
        out.sort();
        out
    }

    pub fn play(&self, uci: &str) -> Self {
        let b = uci.as_bytes();
        let sq = |i: usize| (i32::from(b[i] - b'a'), i32::from(b[i + 1] - b'1'));
        self.after(sq(0), sq(2), b.get(4).copied().unwrap_or(0))
    }

    pub fn perft(&self, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let moves = self.legal();
        moves.iter().map(|m| self.play(m).perft(depth - 1)).sum()
    }

    /// Placement, side and castling, in FEN order.
    pub fn first_fields(&self) -> String {
        let rows: Vec<String> = self
            .grid
            .iter()
            .rev()
            .map(|row| {
                let mut text = String::from_utf8(row.to_vec()).unwrap();
                for n in (1..=8).rev() {
                    text = text.replace(&".".repeat(n), &n.to_string());
                }
                text
            })
            .collect();
        let castling = if self.castling.is_empty() {
            "-"
        } else {
            &self.castling
        };
        let side = if self.white { "w" } else { "b" };
        format!("{} {side} {castling}", rows.join("/"))
    }
}

fn uci(from: (i32, i32), to: (i32, i32), promotion: u8) -> String {
    let mut out = String::new();
    for (f, r) in [from, to] {
        out.push(char::from(b'a' + f as u8));
        out.push(char::from(b'1' + r as u8));
    }
    if promotion != 0 {
        out.push(char::from(promotion));
    }
    out
}
