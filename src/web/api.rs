//! JSON command interface over a [`Game`] and the engine, as used by the browser (through the
//! WASM build). One request in, one response out: `{"cmd": ..., ...}` → `{"ok": true, ...}` or
//! `{"ok": false, "error": ...}`.

use super::json::Json;
use super::record::{self, VARIANTS};
use super::tree::{parse_lan_moves, parse_move_json, v4, Game, ROOT};
use crate::core::action::{Action, ExtMove};
use crate::core::variants::position_from_uci;
use crate::engine::ab::AlphaBeta;
use crate::engine::{Limits, OptionValue};
use crate::obj;
use std::sync::atomic::AtomicBool;

#[derive(Default)]
pub struct Api {
    game: Option<Game>,
    engine: Option<AlphaBeta>,
    hash_mb: Option<usize>,
    /// Engine options (`Threads`, ...) applied to the engine now and when it is created.
    options: Vec<(String, OptionValue)>,
}

/// The integer value of option `name`, if set.
fn int_option(options: &[(String, OptionValue)], name: &str) -> Option<i64> {
    options.iter().find(|(n, _)| n == name).and_then(|(_, v)| if let OptionValue::Int(i) = v { Some(*i) } else { None })
}

fn err(e: impl Into<String>) -> Json {
    obj![("ok", false), ("error", e.into())]
}

fn ok(mut fields: Json) -> Json {
    if let Json::Obj(kv) = &mut fields {
        kv.insert(0, ("ok".into(), true.into()));
    }
    fields
}

fn moves_of(j: &Json) -> Result<Vec<ExtMove>, String> {
    j.arr().iter().map(|m| parse_move_json(m).ok_or_else(|| "bad move object".to_string())).collect()
}

/// A start position from a variant name, `startpos` or a 5DUCI position argument.
pub fn resolve_position(p: &str) -> Result<String, String> {
    let p = p.trim();
    if let Some(v) = record::as_position(p) {
        return Ok(v);
    }
    position_from_uci(p)?;
    Ok(p.to_string())
}

impl Api {
    pub fn new() -> Api {
        Api::default()
    }

    fn game(&mut self) -> Result<&mut Game, String> {
        self.game.as_mut().ok_or_else(|| "no game loaded".to_string())
    }

    /// Handle one request; `info` receives engine progress lines during `search`.
    pub fn call(&mut self, req: &str, info: &mut dyn FnMut(&str)) -> String {
        let r = match Json::parse(req) {
            Ok(j) => self.dispatch(&j, info).unwrap_or_else(err),
            Err(e) => err(e),
        };
        r.to_string()
    }

    fn node_arg(&self, j: &Json) -> usize {
        j.get("node").int().map(|n| n as usize).unwrap_or(ROOT)
    }

