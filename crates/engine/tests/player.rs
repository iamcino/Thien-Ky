//! The engine through the seam that the Host uses.
use std::{
    num::NonZeroU64,
    thread,
    time::{Duration, Instant},
};

use tk_engine::{Player, MODEL};
use tk_protocol::{DrawClaim, Move, Ruleset};
use tk_rules::{Game, Position};
use tk_search_api::{Budget, Report, Score, SearchEngine, SearchError, StopToken};

fn nodes(count: u64) -> Budget {
    Budget::Nodes(NonZeroU64::new(count).unwrap())
}

fn game(fen: &str) -> Game {
    Game::from_position(Ruleset::Fide2023, Position::from_fen(fen).unwrap())
}

fn think(game: &Game, budget: Budget) -> Report<Move> {
    Player::new(1 << 20)
        .search(game, budget, &StopToken::default())
        .unwrap()
}

#[test]
fn reports_mate_in_moves_of_the_winning_side() {
    let won = think(&game("7k/8/8/8/8/8/R7/1R4K1 w - - 0 1"), nodes(50_000));
    assert_eq!(won.score, Some(Score::MateIn(2)));
    assert_eq!(won.model_id, MODEL);
    assert_eq!(won.pv.first(), won.best.as_ref());
    assert!(!won.stopped);
    let lost = think(&game("7k/R7/8/8/8/8/8/1R4K1 b - - 0 1"), nodes(50_000));
    assert_eq!(lost.score, Some(Score::MateIn(-1)));
}

#[test]
fn a_finished_game_has_no_move() {
    let mated = think(&game("R5k1/5ppp/8/8/8/8/8/6K1 b - - 0 1"), nodes(100));
    assert_eq!((mated.best, mated.score), (None, Some(Score::MateIn(0))));
    let stalemate = think(&game("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1"), nodes(100));
    assert_eq!(
        (stalemate.best, stalemate.score),
        (None, Some(Score::Centipawns(0)))
    );
    let mut resigned = Game::new(Ruleset::Fide2023);
    resigned.resign(tk_protocol::Side::White).unwrap();
    let report = think(&resigned, nodes(100));
    assert_eq!((report.best, report.score), (None, None));
}

#[test]
fn a_binding_move_is_the_only_choice() {
    let mut game = Game::new(Ruleset::Fide2023);
    let odd: Move = "a2a3".parse().unwrap();
    game.claim_draw(tk_protocol::Side::White, DrawClaim::Threefold, Some(odd))
        .unwrap();
    assert_eq!(game.must_play(), Some(odd));
    assert_eq!(think(&game, nodes(2_000)).best, Some(odd));
}

#[test]
fn knows_the_history_of_the_game() {
    // The same board twice before: going back again would be a draw.
    let mut game = game("6k1/8/8/8/8/8/8/R5K1 w - - 0 1");
    for mv in "a1a2 g8h8 a2a1 h8g8 a1a2 g8h8 a2a1 h8g8".split_whitespace() {
        game.play(mv.parse().unwrap()).unwrap();
    }
    let report = think(&game, nodes(20_000));
    let mut after = game.clone();
    after.play(report.best.unwrap()).unwrap();
    assert!(after.claimable_now().is_empty());
}

#[test]
fn a_cancelled_token_ends_it() {
    let stop = StopToken::default();
    stop.cancel();
    let mut player = Player::new(1 << 20);
    let game = Game::new(Ruleset::CasualV1);
    assert_eq!(
        player.search(&game, nodes(100), &stop).unwrap_err(),
        SearchError::Cancelled
    );
    // The next job has its own token.
    assert!(player
        .search(&game, nodes(100), &StopToken::default())
        .is_ok());
}

#[test]
fn keeps_to_its_time_and_tells_when_it_was_stopped() {
    let game = Game::new(Ruleset::CasualV1);
    let started = Instant::now();
    let report = think(&game, Budget::Millis(NonZeroU64::new(80).unwrap()));
    let spent = started.elapsed();
    assert!(spent >= Duration::from_millis(75), "{spent:?}");
    assert!(spent < Duration::from_millis(1_000), "{spent:?}");
    assert!(report.best.is_some() && !report.stopped);

    let stop = StopToken::default();
    let token = stop.clone();
    let waiting = thread::spawn(move || {
        thread::sleep(Duration::from_millis(60));
        token.cancel();
    });
    let report = Player::new(1 << 20)
        .search(&game, nodes(u64::MAX), &stop)
        .unwrap();
    waiting.join().unwrap();
    assert!(report.stopped && report.best.is_some());
}

#[test]
fn more_threads_search_more() {
    let game = Game::new(Ruleset::CasualV1);
    let report = Player::new(1 << 20)
        .with_threads(3)
        .search(&game, nodes(60_000), &StopToken::default())
        .unwrap();
    // One thread would stop at exactly the limit.
    assert!(report.nodes >= 60_000 && report.best.is_some());
    assert!(report.nodes < 70_000, "{}", report.nodes);
}
