//! How much a machine of each strength loses per move by the count of [`Judge`],
//! from games against itself. The table in `level.rs` comes from here.
//!
//! ```sh
//! cargo run --release -p tk-engine --example losses -- GAMES POINTS...
//! ```
use tk_engine::{Finish, Judge, Limits, Line, Options, Rival, Strength};
use tk_protocol::{Ruleset, Side};
use tk_rules::Game;
use tk_search_api::StopToken;

fn main() {
    let mut words = std::env::args().skip(1).map(|word| word.parse::<i32>());
    let games = words.next().and_then(Result::ok).unwrap_or(20);
    for points in words.map_while(Result::ok) {
        let (mut sum, mut square, mut count) = (0i64, 0i64, 0i64);
        for seed in 0..games as u64 {
            for slip in game(Strength::new(points), seed) {
                sum += i64::from(slip.lost);
                square += i64::from(slip.lost).pow(2);
                count += 1;
            }
        }
        let mean = sum as f64 / count.max(1) as f64;
        let spread = (square as f64 / count.max(1) as f64 - mean * mean).max(0.0);
        let error = 1.96 * (spread / count.max(1) as f64).sqrt();
        println!(
            "{points} points: {mean:.1} ± {error:.1} per move, spread {:.0}, {count} moves",
            spread.sqrt()
        );
    }
}

fn game(strength: Strength, seed: u64) -> Vec<tk_engine::Slip> {
    let stop = StopToken::default();
    let mut game = Game::new(Ruleset::CasualV1);
    let mut rivals = [Rival::new(4 << 20), Rival::new(4 << 20)];
    // A few random moves make every game another one.
    let mut random = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    for ply in 0..200 {
        let moves = game.legal_moves();
        if moves.is_empty() {
            break;
        }
        let mv = if ply < 6 {
            random = random.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
            moves[(random >> 33) as usize % moves.len()]
        } else {
            let line = Line::from(&game);
            match rivals[ply % 2].choose(
                &line,
                None,
                strength,
                seed ^ (ply as u64 % 2),
                Limits::default(),
                Options::default(),
                &stop,
                |_| {},
            ) {
                Finish::Best { mv, .. } => mv,
                Finish::NoMove => break,
            }
        };
        game.play(mv).expect("a legal move");
    }
    let line = Line::from(&game);
    let mut judge = Judge::new();
    let mut slips = Vec::new();
    for side in [Side::White, Side::Black] {
        let read = judge.read(&line, side, &stop).unwrap_or_default();
        slips.extend(read.into_iter().skip(3));
    }
    slips
}
