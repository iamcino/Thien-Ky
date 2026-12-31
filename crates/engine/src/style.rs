//! Choosing, among moves that are nearly as good as the best one, the move that
//! is hardest to answer.
//!
//! The main search comes first and has the last word. Then several skills mark
//! the same moves, each without seeing the marks of the others, and all of them
//! spend one common budget: how much a move may be worse than the best. A move
//! is changed only when at least two vote for it, nobody forbids it, and what
//! it promises is worth more than it costs against the best reply. The move
//! chosen is then searched once more, as deep as the main search went.
//!
//! - **Trap**: replies that look natural lose something. Tried on people who look
//!   one to six plies ahead.
//! - **Weak spots**: pieces gather where the other side is weak.
//! - **Tempo**: presses and rests in turns, leaning to where the other side errs.
//! - **Strike**: looks for a mate by a search that does not mind sacrifices.
//! - **Patience**: with nothing to strike at, frees the piece that stands worst.
//! - **Second look**: the plain engine, shallow. May forbid a move.
//! - **Rules**: does not let a worse side escape by repetition or by fifty quiet
//!   moves. May forbid a move.
//!
//! How much may be risked follows from what the other side has shown in this
//! game. Nothing is kept beyond it.
//!
//! Ideas, structure and first numbers come from `weave.rs`, `trap.rs` and
//! `Tune::cunning` of Dịch Trận (d11c2b2).
use tk_protocol::{Move, Square};
use tk_rules::{Kind, Position};
use tk_search_api::StopToken;

use crate::{
    search::{mix, Finish, Limits, Options, Report, Run, Searcher, MATE_BOUND},
    sight::{by, phase, presses, ripe, room, Weak},
    Line,
};

/// How many plies ahead the imagined opponents look at most.
const GLANCES: usize = 6;
/// Nodes for all of them together at one position.
const GLANCE_NODES: u64 = 1_200;
/// Below this a side counts as losing.
const LOSING: i32 = -120;
/// The main search must be this deep before anybody else is asked.
const LEAST_DEPTH: u32 = 8;
/// A trap never counts for more than this.
const PRIZE: i32 = 500;
/// Two searches differ by this much without anybody having erred.
const NOISE: i32 = 30;
/// One move counts as costing at most this.
const SLIP: i32 = 120;
/// Who loses this much per move on average is careless through and through.
const CARELESS: i32 = 15;
/// One move of the other side, so that fading loses no fractions.
const UNIT: i32 = 64;
/// A strike that sees this much more than the main search is close to breaking
/// through.
const NEAR: i32 = 100;

const VOTERS: usize = 7;
const TRAP: usize = 0;
const TEMPO: usize = 1;
const WEAK: usize = 2;
const SECOND: usize = 3;
const RULES: usize = 4;
const STRIKE: usize = 5;
const PATIENCE: usize = 6;
/// A full vote for a move. Against it the same with a minus.
const VOTE: i32 = 1_024;
/// From here on it counts as a vote for the move.
const FOR: i32 = VOTE / 4;
/// The marks of each voter that make a full vote.
const SIZE: [i32; VOTERS] = [30, 8, 10, 60, 30, 20, 6];
/// A move must promise more than this to replace the best one.
const LEAST: i32 = 3;

/// The five elements in the order in which each feeds the next.
const WOOD: usize = 0;
const FIRE: usize = 1;
const EARTH: usize = 2;
const METAL: usize = 3;
const WATER: usize = 4;
/// Where each voter belongs.
const ELEMENT: [usize; VOTERS] = [FIRE, WATER, FIRE, EARTH, EARTH, METAL, WOOD];
/// Weight of the leading element, the one it feeds, the one it holds down, the
/// one that holds it down, and the one that feeds it, in 1024ths.
const CYCLE: [i32; 5] = [1_536, 1_229, 512, 768, 1_024];

/// Which element leads: strike when close to it or in the ending, hold when
/// ahead, bring out the pieces at first, attack the careless, otherwise watch
/// and steer.
fn leader(position: &Position, ply: usize, value: i32, mood: &Mood) -> usize {
    let phase = phase(position);
    if mood.heat > 0 || phase <= 8 {
        METAL
    } else if value >= 150 {
        EARTH
    } else if ply < 20 && phase >= 22 {
        WOOD
    } else if mood.careless() >= 400 {
        FIRE
    } else {
        WATER
    }
}

