//! Every way a game ends, by FIDE article.
use tk_protocol::{
    Command, DrawClaim, FinishReason as R, Move, Outcome, Ruleset, Side, Side::Black, Side::White,
};
use tk_rules::{
    Applied, ClaimDecision, Game, GameClock, GameRecord, Position, RecordError, RuleError,
};

fn mv(text: &str) -> Move {
    text.parse().unwrap()
}

fn game(fen: &str) -> Game {
    Game::from_position(Ruleset::Fide2023, Position::from_fen(fen).unwrap())
}

fn play(game: &mut Game, moves: &str) -> Option<Outcome> {
    let mut last = None;
    for text in moves.split_whitespace() {
        last = game
            .play(mv(text))
            .unwrap_or_else(|e| panic!("{text}: {e}"));
    }
    last
}

fn draw(reason: R) -> Outcome {
    Outcome::Draw { reason }
}

fn win(winner: Side, reason: R) -> Outcome {
    Outcome::Win { winner, reason }
}

/// Four plies that return to the same position.
const SHUFFLE: &str = "g1f3 g8f6 f3g1 f6g8 ";

#[test]
fn checkmate_and_stalemate() {
    let mut g = Game::new(Ruleset::Fide2023);
    assert_eq!(
        play(&mut g, "f2f3 e7e5 g2g4 d8h4"),
        Some(win(Black, R::Checkmate))
    );
    assert_eq!(g.play(mv("a2a3")), Err(RuleError::Finished));
    assert_eq!(g.resign(White), Err(RuleError::Finished));
    assert_eq!(g.flag_fall(White), Err(RuleError::Finished));
    assert!(g.legal_moves().is_empty());

    let mut g = game("k7/8/1K6/8/8/8/8/2Q5 w - - 0 1");
    assert_eq!(play(&mut g, "c1c7"), Some(draw(R::Stalemate)));
    // Set up already over.
    assert_eq!(
        game("k7/2Q5/1K6/8/8/8/8/8 b - - 0 1").outcome(),
        Some(draw(R::Stalemate))
    );
    // Checkmate by en passant and by castling.
    let mut g = game("8/8/8/8/8/8/7R/k3K2R w K - 0 1");
    assert_eq!(play(&mut g, "e1g1"), Some(win(White, R::Checkmate)));
}

#[test]
fn seventy_five_moves_is_automatic_and_yields_to_checkmate() {
    let mut g = game("7k/8/6K1/8/8/8/8/R7 w - - 148 90");
    assert_eq!(play(&mut g, "a1a2"), None);
    assert_eq!(play(&mut g, "h8g8"), Some(draw(R::SeventyFiveMoveRule)));

    // The 150th ply gives mate: the win stands (Article 9.6.2).
    let mut g = game("7k/8/6K1/8/8/8/8/R7 w - - 149 90");
    assert_eq!(play(&mut g, "a1a8"), Some(win(White, R::Checkmate)));

    // One ply too late: the game was already drawn.
    let mut g = game("7k/8/6K1/8/8/8/8/R7 w - - 149 90");
    assert_eq!(play(&mut g, "a1a2"), Some(draw(R::SeventyFiveMoveRule)));
    assert_eq!(g.play(mv("h8g8")), Err(RuleError::Finished));

    // A capture on the last ply resets the count.
    let mut g = game("7k/8/6K1/8/8/8/p6P/R7 w - - 149 90");
    assert_eq!(play(&mut g, "a1a2"), None);
}

#[test]
fn threefold_waits_for_a_claim_and_fivefold_does_not() {
    let mut g = Game::new(Ruleset::Fide2023);
    play(&mut g, SHUFFLE);
    assert_eq!(g.claimable_now(), []);
    // Third time after the next cycle; nothing ends by itself.
    assert_eq!(play(&mut g, SHUFFLE), None);
    assert_eq!(g.claimable_now(), [DrawClaim::Threefold]);
    // Four times: still only a claim. Five times: over.
    assert_eq!(play(&mut g, SHUFFLE), None);
    assert_eq!(play(&mut g, "g1f3 g8f6 f3g1"), None);
    assert_eq!(play(&mut g, "f6g8"), Some(draw(R::FivefoldRepetition)));
}

