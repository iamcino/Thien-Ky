-- One row for each puzzle that a player has opened. It names the puzzle as it
-- was then, so that it can be read even when the catalogue has it no more. The
-- rest sums up its events, for lists and totals.
CREATE TABLE puzzles (
    id          TEXT PRIMARY KEY,
    actor       TEXT NOT NULL,
    puzzle_id   TEXT NOT NULL,
    fen         TEXT NOT NULL,
    mate_in     INTEGER NOT NULL,
    difficulty  TEXT NOT NULL,
    sources     TEXT NOT NULL,
    rev         INTEGER NOT NULL,
    events      INTEGER NOT NULL,
    attempts    INTEGER NOT NULL,
    solved      INTEGER NOT NULL,
    best_points INTEGER NOT NULL,
    revealed    INTEGER NOT NULL,
    UNIQUE (actor, puzzle_id)
) STRICT;

-- One row for each request that was carried out, numbered from 1. Receipts are
-- rebuilt from here. Nearly every event is a revision; only asking for a known
-- solution once more is none.
CREATE TABLE puzzle_events (
    match_id   TEXT NOT NULL REFERENCES puzzles (id) ON DELETE CASCADE,
    n          INTEGER NOT NULL,
    request_id TEXT NOT NULL,
    body       TEXT NOT NULL,
    -- What the Host made of it: the verdict and the reply, the hint or the solution.
    given      TEXT NOT NULL,
    PRIMARY KEY (match_id, n),
    UNIQUE (match_id, request_id)
) STRICT;

-- One row for each request that opened a puzzle, and after how many events.
CREATE TABLE puzzle_opens (
    actor      TEXT NOT NULL,
    request_id TEXT NOT NULL,
    match_id   TEXT NOT NULL REFERENCES puzzles (id) ON DELETE CASCADE,
    events     INTEGER NOT NULL,
    PRIMARY KEY (actor, request_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX puzzle_opens_of ON puzzle_opens (match_id);