fn strength(lead: usize, element: usize) -> i32 {
    CYCLE[(element + 5 - lead) % 5]
}

/// What all skills know about this game and its other side.
#[derive(Clone, Copy, Debug, Default)]
struct Mood {
    /// Moves of the other side after a quiet and after a pressing move of ours,
    /// and what they lost by them.
    asked: [i32; 2],
    lost: [i32; 2],
    /// Traps set, and those walked into.
    baits: i32,
    bitten: i32,
    /// Our last move: was it a trap, did it press, and who voted for it.
    baited: bool,
    pressed: bool,
    backers: [bool; VOTERS],
    /// Moves for which a breakthrough still counts as close.
    heat: i32,
    /// How careless they count before they have shown anything.
    guess: i32,
    weak: Weak,
    /// How often each voter got its way, and how often we were no worse for it.
    voted: [i32; VOTERS],
    right: [i32; VOTERS],
    /// The move that the search for a strike would play.
    daring: Option<Move>,
}

impl Mood {
    /// Takes note of their last move, from our score before and after it.
    fn watch(&mut self, before: i32, value: i32, bite: i32) {
        self.heat = (self.heat - 1).max(0);
        self.daring = None;
        let baited = std::mem::take(&mut self.baited);
        let backers = std::mem::take(&mut self.backers);
        if before.abs() >= MATE_BOUND || value.abs() >= MATE_BOUND {
            return;
        }
        for (index, _) in backers.iter().enumerate().filter(|(_, backed)| **backed) {
            self.voted[index] += 1;
            self.right[index] += i32::from(value >= before - NOISE / 2);
        }
        // Later moves weigh more, to notice when somebody plays differently.
        for number in self.asked.iter_mut().chain(&mut self.lost) {
            *number -= *number / 12;
        }
        let pace = usize::from(self.pressed);
        self.asked[pace] += UNIT;
        self.lost[pace] += UNIT * (value - before - NOISE).clamp(0, SLIP);
        self.baits += i32::from(baited);
        self.bitten += i32::from(baited && value - before >= bite);
    }

    /// From 0 for a steady hand to 1024 for a careless one.
    fn careless(&self) -> i32 {
        let asked = self.asked.iter().sum::<i32>();
        let lost = self.lost.iter().sum::<i32>();
        let shown = (lost / CARELESS * 1_024 + 8 * UNIT * self.guess) / (asked + 8 * UNIT);
        // Who loses cheap points but steps around every trap may be pretending.
        (shown.min(1_024) * (8 * self.bitten + 8) / (self.baits + 8)).min(1_024)
    }

    /// `most` against the careless, a quarter of it against a steady hand.
    fn scaled(&self, most: i32) -> i32 {
        most * (256 + self.careless() * 3 / 4) / 1_024
    }

    /// How often they walk into a trap, in 1024ths.
    fn bite(&self) -> i32 {
        let guess = 64 + self.careless() * 3 / 4;
        (self.bitten * 1_024 + 4 * guess) / (self.baits + 4)
    }

    /// What they lose more per move when we play at this pace.
    fn tempo(&self, pressing: bool) -> i32 {
        let all = self.lost.iter().sum::<i32>() / (self.asked.iter().sum::<i32>() + 8 * UNIT);
        let pace = usize::from(pressing);
        (self.lost[pace] + 6 * UNIT * all) / (self.asked[pace] + 6 * UNIT) - all
    }

    /// The weight of a voter, by how often it was right.
    fn trust(&self, index: usize) -> i32 {
        (self.right[index] + 4) * 1_024 / (self.voted[index] + 5)
    }

    /// The strike did not break through; `found` is what it saw.
    fn near_miss(&mut self, found: &Report, value: i32) {
        self.daring = found.pv.first().copied();
        if found.value - value < NEAR {
            return;
        }
        self.heat = 3;
        for mv in found.pv.iter().step_by(2).take(4) {
            self.weak.expose(mv.to, 30, by::STRIKE);
        }
    }
}

