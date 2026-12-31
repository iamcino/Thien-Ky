//! The style on top of the search: off it changes nothing, on it stays inside
//! its budget, and it repeats itself.
use tk_engine::{Advice, Finish, Limits, Line, Options, Report, Searcher, Style};
use tk_protocol::Move;
use tk_rules::{Kind, Position};
use tk_search_api::StopToken;

fn line(fen: &str) -> Line {
    Line::new(Position::from_fen(fen).unwrap())
}

fn nodes(nodes: u64) -> Limits {
    Limits {
        nodes,
        ..Limits::default()
    }
}

fn cunning() -> Options {
    let mut options = Options::default();
    options.tune = options.tune.cunning();
    options
}

struct Seat {
    searcher: Searcher,
    style: Style,
    options: Options,
}

impl Seat {
    fn new(options: Options) -> Self {
        Self {
            searcher: Searcher::new(4 << 20),
            style: Style::new(),
            options,
        }
    }

    fn think(&mut self, line: &Line, only: Option<&[Move]>, limits: Limits) -> (Report, Advice) {
        let stop = StopToken::default();
        let (finish, advice) = self.style.search(
            &mut self.searcher,
            line,
            only,
            limits,
            self.options,
            &stop,
            |_| {},
        );
        match finish {
            Finish::Best { mv, report, .. } => {
                assert_eq!(report.pv.first(), Some(&mv));
                assert!(line.position().is_legal(mv));
                (report, advice)
            }
            Finish::NoMove => panic!("no move in {}", line.position()),
        }
    }
}

/// The score of a move, or of the best one, by a longer search without style.
fn judge(line: &Line, only: Option<Move>) -> i32 {
    let only = only.map(|mv| [mv]);
    let only = only.as_ref().map(<[_; 1]>::as_slice);
    let stop = StopToken::default();
    match Searcher::new(16 << 20).search(
        line,
        only,
        nodes(200_000),
        Options::default(),
        &stop,
        |_| {},
    ) {
        Finish::Best { report, .. } => report.value,
        Finish::NoMove => panic!("no move in {}", line.position()),
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
        (self.0 >> 33) as usize % limit
    }
}

/// A game in which one side has style and the other moves at random now and then.
fn game(
    seed: u64,
    plies: usize,
    budget: u64,
    options: Options,
    mut seen: impl FnMut(&Line, &Report, Advice),
) {
    let mut random = Random(seed);
    let mut line = Line::new(Position::start());
    let mut with = Seat::new(options);
    let mut without = Seat::new(Options::default());
    for ply in 0..plies {
        let moves = line.position().legal_moves();
        if moves.is_empty() || line.position().halfmove_clock() >= 100 {
            break;
        }
        let mv = if ply < 4 || ply % 2 == 1 && random.below(6) == 0 {
            moves[random.below(moves.len())]
        } else if ply % 2 == 1 {
            without.think(&line, None, nodes(2_000)).0.pv[0]
        } else {
            let (report, advice) = with.think(&line, None, nodes(budget));
            assert!(report.nodes <= budget, "{} nodes", report.nodes);
            seen(&line, &report, advice);
            report.pv[0]
        };
        line.play(mv).unwrap();
    }
}

#[test]
fn off_it_is_the_search_and_nothing_else() {
    let mut random = Random(5);
    let mut line = Line::new(Position::start());
    // All of style but its switch.
    let mut off = cunning();
    (off.tune.style, off.tune.dislike_draw) = (0, 30);
    let mut styled = Seat::new(off);
    let mut plain = Searcher::new(4 << 20);
    for _ in 0..12 {
        let (report, advice) = styled.think(&line, None, nodes(5_000));
        let stop = StopToken::default();
        let finish = plain.search(&line, None, nodes(5_000), Options::default(), &stop, |_| {});
        let Finish::Best { report: other, .. } = finish else {
            panic!("no move");
        };
        assert_eq!(advice, Advice::default());
        let bare = |report: &Report| (report.pv.clone(), report.value, report.depth, report.nodes);
        assert_eq!(bare(&report), bare(&other));
        for _ in 0..2 {
            let moves = line.position().legal_moves();
            line.play(moves[random.below(moves.len())]).unwrap();
        }
    }
}

#[test]
fn a_changed_move_costs_no_more_than_the_budget() {
    // Bolder than any setting in use, so that there is something to see.
    let mut bold = cunning();
    (bold.tune.style, bold.tune.pace, bold.tune.trap) = (45, 60, 20);
    bold.tune.guess = 1_024;
    let mut changed = 0;
    for seed in 0..2 {
        game(seed, 50, 120_000, bold, |line, report, advice| {
            if !advice.changed {
                return;
            }
            changed += 1;

            let (best, played) = (judge(line, None), judge(line, Some(report.pv[0])));
            // 60 and 60 at most, 120 more when lost, and two searches never agree.
            let most = 120 + (-120 - best).clamp(0, 120) + 80;
            assert!(
                played >= best - most,
                "{}: {} gives {played} instead of {best}",
                line.position(),
                report.pv[0]
            );
            if best > 0 {
                assert!(played > -200, "{}: {}", line.position(), report.pv[0]);
            }
        });
    }
    assert!(changed > 0, "only {changed} moves changed");
}

#[test]
fn the_same_game_gives_the_same_moves() {
    let record = || {
        let mut all = Vec::new();
        game(77, 40, 40_000, cunning(), |_, report, advice| {
            all.push((report.pv.clone(), report.value, report.nodes, advice));
        });
        all
    };
    assert_eq!(record(), record());
}

