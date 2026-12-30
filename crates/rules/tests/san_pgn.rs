use tk_protocol::{Move, Ruleset, Side};
use tk_rules::{
    pgn::{self, PgnErrorKind as K, PgnResult},
    Game, GameRecord, Position, SanError,
};

fn at(fen: &str) -> Position {
    Position::from_fen(fen).unwrap_or_else(|e| panic!("{fen}: {e}"))
}

fn mv(text: &str) -> Move {
    text.parse().unwrap()
}

#[test]
fn san_spelling() {
    let table = [
        (tk_protocol::START_FEN, "g1f3", "Nf3"),
        (tk_protocol::START_FEN, "e2e4", "e4"),
        ("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1", "e4d5", "exd5"),
        ("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", "e5d6", "exd6"),
        ("4k3/P7/8/8/8/8/8/4K3 w - - 0 1", "a7a8q", "a8=Q+"),
        ("4k3/P7/8/8/8/8/8/4K3 w - - 0 1", "a7a8n", "a8=N"),
        ("1n2k3/P7/8/8/8/8/8/4K3 w - - 0 1", "a7b8r", "axb8=R+"),
        ("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", "e1g1", "O-O"),
        ("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1", "e8c8", "O-O-O"),
        ("5k2/8/8/8/8/8/8/4K2R w K - 0 1", "e1g1", "O-O+"),
        ("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1", "a1a8", "Ra8#"),
        // File first, then rank, then both.
        ("4k3/8/8/8/8/8/8/R2K3R w - - 0 1", "a1c1", "Rc1"),
        ("4k3/8/8/8/8/5N2/8/1N2K3 w - - 0 1", "b1d2", "Nbd2"),
        ("4k3/8/8/1N6/8/8/8/1N2K3 w - - 0 1", "b1c3", "N1c3"),
        ("6k1/8/8/8/Q2Q4/8/8/4K3 w - - 0 1", "a4d1", "Qad1"),
        ("1k6/8/8/8/4Q2Q/8/8/K6Q w - - 0 1", "h4e1", "Qh4e1"),
        // The other knight is pinned, so there is nothing to tell apart.
        ("4k3/4r3/8/8/8/2N5/4N3/4K3 w - - 0 1", "c3d5", "Nd5"),
        ("4k3/4r3/8/8/8/8/4N3/N3K3 w - - 0 1", "a1c2", "Nc2"),
        ("4k3/8/8/8/1b6/2N5/8/4K1N1 w - - 0 1", "g1e2", "Ne2"),
    ];
    for (fen, uci, san) in table {
        let p = at(fen);
        assert_eq!(p.san(mv(uci)).as_deref(), Some(san), "{fen} {uci}");
        assert_eq!(p.parse_san(san), Ok(mv(uci)), "{fen} {san}");
    }
    assert_eq!(Position::start().san(mv("e2e5")), None);
}