/// What is remembered of one game.
#[derive(Clone, Default)]
struct Known {
    /// Our last position and its score.
    last: Option<(Line, i32)>,
    /// Whether that score came from a search deep enough to blame a move for what
    /// the next search makes of it.
    sound: bool,
    mood: Mood,
    /// Moves of theirs that somebody looking so many plies ahead would have played.
    alike: [i32; GLANCES],
    moves: i32,
}

/// The skills and what they remember of the game.
pub struct Style {
    naive: Searcher,
    striker: Searcher,
    now: Known,
    /// As it was before the last search, for when that one is asked again.
    then: Known,
}

/// What came of asking the skills, for tools and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Advice {
    /// The move of the main search was replaced.
    pub changed: bool,
    /// The move sets a trap for this many of the six imagined opponents.
    pub fooled: u32,
    /// How careless the other side counts, up to 1024.
    pub careless: i32,
}

impl Default for Style {
    fn default() -> Self {
        Self::new()
    }
}

impl Style {
    pub fn new() -> Self {
        Self {
            naive: Searcher::new(1 << 18),
            striker: Searcher::new(4 << 20),
            now: Known::default(),
            then: Known::default(),
        }
    }

    /// Forgets the game before.
    pub fn new_game(&mut self) {
        self.striker.new_game();
        self.now = Known::default();
        self.then = Known::default();
    }

    /// Searches with `searcher`, then lets the skills choose. With `style` at 0
    /// this is the search and nothing else.
    #[allow(clippy::too_many_arguments)]
    pub fn search(
        &mut self,
        searcher: &mut Searcher,
        line: &Line,
        only: Option<&[Move]>,
        limits: Limits,
        mut options: Options,
        stop: &StopToken,
        on_depth: impl FnMut(&Report),
    ) -> (Finish, Advice) {
        let mut advice = Advice::default();
        if options.tune.style == 0 {
            // Minding draws is style too.
            options.tune.dislike_draw = 0;
            let finish = searcher.search(line, only, limits, options, stop, on_depth);
            return (finish, advice);
        }
        let same = |known: &Known| known.last.as_ref().is_some_and(|(last, _)| last == line);
        let going = |known: &Known| {
            known.last.as_ref().is_some_and(|(last, _)| {
                line.continues(last) && line.moves().len() == last.moves().len() + 2
            })
        };
        // Asked again, or their last move was taken back and another one played.
        if same(&self.now) || !going(&self.now) && going(&self.then) {
            self.now = self.then.clone();
        }
        if self.now.last.is_some() && !going(&self.now) {
            self.new_game();
        }
        self.then = self.now.clone();
        self.now.mood.guess = options.tune.guess;
        let us = line.position().side_to_move();
        let tune = &mut options.tune;
        // Against a steady hand nearly everything goes to the main search.
        let skills = self.now.mood.scaled(tune.style).clamp(2, 45) as u32;
        let strike = if ripe(line.position(), us) {
            self.now.mood.scaled(tune.strike).clamp(1, 45) as u32
        } else {
            0
        };
        let before = self.now.last.as_ref().map_or(0, |&(_, value)| value);
        tune.dislike_draw = dislike(tune.dislike_draw, before);
        let mut value = None;
        let mut asked = None;
        let finish = searcher.search_then(
            line,
            only,
            limits,
            skills + strike,
            options,
            stop,
            on_depth,
            |run, report| {
                if report.depth < LEAST_DEPTH && report.value.abs() < MATE_BOUND {
                    // Too hurried to say anything about their move or ours.
                    advice.careless = self.now.mood.careless();
                    return false;
                }
                value = Some(report.value);
                self.note(run, line, report.value, options.tune.trap);
                if report.value.abs() < MATE_BOUND {
                    if strike > 0 && self.strike(run, line, only, strike, report) {
                        value = Some(report.value);
                        advice.changed = true;
                        return true;
                    }
                    self.vote(run, line, report, &mut advice);
                    asked = report.pv.first().copied();
                }
                advice.careless = self.now.mood.careless();
                advice.changed
            },
        );
        self.now.last = match &finish {
            Finish::Best { report, .. } => {
                self.now.sound = value.is_some() || report.depth >= LEAST_DEPTH;
                Some((line.clone(), value.unwrap_or(report.value)))
            }
            Finish::NoMove => None,
        };
        if let Finish::Best { mv, report, .. } = &finish {
            // The search went on and may have found better.
            if !advice.changed && Some(*mv) != asked && report.value.abs() < MATE_BOUND {
                self.played(line, *mv, report.value);
                advice.fooled = 0;
            }
        }
        (finish, advice)
    }

