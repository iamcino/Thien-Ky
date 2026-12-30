use tk_protocol::START_FEN;
use tk_rules::{FenError as E, Position};

#[test]
fn rejects_each_kind_of_invalid_fen() {
    let cases = [
        ("", E::Fields),
        (
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -",
            E::Fields,
        ),
        (
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 x",
            E::Fields,
        ),
        (
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w  KQkq - 0 1",
            E::Fields,
        ),
        (
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 ",
            E::Fields,
        ),
        ("4k3/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/8/8/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/44/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/7/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/9/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/0p7/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/7pp/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/8p/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/x7/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/é7/8/8/8/8/8/4K3 w - - 0 1", E::Placement),
        ("4k3/8/8/8/8/8/8/4K3 W - - 0 1", E::SideToMove),
        ("4k3/8/8/8/8/8/8/4K3 white - - 0 1", E::SideToMove),
        ("r3k2r/8/8/8/8/8/8/R3K2R w QK - 0 1", E::CastlingSyntax),
        ("r3k2r/8/8/8/8/8/8/R3K2R w KK - 0 1", E::CastlingSyntax),
        ("r3k2r/8/8/8/8/8/8/R3K2R w K- - 0 1", E::CastlingSyntax),
        ("r3k2r/8/8/8/8/8/8/R3K2R w HAha - 0 1", E::CastlingSyntax),
        ("r3k2r/8/8/8/8/8/8/R3K2R w  - 0 1", E::CastlingSyntax),
        ("4k3/8/8/8/8/8/8/4K3 w - e9 0 1", E::EnPassantSyntax),
        ("4k3/8/8/8/8/8/8/4K3 w - E3 0 1", E::EnPassantSyntax),
        ("4k3/8/8/8/8/8/8/4K3 w - - -1 1", E::Counter),
        ("4k3/8/8/8/8/8/8/4K3 w - - +1 1", E::Counter),
        ("4k3/8/8/8/8/8/8/4K3 w - - 00 1", E::Counter),
        ("4k3/8/8/8/8/8/8/4K3 w - - 0 0", E::Counter),
        ("4k3/8/8/8/8/8/8/4K3 w - - 65536 1", E::Counter),
        ("4k3/8/8/8/8/8/8/4K3 w - - 0 4294967296", E::Counter),
        ("4k3/8/8/8/8/8/8/4K3 w - - 0.5 1", E::Counter),
        ("8/8/8/8/8/8/8/4K3 w - - 0 1", E::Kings),
        ("4k3/8/8/8/8/8/8/3KK3 w - - 0 1", E::Kings),
        ("4k2P/8/8/8/8/8/8/4K3 w - - 0 1", E::PawnRank),
        ("4k3/8/8/8/8/8/8/p3K3 w - - 0 1", E::PawnRank),
        ("4k3/8/8/8/8/P7/PPPPPPPP/4K3 w - - 0 1", E::TooManyPieces),
        ("4k3/8/8/8/8/8/PPPPPPPP/QQ2K3 w - - 0 1", E::TooManyPieces),
        ("4k3/8/8/8/8/8/8/4K3 w K - 0 1", E::CastlingPlacement),
        ("4k3/8/8/8/8/8/8/R2K3R w Q - 0 1", E::CastlingPlacement),
        ("4k2R/8/8/8/8/8/8/4K3 b k - 0 1", E::CastlingPlacement),
        ("4k2r/8/8/8/8/8/8/4K3 w q - 0 1", E::CastlingPlacement),
        ("4k3/8/8/8/8/8/8/4R1K1 w - - 0 1", E::OpponentInCheck),
        ("8/8/8/3kK3/8/8/8/8 w - - 0 1", E::OpponentInCheck),
        ("4k3/8/8/b7/8/3n4/8/r3K3 w - - 0 1", E::TooManyCheckers),
    ];
    for (fen, expected) in cases {
        assert_eq!(Position::from_fen(fen).unwrap_err(), expected, "{fen}");
    }
}