#[test]
fn san_strict_and_loose_reading() {
    let p = Position::start();
    for text in [
        "", "e", "e9", "i4", "Pe4", "e4=Q", "e2-e4", "Nf3é", "é", "+", "ne4",
    ] {
        assert!(p.parse_san(text).is_err(), "{text}");
        assert!(p.parse_san_loose(text).is_err(), "{text}");
    }
    // Longer than SAN needs: only the loose reader takes it.
    assert_eq!(p.parse_san("Ng1f3"), Err(SanError::NotCanonical));
    assert_eq!(p.parse_san_loose("Ng1f3"), Ok(mv("g1f3")));
    // A capture or check that is not there.
    assert_eq!(p.parse_san_loose("Nxf3"), Err(SanError::NoSuchMove));
    assert_eq!(p.parse_san_loose("Nf3+"), Err(SanError::NoSuchMove));

    let p = at("4k3/8/8/8/8/5N2/8/1N2K3 w - - 0 1");
    assert_eq!(p.parse_san_loose("Nd2"), Err(SanError::Ambiguous));

    let p = at("6k1/5ppp/8/8/8/8/8/R3K2R w KQ - 0 1");
    assert_eq!(p.parse_san("Ra8"), Err(SanError::NotCanonical));
    for text in ["Ra8", "Ra8+", "Ra8#"] {
        assert_eq!(p.parse_san_loose(text), Ok(mv("a1a8")));
    }
    assert_eq!(p.parse_san_loose("0-0"), Ok(mv("e1g1")));
    assert_eq!(p.parse_san("0-0"), Err(SanError::NotCanonical));
    // Castling has its own spelling.
    assert_eq!(p.parse_san_loose("Kg1"), Err(SanError::NoSuchMove));
    // A promotion must name the piece.
    let p = at("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
    assert_eq!(p.parse_san_loose("a8"), Err(SanError::NoSuchMove));
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Every legal move has its own SAN and reads back, and whole games survive
/// PGN export and import.
#[test]
fn random_games_round_trip_through_san_and_pgn() {
    let starts = [
        tk_protocol::START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "n1n1k3/1P6/8/8/8/8/1p6/N1N1K3 b - - 0 1",
        "3qk3/8/1Q3Q2/8/8/1Q3Q2/8/4K3 w - - 0 40",
    ];
    let mut random = Random(31);
    for n in 0..40 {
        let mut game = Game::from_position(Ruleset::Fide2023, at(starts[n % 4]));
        for _ in 0..160 {
            let moves = game.legal_moves();
            if moves.is_empty() {
                break;
            }
            let p = game.position();
            let mut names: Vec<String> = moves.iter().map(|&m| p.san(m).unwrap()).collect();
            for (&m, name) in moves.iter().zip(&names) {
                assert_eq!(p.parse_san(name), Ok(m), "{p} {name}");
            }
            names.sort();
            names.dedup();
            assert_eq!(names.len(), moves.len(), "{p}");
            game.play(moves[random.below(moves.len())]).unwrap();
        }
        let text = pgn::export(&game, &[("Event", "Random")]).unwrap();
        assert!(text.lines().all(|l| l.len() < 80 || l.starts_with('[')));
        let read = pgn::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(read.moves, game.moves());
        assert_eq!(&read.start, game.start());
        assert_eq!(read.result, PgnResult::from(game.outcome()));
        // Windows line endings make no difference.
        assert_eq!(pgn::parse(&text.replace('\n', "\r\n")), Ok(read.clone()));
        let record = GameRecord {
            start_fen: read.start.to_fen(),
            moves: read.moves,
            ..game.record()
        };
        assert_eq!(Game::from_record(&record).unwrap(), game);
    }
}

#[test]
fn export_layout() {
    let mut game = Game::new(Ruleset::Fide2023);
    for m in ["f2f3", "e7e5", "g2g4", "d8h4"] {
        game.play(mv(m)).unwrap();
    }
    let text = pgn::export(
        &game,
        &[
            ("White", "A \"B\" \\ C"),
            ("Annotator", "x"),
            ("ECO", "A00"),
        ],
    )
    .unwrap();
    assert_eq!(
        text,
        r#"[Event "?"]
[Site "?"]
[Date "????.??.??"]
[Round "?"]
[White "A \"B\" \\ C"]
[Black "?"]
[Result "0-1"]
[Annotator "x"]
[ECO "A00"]

1. f3 e5 2. g4 Qh4# 0-1
"#
    );
    let read = pgn::parse(&text).unwrap();
    assert_eq!(read.tags[4].1, "A \"B\" \\ C");
    assert_eq!(read.result, PgnResult::Win(Side::Black));

    // Black to move first, from a set-up position.
    let fen = "4k3/8/8/8/8/8/4P3/4K3 b - - 5 30";
    let mut game = Game::from_position(Ruleset::Fide2023, at(fen));
    game.play(mv("e8e7")).unwrap();
    game.play(mv("e2e4")).unwrap();
    let text = pgn::export(&game, &[]).unwrap();
    assert!(text.contains(&format!("[FEN \"{fen}\"]\n[SetUp \"1\"]\n")));
    assert!(text.ends_with("\n30... Ke7 31. e4 *\n"));

    for tag in [
        ("Result", "1-0"),
        ("FEN", "x"),
        ("lower", "x"),
        ("A b", "x"),
        ("A", "line\nbreak"),
    ] {
        assert_eq!(pgn::export(&game, &[tag]).unwrap_err().kind, K::Tag);
    }
}

#[test]
fn import_skips_and_counts_what_it_does_not_keep() {
    let text = "\u{feff}% escaped line
[Event \"Tập luyện\"] [Result \"*\"]
; a comment line
1.e4 {best (by test) ; still inside} e5!? $1 2 . Nf3 (2. f4 {King's (Gambit)} exf4 (2... d5 $2)) 2... Nc6
% another escape
3. Bb5 a6 ! * ; end";
    let read = pgn::parse(text).unwrap();
    let moves: Vec<String> = read.moves.iter().map(ToString::to_string).collect();
    assert_eq!(moves, ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6"]);
    assert_eq!(read.tags[0].1, "Tập luyện");
    assert_eq!(read.skipped.comments, 3);
    assert_eq!(read.skipped.annotations, 3);
    assert_eq!(read.skipped.variations, 1);
}

#[test]
fn import_errors_name_the_line() {
    let cases = [
        ("", 1, K::Result),
        ("1. e4 e5", 1, K::Result),
        ("1. e4 e5\n2. Ke3 *", 2, K::Move),
        ("1. e4 e5\n3. Nf3 *", 2, K::MoveNumber),
        ("1. e4 {open", 1, K::Syntax),
        ("1. e4 (1. d4 *", 1, K::Syntax),
        ("1. e4 ) *", 1, K::Syntax),
        ("1. e4 $300 *", 1, K::Syntax),
        ("1. é4 *", 1, K::Syntax),
        ("[Event \"x\n\"]\n*", 1, K::Syntax),
        ("[Event x]\n*", 1, K::Syntax),
        ("[Event \"a\"]\n[Event \"b\"]\n*", 2, K::Tag),
        ("[FEN \"nonsense\"]\n*", 2, K::Tag),
        ("[SetUp \"1\"]\n*", 2, K::Tag),
        ("[Variant \"Chess960\"]\n*", 2, K::UnsupportedVariant),
        ("[Result \"1-0\"]\n1. e4 0-1", 2, K::Result),
        ("1. f3 e5 2. g4 Qh4# 1-0", 1, K::Result),
        ("1. f3 e5 2. g4 Qh4# 1/2-1/2", 1, K::Result),
        ("1. e4 *\n\n1. d4 *", 3, K::Trailing),
    ];
    for (text, line, kind) in cases {
        let error = pgn::parse(text).unwrap_err();
        assert_eq!((error.line, error.kind), (line, kind), "{text:?}");
    }
}

/// Damaged input must give an error or a game, never a panic.
#[test]
fn import_never_panics_on_damaged_text() {
    let good = "[Event \"Ván é\"]\n[Result \"1-0\"]\n\n1. e4 {ý} e5 2. Qh5 (2. Nf3 $1) Nc6 3. Bc4 Nf6?? 4. Qxf7# 1-0\n";
    assert!(pgn::parse(good).is_ok());
    let mut random = Random(77);
    let alphabet: Vec<char> = "[]{}()\"\\;%$.*!?=+#-x0189abhKQRBNO \né".chars().collect();
    for _ in 0..20_000 {
        let mut chars: Vec<char> = good.chars().collect();
        for _ in 0..1 + random.below(4) {
            let i = random.below(chars.len().max(1));
            if chars.is_empty() {
                break;
            }
            match random.below(3) {
                0 => chars[i] = alphabet[random.below(alphabet.len())],
                1 => {
                    chars.remove(i);
                }
                _ => chars.truncate(i + 1),
            }
        }
        let text: String = chars.into_iter().collect();
        let _ = pgn::parse(&text);
        for word in text.split_whitespace() {
            let _ = Position::start().parse_san_loose(word);
            let _ = Position::from_fen(word);
        }
        let _ = Position::from_fen(&text);
    }
}