    fn dispatch(&mut self, j: &Json, info: &mut dyn FnMut(&str)) -> Result<Json, String> {
        let cmd = j.get("cmd").str().unwrap_or("");
        match cmd {
            "variants" => {
                let list: Vec<Json> = VARIANTS
                    .iter()
                    .map(|v| obj![("name", *v), ("position", record::variant_position(v).unwrap_or_default())])
                    .collect();
                Ok(ok(obj![("variants", Json::Arr(list))]))
            }
            // The variant a record's start position is (the game browser's variant column).
            "variant" => {
                let pos = j.get("position").str().unwrap_or("startpos");
                let name = match position_from_uci(pos) {
                    Ok(s) => record::variant_of(&s).unwrap_or("Custom"),
                    Err(_) => "Invalid",
                };
                Ok(ok(obj![("variant", name)]))
            }
            "load" => {
                let text = j.get("text").str().ok_or("missing text")?;
                let l = record::load(text, j.get("position").str().filter(|s| !s.trim().is_empty()))?;
                let tree = l.game.tree_json();
                let mainline = l.game.mainline();
                self.game = Some(l.game);
                Ok(ok(obj![("meta", l.meta), ("tree", tree), ("mainline", mainline)]))
            }
            "new" => {
                let pos = resolve_position(j.get("position").str().unwrap_or("Standard - Turn Zero"))?;
                let g = Game::new(&pos)?;
                let tree = g.tree_json();
                let variant = record::variant_of(&g.nodes[ROOT].state);
                self.game = Some(g);
                Ok(ok(obj![("tree", tree), ("meta", obj![("format", "new"), ("variant", variant.unwrap_or("Custom"))])]))
            }
            // Check a board-editor position without touching the loaded game: whether it
            // loads, its view, and whether the side to move can capture a royal at once.
            "inspect" => {
                let text = j.get("text").str().ok_or("missing text")?;
                let mut l = match record::load(text, None) {
                    Ok(l) => l,
                    Err(e) => return Ok(ok(obj![("valid", false), ("error", e)])),
                };
                let end = *l.game.mainline().last().unwrap_or(&ROOT);
                let view = l.game.view(end, &[])?;
                let s = &l.game.nodes[end].state;
                let player = s.get_present().1;
                let capture = s.first_check(player).map(|fm| obj![("from", v4(fm.from)), ("to", v4(fm.to)), ("c", player as i32)]);
                Ok(ok(obj![("valid", true), ("view", view), ("meta", l.meta), ("capture", capture)]))
            }
            "tree" => Ok(ok(obj![("tree", self.game()?.tree_json())])),
            "view" => {
                let id = self.node_arg(j);
                let draft = moves_of(j.get("draft"))?;
                Ok(ok(obj![("view", self.game()?.view(id, &draft)?)]))
            }
            "targets" => {
                let id = self.node_arg(j);
                let draft = moves_of(j.get("draft"))?;
                let from = parse_move_json(&obj![("from", j.get("from").clone()), ("to", j.get("from").clone())])
                    .ok_or("bad from")?
                    .fm
                    .from;
                let color = j.get("color").int().map(|c| c != 0);
                let t = self.game()?.piece_targets(id, &draft, from, color)?;
                Ok(ok(obj![("targets", Json::Arr(t.into_iter().map(v4).collect()))]))
            }
            "check_move" => {
                // Validate one more move of a draft; returns the draft position's view.
                let id = self.node_arg(j);
                let mut draft = moves_of(j.get("draft"))?;
                draft.push(parse_move_json(j.get("move")).ok_or("bad move")?);
                let g = self.game()?;
                g.draft_state(id, &draft)?;
                Ok(ok(obj![("view", g.view(id, &draft)?)]))
            }
            "play" => {
                let id = self.node_arg(j);
                let moves = if let Some(lan) = j.get("lan").str() { parse_lan_moves(lan)? } else { moves_of(j.get("moves"))? };
                let g = self.game()?;
                let n = g.add_child(id, &moves)?;
                Ok(ok(obj![("node", n), ("tree", g.tree_json())]))
            }
            "play_line" => {
                // A sequence of actions (`lan ... submit lan ... submit`), e.g. an engine PV.
                let mut id = self.node_arg(j);
                let line = j.get("line").str().ok_or("missing line")?;
                let count = j.get("count").int().map(|c| c as usize).unwrap_or(usize::MAX);
                let g = self.game()?;
                for (k, act) in line.split("submit").filter(|a| !a.trim().is_empty()).enumerate() {
                    if k >= count {
                        break;
                    }
                    id = g.add_child(id, &parse_lan_moves(act)?)?;
                }
                Ok(ok(obj![("node", id), ("tree", g.tree_json())]))
            }
            "line_san" => {
                // 5dpgn text of each action of a line played from node.
                let id = self.node_arg(j);
                let line = j.get("line").str().ok_or("missing line")?;
                let g = self.game()?;
                let mut s = g.node(id)?.state.clone();
                let mut out = Vec::new();
                for act in line.split("submit").filter(|a| !a.trim().is_empty()) {
                    let Ok(moves) = parse_lan_moves(act) else { break };
                    let a = Action::from_vector(&moves, &s);
                    let Ok(next) = super::tree::play_action(&s, a.moves()) else { break };
                    let (san, full) = super::tree::action_san_pair(&s, &a);
                    out.push(obj![("san", san), ("sanFull", full), ("lone", super::tree::lone_board(&s)), ("lan", act.trim()), ("player", s.get_present().1)]);
                    s = next;
                }
                Ok(ok(obj![("actions", Json::Arr(out))]))
            }
            "delete" => {
                let id = self.node_arg(j);
                let g = self.game()?;
                let p = g.delete(id)?;
                Ok(ok(obj![("node", p), ("tree", g.tree_json())]))
            }
            "promote" => {
                let id = self.node_arg(j);
                let g = self.game()?;
                // `fork`: only among its siblings ("Promote variation"); else to the main line.
                if j.get("fork").bool() == Some(true) {
                    g.promote_at_fork(id);
                } else {
                    g.promote(id);
                }
                Ok(ok(obj![("tree", g.tree_json())]))
            }
            "comment" => {
                let id = self.node_arg(j);
                let text = j.get("text").str().unwrap_or("").trim().to_string();
                let g = self.game()?;
                g.node(id)?;
                g.nodes[id].comments = if text.is_empty() { Vec::new() } else { vec![text] };
                Ok(ok(obj![("tree", g.tree_json())]))
            }
            "export" => {
                // The path to `node` (default: the main line) as 5dpgn and as a 5DUCI line.
                let g = self.game()?;
                let path = match j.get("node").int() {
                    Some(n) => {
                        let mut p = g.path(n as usize);
                        let mut c = n as usize;
                        while let Some(&f) = g.nodes[c].children.first() {
                            p.push(f);
                            c = f;
                        }
                        p
                    }
                    None => g.mainline(),
                };
                let mut actions = Vec::new();
                for w in path.windows(2) {
                    actions.push(Action::from_vector(&g.nodes[w[1]].moves, &g.nodes[w[0]].state));
                }
                let setup = record::setup_of_state(&g.nodes[ROOT].state);
                let headers: Vec<(String, String)> = j
                    .get("headers")
                    .arr()
                    .iter()
                    .filter_map(|h| Some((h.arr().first()?.str()?.to_string(), h.arr().get(1)?.str()?.to_string())))
                    .collect();
                let mate = super::tree::searchable(&g.nodes[*path.last().unwrap()].state);
                let opts = super::pgn::PgnOptions { short: false, mate };
                let pgn = super::pgn::write_5dpgn_opts(&headers, &setup, &actions, opts);
                let last = *path.last().unwrap();
                Ok(ok(obj![("pgn", pgn), ("uci", g.position_command(last))]))
            }
            "search" => self.search(j, info),
            #[cfg(feature = "variants")]
            "vmoves" | "vplay" | "vperft" | "vsearch" => crate::variant::command(cmd, j, info).map(ok),
            "book" => {
                // The opening book's actions for a node of the game (or a 5DUCI `position`):
                // [{lan, pgn, play, weight}], `play` ones first by weight, then the known ones.
                let book = crate::engine::book::Book::theory();
                let (s, opening) = match j.get("position").str() {
                    Some(p) => {
                        let s = Self::uci_state(p)?;
                        let opening = book.opening_name(&s).map(|name| obj![("name", name)]).unwrap_or(Json::Null);
                        (s, opening)
                    }
                    None => {
                        let id = self.node_arg(j);
                        let game = self.game()?;
                        let s = game.node(id)?.state.clone();
                        let mut opening = Json::Null;
                        // The current branch's last recognized opening survives leaving theory.
                        let mut at = Some(id);
                        while let Some(node_id) = at {
                            let node = game.node(node_id)?;
                            if let Some(name) = book.opening_name(&node.state) {
                                opening = obj![("name", name), ("node", node_id), ("ply", node.ply)];
                                break;
                            }
                            at = node.parent;
                        }
                        (s, opening)
                    }
                };
                let trans = book.transpositions(&s);
                let own = book.probe(&s).map(|v| v.into_owned()).unwrap_or_default();
                let mut moves: Vec<&crate::engine::book::BookMove> = own.iter().collect();
                moves.extend(trans.iter());
                moves.sort_by_key(|m| (!m.play, std::cmp::Reverse(m.weight)));
                let list: Vec<Json> =
                    moves.iter().map(|m| obj![("lan", m.lan.as_str()), ("pgn", m.pgn.as_str()), ("play", m.play), ("weight", m.weight as i64)]).collect();
                Ok(ok(obj![("moves", Json::Arr(list)), ("opening", opening)]))
            }
            "set_hash" => {
                let mb = j.get("mb").int().unwrap_or(32).max(1) as usize;
                self.hash_mb = Some(mb);
                self.engine = None;
                Ok(ok(obj![]))
            }
            "set_option" => {
                // An integer, or a string (`MateVerify` takes `counted`, say).
                let name = j.get("name").str().ok_or("missing name")?.to_string();
                let v = j.get("value");
                let value = match (v.int(), v.str()) {
                    (Some(n), _) => OptionValue::Int(n),
                    (None, Some(s)) => OptionValue::Str(s.to_string()),
                    _ => return Err("missing value".into()),
                };
                if let Some(e) = self.engine.as_mut() {
                    e.set_option(&name, &value);
                }
                self.options.retain(|(n, _)| *n != name);
                self.options.push((name, value));
                Ok(ok(obj![]))
            }
            _ => Err(format!("unknown command {:?}", cmd)),
        }
    }

