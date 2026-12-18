# Seven-fold repetition (a community rule, like exiled kings)

A game is drawn when the same position has arisen seven times (not necessarily in a row).
Mate and stalemate come first: a repeat that gives mate is mate. Seven, not three or five,
because long travellers reach a position by many innocent routes.

**Position** (`State::repetition_key`, `Multiverse::repetition_hash`):

- the side to move;
- for every timeline, its latest board: the pieces and which have moved (castling, the double
  step), keyed by the timeline's number;
- for a timeline in the active range, how far its latest board lies from the present (half-turns);
  a timeline outside it is never played again, so only its pieces count (its distance grows every
  turn and would make a game with one dead timeline never repeat);
- NOT any board's own time, nor the earlier boards: time only moves forward, so a position can only
  recur if time is left out.

Consequences: with several active timelines every one of them must return to the same arrangement
together; one board repeating while another changes is no repetition; creating a timeline gives a
different position.

**Counting**: occurrences along the game from the start (`Game::repetitions`, constant
`web::tree::REPETITION_DRAW = 7`). In a search, the count is the game's history (the `position ...
moves` list) plus the search path; only positions already seen 3+ times in the history need
checking, so a game without repeats pays nothing.

**Where**: `Game::status` -> `Status::Repetition` ("repetition" in the wasm view), the sprt
referee, the site's game server (`supabase/functions/game`, status `repetition` -> termination
`repetition`), the rules page.
