# Seven-fold repetition (a community rule, like exiled kings)

A game is drawn when the same position has come round seven times **in a row**: the game is going
round a loop, and has been through the loop's position seven times with nothing new in between.
Mate and stalemate come first: a repeat that gives mate is mate. Seven, not three or five, because
long travellers reach a position by many innocent routes.

Precisely: for some loop length `p` actions (even: the side to move is part of a position), every
one of the last `6p` positions equals the one `p` actions before it. (So a shuffle that takes 4
actions per round is drawn after 24 actions, and the engine only ever looks at the last `6p + 1`
positions, never the whole game. Seven visits to a position scattered through a game, by different
routes, are not a repetition: a game's history is never the same twice, so only an unbroken loop
is a stuck game.)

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

**Counting**: `web::tree::loops_of(keys)` takes the positions' keys newest first and returns the
largest loop count over the even `p` (each `p` is followed back only while it keeps repeating, so a
game with no loop costs a comparison or two per `p`); `Game::repetitions` feeds it the path to a
node; the constant is `web::tree::REPETITION_DRAW = 7`. In a search, the keys are the game's
history (the `position ... moves` list) followed by the search path; a position can only be the
7th of a loop if the last `p` positions already repeat, so the search only needs to look when the
game's own last positions are in a loop (>= 3 rounds is a safe gate); a game that is not in one
pays nothing.

**Where**: `Game::status` -> `Status::Repetition` ("repetition" in the wasm view), the sprt
referee, the site's game server (`supabase/functions/game`, status `repetition` -> termination
`repetition`), the rules page.