#[test]
fn en_passant_square_needs_a_possible_double_step() {
    for fen in [
        // Wrong rank for the side to move.
        "4k3/8/8/8/4P3/8/8/4K3 w - e3 0 1",
        "4k3/8/8/8/4P3/8/8/4K3 b - e6 0 1",
        // No pawn in front, target taken, origin taken.
        "4k3/8/8/8/8/8/8/4K3 b - e3 0 1",
        "4k3/8/8/8/4P3/4N3/8/4K3 b - e3 0 1",
        "4k3/8/8/8/4P3/8/4N3/4K3 b - e3 0 1",
        // A pawn move resets the counter.
        "4k3/8/8/8/4P3/8/8/4K3 b - e3 1 1",
        // Black was already in check from the rook before the step.
        "4k3/8/8/8/3P4/8/8/4RK2 b - d3 0 1",
        // Black's king stood next to the pawn on its origin square.
        "8/8/8/8/4P3/3k4/8/K7 b - e3 0 1",
    ] {
        assert_eq!(
            Position::from_fen(fen).unwrap_err(),
            E::EnPassantPlacement,
            "{fen}"
        );
    }
}

#[test]
fn en_passant_field_is_kept_even_when_nothing_can_capture() {
    let mut p = Position::start();
    let _ = p.play("e2e4".parse().unwrap()).unwrap();
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
    assert_eq!(p.to_fen(), fen);
    assert_eq!(p.legal_en_passant(), None);
    // The same position without the field is the same for repetition.
    let q = Position::from_fen(&fen.replace("e3", "-")).unwrap();
    assert_ne!(p, q);
    assert_eq!(p.repetition_key(), q.repetition_key());
    assert_eq!(p.key(), q.key());
}

#[test]
fn zobrist_separates_side_castling_and_live_en_passant() {
    let key = |fen: &str| Position::from_fen(fen).unwrap().key();
    let base = key("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
    let mut keys = vec![base];
    for (side, castling) in [
        ("b", "KQkq"),
        ("w", "Qkq"),
        ("w", "Kkq"),
        ("w", "KQq"),
        ("w", "KQk"),
        ("w", "-"),
    ] {
        keys.push(key(&format!(
            "r3k2r/8/8/8/8/8/8/R3K2R {side} {castling} - 0 1"
        )));
    }
    let distinct: std::collections::HashSet<_> = keys.iter().collect();
    assert_eq!(distinct.len(), keys.len());
    // Counters are not part of the identity.
    assert_eq!(base, key("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 42 99"));
    // A capturable pawn counts; one whose capturer is pinned does not.
    assert_ne!(
        key("4k3/8/8/8/3pP3/8/8/4K3 b - e3 0 1"),
        key("4k3/8/8/8/3pP3/8/8/4K3 b - - 0 1")
    );
    assert_eq!(
        key("3k4/8/8/8/3pP3/8/8/3RK3 b - e3 0 1"),
        key("3k4/8/8/8/3pP3/8/8/3RK3 b - - 0 1")
    );
}

#[test]
fn counters_follow_the_moves() {
    let mut p = Position::start();
    let mut seen = Vec::new();
    for mv in ["g1f3", "g8f6", "e2e4", "f6e4", "f3g1"] {
        let _ = p.play(mv.parse().unwrap()).unwrap();
        seen.push((p.halfmove_clock(), p.fullmove_number()));
    }
    assert_eq!(seen, [(1, 1), (2, 2), (0, 2), (0, 3), (1, 3)]);
    // The largest counters neither overflow nor break unmake.
    let mut p = Position::from_fen("4k3/8/8/8/8/8/8/4K2R b - - 65535 4294967295").unwrap();
    let before = p.clone();
    let undo = p.play("e8e7".parse().unwrap()).unwrap();
    assert_eq!(p.halfmove_clock(), 65_535);
    p.unmake(undo);
    assert_eq!(p, before);
}

#[test]
fn start_position_round_trips() {
    assert_eq!(Position::start().to_fen(), START_FEN);
    assert_eq!(START_FEN.parse::<Position>().unwrap(), Position::start());
}
