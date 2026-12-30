//! Reading `position` and `go`.
use std::time::Duration;

use tk_engine::{Clock, Limits, Line};
use tk_protocol::{Move, Side};
use tk_rules::Position;

/// The words after `position`. An error leaves nothing half done.
pub fn position(words: &[&str]) -> Result<Line, String> {
    let moves_at = words.iter().position(|&word| word == "moves");
    let (setup, moves) = match moves_at {
        Some(at) => (&words[..at], &words[at + 1..]),
        None => (words, &[][..]),
    };
    let start = match setup {
        ["startpos"] => Position::start(),
        ["fen", fields @ ..] => from_fen(fields)?,
        _ => return Err("expected startpos or fen".to_owned()),
    };
    let mut line = Line::new(start);
    for (index, word) in moves.iter().enumerate() {
        let wrong = || format!("move {} ({}) cannot be played", index + 1, shown(word));
        let mv: Move = word.parse().map_err(|_| wrong())?;
        line.play(mv).map_err(|_| wrong())?;
    }
    Ok(line)
}

/// Many programs leave out the counters or start counting moves at 0.
fn from_fen(fields: &[&str]) -> Result<Position, String> {
    let mut fields = fields.to_vec();
    if fields.len() == 4 {
        fields.extend(["0", "1"]);
    }
    if fields.len() == 6 && fields[5] == "0" {
        fields[5] = "1";
    }
    Position::from_fen(&fields.join(" ")).map_err(|error| error.to_string())
}

/// Safe to print back: short, and without control characters.
pub fn shown(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(20)
        .collect::<String>()
}

/// The words after `go`.
#[derive(Debug, Default, PartialEq)]
pub struct Go {
    pub limits: Limits,
    pub only: Vec<Move>,
    /// Hold back `bestmove` until `stop`.
    pub wait: bool,
    /// Enough to find a mate in this many moves.
    pub mate: Option<u32>,
}

/// Words that let a search end by itself.
pub const LIMITS: [&str; 8] = [
    "wtime", "btime", "winc", "binc", "depth", "nodes", "mate", "movetime",
];

const KEYWORDS: [&str; 12] = [
    "searchmoves",
    "ponder",
    "wtime",
    "btime",
    "winc",
    "binc",
    "movestogo",
    "depth",
    "nodes",
    "mate",
    "movetime",
    "infinite",
];

/// Values that make no sense are read as the nearest one that does. Programs do
/// send negative clocks.
pub fn go(words: &[&str], side: Side, overhead: Duration, threads: usize) -> Go {
    let mut out = Go::default();
    out.limits.threads = threads;
    let mut time = [None; 2];
    let mut increment = [None; 2];
    let mut moves_to_go = None;
    let mut move_time = None;
    let mut words = words.iter().copied().peekable();
    while let Some(word) = words.next() {
        match word {
            "infinite" | "ponder" => out.wait = true,
            "searchmoves" => {
                while let Some(word) = words.next_if(|word| !KEYWORDS.contains(word)) {
                    out.only.extend(word.parse::<Move>());
                }
            }
            _ if KEYWORDS.contains(&word) => {
                let Some(value) = words
                    .next_if(|word| !KEYWORDS.contains(word))
                    .and_then(number)
                else {
                    continue;
                };
                let small = u32::try_from(value).unwrap_or(u32::MAX);
                match word {
                    "wtime" => time[0] = Some(Duration::from_millis(value)),
                    "btime" => time[1] = Some(Duration::from_millis(value)),
                    "winc" => increment[0] = Some(Duration::from_millis(value)),
                    "binc" => increment[1] = Some(Duration::from_millis(value)),
                    "movestogo" => moves_to_go = Some(small),
                    "depth" => out.limits.depth = small.max(1),
                    "nodes" => out.limits.nodes = value.max(1),
                    "mate" => out.mate = Some(small.max(1)),
                    _ => move_time = Some(Duration::from_millis(value)),
                }
            }
            _ => {}
        }
    }
    let own = usize::from(side == Side::Black);
    // With only the other clock given, assume both have the same. With only an
    // increment, that is all there is.
    let left = time[own].or(time[1 - own]);
    let left = left.or(increment[own]
        .or(increment[1 - own])
        .map(|_| Duration::ZERO));
    if let Some(left) = left.filter(|_| !out.wait) {
        let share = Clock {
            left,
            increment: increment[own].unwrap_or_default(),
            moves_to_go,
        }
        .share(overhead);
        out.limits.time = Some(share.most);
        out.limits.aim = Some(share.aim);
    }
    if let Some(limit) = move_time.filter(|_| !out.wait) {
        let limit = limit.saturating_sub(overhead).max(Duration::from_millis(1));
        out.limits.time = Some(out.limits.time.map_or(limit, |time| time.min(limit)));
    }
    out
}

