-- One row per match: its settings and where it stands now.
CREATE TABLE matches (
    id           TEXT PRIMARY KEY,
    creator      TEXT NOT NULL,
    request_id   TEXT NOT NULL,
    settings     TEXT NOT NULL,
    rev          INTEGER NOT NULL,
    -- Time left when last written. NULL without a clock.
    white_ms     INTEGER,
    black_ms     INTEGER,
    -- Clock samples below this number may have been handed out.
    seq_reserved INTEGER NOT NULL,
    UNIQUE (creator, request_id)
) STRICT;

-- Who may see a match, and which seats they hold.
CREATE TABLE access (
    match_id TEXT NOT NULL REFERENCES matches (id) ON DELETE CASCADE,
    actor    TEXT NOT NULL,
    white    INTEGER NOT NULL,
    black    INTEGER NOT NULL,
    PRIMARY KEY (match_id, actor)
) STRICT, WITHOUT ROWID;

-- One row per revision. Receipts are rebuilt from here, so a row holds
-- everything its receipt showed that the moves alone do not give.
CREATE TABLE events (
    match_id   TEXT NOT NULL REFERENCES matches (id) ON DELETE CASCADE,
    rev        INTEGER NOT NULL,
    -- NULL when the Host itself acted: a flag, or the machine.
    actor      TEXT,
    request_id TEXT,
    body       TEXT NOT NULL,
    claim      TEXT,
    -- The move list changes by dropping `undone` moves, then adding `move`.
    undone     INTEGER NOT NULL,
    move       TEXT,
    draw_offer TEXT,
    paused     INTEGER NOT NULL,
    winner     TEXT,
    reason     TEXT,
    white_ms   INTEGER,
    black_ms   INTEGER,
    running    TEXT,
    sample_seq INTEGER,
    -- Seats the actor held at that moment.
    white_seat INTEGER NOT NULL,
    black_seat INTEGER NOT NULL,
    PRIMARY KEY (match_id, rev),
    UNIQUE (match_id, actor, request_id)
) STRICT;

CREATE TABLE studies (
    id         TEXT PRIMARY KEY,
    actor      TEXT NOT NULL,
    request_id TEXT NOT NULL,
    pgn        TEXT NOT NULL,
    start_fen  TEXT NOT NULL,
    moves      TEXT NOT NULL,
    result     TEXT NOT NULL,
    variations INTEGER NOT NULL,
    UNIQUE (actor, request_id)
) STRICT;