    /// The position of a 5DUCI `position` argument (with optional `moves`).
    fn uci_state(pos: &str) -> Result<crate::core::state::State, String> {
        Ok(Self::uci_game(pos)?.0)
    }

    /// `uci_state` and `State::repetition_key` of every position of the game up to it (the
    /// search draws by repetition with them, as in `engine::uci`).
    fn uci_game(pos: &str) -> Result<(crate::core::state::State, Vec<u64>), String> {
        let (p, moves) = match pos.find(" moves") {
            Some(i) => (&pos[..i], &pos[i + 6..]),
            None => (pos, ""),
        };
        let mut s = if p.trim() == "startpos" { crate::core::variants::startpos() } else { position_from_uci(p)? };
        let mut keys = vec![s.repetition_key()];
        for tok in moves.split_whitespace() {
            crate::core::variants::apply_uci_moves(&mut s, tok)?;
            if tok == "submit" {
                keys.push(s.repetition_key());
            }
        }
        Ok((s, keys))
    }

    /// A search's restriction (Hand and Brain): `draft`, the moves of this turn already played
    /// (each a move object, from the position searched), and `require` {board: [l, t], kind}
    /// ("n", "q"...), the board and the kind of piece the turn's next move is made with.
    fn root_require(s: &crate::core::state::State, j: &Json) -> Result<Option<crate::engine::ab::RootRequire>, String> {
        let draft = moves_of(j.get("draft"))?;
        let req = j.get("require");
        if draft.is_empty() && matches!(req, Json::Null) {
            return Ok(None);
        }
        let from = match req {
            Json::Null => None,
            r => {
                let b = r.get("board").arr();
                let (l, t) = match (b.first().and_then(|v| v.int()), b.get(1).and_then(|v| v.int())) {
                    (Some(l), Some(t)) => (l as i32, t as i32),
                    _ => return Err("bad require board".into()),
                };
                let kind = r.get("kind").str().and_then(|k| k.bytes().next()).ok_or("bad require kind")?.to_ascii_uppercase();
                let c = s.player();
                let (w, h) = s.get_board_size();
                let mut squares = Vec::new();
                for y in 0..h {
                    for x in 0..w {
                        let v = crate::core::vec4::Vec4::new(x, y, t, l);
                        let p = s.get_piece(v, c);
                        let name = crate::core::piece::piece_name(p);
                        if p != crate::core::piece::NO_PIECE && p != crate::core::piece::WALL_PIECE
                            && crate::core::piece::piece_color(name) == c && crate::core::piece::to_white(name) == kind {
                            squares.push(v);
                        }
                    }
                }
                Some(squares)
            }
        };
        Ok(Some(crate::engine::ab::RootRequire { moves: draft.iter().map(|m| m.fm).collect(), from }))
    }