#[test]
fn threefold_claims_need_the_move_and_the_right_moment() {
    let mut g = Game::new(Ruleset::Fide2023);
    play(&mut g, SHUFFLE);
    play(&mut g, SHUFFLE);
    let claim = DrawClaim::Threefold;
    assert_eq!(
        g.clone().claim_draw(Black, claim, None),
        Err(RuleError::NotYourTurn)
    );
    assert_eq!(
        g.clone().claim_draw(White, claim, None),
        Ok(ClaimDecision::Accepted(draw(R::ThreefoldClaim)))
    );
    // Playing on loses this claim, but the next position now repeats too.
    play(&mut g, "g1f3");
    assert_eq!(g.claimable_now(), [DrawClaim::Threefold]);
}

#[test]
fn intended_move_claims() {
    // One ply before the third occurrence.
    let mut g = Game::new(Ruleset::Fide2023);
    play(&mut g, SHUFFLE);
    play(&mut g, "g1f3 g8f6 f3g1");
    let claim = DrawClaim::Threefold;
    assert_eq!(g.claimable_now(), []);
    assert_eq!(g.claimable_by_move(), [(claim, mv("f6g8"))]);
    assert_eq!(
        g.clone().claim_draw(Black, claim, Some(mv("f6g8"))),
        Ok(ClaimDecision::Accepted(draw(R::ThreefoldClaim)))
    );
    // An illegal announcement changes nothing.
    let before = g.clone();
    assert_eq!(
        g.claim_draw(Black, claim, Some(mv("f6f5"))),
        Err(RuleError::IllegalMove)
    );
    assert_eq!(g, before);

    // A wrong claim: the announced move is binding (Article 9.5.3).
    let wrong = Some(mv("f6e4"));
    assert_eq!(
        g.claim_draw(Black, claim, wrong),
        Ok(ClaimDecision::Rejected { must_play: wrong })
    );
    assert_eq!(g.legal_moves(), [mv("f6e4")]);
    assert_eq!(g.play(mv("f6g8")), Err(RuleError::IllegalMove));
    assert_eq!(
        g.claim_draw(Black, claim, None),
        Err(RuleError::InvalidClaim)
    );
    assert_eq!(g.play(mv("f6e4")), Ok(None));
    assert_eq!(g.must_play(), None);
    // All of White's moves are back, less e2e4, which the knight now blocks.
    assert_eq!(g.legal_moves().len(), 19);
}

#[test]
fn a_rejected_claim_stands_as_a_draw_offer() {
    let mut g = Game::new(Ruleset::Fide2023);
    // Nobody can agree a draw yet, so nothing is left open.
    g.claim_draw(White, DrawClaim::Threefold, None).unwrap();
    assert_eq!(g.draw_offer(), None);
    play(&mut g, "e2e4 e7e5");
    let intended = Some(mv("g1f3"));
    g.claim_draw(White, DrawClaim::Threefold, intended).unwrap();
    assert_eq!(g.draw_offer(), Some(White));
    assert_eq!(Game::from_record(&g.record()).unwrap(), g);
    play(&mut g, "g1f3");
    assert_eq!(g.answer_draw(Black, true), Ok(Some(draw(R::Agreement))));
}

#[test]
fn fifty_move_claims() {
    let claim = DrawClaim::FiftyMove;
    let ready = game("7k/8/6K1/8/8/8/8/R7 w - - 100 90");
    assert_eq!(ready.outcome(), None);
    assert_eq!(ready.claimable_now(), [claim]);
    assert_eq!(
        ready.clone().claim_draw(White, claim, None),
        Ok(ClaimDecision::Accepted(draw(R::FiftyMoveClaim)))
    );

    let mut early = game("7k/8/6K1/8/8/8/7P/R7 w - - 99 90");
    assert_eq!(early.claimable_now(), []);
    assert_eq!(
        early.clone().claim_draw(White, claim, None),
        Ok(ClaimDecision::Rejected { must_play: None })
    );
    assert_eq!(
        early.clone().claim_draw(White, claim, Some(mv("a1a2"))),
        Ok(ClaimDecision::Accepted(draw(R::FiftyMoveClaim)))
    );
    // A pawn move resets the count, so it cannot support the claim.
    assert_eq!(
        early.claim_draw(White, claim, Some(mv("h2h3"))),
        Ok(ClaimDecision::Rejected {
            must_play: Some(mv("h2h3"))
        })
    );
}