/// A whole number of any size, kept within what fits.
fn number(word: &str) -> Option<u64> {
    let (negative, digits) = match word.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, word),
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // Longer than any clock, and far from overflowing when added up.
    const MOST: u64 = 1 << 50;
    Some(if negative {
        0
    } else {
        digits.parse().map_or(MOST, |value: u64| value.min(MOST))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, side: Side) -> Go {
        let words: Vec<&str> = text.split_whitespace().collect();
        go(&words, side, Duration::from_millis(20), 1)
    }

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn reads_limits() {
        let go = read("depth 7 nodes 5000 movetime 120", Side::White);
        assert_eq!((go.limits.depth, go.limits.nodes), (7, 5_000));
        assert_eq!(go.limits.time, Some(ms(100)));
        assert_eq!(go.limits.aim, None);
        assert!(!go.wait);
        assert_eq!(read("mate 3", Side::White).mate, Some(3));
        assert_eq!(read("nodes 0 depth 0", Side::White).limits.nodes, 1);
        assert_eq!(read("depth 0", Side::White).limits.depth, 1);
    }

    #[test]
    fn uses_the_clock_of_the_side_to_move() {
        let text = "wtime 60000 btime 1000 winc 0 binc 0";
        let (white, black) = (read(text, Side::White), read(text, Side::Black));
        assert!(white.limits.time > black.limits.time);
        assert!(black.limits.time.unwrap() < ms(1_000));
        assert_eq!(
            read("wtime 1000", Side::Black).limits,
            read("btime 1000", Side::Black).limits
        );
    }

    #[test]
    fn strange_numbers_do_no_harm() {
        for text in [
            "wtime -50 btime -50",
            "wtime 99999999999999999999999999 btime 1",
            "wtime winc btime binc",
            "movetime",
            "movetime -1",
            "nodes x depth y",
            "movestogo 0 wtime 100",
            "wtime 100 movestogo 99999999999",
            "winc 99999999999999999999 wtime 99999999999999999999",
        ] {
            for side in [Side::White, Side::Black] {
                let _ = read(text, side);
            }
        }
        assert_eq!(read("wtime -50", Side::White).limits.time, Some(ms(1)));
        assert_eq!(read("movetime -1", Side::White).limits.time, Some(ms(1)));
    }

    #[test]
    fn waits_for_stop_without_a_time_limit() {
        for text in [
            "infinite",
            "ponder wtime 1000 btime 1000",
            "infinite movetime 5",
        ] {
            let go = read(text, Side::White);
            assert!(go.wait);
            assert_eq!(go.limits.time, None);
        }
    }

    #[test]
    fn reads_root_moves_up_to_the_next_word() {
        let go = read("searchmoves e2e4 d2d4 zz depth 3", Side::White);
        assert_eq!(go.only.len(), 2);
        assert_eq!(go.limits.depth, 3);
    }

    #[test]
    fn reads_positions() {
        let read = |text: &str| position(&text.split_whitespace().collect::<Vec<_>>());
        assert_eq!(read("startpos moves e2e4 e7e5").unwrap().moves().len(), 2);
        let line = read("fen 4k3/P7/8/8/8/8/8/4K3 w - - 0 0 moves a7a8n").unwrap();
        assert!(line.position().to_fen().starts_with("N3k3/"));
        assert!(read("fen 4k3/P7/8/8/8/8/8/4K3 w - -").is_ok());
        for bad in [
            "",
            "moves e2e4",
            "startpos e2e4",
            "startpos moves e2e5",
            "startpos moves e2e4 0000",
            "startpos moves e2e4 e2e4",
            "fen",
            "fen x y z",
            "fen 8/8/8/8/8/8/8/8 w - - 0 1",
            "fen 4k3/P7/8/8/8/8/8/4K3 w - - 0 1 moves a7a8",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}
