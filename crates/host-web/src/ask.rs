//! A search on its way from the Host's Worker to the engine's, and the result
//! on its way back. Both ends are this very program, so this is no contract:
//! nothing else may read it, and nothing stores it.
use serde_json::{json, Value};
use tk_engine::{Rating, Strength};
use tk_host::{wire::Level, Found, Need, Opponent, Purpose};
use tk_protocol::{Clock, Move, Ruleset, Side};
use tk_rules::{Game, GameRecord};
use tk_search_api::Report;

const LEVELS: [Level; 5] = [
    Level::Easy,
    Level::Medium,
    Level::Hard,
    Level::Auto,
    Level::Sovereign,
];

pub fn write(need: &Need, game: &Game) -> String {
    let opponent = match need.purpose {
        Purpose::Hint => Value::Null,
        Purpose::Machine(o) => json!({
            "level": LEVELS.iter().position(|level| *level == o.level),
            "rating": [o.rating.exact(), o.rating.games(), o.rating.streak()],
            "seed": o.seed,
            "used": o.used.map(Strength::points),
        }),
    };
    let clock = need
        .clock
        .map(|(c, increment)| json!([c.white_ms, c.black_ms, c.running.map(white), increment]));
    // A search is only ever for a game that goes on, so there is no outcome.
    let g = game.record();
    json!({
        "opponent": opponent,
        "match": need.match_id,
        "clock": clock,
        "fide": g.ruleset == Ruleset::Fide2023,
        "start": g.start_fen,
        "moves": text(&g.moves),
        "offer": g.draw_offer.map(white),
        "must": g.must_play.map(|mv| mv.to_string()),
    })
    .to_string()
}

/// `late_ms` have passed since the clock was read.
pub fn read(text: &[u8], late_ms: u64) -> Option<(Need, Game)> {
    let v: Value = serde_json::from_slice(text).ok()?;
    let o = &v["opponent"];
    let purpose = if o.is_null() {
        Purpose::Hint
    } else {
        let (exact, games, streak) = (&o["rating"][0], &o["rating"][1], &o["rating"][2]);
        Purpose::Machine(Opponent {
            level: *LEVELS.get(o["level"].as_u64()? as usize)?,
            rating: Rating::restore(
                exact.as_f64()?,
                games.as_u64()? as u32,
                streak.as_i64()? as i32,
            ),
            seed: o["seed"].as_u64()?,
            used: o["used"]
                .as_i64()
                .map(|points| Strength::new(points as i32)),
        })
    };
    let c = &v["clock"];
    let clock = if c.is_null() {
        None
    } else {
        let running = side(&c[2]);
        let left = |n: usize, this| {
            let late = if running == Some(this) { late_ms } else { 0 };
            Some(c[n].as_u64()?.saturating_sub(late))
        };
        let clock = Clock {
            white_ms: left(0, Side::White)?,
            black_ms: left(1, Side::Black)?,
            running,
        };
        Some((clock, c[3].as_u64()?))
    };
    let moves = v["moves"].as_str()?.split_whitespace();
    let record = GameRecord {
        ruleset: if v["fide"].as_bool()? {
            Ruleset::Fide2023
        } else {
            Ruleset::CasualV1
        },
        start_fen: v["start"].as_str()?.to_owned(),
        moves: moves.map(|mv| mv.parse().ok()).collect::<Option<_>>()?,
        draw_offer: side(&v["offer"]),
        must_play: v["must"].as_str().and_then(|mv| mv.parse().ok()),
        outcome: None,
    };
    let need = Need {
        purpose,
        match_id: v["match"].as_str()?.to_owned(),
        clock,
    };
    Some((need, Game::from_record(&record).ok()?))
}

/// What the Host looks at. It has no use for the line and the score.
pub fn write_found(found: &Found) -> String {
    let Found { report, used } = found;
    json!({
        "best": report.best.map(|mv| mv.to_string()),
        "nodes": report.nodes,
        "depth": report.depth,
        "stopped": report.stopped,
        "model": report.model_id,
        "used": used.map(Strength::points),
    })
    .to_string()
}

/// `None` if the search failed.
pub fn read_found(text: &[u8]) -> Option<Found> {
    let v: Value = serde_json::from_slice(text).ok()?;
    let report = Report {
        best: v["best"].as_str().and_then(|mv| mv.parse().ok()),
        pv: Vec::new(),
        score: None,
        nodes: v["nodes"].as_u64()?,
        depth: v["depth"].as_u64()? as u16,
        stopped: v["stopped"].as_bool()?,
        model_id: v["model"].as_str()?.to_owned(),
    };
    let used = v["used"].as_i64();
    Some(Found {
        report,
        used: used.map(|points| Strength::new(points as i32)),
    })
}

