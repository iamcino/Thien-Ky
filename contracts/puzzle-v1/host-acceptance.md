# Puzzle-v1 acceptance gate (proposal; B proof/Host, A UI)

Schema tests are shape only. Real tk-rules/tk-engine proof, SQLite Host,
WASM Host/Worker and actual client must pass; no fixture-only claims.
B supplies verified catalog examples and independent checker. A+B record
exact hashes, results, limitations; Cino decides merge, enablement, release.

| ID | Real test / expected result |
|---|---|
| P01 | Lichess CC0 import applies first UCI setup move, correct presented FEN, never trusts following PV/theme. Reject illegal setup/FEN, unknown proof, mate 1/6. Verify exact mate distances 2/3/4/5 for both colors with independent verifier. Generated + Lichess duplicates dedup, both sources recorded. |
| P02 | ≥2 winning first moves, both accepted. Exercise all defender branches: longest mate defense, deterministic tie; faster mate allowed in valid branch. Legal non-mate/out-of-budget fails immediately; illegal returns illegal_move, no mutation. Actual promotion, castle/EP, stalemate, dead, repetition/halfmove/claim and final move mate. Timeout/unknown never wrong. |
| P03 | White & Black solves, nonterminal history +2 and rev+1 atomically, same solver turn; terminal +1, solved/remaining0/no legal moves. No clock, ordinary commands unavailable. Restart after each receipt, exact replay, no unconfirmed defense. |
| P04 | Wrong legal move commits failed receipt and rev+1, previous accepted FEN/history unchanged, 0 points. Reopen/select does not consume attempt; explicit retry increments and restores gốc, rev monotonic, old receipt exact, stale new ID cannot affect next attempt. |
| P05 | All normal page/snapshot/receipt/error/backup before explicit reveal: no answer list/PV/proof or Lichess ID. Piece hint only from, move only one proven UCI, penalty persists before response. Foreign actor/revoked cannot replay hint/solution. Reveal after explicit user gesture, line from root, FEN/SAN checked, UI read-only. |
| P06 | Easy/Vừa/Khó 100/200/300, piece 85/170/255, move/retry 60/120/180, piece+move or retry+piece min60%, repeated hints no compounding, reveal 0 for unfinished and future attempts. Solved then reveal preserves earned/best; 0-point solve marked solved. Re-solving/replay never duplicates total; Auto rating unchanged. |
| P07 | Lose reply after select/play wrong/play correct/play solved/hint piece/hint move/reveal/retry, terminate and reopen Host; same payload ID exact historical receipt, cross-type/different payload conflict, stale new ID no commit. Disk full/BUSY, proof error, Worker failure before commit never changes rev/attempt/score/reveal. Actor/seat isolation, revoked rights, ordinary match IDs. |
| P08 | >300 rows, difficulty/solved filters, limits 1/50, empty final page, stable order, no gaps/duplicates; cursor scoped to actor/filter/version/progress, update catalogue/progress forces reload, invalid cursor safe, delayed stale page dropped, global points not page totals. |
| P09 | Native old SQLite ván/study/receipt/clock migration atomic; exact old IDs/replays and data intact. WASM OPFS likewise; interrupt each migration write (including quota/full), old or fully new valid DB, retry idempotent, older program refuses too_new; no hidden fallback. Multi-tab/BFCache/lease, explicit RAM labeling and keep request user gesture. |
| P10 | Save/load v1 compatibility, puzzle-bearing version older Host rejects politely. Verify full event path incl failed/discarded attempts/receipts, typed evidence; malformed points/overflow, illegal archived move, forged solved, unknown proof, other-actor data reject, score recomputed. added/continued/known/different no duplicate, divergent local preserved, write failure rollback. Lost import reply then repeated file known: reconcile IDs plus refresh active snapshot, no Auto/online rank impact. |
| P11 | Actual A UI list/filter/paging, source+solved badge/points, no clock, mate goal, both colors and 30/40 views, keyboard/tap/drag/promotion, wrong/retry/reveal confirm, stale/loss/reload blocked storage and RAM explicit, backup. No optimistic moves/points, animation confirmed snapshot only, stale route discarded. Chromium/Firefox/WebKit actual; Windows physical later. |
| P12 | Unchanged core wire fixtures and Rust CI all pass, ordinary play/clock/AI/Auto/study/export/hint unaffected. Strict integer/duplicate/unknown key parser. Old client never opens reserved puz- IDs. |

The JSON examples check shape, requests vs replies, absence of hidden
fields, source, pagination, scoring, wire-play reuse; not real Host
outputs. Lichess 00sHx sample is format-only (not admitted puzzle), legal
lists are abbreviated and Black example synthetic. No schema assertion
proves chess/durability; B supplies verified examples, tests and evidence.
