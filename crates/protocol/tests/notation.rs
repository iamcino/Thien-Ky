use tk_protocol::{Move, Square, START_FEN};

#[test]
fn all_squares_roundtrip() {
    for rank in 0..8 {
        for file in 0..8 {
            let square = Square::new(file, rank).unwrap();
            assert_eq!(square.index(), rank * 8 + file);
            assert_eq!(square.to_string().parse::<Square>().unwrap(), square);
        }
    }
    assert!(Square::new(8, 0).is_none());
    assert!(Square::new(0, 8).is_none());
}

#[test]
fn moves_roundtrip_and_promotions() {
    for text in ["e2e4", "e1g1", "e1c1", "e7e8q", "e7e8r", "e7e8b", "e7e8n"] {
        assert_eq!(text.parse::<Move>().unwrap().to_string(), text);
    }
}
#[test]
fn malformed_is_rejected_not_mistaken_for_legal() {
    for text in [
        "", "0000", "a0a1", "i2e4", "E2e4", "a1a1", "e7e8k", "e2e4\n", "é2e4", "e7e8qq",
    ] {
        assert!(text.parse::<Move>().is_err(), "{text}");
    }
    // Syntax is not a legal-move check.
    assert!("e2e8".parse::<Move>().is_ok());
}
#[test]
fn standard_start_fixture() {
    assert_eq!(
        START_FEN,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );
}