fn white(side: Side) -> bool {
    side == Side::White
}

fn side(white: &Value) -> Option<Side> {
    let white = white.as_bool()?;
    Some(if white { Side::White } else { Side::Black })
}

fn text(moves: &[Move]) -> String {
    let moves: Vec<String> = moves.iter().map(Move::to_string).collect();
    moves.join(" ")
}

#[cfg(test)]
mod tests {
    use tk_protocol::DrawClaim;

    use super::*;

    fn clock(white_ms: u64, black_ms: u64, running: Option<Side>) -> Clock {
        Clock {
            white_ms,
            black_ms,
            running,
        }
    }

    fn need(purpose: Purpose, clock: Option<(Clock, u64)>) -> Need {
        Need {
            purpose,
            match_id: "m-1".to_owned(),
            clock,
        }
    }

    fn arrives(need: &Need, game: &Game) {
        let (there, same) = read(write(need, game).as_bytes(), 0).unwrap();
        // `Need` has no `==`, and its `Debug` shows every field.
        assert_eq!(format!("{there:?}"), format!("{need:?}"));
        assert_eq!(&same, game);
    }

    #[test]
    fn every_search_arrives_as_it_was_sent() {
        let mut dice = 88_172_645_463_325_252_u64;
        let mut roll = |sides: usize| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            (dice % sides as u64) as usize
        };
        for n in 0..200 {
            let fide = n % 2 == 0;
            let mut game = Game::new(if fide {
                Ruleset::Fide2023
            } else {
                Ruleset::CasualV1
            });
            for _ in 0..roll(120) {
                let moves = game.legal_moves();
                let before = game.clone();
                let over = game.play(moves[roll(moves.len())]).unwrap().is_some();
                if over {
                    game = before;
                    break;
                }
            }
            if roll(3) == 0 {
                let mover = game.position().side_to_move();
                let _ = game.offer_draw(mover);
            }
            let rating = Rating::restore(700.0 + roll(900) as f64 / 7.0, roll(40) as u32, 2);
            let used = (roll(2) == 0).then(|| Strength::new(600 + roll(1000) as i32));
            let seed = u64::MAX - roll(1000) as u64;
            let opponent = Opponent {
                level: LEVELS[n % 5],
                rating,
                seed,
                used,
            };
            let time = clock(roll(99_999) as u64, 0, Some(Side::Black));
            arrives(&need(Purpose::Machine(opponent), Some((time, 2000))), &game);
            arrives(&need(Purpose::Hint, None), &game);
        }
    }

    #[test]
    fn a_move_that_has_to_be_played_arrives_too() {
        let mut game = Game::new(Ruleset::Fide2023);
        let intended: Move = "e2e4".parse().unwrap();
        let claim = DrawClaim::Threefold;
        let _ = game.claim_draw(Side::White, claim, Some(intended));
        assert_eq!(game.must_play(), Some(intended));
        arrives(&need(Purpose::Hint, None), &game);
    }

    #[test]
    fn the_way_there_is_charged_to_the_running_side() {
        let game = Game::new(Ruleset::CasualV1);
        for (running, left) in [
            (Some(Side::White), (70, 100)),
            (Some(Side::Black), (100, 70)),
            (None, (100, 100)),
        ] {
            let sent = need(Purpose::Hint, Some((clock(100, 100, running), 0)));
            let (there, _) = read(write(&sent, &game).as_bytes(), 30).unwrap();
            let c = there.clock.unwrap().0;
            assert_eq!((c.white_ms, c.black_ms), left);
            let (late, _) = read(write(&sent, &game).as_bytes(), 9999).unwrap();
            let c = late.clock.unwrap().0;
            assert_eq!(
                c.white_ms.min(c.black_ms),
                if running.is_some() { 0 } else { 100 }
            );
        }
    }

    #[test]
    fn results_arrive_and_failures_do_too() {
        let found = Found {
            report: Report {
                best: Some("e7e8q".parse().unwrap()),
                pv: Vec::new(),
                score: None,
                nodes: u64::MAX,
                depth: 30,
                stopped: true,
                model_id: "một \"máy\"".to_owned(),
            },
            used: Some(Strength::new(812)),
        };
        let there = read_found(write_found(&found).as_bytes()).unwrap();
        assert_eq!((there.report, there.used), (found.report, found.used));
        assert!(read_found(b"").is_none() && read_found(b"null").is_none());
        assert!(read(b"", 0).is_none() && read(b"{}", 0).is_none());
    }
}