    /// Tells that `mv` was played after the last search and not the move chosen
    /// there, with the score of the position when it is played.
    pub(crate) fn played(&mut self, line: &Line, mv: Move, value: i32) {
        let mood = &mut self.now.mood;
        mood.baited = false;
        mood.backers = [false; VOTERS];
        mood.pressed = presses(line.position(), mv);
        self.now.last = Some((line.clone(), value));
    }

    /// Reads the move the other side has just played.
    fn note(&mut self, run: &mut Run, line: &Line, value: i32, bite: i32) {
        let Some((last, before)) = self.now.last.take() else {
            return;
        };
        if !self.now.sound {
            self.now.mood.baited = false;
            self.now.mood.backers = [false; VOTERS];
            return;
        }
        self.now.mood.watch(before, value, bite);
        let (ours, theirs) = (
            line.moves()[last.moves().len()],
            line.moves()[last.moves().len() + 1],
        );
        let mut back = last;
        if back.play(ours).is_err() {
            return;
        }
        let (replies, nodes) = self.naive_replies(&back, run.left());
        run.spend(nodes);
        if run.late() {
            // Cut short, so it says nothing about how far they look.
            return;
        }
        for (alike, mv) in self.now.alike.iter_mut().zip(replies) {
            *alike += i32::from(mv == Some(theirs));
        }
        self.now.moves += 1;
    }

    /// What people who look one to six plies ahead would play here, and the nodes
    /// that took, no more than are `left`.
    fn naive_replies(
        &mut self,
        line: &Line,
        (left, stop): (Limits, &StopToken),
    ) -> ([Option<Move>; GLANCES], u64) {
        let mut replies = [None; GLANCES];
        let limits = Limits {
            depth: GLANCES as u32,
            nodes: GLANCE_NODES.min(left.nodes),
            time: left.time,
            ..Limits::default()
        };
        self.naive.new_game();
        let finish = self
            .naive
            .search(line, None, limits, Options::default(), stop, |report| {
                if let Some(reply) = replies.get_mut(report.depth.max(1) as usize - 1) {
                    *reply = report.pv.first().copied();
                }
            });
        let nodes = match finish {
            Finish::Best { report, .. } => report.nodes,
            Finish::NoMove => 0,
        };
        // Who ran out of nodes stays with what was found.
        for index in 1..GLANCES {
            replies[index] = replies[index].or(replies[index - 1]);
        }
        (replies, nodes)
    }

    /// The share of their moves that somebody looking `index + 1` plies ahead would
    /// also have played, in 1024ths.
    fn share(&self, index: usize) -> i32 {
        (self.now.alike[index] + 3) * 1_024 / (self.now.moves + 18)
    }

    /// Looks for a mate without minding sacrifices. `true` when there is one and
    /// `report` now holds it.
    fn strike(
        &mut self,
        run: &mut Run,
        line: &Line,
        only: Option<&[Move]>,
        share: u32,
        report: &mut Report,
    ) -> bool {
        let (left, stop) = run.left();
        // The skills keep their part of what is left.
        let part = u64::from(share) * 100
            / u64::from(share + self.now.mood.scaled(run.options().tune.style) as u32).max(1);
        let limits = Limits {
            nodes: match left.nodes {
                u64::MAX => u64::MAX,
                nodes => nodes / 100 * part,
            },
            time: left.time.map(|time| time * part as u32 / 100),
            ..left
        };
        if limits.nodes == 0 || limits.nodes == u64::MAX && limits.time.is_none() {
            return false;
        }
        let finish = self
            .striker
            .search(line, only, limits, Options::daring(), stop, |_| {});
        let Finish::Best { report: found, .. } = finish else {
            return false;
        };
        run.spend(found.nodes);
        if found.value >= MATE_BOUND {
            report.pv = found.pv;
            report.value = found.value;
            return true;
        }
        self.now.mood.near_miss(&found, report.value);
        false
    }