#[test]
fn keeps_to_the_root_moves_and_the_time() {
    let line = line("r1bq1rk1/pp2bppp/2n1pn2/2pp4/3P1B2/2PBPN2/PP1N1PPP/R2QK2R w KQ - 0 8");
    let only: Vec<Move> = ["h2h3", "a2a3", "d4c5"]
        .map(|mv| mv.parse().unwrap())
        .to_vec();
    let mut seat = Seat::new(cunning());
    for _ in 0..2 {
        let (report, _) = seat.think(&line, Some(&only), nodes(60_000));
        assert!(only.contains(&report.pv[0]));
    }
    let limits = Limits {
        time: Some(std::time::Duration::from_millis(300)),
        ..Limits::default()
    };
    let started = std::time::Instant::now();
    let _ = seat.think(&line, None, limits);
    let spent = started.elapsed().as_millis();
    assert!((100..400).contains(&spent), "{spent} ms");
}

#[test]
fn never_gives_a_won_game_away_by_stalemate_or_repetition() {
    for fen in [
        "7k/8/5K2/6Q1/8/8/8/8 w - - 0 1",
        "k7/8/2K5/8/8/8/1Q6/8 w - - 0 1",
        "8/8/8/8/8/1k6/7q/K7 b - - 0 1",
        "5k2/5P2/4K3/8/8/8/6P1/8 w - - 0 1",
    ] {
        let mut line = line(fen);
        let mut seat = Seat::new(cunning());
        let us = line.position().side_to_move();
        for _ in 0..80 {
            let moves = line.position().legal_moves();
            if moves.is_empty() {
                break;
            }
            let mv = if line.position().side_to_move() == us {
                seat.think(&line, None, nodes(20_000)).0.pv[0]
            } else {
                moves[0]
            };
            line.play(mv).unwrap();
        }
        let position = line.position();
        assert!(position.is_checkmate(), "{fen}: ends in {position}");
        assert!(position.pieces(us, Kind::Queen) != 0);
    }
}

#[test]
fn notices_who_is_careless() {
    // The other side hangs something every few moves, then a steady one plays.
    let (mut first, mut last) = (None, 0);
    game(9, 60, 40_000, cunning(), |_, _, advice| {
        first.get_or_insert(advice.careless);
        last = advice.careless;
    });
    let hasty = last;
    let mut line = Line::new(Position::start());
    let (mut with, mut without) = (Seat::new(cunning()), Seat::new(Options::default()));
    let mut steady = 0;
    for ply in 0..60 {
        if line.position().legal_moves().is_empty() {
            break;
        }
        let mv = if ply % 2 == 0 {
            let (report, advice) = with.think(&line, None, nodes(30_000));
            steady = advice.careless;
            report.pv[0]
        } else {
            without.think(&line, None, nodes(30_000)).0.pv[0]
        };
        line.play(mv).unwrap();
    }
    assert!(hasty > steady, "{hasty} against {steady}");
}

/// A first search with too few nodes to see much must not count against the other
/// side when a deeper one then finds more.
#[test]
fn a_hurried_search_blames_nobody() {
    let mut line = Line::new(Position::start());
    let mut player = Seat::new(Options::default());
    let mut asked = 0;
    for ply in 0..60 {
        if line.position().legal_moves().is_empty() {
            break;
        }
        if ply % 3 == 0 {
            let mut seat = Seat::new(cunning());
            let ours = seat.think(&line, None, nodes(1_500)).0.pv[0];
            let mut after = line.clone();
            after.play(ours).unwrap();
            if after.position().legal_moves().is_empty() {
                break;
            }
            // The best there is, so nothing was lost by it.
            let theirs = player.think(&after, None, nodes(40_000)).0.pv[0];
            after.play(theirs).unwrap();
            if after.position().legal_moves().is_empty() {
                break;
            }
            let careless = seat.think(&after, None, nodes(40_000)).1.careless;
            assert!(careless < 100, "{careless} after {}", after.position());
            asked += 1;
        }
        // Uneven play, to see all kinds of positions.
        let few = nodes(if ply % 2 == 0 { 400 } else { 4_000 });
        let mv = player.think(&line, None, few).0.pv[0];
        line.play(mv).unwrap();
    }
    assert!(asked >= 10, "{asked}");
}

/// What the skills know of the other side stays when it takes its last move back
/// and plays another one.
#[test]
fn a_move_taken_back_does_not_wipe_the_reading() {
    let mut seat = Seat::new(cunning());
    let mut player = Seat::new(Options::default());
    let mut line = Line::new(Position::start());
    let mut known = 0;
    for round in 0..8 {
        let (report, advice) = seat.think(&line, None, nodes(20_000));
        known = advice.careless;
        if round == 7 {
            break;
        }
        line.play(report.pv[0]).unwrap();
        // Any move at all, most of them poor.
        let moves = line.position().legal_moves().to_vec();
        let theirs = moves[(round * 7 + 3) % moves.len()];
        let before = line.clone();
        line.play(theirs).unwrap();
        if round == 6 {
            assert!(known > 80, "{known}");
            seat.think(&line, None, nodes(20_000));
            line = before;
            let other = player.think(&line, None, nodes(20_000)).0.pv[0];
            assert_ne!(other, theirs);
            line.play(other).unwrap();
        }
    }
    assert!(known > 40, "{known}");
}