#[test]
fn repetition_compares_rights_not_just_pieces() {
    // The king's trip loses castling, so the first position does not count.
    let mut g = game("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
    let trip = "e1e2 e8e7 e2e1 e7e8 ";
    play(&mut g, trip);
    play(&mut g, trip);
    assert_eq!(g.claimable_now(), []);
    play(&mut g, trip);
    assert_eq!(g.claimable_now(), [DrawClaim::Threefold]);

    // En passant was possible the first time only.
    let mut g = game("4k3/8/8/8/3p4/8/4P3/4K3 w - - 0 1");
    play(&mut g, "e2e4 e8d8 e1d1 d8e8 d1e1");
    // Black to move, second time on the board, first without en passant.
    play(&mut g, "e8d8 e1d1 d8e8 d1e1");
    assert_eq!(g.claimable_now(), []);
    play(&mut g, "e8d8 e1d1 d8e8 d1e1");
    assert_eq!(g.claimable_now(), [DrawClaim::Threefold]);

    // A double step nobody can capture does not split the count.
    let mut g = game("4k3/8/8/8/8/8/p3P3/4K3 w - - 0 1");
    play(&mut g, "e2e4 e8d8");
    play(&mut g, "e1d1 d8e8 d1e1 e8d8");
    play(&mut g, "e1d1 d8e8 d1e1");
    assert_eq!(g.claimable_now(), [DrawClaim::Threefold]);
}

#[test]
fn draw_by_agreement() {
    let mut g = Game::new(Ruleset::Fide2023);
    assert_eq!(g.offer_draw(White), Err(RuleError::TooEarlyToAgree));
    play(&mut g, "e2e4");
    assert_eq!(g.offer_draw(White), Err(RuleError::TooEarlyToAgree));
    play(&mut g, "e7e5");
    assert_eq!(g.answer_draw(White, true), Err(RuleError::NoDrawOffer));
    g.offer_draw(White).unwrap();
    assert_eq!(g.offer_draw(White), Err(RuleError::DrawOfferPending));
    assert_eq!(g.offer_draw(Black), Err(RuleError::DrawOfferPending));
    assert_eq!(g.answer_draw(White, true), Err(RuleError::NoDrawOffer));
    // The offer survives the offerer's own move and falls with the reply.
    play(&mut g, "g1f3");
    assert_eq!(g.draw_offer(), Some(White));
    assert_eq!(
        g.clone().answer_draw(Black, true),
        Ok(Some(draw(R::Agreement)))
    );
    assert_eq!(g.clone().answer_draw(Black, false), Ok(None));
    play(&mut g, "b8c6");
    assert_eq!(g.draw_offer(), None);
}

#[test]
fn resignation_and_flag_fall_depend_on_mating_chances() {
    // Black has only a king: White cannot lose on time or by resigning.
    let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    assert_eq!(
        game(fen).flag_fall(White),
        Ok(draw(R::TimeoutNoPossibleMate))
    );
    assert_eq!(game(fen).flag_fall(Black), Ok(win(White, R::Timeout)));
    assert_eq!(game(fen).resign(White), Ok(draw(R::Resignation)));
    assert_eq!(game(fen).resign(Black), Ok(win(White, R::Resignation)));
    // A lone knight can still mate a king boxed in by its own pawn.
    let fen = "k7/p7/8/8/8/8/8/1N2K3 b - - 0 1";
    assert_eq!(game(fen).flag_fall(Black), Ok(win(White, R::Timeout)));
}

#[test]
fn dead_position_ends_the_game_at_once() {
    // The last pawn is taken.
    let mut g = game("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1");
    assert_eq!(play(&mut g, "e1e2"), Some(draw(R::DeadPosition)));
    // Only legal move takes the last piece: dead before it is played.
    assert_eq!(
        game("8/8/8/8/8/5k2/8/6qK w - - 0 1").outcome(),
        Some(draw(R::DeadPosition))
    );
}

#[test]
fn contract_commands() {
    let mut g = Game::new(Ruleset::CasualV1);
    let e4 = Command::Play(mv("e2e4"));
    assert_eq!(g.apply(Black, &e4), Err(RuleError::NotYourTurn));
    assert_eq!(g.apply(White, &e4), Ok(Applied::Done(None)));
    assert_eq!(
        g.apply(Black, &Command::Play(mv("e7e5"))),
        Ok(Applied::Done(None))
    );
    assert_eq!(
        g.apply(
            White,
            &Command::ClaimDraw {
                reason: DrawClaim::FiftyMove,
                intended: None
            }
        ),
        Ok(Applied::ClaimRejected { must_play: None })
    );
    // The claim already counts as an offer.
    assert_eq!(
        g.apply(White, &Command::OfferDraw),
        Err(RuleError::DrawOfferPending)
    );
    let yes = Command::AnswerDraw { accept: true };
    let done = Ok(Applied::Done(Some(draw(R::Agreement))));
    assert_eq!(g.clone().apply(Black, &yes), done);
    assert_eq!(
        g.apply(Black, &Command::Resign),
        Ok(Applied::Done(Some(win(White, R::Resignation))))
    );
    assert_eq!(g.apply(White, &e4), Err(RuleError::Finished));
}

#[test]
fn snapshot_shows_the_contract_view() {
    let mut g = Game::new(Ruleset::Fide2023);
    play(&mut g, SHUFFLE);
    play(&mut g, SHUFFLE);
    let mut clock = GameClock::new(60_000, 0);
    clock.start(White);
    let s = g.snapshot("m1", 8, Some((&clock).into()));
    assert_eq!((s.rev, s.side_to_move, s.legal_moves.len()), (8, White, 20));
    assert_eq!(s.claimable_draws, [DrawClaim::Threefold]);
    assert_eq!(s.fen, g.position().to_fen());
    assert_eq!(s.clock.unwrap().running, Some(White));
    assert_eq!(s.outcome, None);
}

#[test]
fn records_round_trip_with_history() {
    let mut g = Game::new(Ruleset::Fide2023);
    play(&mut g, SHUFFLE);
    play(&mut g, "g1f3 g8f6 f3g1");
    assert_eq!(Game::from_record(&g.record()).unwrap(), g);
    // The restored game still knows the earlier positions.
    let mut restored = Game::from_record(&g.record()).unwrap();
    play(&mut restored, "f6g8");
    assert_eq!(restored.claimable_now(), [DrawClaim::Threefold]);
    // FEN alone does not.
    assert_eq!(game(&restored.position().to_fen()).claimable_now(), []);

    let mut open = g.clone();
    open.offer_draw(White).unwrap();
    open.claim_draw(Black, DrawClaim::Threefold, Some(mv("f6e4")))
        .unwrap();
    assert_eq!(Game::from_record(&open.record()).unwrap(), open);

    let mut endings = vec![g.clone(); 4];
    endings[0].resign(White).unwrap();
    endings[1].flag_fall(Black).unwrap();
    endings[2]
        .claim_draw(Black, DrawClaim::Threefold, Some(mv("f6g8")))
        .unwrap();
    endings[3].offer_draw(White).unwrap();
    endings[3].answer_draw(Black, true).unwrap();
    for ended in endings {
        assert!(ended.outcome().is_some());
        assert_eq!(Game::from_record(&ended.record()).unwrap(), ended);
    }
}

#[test]
fn tampered_records_are_refused() {
    let mut g = Game::new(Ruleset::Fide2023);
    play(&mut g, "f2f3 e7e5 g2g4 d8h4");
    let mated = g.record();
    let refuse = |change: &dyn Fn(&mut GameRecord), expected: RecordError| {
        let mut record = mated.clone();
        change(&mut record);
        assert_eq!(Game::from_record(&record), Err(expected));
    };
    refuse(&|r| r.outcome = None, RecordError::Outcome);
    refuse(
        &|r| r.outcome = Some(win(White, R::Checkmate)),
        RecordError::Outcome,
    );
    refuse(&|r| r.moves.push(mv("a2a3")), RecordError::Move(4));
    refuse(&|r| r.moves[0] = mv("f2f5"), RecordError::Move(0));
    refuse(&|r| r.draw_offer = Some(White), RecordError::State);
    refuse(
        &|r| {
            r.moves.pop();
        },
        RecordError::Outcome,
    );
    refuse(
        &|r| {
            r.moves.pop();
            r.outcome = Some(draw(R::ThreefoldClaim));
        },
        RecordError::Outcome,
    );
    refuse(
        &|r| {
            r.moves.pop();
            r.outcome = Some(draw(R::TimeoutNoPossibleMate));
        },
        RecordError::Outcome,
    );
}

#[test]
fn clock_arithmetic() {
    let mut c = GameClock::new(1_000, 200);
    assert_eq!(c.elapse(500), None);
    assert_eq!(c.left(White), 1_000);
    assert!(!c.press());
    c.start(White);
    assert_eq!(c.elapse(999), None);
    assert!(c.press());
    assert_eq!((c.left(White), c.left(Black)), (201, 1_000));
    // Exactly zero is a fallen flag, and a late press does not rescue it.
    assert_eq!(c.elapse(1_000), Some(Black));
    assert!(!c.press());
    assert_eq!(c.left(Black), 0);
    c.pause();
    assert_eq!(c.elapse(5_000), None);
    c.add(White, 120_000);
    assert_eq!(c.left(White), 120_201);
    let wire = tk_protocol::Clock::from(&c);
    assert_eq!(GameClock::restore(wire, 200), c);
}