    /// Lets every skill mark every move within the budget and changes `report` to
    /// the move that comes out on top.
    fn vote(&mut self, run: &mut Run, line: &Line, report: &mut Report, advice: &mut Advice) {
        let tune = run.options().tune;
        let position = run.board().clone();
        let us = position.side_to_move();
        let (best, value, depth) = (report.pv[0], report.value, report.depth as i32);
        self.now.mood.weak.look_over(&position);
        for mv in report.pv.iter().step_by(2).skip(1).take(3) {
            self.now.mood.weak.expose(mv.to, 15, by::SEARCH);
        }
        let mood = self.now.mood;
        let small = mood.scaled(tune.pace);
        let budget = small + tune.bold * mood.careless() / 1_024;
        let floor = value - allowed(budget, value, tune.desperate);
        let ply = run.played();
        let aim = mood.weak.aim(&position, us);
        let space = room(&position, us);
        // Stretches of five moves, by no rule that could be seen through.
        let wave = mix(u64::from(tune.luck as u32) ^ mix(ply as u64 / 10)).is_multiple_of(2);
        let patient = mood.heat == 0 && value.abs() < 300;
        let lead = leader(&position, ply, value, &mood);
        let weigh = |element| {
            if tune.elements > 0 {
                strength(lead, element)
            } else {
                1_024
            }
        };
        let heard = |index: usize| tune.voters & 1 << index != 0;

        let first = Choice {
            mv: best,
            worth: LEAST,
            fooled: 0,
            pressing: presses(&position, best),
            backers: [false; VOTERS],
            lure: None,
        };
        let mut chosen = first;
        let mut own = first;
        // What can be seen without searching comes first, so that the searches go to
        // the moves with the best prospects.
        let mut seen: Vec<Seen> = Vec::new();
        let mut roots = vec![best];
        roots.extend(run.roots().iter().copied().filter(|&mv| mv != best));
        for mv in roots {
            let mut next = line.clone();
            if next.play(mv).is_err() || next.position().legal_moves().is_empty() {
                if mv == best {
                    return;
                }
                continue;
            }
            let pressing = presses(&position, mv);
            let after = next.position();
            let mut marks = [0; VOTERS];
            marks[TEMPO] = mood.tempo(pressing)
                + if pressing == wave { small / 2 } else { 0 }
                + if mood.heat > 0 && pressing { 5 } else { 0 };
            marks[WEAK] = (mood.weak.aim(after, us) - aim) / 8;
            marks[RULES] = rules(run, &position, mv, value);
            if mood.daring == Some(mv) {
                marks[STRIKE] = 20;
            }
            if patient && !pressing {
                marks[PATIENCE] = room(after, us) - space;
            }
            seen.push(Seen {
                mv,
                next,
                pressing,
                marks,
            });
        }
        // Each voter has its own scale, so all are brought to votes.
        let promise = |marks: &[i32; VOTERS], mark: &[i32; VOTERS]| {
            let more: [i32; VOTERS] = std::array::from_fn(|index| {
                if heard(index) {
                    marks[index] - mark[index]
                } else {
                    0
                }
            });
            let votes: [i32; VOTERS] =
                std::array::from_fn(|index| (more[index] * VOTE / SIZE[index]).clamp(-VOTE, VOTE));
            let hoped: i32 = (0..VOTERS)
                .map(|index| {
                    let gain = more[index].clamp(-60, 200) * mood.trust(index) / 1_024;
                    // Helped along when the element before it agrees.
                    let fed = tune.elements > 0
                        && (0..VOTERS).any(|other| {
                            (ELEMENT[other] + 1) % 5 == ELEMENT[index] && votes[other] >= FOR
                        });
                    let gain = if fed && gain > 0 { gain * 5 / 4 } else { gain };
                    gain * weigh(ELEMENT[index]) / 1_024
                })
                .sum();
            (hoped, votes)
        };
        let plain_marks = seen[0].marks;
        seen[1..].sort_by_key(|other| -promise(&other.marks, &plain_marks).0);
        // The marks of the best move, which all others are held against.
        let mut base: Option<[i32; VOTERS]> = None;
        let mut plain: Option<Vec<i32>> = None;
        let start = run.left().0;
        for Seen {
            mv,
            next,
            pressing,
            mut marks,
        } in seen
        {
            // Keep enough for the last look at the move chosen.
            if run.out_of_budget() || scarce(run.left().0, start) {
                break;
            }
            // Clearly worse moves go first and cheaply.
            let near = |run: &mut Run| {
                run.after(&[mv], depth - 5, floor - 1, floor)
                    .is_some_and(|score| score >= floor)
            };
            if mv != best && !near(run) {
                continue;
            }
            let bait = if heard(TRAP) {
                self.bait(run, mv, &next, value, depth)
            } else {
                Bait::default()
            };
            marks[TRAP] = bait.hope * mood.bite() / 1_024;
            let Some(mark) = base else {
                base = Some(marks);
                own.fooled = bait.fooled;
                own.lure = bait.lure;
                chosen = own;
                continue;
            };
            let (hoped, mut votes) = promise(&marks, &mark);
            if hoped <= chosen.worth {
                continue;
            }
            if heard(SECOND) {
                if plain.is_none() {
                    let mut other = line.clone();
                    if other.play(best).is_ok() {
                        plain = Some(self.second_look(run, &other));
                    }
                }
                let second = self.second_look(run, &next);
                // Two depths would be compared otherwise.
                let both = plain.iter().flatten().zip(&second).last();
                if let Some((plain, second)) = both {
                    votes[SECOND] = ((second - plain) * VOTE / SIZE[SECOND]).clamp(-VOTE, VOTE);
                }
            }
            if !approved(&votes) {
                continue;
            }
            let Some(price) = price(run, mv, depth - 4, value, floor) else {
                continue;
            };
            let worth = hoped - price;
            if worth > chosen.worth {
                chosen = Choice {
                    mv,
                    worth,
                    fooled: bait.fooled,
                    pressing,
                    backers: votes.map(|vote| vote >= FOR),
                    lure: bait.lure,
                };
            }
        }
        // Out of many moves the one picked is easily one that was overrated, so it
        // must hold in a search as deep as the main one.
        let mut score = value;
        if chosen.mv != best {
            match run.after(&[chosen.mv], depth, floor - 1, floor) {
                Some(after) if after >= floor => score = after.min(value),
                _ => chosen = own,
            }
        }
        self.now.mood.baited = chosen.fooled > 0;
        self.now.mood.pressed = chosen.pressing;
        self.now.mood.backers = chosen.backers;
        if let Some(lure) = chosen.lure {
            self.now.mood.weak.expose(lure, 20, by::TRAP);
        }
        advice.fooled = chosen.fooled;
        if chosen.mv != best {
            advice.changed = true;
            report.pv = vec![chosen.mv];
            report.value = score;
        }
    }