    /// Run the engine on a 5DUCI position, answering from the opening book first if `book`.
    /// Takes search limits, clock fields (`timeLeft`, `otherTime`, `increment`, `delay`, `delayPerTimeline`)
    /// and `multiPV` (see README).
    fn search(&mut self, j: &Json, info: &mut dyn FnMut(&str)) -> Result<Json, String> {
        let (s, keys) = Self::uci_game(j.get("position").str().ok_or("missing position")?)?;
        let limits = Limits {
            depth: j.get("depth").int().map(|d| d as u32),
            movetime: j.get("movetime").int().map(|d| d as u64),
            nodes: j.get("nodes").int().map(|d| d as u64),
            time_left: j.get("timeLeft").int().map(|d| d as u64),
            increment: j.get("increment").int().map(|d| d as u64),
            other_time: j.get("otherTime").int().map(|d| d as u64),
            delay: j.get("delay").int().map(|d| d as u64),
            delay_per_timeline: j.get("delayPerTimeline").int().map(|d| d as u64),
            resume: j.get("resume").bool() == Some(true),
        };
        let hash = self.hash_mb;
        let options = &self.options;
        let eng = self.engine.get_or_insert_with(|| {
            let mut e = AlphaBeta::new();
            if let Some(mb) = hash {
                e.set_option("Hash", &OptionValue::Int(mb as i64));
            }
            for (name, value) in options {
                e.set_option(name, value);
            }
            e
        });
        if j.get("newGame").bool() == Some(true) {
            eng.new_game();
        }
        eng.set_option("OwnBook", &OptionValue::Bool(j.get("book").bool() == Some(true)));
        // `multiPV`: this search's, else the `set_option` value, else 1.
        let multipv = j.get("multiPV").int().or_else(|| int_option(options, "MultiPV")).unwrap_or(1);
        eng.set_option("MultiPV", &OptionValue::Int(multipv));
        let skill = j.get("skillLevel").int().or_else(|| int_option(options, "Skill Level")).unwrap_or(8);
        eng.set_option("Skill Level", &OptionValue::Int(skill));
        eng.set_root_require(Self::root_require(&s, j)?);
        eng.set_game_history(&keys);
        let stop = AtomicBool::new(false);
        let best = eng.find_best_move(&s, &limits, &stop, &mut |m| info(&m));
        let bestmove = best.map(|a| super::tree::action_lan(&s, &a));
        Ok(ok(obj![("bestmove", bestmove)]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(api: &mut Api, req: String) -> Vec<ExtMove> {
        let r = Json::parse(&api.call(&req, &mut |_| {})).unwrap();
        assert_eq!(r.get("ok").bool(), Some(true), "{req}");
        parse_lan_moves(r.get("bestmove").str().expect("an action")).unwrap()
    }

    fn mv(m: &ExtMove) -> String {
        let (f, t) = (m.fm.from, m.fm.to);
        format!("{{\"from\":[{},{},{},{}],\"to\":[{},{},{},{}]}}", f.l(), f.t(), f.x(), f.y(), t.l(), t.t(), t.x(), t.y())
    }

    /// Hand and Brain: a search restricted to the rest of a turn, its next move from a named board
    /// with a named kind of piece.
    #[test]
    fn restricted_root_searches_the_rest_of_the_turn() {
        let mut api = Api::new();
        let pos = record::variant_position("Standard - Two Timelines").unwrap();
        let q = |extra: &str| format!("{{\"cmd\":\"search\",\"position\":{:?},\"depth\":2{}}}", pos, extra);
        let free = search(&mut api, q(""));
        assert_eq!(free.len(), 2, "a move on each board");
        // The first move played: the rest of the turn keeps it.
        let kept = search(&mut api, q(&format!(",\"draft\":[{}]", mv(&free[0]))));
        assert!(kept.iter().any(|m| m.fm == free[0].fm), "the played move stays in the action");
        // The other board's next move with a knight.
        let other = free[1].fm.from;
        let s = Api::uci_state(&pos).unwrap();
        let knight = search(&mut api, q(&format!(",\"draft\":[{}],\"require\":{{\"board\":[{},{}],\"kind\":\"n\"}}", mv(&free[0]), other.l(), other.t())));
        assert!(knight.iter().any(|m| m.fm == free[0].fm));
        let k = knight.iter().find(|m| m.fm.from.l() == other.l() && m.fm.from.t() == other.t()).expect("a move from the named board");
        let p = s.get_piece(k.fm.from, s.player());
        assert_eq!(crate::core::piece::to_white(crate::core::piece::piece_name(p)), b'N');
        // A plain search afterwards is not restricted.
        let again = search(&mut api, q(""));
        assert_eq!(again.len(), 2);
        // Weaker levels keep the restriction too.
        let weak = search(&mut api, q(&format!(",\"skillLevel\":2,\"require\":{{\"board\":[{},{}],\"kind\":\"p\"}}", other.l(), other.t())));
        let pm = weak.iter().find(|m| m.fm.from.l() == other.l() && m.fm.from.t() == other.t()).expect("a pawn move from the named board");
        assert_eq!(crate::core::piece::to_white(crate::core::piece::piece_name(s.get_piece(pm.fm.from, s.player()))), b'P');
    }
}
