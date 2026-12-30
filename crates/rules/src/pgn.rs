//! PGN, stage one: one game, main line only.
//!
//! Import checks every move and the result. Comments, numeric glyphs, `!`/`?`
//! marks and variations are skipped and counted in [`Skipped`], not kept.
use std::{collections::HashSet, fmt};

use tk_protocol::{Move, Outcome, Side, START_FEN};

use crate::{opponent, position::Position, Game};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PgnResult {
    Win(Side),
    Draw,
    /// `*`: unfinished or unknown.
    Open,
}

impl PgnResult {
    const ALL: [Self; 4] = [
        Self::Win(Side::White),
        Self::Win(Side::Black),
        Self::Draw,
        Self::Open,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Win(Side::White) => "1-0",
            Self::Win(Side::Black) => "0-1",
            Self::Draw => "1/2-1/2",
            Self::Open => "*",
        }
    }
}

impl From<Option<Outcome>> for PgnResult {
    fn from(outcome: Option<Outcome>) -> Self {
        match outcome {
            Some(Outcome::Win { winner, .. }) => Self::Win(winner),
            Some(Outcome::Draw { .. }) => Self::Draw,
            None => Self::Open,
        }
    }
}

/// What import read but did not keep.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    pub comments: usize,
    pub annotations: usize,
    pub variations: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pgn {
    /// In file order.
    pub tags: Vec<(String, String)>,
    pub start: Position,
    /// Legal in order. They may run past an automatic draw, because older
    /// games did; [`Game::from_record`] applies today's rules.
    pub moves: Vec<Move>,
    pub result: PgnResult,
    pub skipped: Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PgnErrorKind {
    Syntax,
    /// A tag is repeated, reserved, badly named or has an impossible value.
    Tag,
    /// Chess960 and other variants.
    UnsupportedVariant,
    MoveNumber,
    /// The move is illegal, ambiguous or unreadable.
    Move,
    /// The result is missing or contradicts the tag or the final position.
    Result,
    /// Text after the end of the game, usually a second game.
    Trailing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PgnError {
    /// One-based line in the input. Zero when exporting.
    pub line: usize,
    pub kind: PgnErrorKind,
}

impl fmt::Display for PgnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            PgnErrorKind::Syntax => "invalid PGN syntax",
            PgnErrorKind::Tag => "invalid tag",
            PgnErrorKind::UnsupportedVariant => "only standard chess is supported",
            PgnErrorKind::MoveNumber => "wrong move number",
            PgnErrorKind::Move => "move cannot be played",
            PgnErrorKind::Result => "missing or contradictory result",
            PgnErrorKind::Trailing => "text after the end of the game",
        };
        write!(f, "line {}: {what}", self.line)
    }
}