    /// What `mv` gains on average against people who look a few plies ahead.
    fn bait(&mut self, run: &mut Run, mv: Move, next: &Line, value: i32, depth: i32) -> Bait {
        let least = run.options().tune.trap;
        let mut bait = Bait::default();
        let (replies, nodes) = self.naive_replies(next, run.left());
        run.spend(nodes);
        let mut known: Vec<(Move, i32)> = Vec::new();
        for (index, reply) in replies.into_iter().enumerate() {
            let Some(reply) = reply else { continue };
            let gain = match known.iter().find(|(mv, _)| *mv == reply) {
                Some(&(_, gain)) => gain,
                None => {
                    let score =
                        run.after(&[mv, reply], depth - 6, value + least - 1, value + PRIZE);
                    let gain = score.map_or(0, |score| (score - value).min(PRIZE));
                    let gain = if gain >= least { gain } else { 0 };
                    known.push((reply, gain));
                    gain
                }
            };
            bait.hope += gain * self.share(index);
            if gain > 0 {
                bait.fooled += 1;
                bait.lure = Some(reply.to);
            }
        }
        let total: i32 = (0..GLANCES).map(|index| self.share(index)).sum();
        bait.hope /= total.max(1_024);
        bait
    }

    /// Our score after a move of ours by the engine at its simplest, ply by ply, to
    /// check the main search by quite another way of looking.
    fn second_look(&mut self, run: &mut Run, next: &Line) -> Vec<i32> {
        let (left, stop) = run.left();
        let limits = Limits {
            depth: 5,
            nodes: left.nodes.min(10_000),
            time: left.time,
            ..Limits::default()
        };
        self.naive.new_game();
        let mut rounds = Vec::new();
        let finish = self
            .naive
            .search(next, None, limits, Options::PLAIN, stop, |report| {
                rounds.push(-report.value);
            });
        if let Finish::Best { report, .. } = finish {
            run.spend(report.nodes);
        }
        rounds
    }
}

