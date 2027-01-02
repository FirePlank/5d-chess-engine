# Changelog

All notable changes to Kairos are documented in this file.

The format is based on [Keep a Changelog 2.0.0](https://keepachangelog.com/en/2.0.0/). Version numbers match the `version` field in `Cargo.toml` and follow playing strength, not API compatibility:

- **major**: decided by hand
- **minor**: a clear strength gain (usually 20 Elo or more) or a new game mode
- **patch**: smaller gains, fixes and rule updates

The bold line under a release is one direct match against the release before it, on one thread, from normal and book openings: at 8+0.08 up to 2.1.1, at 10+0.1 since. A figure after a single change comes from that change's own match against the code before it. These do not add up to the bold line. A change without a figure measured within the error of zero, or was not measured.

## [Unreleased]

### Changed

- Evaluation: a new network trained for one more pass on 11 million positions from real games, averaged from four versions.
- Evaluation: the network then learned from 1.5 million new positions of fast games, averaged from six versions.
- Evaluation: the network then learned more from real games and less from searched positions: +4.1 ± 2.1 Elo.

## [3.4.4] - 2027-01-01

**About 7 Elo stronger in standard 5D: +7.3 ± 3.2 over 3.4.3, 27,776 games.**

### Changed

- Evaluation: a new network trained directly on the scores and results of 27 million recent positions, averaged from six
  versions: +7.6 ± 6.7 Elo.

## [3.4.3] - 2027-01-01

**About 10 Elo stronger in standard 5D: +9.6 ± 6.9 over 3.4.2, 6,418 games.**

### Changed

- Evaluation: a new network that also learned from 2.1 million positions searched from balanced games with one or two
  active timelines: +8.1 ± 7.0 Elo.
- Evaluation: the network then learned from 4.9 million more positions of that kind.
- Evaluation: it then learned from 7.7 million more, with real game results counting for more when its versions were
  averaged.
- Scores move about a tenth less between depths with six or more active timelines.
- Search: eight settings retuned, among them a smaller cost for opening new timelines and fewer actions tried where the
  evaluation is far behind.

## [3.4.2] - 2026-12-31

**About 17 Elo stronger in standard 5D: +17.4 ± 6.7 over 3.4.1, 6,350 games.**

### Changed

- Evaluation: a new network, trained on 6.3 million more positions from recent games: +13.0 ± 7.1 Elo.
- Search: with two or more active timelines, Kairos tries less at each step and looks deeper: +6.3 ± 4.6 Elo from
  positions with four or more timelines, +8.1 ± 6.2 with two or three.
- Search settings tuned again: actions that lose material are tried later, and with two or more active timelines
  the search prunes less near the end of a line and reduces doubtful actions more: +8.1 ± 6.9 Elo.

## [3.4.1] - 2026-12-30

**About 10 Elo stronger in standard 5D: +10.1 ± 6.9 over 3.4.0, 6,298 games.**

### Changed

- Search: fewer late actions are tried where the position is already clearly worse than needed: +8.1 ± 6.9 Elo.
- On a clock, more time goes to positions with three or more timelines, where most mistakes are made, and less to those
  with one.
- Atomic, Duck and Hex: the networks went through three more rounds of training on games they played themselves. Each
  round plays better than the one before it at 0.15 s per move: +90 ± 25 (732 games), +89 ± 19 (1,370 games) and
  +53 ± 18 (1,350 games).

## [3.4.0] - 2026-12-29

**Atomic, Duck and Hex play about 105 Elo better, standard 5D about 8 Elo (+7.9 ± 6.9 over 3.3.5, 6,310 games).**

### Changed

- Atomic, Duck and Hex: a small network for each that sees where every piece stands on every board. They play about 105
  Elo better (+105 ± 8 at 0.3 s per move, 6,650 games).
- About 1 to 2% faster with the same search, most with several timelines.
- Fewer late moves are looked at near the end of a line, and an early cutoff needs a wider margin.

### Fixed

- Atomic, Duck and Hex: with a fixed time per move, the engine stopped once half of it was gone. It now uses all
  of it and plays about 36 Elo better (+36 ± 7 at 0.3 s per move, 6,220 games).
- 4-player Teams: the same, at full strength.
- In rare positions with several timelines, the search looked only at moves to other timelines and skipped the rest.
- The browser engine knows which positions of the game were there before, so it sees a draw by repetition coming, as
  the desktop engine does.

## [3.3.5] - 2026-12-29

**About 55 Elo better than 3.3.4 with a fixed time per move** (+55 ± 10 at 0.2 s per move, 3,388 games). On a clock it
plays about the same.

### Fixed

- With a fixed time per move, the engine stopped once half of it was gone and lost the rest. It now uses all of
  it.
- The extra time for being in check two moves running got lost after thinking on the opponent's time or
  playing a forced move.
- On delay clocks, the free delay time was scaled along with the base time.

## [3.3.4] - 2026-12-28

**About 14 Elo better than 3.3.3** (+13.8 ± 6.8, 6,362 games).

### Changed

- New network, trained on corrected data and on the newest games.

### Fixed

- A line shown with an ordinary score could end in checkmate. The last position of a line is now
  checked for mate, and short lines are only extended with moves the search settled on.
- Replies remembered from elsewhere in the search were tied to the turn they were played on, so a quarter to
  half of them could never be used. They now apply on any later turn.

## [3.3.3] - 2026-12-28

**About 10 Elo better than 3.3.2** (+9.6 ± 6.3, 6,316 games).

### Changed

- A side that can't branch, because its next branch would activate a timeline where it has to move in
  check, is no longer credited with an advantage it can't use. The other side is scored up to 1.07
  higher, more the more pieces it has left on its weakest timeline. This is what the strategy of moving
  all kings to inactive timelines relies on.

## [3.3.2] - 2026-12-28

**About 9 Elo better than 3.3.1** (+9.2 ± 6.8, 6,420 games).

### Changed

- New evaluation network. Earlier ones had learned from positions scored wrongly when the present is
  12 or more turns behind; this one learned from corrected positions and 3.5 million newer ones. The
  correction alone gained +8.8 ± 6.4, the network on top of it +10.0 ± 6.9. The one now in use copies
  the average answer of six such networks.
- The side whose travel holds the present 12 or more turns back is scored up to 0.50 higher, as game
  results say (+6.7 ± 6.4).

## [3.3.1] - 2026-12-28

**About 9 Elo better than 3.3.0** (+9.1 ± 6.9, 6,390 games).

### Changed

- New evaluation network, trained to copy the average answer of five earlier ones (+8.8 ± 6.9)
- The network's first layer is stored in steps four times finer, with a network trained for it. `EvalFile` loads only networks in this new format (`KNNUE018`)
- Opening book checked again with 3.3.0: 95 moves it rated clearly worse than its own choice are no longer played, 59 are played less often. 13 more are out because they score 43% or less in real games

### Removed

- Three search rules that made no difference: the bonus for repeating moves that worked on the same board, the smaller reduction when passing the turn almost caused a cutoff, and the ordering penalty for quiet travels

## [3.3.0] - 2026-12-27

**About 21 Elo better than 3.2.0** (+21.3 ± 6.9, 6,332 games).

### Added

- The search remembers the last two actions that refuted each opponent action (was one)
- More time is spent late in the game and with many active timelines, and less early on

### Changed

- How much shallower late moves are searched is counted in fractions of a ply, and is higher where a refutation is expected. Even fewer unlikely quiet moves are searched, more positions that are clearly good already are cut off early, and the penalties for lagging behind the present and for short trips back were retuned. All of it comes from a fourth match that tested 101 settings and ideas at once. Together with the two additions: +7.9 ± 6.9
- Settings from a fifth match of 100: fewer late quiet moves with several active timelines, a shallower test of whether the best move is the only good one, and about ten smaller changes. Together with the clock change below and three removals, measured in two steps: +8.2 ± 7.0 and +8.9 ± 6.9
- With more time left than the opponent, a move may take longer, and with less, it takes less. The engine protocol passes the opponent's clock on for this, and the web interface takes it as `otherTime`
- Settings from a sixth match of 93: a clear refutation teaches the search more, good positions are cut off early less readily when the evaluation has just improved, and about a dozen smaller changes

### Removed

- The ordering penalty for travels that capture nothing, the minimum depth for passing the turn as a test, and the clearing of remembered quiet moves two plies further down
- The rules that favoured moving an attacked piece, reduced late moves more where a refutation is expected, and ordered whole actions by the history of their quiet moves

## [3.2.0] - 2026-12-27

**About 36 Elo better than 3.1.3** (+35.6 ± 6.9, 6,460 games).

### Added

- The search tries two more remembered actions early: the last one that refuted the same opponent action, and the last capture that worked at the same depth of the line

### Changed

- What the search has learned about quiet moves and captures is kept whole from move to move (was halved), and a quiet move that improves the score without ending the search there is learned from too. When another action holds as well, the remembered best one is searched a ply shallower. Late quiet moves, passing the turn and three other settings were retuned. Together with the two remembered actions: +38.3 ± 10.6
- Twelve search and clock settings were retuned again from a second match of the same kind. Mainly, still fewer late quiet moves are searched, and more time may be spent on a hard move

### Removed

- The extra search that confirmed a cutoff found by passing the turn near the root

## [3.1.3] - 2026-12-27

**About 18 Elo better than 3.1.2** (+17.9 ± 6.9, 6,632 games).

### Changed

- The network was trained further on 1,061,000 newly scored positions from inside searches, and half of the positions in which no king can castle are shown to it mirrored left to right, all boards of the position together. A last pass counted the positions from inside searches once instead of twice
- The browser build evaluates positions with fewer instructions, so it searches 3 to 7% more positions per second
- Sixteen search and clock settings were retuned together from one match in which each game pair played with a random half of 74 settings raised and the rest lowered. Mainly, fewer late quiet moves are searched, passing the turn as a test is searched to a smaller depth, and more time is spent when the best move changes or creates a timeline (+29.0 ± 10.1)
- Where the search ends with one 8x8 timeline, captures still open to the side to move count one and a half times their value (was one and a quarter), which is closer to what deeper searches find (+7.5 ± 6.7)
- With several threads on Windows, no two of them share a processor core while there are cores enough, for about 3% more positions per second

## [3.1.2] - 2026-12-26

**About 8 Elo better than 3.1.1** (+7.8 ± 6.9, 6,624 games).

### Changed

- The network now learns mostly from how match games went on (three quarters) and less from the engine's own scores of those positions (a quarter, was half) (+9.0 ± 6.8)
- The network was trained further on the newest match games and 463,000 newly scored positions from inside searches, and such positions now count twice in its training
- About 4% more positions per second with one timeline and 2% with two, with the same search: the network's piece inputs, which training had left almost empty, are folded into its other inputs. The network file is 0.5 MB smaller
- `EvalFile` loads only networks in the new format (`KNNUE017`)

## [3.1.1] - 2026-12-25

**About 16 Elo better than 3.1.0** (+15.6 ± 6.9, 6,630 games).

### Changed

- Opening an active timeline fewer than 10 turns back now counts slightly against the side that does it, most for the shortest trips: the search used to rate such moves better than they turned out in games (+9.3 ± 7.0)
- About 5% more positions per second with one timeline and 2% with two, with the same search: less copying in the network, cheaper table lookups, and no work on captures or check tests whose result is not needed
- The network was averaged with a three-pass training run that adds the newest match games and half a million newly scored positions

## [3.1.0] - 2026-12-25

**About 23 Elo better than 3.0.2** (+23.5 ± 6.9, 6,630 games).

### Changed

- Quiet moves that cannot bring the score back up are dropped as soon as they are generated, before they are scored and played: 2% to 6% more positions per second, and fewer of them to the same depth (+10.2 ± 7.0)
- Late moves are searched a step deeper when the position right after them looks good enough, and less deep when it looks far too weak
- The network was averaged with a longer training run that includes 3.1 million positions it had never seen (+9.5 ± 6.8)

### Removed

- The rule that skipped late quiet moves on several boards when each ranked low on its own board

## [3.0.2] - 2026-12-25

**About 15 Elo better than 3.0.1** (+14.7 ± 7.0, 6,636 games).

### Changed

- With one board to play, the capture that wins the most is searched before the moves that worked in similar positions: about 5% fewer positions searched to the same depth
- The network got one more gentle pass that trains with its weights rounded the way the engine stores them, so the rounding no longer costs accuracy (+7.8 ± 6.5)

### Removed

- Nineteen search rules from October to December that no longer gain anything with the current network: parts of the move histories, of the late move reductions, of the pruning margins and of the quiescence search

## [3.0.1] - 2026-12-24

**About 18 Elo better than 3.0.0** (+17.7 ± 7.0, 6,734 games).

### Changed

- The network is averaged with one more pass at a third of the learning rate over 26 million positions, 14 million of them from older games but never trained on before (+11.2 ± 7.0)
- The network is averaged half and half with a run of three passes over 20 million positions that started from the 3.0.0 network (+7.1 ± 7.0)
- The network is averaged, two thirds to one, with a second such run on other positions of the older games
- The network is averaged, two thirds to one, with a run of three passes that started from the newer network (+7.7 ± 6.8)
- Two more runs of three passes, with 14 million positions of older games that were never trained on before, make up 40% of the network
- The opening book was checked again with deeper searches, first moves included: 99 more moves are no longer recommended and 40 have a lower weight

## [3.0.0] - 2026-12-24

**About 23 Elo better than 2.9.0** (+22.7 ± 7.5, 5,736 games).

### Changed

- The shipped network averages three long trainings instead of two, the new one with three passes over 15 million positions
- The network is then trained for two more passes over 15.7 million positions at a third of the learning rate, and averaged with the one before (+13.9 ± 7.3)
- A second round of the same training, with 0.8 million newer positions, is averaged in as well
- The network is averaged with a further training of three passes over 17.7 million positions at the full learning rate (+20.4 ± 8.3)

## [2.9.0] - 2026-12-24

**About 29 Elo better than 2.8.0** (+29.0 ± 7.3, 5,988 games).

### Changed

- For positions from games, the network now learns from how the game went on: half of its target is the engine's own score, the other half is both engines' later scores with the result at the end. Before, that half was 30% and only the result (+10.8 ± 6.9)
- The network is trained for two passes over 14 million positions at once, 4 million of them from inside searches, at twice the earlier learning rate (+22.6 ± 8.4)
- The shipped network averages two such trainings with the best of the shorter ones (+8.9 ± 6.8)

## [2.8.0] - 2026-12-24

**About 60 Elo better than 2.7.0** (+59.9 ± 7.6, 5,982 games).

### Added

- A penalty for holding the present back with your own timeline. Right after a short travel back it is about 0.4 pawns; it shrinks with every turn the present is behind the newest board and is gone after 11. The network cannot see how far behind the present is, and scored these travels too kindly (+15.2 ± 6.8)

### Changed

- The network is trained on game results again, next to positions from inside searches: 70% engine score and 30% result, on quiet positions of about 980,000 games (+13.3 ± 7.5, then +14.9 ± 7.2 with more games)
- More of the search positions are labelled by 32,000-node searches instead of 8,000 (+7.9 ± 7.0)

## [2.7.0] - 2026-12-23

**About 46 Elo better than 2.6.0** (+46.1 ± 14.2, 1,624 games).

### Added

- The network sees every square from which a queen, rook, bishop or knight could check a king on its own board, and whether the piece could be captured there (+12.7 ± 7.1)
- The network sees checks across boards: how many moves would check a king on a past board or another active timeline, and how many pieces already do. A timeline's own past is covered seven steps back, other timelines three (+20.7 ± 8.5 for the longer reach and a full training)

### Changed

- A node whose null move fails by less than about 0.2 pawns is searched a ply shallower
- The network is retrained on 965,000 more search positions, 428,000 of them labelled at 32,000 nodes
- **Breaking:** `EvalFile` loads only networks in this version's format (`KNNUE014`)

## [2.6.0] - 2026-12-23

**About 55 Elo better than 2.5.0** (+55.2 ± 13.7, 1,834 games).

### Added

- The network sees which pieces attack and defend each other on every board (+20.9 ± 8.4), how many squares each piece can go to (+11.1 ± 7.1), and each piece's cheapest attacker and its defence, so it can tell a hanging piece from a guarded one (+7.5 ± 7.1)
- Boards read each other: the latest board of each active timeline takes in the other timelines' boards and its own last four half-turns (+10.8 ± 8.1)
- Where nothing else gave a cutoff, single travels that create a timeline and move the present back are tested for mate. Losses to a mate that came unseen fell by 21%

### Changed

- The network decides the evaluation alone; the handcrafted evaluation had a 25% share. It is still used by levels 1 to 7, and `EvalBlend` now defaults to 100 (+15.4 ± 8.7, then +15.8 ± 8.9)
- The network is trained on 15 million positions, including ones with captures still pending (+11.4 ± 7.7) and many-timeline positions labelled by 64,000-node searches. The file grows from 0.6 to 4.3 MB
- Threads share finished depths and improved moves with each other: 4 threads reach a depth 1.37 times as fast as in 2.5.0. In the final vote every thread now has a real say, so one overly hopeful thread no longer outvotes three that agree
- Reverse futility, futility, razoring and ProbCut margins are 20% tighter
- No razoring right after the opponent answered a check
- The browser build is about 7.5% faster, with the same moves
- **Breaking:** `EvalFile` no longer loads networks made for 2.5.0 or earlier

### Fixed

- A mate could be called proven although one possible defence was never searched: an action that creates a timeline and also moves on a board that then falls out of the present
- Helper threads could play root moves the search was told to leave out

## [2.5.0] - 2026-12-22

**About 30 Elo better than 2.4.0** (+30.5 ± 10.9, 3,418 games).

### Changed

- The network is trained on 3.9 million positions from inside the engine's own searches as well as positions from games. Most positions it has to judge never occur in a game
- The network's output layers are separate for 1, 2, 3 to 4, and 5 or more active timelines (+7.4 ± 6.3)

## [2.4.0] - 2026-12-21

**About 52 Elo better with 4 threads** (+52.2 ± 28.6, 516 games at 4+0.04, against the version just before the thread change). Strength on one thread was not measured against 2.3.0 as a whole.

### Added

- Each board remembers a second move that caused a cutoff there, not only the last one

### Changed

- Threads split the work: an action another thread is already searching is put off to the end of the node, and actions that failed low are shared. A depth is reached 1.29 times as fast as before with 2 threads, 1.7 times with 4 and 2.07 times with 8. Until now 4 threads were no faster than one
- Shallow null move cutoffs in the first three plies are verified by the normal search when the side to move is losing, and a winning move stays first when more root moves are added (+22.8 ± 11.2 together)
- The small network that corrects the handcrafted evaluation is retrained on 1.25 million newer games (+9.5 ± 7.7)
- A king next to a square that an enemy queen attacks and only the king defends counts as exposed, so quiet moves building an attack on it are no longer reduced or pruned (+7.7 ± 6.6)
- Release builds are optimized with a recorded profile: about 9% more positions per second, same search
- Opening book: 1...e6 is the main answer to 1. c3; 1...Nf6 is now rare

### Fixed

- Atomic 5D: every stalemate was scored as a draw. As on the site, a side whose kings are all on inactive timelines now loses, unless the same is true of the other side
- 4-player free-for-all: the search ran past the depth it was asked for

## [2.3.0] - 2026-12-20

Strength against 2.2.5 was not measured as a whole.

### Added

- 4-player 5D, free-for-all and Teams, under the site's king capture rules (`vsearch`). Free-for-all uses a Monte Carlo tree search at full strength; Teams and levels 1 to 7 use alpha-beta
- Seven-fold repetition: a game that goes round the same unbroken loop seven times is a draw, and the search knows it ([exact rule](docs/repetition_rule.md))
- Past a node's action cap, up to 4 single travels are still searched if they create a timeline, move the present back and give check. This is how Kairos now sees sacrifices such as a bishop travelling to h7 (+20.5 ± 9.3 for the capturing ones)
- Razoring: a position far enough below the window is checked by the capture search alone
- Atomic and Duck 5D each have an evaluation network trained on self-play (+66.5 ± 4.4, then +28.0 ± 3.8, over Atomic, Duck and Hex together)

### Changed

- Pruned actions count toward a node's action cap (+18.8 ± 8.2), and from depth 5 the cap doubles with each ply instead of ending (+5.7 ± 5.0). In positions with many timelines a single node could go through more than a million actions
- Root moves that repeat the same checking moves with different moves on other boards are reduced, as they already were deeper in the tree
- The mate check for travels tries three completions of each travel instead of eight
- The null move is skipped when a stored score already says it will fail, and the reverse futility margin follows the history of the opponent's last quiet action
- More time is used while the best move creates a timeline
- The score is close to 0 when only kings can still move, instead of claiming a win that cannot be forced
- Displayed scores are recalibrated by timeline count: +100 means about a 75% chance of winning at any number of timelines. At six timelines it used to mean about 66%
- Repetition draws score a hair above or below 0, so the search does not settle on the first draw it finds
- Atomic, Duck and Hex 5D: principal variation search (+11.3 ± 6.8), aspiration windows (+12.3 ± 3.5), reverse futility except in Duck (+13.5 ± 9.2), and a small bonus for the side to move in Atomic and Hex
- Atomic, Duck and Hex 5D: levels 1 to 7 now work as in standard 5D, with limited depth, a limited understanding of timelines and plausible mistakes. They used to add a random error to every score

## [2.2.5] - 2026-12-14

### Changed

- Atomic, Duck and Hex 5D: the bonus for a spare timeline is halved, so the score jumps less after a time travel (in Hex about -10 instead of -20 after one travel)

## [2.2.4] - 2026-12-14

### Changed

- Rule variants without check: a king taken on an inactive timeline ends the game at once, following the site's rule. It used to count only once that timeline became active. `"royalsSleep": true` in the position keeps the old rule for older games

## [2.2.3] - 2026-12-14

### Added

- Atomic 5D's plus-shaped explosion, which reaches the four squares beside the capture instead of the eight around it (`"plusBlast": true` in the position). The site uses it for new games, without the shield rule: the 3×3 explosion gave White a forced win from the start

## [2.2.2] - 2026-12-14

### Changed

- Atomic, Duck and Hex 5D: no bonus for the side with more boards to move. It made the score swing by about 3 pawns from one depth to the next

### Fixed

- Atomic 5D: the shield rule did not cover a capture made on the new timeline's first board itself, so the king there was still destroyed
- Atomic, Duck and Hex 5D: castling on a small board, where the king lands on its rook's square, counted as a capture

## [2.2.1] - 2026-12-14

### Added

- Standard 5D: quiet moves that cannot bring the evaluation back up to the window are not searched (futility pruning, +8.2 ± 7.9)
- Atomic 5D's shield rule: a capture on the first board of a new timeline cannot destroy a king (`"youngSpares": true` in the position)

## [2.2.0] - 2026-12-14

Strength against 2.1.1 was not measured as a whole.

### Added

- Atomic, Duck and Hex 5D, the rule variants of 5D Chess Lab, with their own search and evaluation. The 5DUCI command is `vsearch <json>`, and the option `RuleVariants` lists the variants the build can play
- ProbCut: a node is cut when its remembered capture, searched four plies shallower, beats the window by about half a pawn (+5.6 ± 5.5)

### Changed

- The capture search credits the captures still pending on each board by the number of active timelines: double with two, one and a half times with three or four, five quarters otherwise (+9.1 ± 6.1 for the first step, one and a half times with several timelines)
- The reverse futility margin is halved right after a move that created a timeline

## [2.1.1] - 2026-12-14

**About 13 Elo better than 2.1.0** (+13.4 ± 8.2, 4,630 games).

### Fixed

- With one timeline, the capture search valued knights, rooks and queens at about a third of their worth, a rook below a bishop. It now uses the evaluation's own piece values (+16.5 ± 7.6)

## [2.1.0] - 2026-12-14

**About 23 Elo better than 2.0.1** (+22.9 ± 11.8, 2,492 games).

### Added

- JSON API: `search` takes `draft` and `require`, to search only the rest of a partly played turn. Hand and Brain on the site uses it
- Quiet moves that lose material by exchange are pruned, with a margin that grows with depth

### Changed

- The capture search credits the captures still pending on each board at five quarters of their value (+13.5 ± 8.0)
- The capture search tries three different defences to a check, and two at its last ply, instead of four (+8.2 ± 7.7 for the three), and one checking sacrifice by travel instead of two
- Late captures whose kind has done badly before are reduced (+8.3 ± 6.5), and repeated captures are reduced more or less by their history
- Late moves can be reduced all the way into the capture search
- In check at depth 2 or less, half as many moves are searched
- Mate checks reuse escapes that worked before: about 4% more positions per second with many timelines and up to 19% in other positions, same search

### Fixed

- Memory grew without limit in long analyses of positions with many timelines

## [2.0.1] - 2026-12-13

**About 8 Elo better than 2.0.0** (+8.3 ± 6.9, 7,052 games).

### Changed

- Late quiet moves are reduced by up to two plies less or more depending on their history (+8.2 ± 6.9), and by one more ply when the remembered best move is a capture or promotion (+9.1 ± 6.9)
- Reverse futility uses a margin one ply smaller when the position is improving (+9.9 ± 6.9)
- 30% more time when in check two moves in a row (+6.4 ± 4.4), and more when most moves lose to a mate
- An unproven mate against Kairos no longer ends its thinking early

## [2.0.0] - 2026-12-12

The first packaged release. Development began on 2026-10-15; everything before this version is only in the commit history.

### Added

- Ready-made binaries for Windows (x64), macOS (Apple silicon and Intel) and Linux (x64 and ARM64), with faster `-avx2` builds for x64 and a `SHA256SUMS.txt`
- The standard game with full 5D rules on boards up to 8x8 and all fairy pieces, over 5DUCI: clocks with increment and delay, `MultiPV`, `Threads`, `Hash`, an optional opening book (`OwnBook`) and strength levels 1 to 8 (`Skill Level`)
- An evaluation made of a neural network (75%) and handcrafted terms (25%)

[Unreleased]: https://github.com/FirePlank/5d-chess-engine/compare/v3.4.4...HEAD
[3.4.4]: https://github.com/FirePlank/5d-chess-engine/compare/v3.4.3...v3.4.4
[3.4.3]: https://github.com/FirePlank/5d-chess-engine/compare/v3.4.2...v3.4.3
[3.4.2]: https://github.com/FirePlank/5d-chess-engine/compare/v3.4.1...v3.4.2
[3.4.1]: https://github.com/FirePlank/5d-chess-engine/compare/v3.4.0...v3.4.1
[3.4.0]: https://github.com/FirePlank/5d-chess-engine/compare/v3.3.5...v3.4.0
[3.3.5]: https://github.com/FirePlank/5d-chess-engine/compare/v3.3.4...v3.3.5
[3.3.4]: https://github.com/FirePlank/5d-chess-engine/compare/v3.3.3...v3.3.4
[3.3.3]: https://github.com/FirePlank/5d-chess-engine/compare/v3.3.2...v3.3.3
[3.3.2]: https://github.com/FirePlank/5d-chess-engine/compare/v3.3.1...v3.3.2
[3.3.1]: https://github.com/FirePlank/5d-chess-engine/compare/v3.3.0...v3.3.1
[3.3.0]: https://github.com/FirePlank/5d-chess-engine/compare/v3.2.0...v3.3.0
[3.2.0]: https://github.com/FirePlank/5d-chess-engine/compare/v3.1.3...v3.2.0
[3.1.3]: https://github.com/FirePlank/5d-chess-engine/compare/v3.1.2...v3.1.3
[3.1.2]: https://github.com/FirePlank/5d-chess-engine/compare/v3.1.1...v3.1.2
[3.1.1]: https://github.com/FirePlank/5d-chess-engine/compare/v3.1.0...v3.1.1
[3.1.0]: https://github.com/FirePlank/5d-chess-engine/compare/v3.0.2...v3.1.0
[3.0.2]: https://github.com/FirePlank/5d-chess-engine/compare/v3.0.1...v3.0.2
[3.0.1]: https://github.com/FirePlank/5d-chess-engine/compare/v3.0.0...v3.0.1
[3.0.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.9.0...v3.0.0
[2.9.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.8.0...v2.9.0
[2.8.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.7.0...v2.8.0
[2.7.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.6.0...v2.7.0
[2.6.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.5.0...v2.6.0
[2.5.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.4.0...v2.5.0
[2.4.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.3.0...v2.4.0
[2.3.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.2.5...v2.3.0
[2.2.5]: https://github.com/FirePlank/5d-chess-engine/compare/v2.2.4...v2.2.5
[2.2.4]: https://github.com/FirePlank/5d-chess-engine/compare/v2.2.3...v2.2.4
[2.2.3]: https://github.com/FirePlank/5d-chess-engine/compare/v2.2.2...v2.2.3
[2.2.2]: https://github.com/FirePlank/5d-chess-engine/compare/v2.2.1...v2.2.2
[2.2.1]: https://github.com/FirePlank/5d-chess-engine/compare/v2.2.0...v2.2.1
[2.2.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.1.1...v2.2.0
[2.1.1]: https://github.com/FirePlank/5d-chess-engine/compare/v2.1.0...v2.1.1
[2.1.0]: https://github.com/FirePlank/5d-chess-engine/compare/v2.0.1...v2.1.0
[2.0.1]: https://github.com/FirePlank/5d-chess-engine/compare/v2.0.0...v2.0.1
[2.0.0]: https://github.com/FirePlank/5d-chess-engine/releases/tag/v2.0.0