impl std::error::Error for PgnError {}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn error(&self, kind: PgnErrorKind) -> PgnError {
        let line = 1 + self.text.as_bytes()[..self.at]
            .iter()
            .filter(|&&b| b == b'\n')
            .count();
        PgnError { line, kind }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    /// Skips whitespace and `%` escape lines.
    fn space(&mut self) {
        while let Some(b) = self.peek() {
            let line_start = self.at == 0 || self.text.as_bytes()[self.at - 1] == b'\n';
            if b == b'%' && line_start {
                self.line_end();
            } else if b.is_ascii_whitespace() {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn line_end(&mut self) {
        self.at += self.rest().find('\n').unwrap_or(self.rest().len());
    }

    /// Skips whitespace and comments, counting the comments.
    fn filler(&mut self, skipped: &mut Skipped) -> Result<(), PgnError> {
        loop {
            self.space();
            match self.peek() {
                Some(b';') => self.line_end(),
                Some(b'{') => match self.rest().find('}') {
                    Some(end) => self.at += end + 1,
                    None => return Err(self.error(PgnErrorKind::Syntax)),
                },
                _ => return Ok(()),
            }
            skipped.comments += 1;
        }
    }

    fn take_while(&mut self, keep: impl Fn(u8) -> bool) -> &'a str {
        let rest = self.rest();
        // Only ASCII bytes are ever kept, so this never splits a character.
        let end = rest
            .bytes()
            .position(|b| !b.is_ascii() || !keep(b))
            .unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn tag(&mut self) -> Result<(String, String), PgnError> {
        let syntax = PgnErrorKind::Syntax;
        self.space();
        let name = self
            .take_while(|b| b.is_ascii_alphanumeric() || b == b'_')
            .to_owned();
        self.space();
        if name.is_empty() || !self.eat("\"") {
            return Err(self.error(syntax));
        }
        let mut value = String::new();
        let mut chars = self.rest().char_indices();
        let end = loop {
            match chars.next() {
                Some((i, '"')) => break i + 1,
                Some((_, '\\')) => match chars.next() {
                    Some((_, c @ ('"' | '\\'))) => value.push(c),
                    _ => return Err(self.error(syntax)),
                },
                Some((_, c)) if !c.is_control() => value.push(c),
                _ => return Err(self.error(syntax)),
            }
        };
        self.at += end;
        self.space();
        if !self.eat("]") {
            return Err(self.error(syntax));
        }
        Ok((name, value))
    }

    /// Skips a balanced variation; the opening parenthesis is already read.
    fn variation(&mut self) -> Result<(), PgnError> {
        let mut depth = 1;
        while depth > 0 {
            self.filler(&mut Skipped::default())?;
            match self.rest().chars().next() {
                None => return Err(self.error(PgnErrorKind::Syntax)),
                Some(c) => {
                    depth += i32::from(c == '(') - i32::from(c == ')');
                    self.at += c.len_utf8();
                }
            }
        }
        Ok(())
    }

    fn result(&mut self) -> Option<PgnResult> {
        PgnResult::ALL.into_iter().find(|r| self.eat(r.as_str()))
    }
}

fn start_from(tags: &[(String, String)]) -> Result<Position, PgnErrorKind> {
    let get = |name: &str| tags.iter().find(|(n, _)| n == name).map(|(_, v)| &**v);
    // "From Position" is how Lichess labels standard chess with a FEN.
    if !matches!(
        get("Variant").map(str::to_ascii_lowercase).as_deref(),
        None | Some("standard" | "from position")
    ) {
        return Err(PgnErrorKind::UnsupportedVariant);
    }
    match (get("SetUp"), get("FEN")) {
        (None | Some("1"), Some(fen)) => Position::from_fen(fen).map_err(|_| PgnErrorKind::Tag),
        (None | Some("0"), None) => Ok(Position::start()),
        _ => Err(PgnErrorKind::Tag),
    }
}

/// Reads exactly one game.
pub fn parse(text: &str) -> Result<Pgn, PgnError> {
    let mut r = Reader {
        text: text.strip_prefix('\u{feff}').unwrap_or(text),
        at: 0,
    };
    let mut skipped = Skipped::default();
    let mut tags: Vec<(String, String)> = Vec::new();
    let mut names = HashSet::new();
    loop {
        r.filler(&mut skipped)?;
        if !r.eat("[") {
            break;
        }
        let tag = r.tag()?;
        if !names.insert(tag.0.clone()) {
            return Err(r.error(PgnErrorKind::Tag));
        }
        tags.push(tag);
    }
    let start = start_from(&tags).map_err(|kind| r.error(kind))?;
    let mut position = start.clone();
    let mut moves = Vec::new();
    let result = loop {
        r.filler(&mut skipped)?;
        if let Some(result) = r.result() {
            break result;
        }
        match r.peek() {
            None => return Err(r.error(PgnErrorKind::Result)),
            Some(b'$') => {
                r.at += 1;
                let glyph = r.take_while(|b| b.is_ascii_digit());
                if glyph.parse::<u8>().is_err() {
                    return Err(r.error(PgnErrorKind::Syntax));
                }
                skipped.annotations += 1;
            }
            Some(b'(') => {
                r.at += 1;
                r.variation()?;
                skipped.variations += 1;
            }
            Some(b'!' | b'?') => {
                r.take_while(|b| matches!(b, b'!' | b'?'));
                skipped.annotations += 1;
            }
            Some(b'0'..=b'9') if !r.rest().starts_with("0-0") => {
                let number = r.take_while(|b| b.is_ascii_digit());
                if number.parse() != Ok(position.fullmove_number()) {
                    return Err(r.error(PgnErrorKind::MoveNumber));
                }
                r.space();
                r.take_while(|b| b == b'.');
            }
            Some(_) => {
                let san = r.take_while(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'#' | b'=' | b'-')
                });
                if san.is_empty() {
                    return Err(r.error(PgnErrorKind::Syntax));
                }
                let mv = position
                    .parse_san_loose(san)
                    .map_err(|_| r.error(PgnErrorKind::Move))?;
                let _ = position.make(mv);
                moves.push(mv);
            }
        }
    };
    let tagged = tags.iter().find(|(name, _)| name == "Result");
    let on_board = if position.has_legal_move() {
        None
    } else if position.in_check() {
        Some(PgnResult::Win(opponent(position.side_to_move())))
    } else {
        Some(PgnResult::Draw)
    };
    if tagged.is_some_and(|(_, value)| value != result.as_str())
        || (result != PgnResult::Open && on_board.is_some_and(|r| r != result))
    {
        return Err(r.error(PgnErrorKind::Result));
    }
    r.filler(&mut skipped)?;
    if r.peek().is_some() {
        return Err(r.error(PgnErrorKind::Trailing));
    }
    Ok(Pgn {
        tags,
        start,
        moves,
        result,
        skipped,
    })
}

const ROSTER: [(&str, &str); 6] = [
    ("Event", "?"),
    ("Site", "?"),
    ("Date", "????.??.??"),
    ("Round", "?"),
    ("White", "?"),
    ("Black", "?"),
];

/// Writes the game in PGN export layout. `tags` may set any tag except
/// `Result`, `SetUp` and `FEN`, which come from the game itself.
pub fn export(game: &Game, tags: &[(&str, &str)]) -> Result<String, PgnError> {
    let bad_tag = PgnError {
        line: 0,
        kind: PgnErrorKind::Tag,
    };
    for (i, (name, value)) in tags.iter().enumerate() {
        let named = name.starts_with(|c: char| c.is_ascii_uppercase())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !named
            || matches!(*name, "Result" | "SetUp" | "FEN" | "Variant")
            || value.chars().any(char::is_control)
            || tags[..i].iter().any(|(n, _)| n == name)
        {
            return Err(bad_tag);
        }
    }
    let result = PgnResult::from(game.outcome()).as_str();
    let start_fen = game.start().to_fen();
    let mut out = String::new();
    let mut write_tag = |name: &str, value: &str| {
        let value = value.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(&format!("[{name} \"{value}\"]\n"));
    };
    for (name, unknown) in ROSTER {
        let given = tags.iter().find(|(n, _)| *n == name);
        write_tag(name, given.map_or(unknown, |(_, v)| v));
    }
    write_tag("Result", result);
    let mut extra: Vec<(&str, &str)> = tags
        .iter()
        .copied()
        .filter(|(name, _)| ROSTER.iter().all(|(r, _)| r != name))
        .collect();
    if start_fen != START_FEN {
        extra.extend([("SetUp", "1"), ("FEN", &*start_fen)]);
    }
    extra.sort_unstable();
    for (name, value) in extra {
        write_tag(name, value);
    }

    let mut words = Vec::new();
    let mut position = game.start().clone();
    for (i, &mv) in game.moves().iter().enumerate() {
        let number = position.fullmove_number();
        match position.side_to_move() {
            Side::White => words.push(format!("{number}.")),
            Side::Black if i == 0 => words.push(format!("{number}...")),
            Side::Black => {}
        }
        words.push(position.san(mv).expect("a game holds legal moves"));
        let _ = position.make(mv);
    }
    words.push(result.to_owned());
    let mut width = 0;
    for word in words {
        if width == 0 || width + 1 + word.len() > 79 {
            out.push('\n');
            width = word.len();
        } else {
            out.push(' ');
            width += 1 + word.len();
        }
        out.push_str(&word);
    }
    out.push('\n');
    Ok(out)
}