/// How much worse than `value` a move may be. Lost, the more it is lost the more
/// may be risked, up to `desperate`. Nothing is worth bringing down a game that is
/// not yet lost.
fn allowed(budget: i32, value: i32, desperate: i32) -> i32 {
    if value < LOSING {
        budget + (LOSING - value).min(desperate)
    } else {
        budget.min(value - LOSING)
    }
}

/// Draws are disliked in full from half a pawn ahead, not at all from half a pawn
/// behind.
fn dislike(most: i32, value: i32) -> i32 {
    most * (value.clamp(-50, 50) + 50) / 100
}

/// At least two for it, and neither the second look nor the rules forbid it.
fn approved(votes: &[i32; VOTERS]) -> bool {
    let agreed = votes.iter().filter(|&&vote| vote >= FOR).count();
    agreed >= 2 && votes[SECOND] > -VOTE && votes[RULES] > -VOTE
}

/// A move and what the skills see at a glance.
struct Seen {
    mv: Move,
    next: Line,
    pressing: bool,
    marks: [i32; VOTERS],
}

/// Whether less than two fifths are left.
fn scarce(left: Limits, start: Limits) -> bool {
    let few = start.nodes != u64::MAX && left.nodes < start.nodes / 5 * 2;
    let short = match (left.time, start.time) {
        (Some(left), Some(start)) => left < start * 2 / 5,
        _ => false,
    };
    few || short
}

#[derive(Clone, Copy)]
struct Choice {
    mv: Move,
    worth: i32,
    fooled: u32,
    pressing: bool,
    backers: [bool; VOTERS],
    lure: Option<Square>,
}

#[derive(Default)]
struct Bait {
    /// Gain on average, before asking how often they walk into traps.
    hope: i32,
    fooled: u32,
    /// Where the reply that falls for it goes.
    lure: Option<Square>,
}

/// What `mv` costs against the best reply. `None` when it falls below `floor`.
fn price(run: &mut Run, mv: Move, depth: i32, value: i32, floor: i32) -> Option<i32> {
    let score = run.after(&[mv], depth, floor - 1, value)?;
    (score >= floor).then_some((value - score).max(0))
}

/// The mark of the rules: ahead, a repetition lets them escape, and so does
/// shuffling on when the fifty moves are half gone.
fn rules(run: &mut Run, position: &Position, mv: Move, value: i32) -> i32 {
    if value <= 0 {
        return 0;
    }
    if run.repeats(mv) {
        return -value.max(SIZE[RULES]);
    }
    let us = position.side_to_move();
    let quiet = position.halfmove_clock();
    let resets = position.piece_at(mv.to).is_some()
        || position.pieces(us, Kind::Pawn) & 1 << mv.from.index() != 0;
    if resets || quiet < 50 {
        0
    } else {
        -value.min(100) * i32::from(quiet - 50).min(50) / 50
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The other side plays `moves` moves that lose `loss` each.
    fn after(mood: &mut Mood, moves: usize, loss: i32) {
        for _ in 0..moves {
            mood.watch(0, loss, 80);
        }
    }

    #[test]
    fn boldness_follows_what_the_other_side_shows() {
        let mut mood = Mood::default();
        assert_eq!(mood.careless(), 0);
        after(&mut mood, 10, 20);
        assert_eq!(mood.careless(), 0, "small differences are noise");
        after(&mut mood, 10, 100);
        let bold = mood.careless();
        assert!(bold > 500, "{bold}");
        // Weak at first, then steady: may have been pretending.
        after(&mut mood, 20, 0);
        assert!(mood.careless() < bold / 2);
    }

    #[test]
    fn who_steps_around_traps_is_not_careless() {
        let (mut honest, mut sly) = (Mood::default(), Mood::default());
        for (mood, step) in [(&mut honest, 100), (&mut sly, 50)] {
            for turn in 0..16 {
                mood.baited = turn % 2 == 0;
                mood.watch(0, step, 80);
            }
        }
        assert!(honest.bite() > sly.bite());
        assert!(honest.careless() > 2 * sly.careless());
    }

    #[test]
    fn a_daring_move_is_for_one_turn() {
        let mut mood = Mood {
            daring: "e2e4".parse().ok(),
            ..Mood::default()
        };
        mood.watch(0, 0, 80);
        assert_eq!(mood.daring, None);
    }

    #[test]
    fn every_element_keeps_a_voice() {
        for lead in 0..5 {
            assert!((0..5).all(|element| strength(lead, element) >= 512));
            assert_eq!(strength(lead, lead), 1_536);
            // Fed by the leader against held down by it.
            assert_eq!(strength(lead, (lead + 1) % 5), 1_229);
            assert_eq!(strength(lead, (lead + 2) % 5), 512);
            assert_eq!(strength(lead, (lead + 3) % 5), 768);
            assert_eq!(strength(lead, (lead + 4) % 5), 1_024);
        }
        let mood = Mood::default();
        assert_eq!(leader(&Position::start(), 0, 0, &mood), WOOD);
        assert_eq!(leader(&Position::start(), 30, 0, &mood), WATER);
        assert_eq!(leader(&Position::start(), 0, 200, &mood), EARTH);
        let ending = Position::from_fen("4k3/8/8/8/8/8/8/R3K3 w - - 0 1").unwrap();
        assert_eq!(leader(&ending, 90, 0, &mood), METAL);
    }

    #[test]
    fn what_a_move_may_cost() {
        assert_eq!(allowed(70, 0, 120), 70);
        assert_eq!(allowed(70, -80, 120), 40, "never below the line");
        assert_eq!(allowed(70, -120, 120), 0);
        assert_eq!(allowed(10, -150, 120), 40, "more when lost");
        assert_eq!(allowed(10, -900, 120), 130, "but not without end");
    }

    #[test]
    fn two_votes_and_no_veto() {
        let votes = |pairs: &[(usize, i32)]| {
            let mut votes = [0; VOTERS];
            for &(voter, vote) in pairs {
                votes[voter] = vote;
            }
            approved(&votes)
        };
        assert!(!votes(&[(TRAP, VOTE)]));
        assert!(!votes(&[(TRAP, VOTE), (TEMPO, FOR - 1)]));
        assert!(votes(&[(TRAP, VOTE), (TEMPO, FOR)]));
        assert!(votes(&[(TRAP, VOTE), (TEMPO, FOR), (SECOND, 1 - VOTE)]));
        assert!(!votes(&[(TRAP, VOTE), (TEMPO, FOR), (SECOND, -VOTE)]));
        assert!(!votes(&[(TRAP, VOTE), (TEMPO, FOR), (RULES, -VOTE)]));
    }

    #[test]
    fn draws_are_welcome_when_worse() {
        let all = [-200, -50, 0, 50, 900].map(|value| dislike(30, value));
        assert_eq!(all, [0, 0, 15, 30, 30]);
    }

    /// Asking again, as after a cancel, reads the same game and not a new one.
    #[test]
    fn asking_twice_changes_nothing() {
        let mut options = Options::default();
        options.tune = options.tune.cunning();
        let limits = Limits {
            nodes: 20_000,
            ..Limits::default()
        };
        let stop = StopToken::default();
        let mut line = Line::new(Position::start());
        let (mut style, mut searcher) = (Style::new(), Searcher::new(1 << 20));
        for mv in ["e2e4", "f7f6", "d2d4", "g7g5"] {
            if line.moves().len().is_multiple_of(2) {
                style.search(&mut searcher, &line, None, limits, options, &stop, |_| {});
            }
            line.play(mv.parse().unwrap()).unwrap();
        }
        let ask = |style: &mut Style, searcher: &mut Searcher| {
            searcher.new_game();
            style
                .search(searcher, &line, None, limits, options, &stop, |_| {})
                .1
        };
        let first = ask(&mut style, &mut searcher);
        let moves = style.now.moves;
        assert!(moves > 0);
        assert_eq!(ask(&mut style, &mut searcher), first);
        assert_eq!(style.now.moves, moves);
    }
}
