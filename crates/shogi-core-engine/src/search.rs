use crate::{
    eval::{evaluate, VALUE},
    position::mix,
    Move, Position, Repetition,
};
use std::time::{Duration, Instant};
#[derive(Copy, Clone, Debug)]
pub struct AiLevelConfig {
    pub level: u8,
    pub max_depth: u8,
    pub time_budget_ms: u64,
    pub noise_cp: i32,
}

impl AiLevelConfig {
    pub fn from_level(level: u8) -> Self {
        match level.clamp(1, 9) {
            1 => Self {
                level: 1,
                max_depth: 1,
                time_budget_ms: 50,
                noise_cp: 250,
            },
            2 => Self {
                level: 2,
                max_depth: 2,
                time_budget_ms: 80,
                noise_cp: 180,
            },
            3 => Self {
                level: 3,
                max_depth: 2,
                time_budget_ms: 120,
                noise_cp: 120,
            },
            4 => Self {
                level: 4,
                max_depth: 3,
                time_budget_ms: 200,
                noise_cp: 80,
            },
            5 => Self {
                level: 5,
                max_depth: 4,
                time_budget_ms: 350,
                noise_cp: 45,
            },
            6 => Self {
                level: 6,
                max_depth: 5,
                time_budget_ms: 500,
                noise_cp: 20,
            },
            7 => Self {
                level: 7,
                max_depth: 6,
                time_budget_ms: 800,
                noise_cp: 8,
            },
            8 => Self {
                level: 8,
                max_depth: 7,
                time_budget_ms: 1200,
                noise_cp: 0,
            },
            _ => Self {
                level: 9,
                max_depth: 9,
                time_budget_ms: 1800,
                noise_cp: 0,
            },
        }
    }
}

const MATE: i32 = 30000;
#[derive(Clone, Copy)]
enum Bound {
    Exact,
    Lower,
    Upper,
}
#[derive(Clone, Copy)]
struct Entry {
    hash: u64,
    history: u64,
    depth: u8,
    value: i32,
    bound: Bound,
    best: Move,
}
struct Search {
    table: Vec<Option<Entry>>,
    deadline: Instant,
}
fn terminal(p: &Position, ply: i32) -> Option<i32> {
    p.repetition().map(|r| match r {
        Repetition::Draw => 0,
        Repetition::PerpetualCheckLoss(c) => {
            if c == p.side_to_move {
                ply - MATE
            } else {
                MATE - ply
            }
        }
    })
}
fn order(p: &Position, m: Move) -> i32 {
    p.piece_at(m.to).map_or(0, |(_, k)| {
        2000 + VALUE[k as usize] - VALUE[m.piece as usize] / 10
    }) + 300 * i32::from(m.promote)
}
impl Search {
    fn quiet(
        &mut self,
        p: &Position,
        mut alpha: i32,
        beta: i32,
        ply: i32,
        left: u8,
    ) -> Option<i32> {
        if Instant::now() >= self.deadline {
            return None;
        }
        if let Some(v) = terminal(p, ply) {
            return Some(v);
        }
        let check = p.in_check(p.side_to_move);
        let mut moves = p.legal_moves();
        if moves.is_empty() {
            return Some(ply - MATE);
        }
        if !check {
            let stand = evaluate(p);
            if stand >= beta {
                return Some(stand);
            }
            alpha = alpha.max(stand);
            moves.retain(|m| m.promote || p.piece_at(m.to).is_some())
        }
        if left == 0 && !check {
            return Some(alpha);
        }
        moves.sort_by_cached_key(|&m| -order(p, m));
        for m in moves {
            let child = p.after(m);
            let value = if left == 0 {
                -terminal(&child, ply + 1).unwrap_or_else(|| evaluate(&child))
            } else {
                -self.quiet(&child, -beta, -alpha, ply + 1, left - 1)?
            };
            alpha = alpha.max(value);
            if alpha >= beta {
                break;
            }
        }
        Some(alpha)
    }
    fn node(
        &mut self,
        p: &Position,
        depth: u8,
        mut alpha: i32,
        beta: i32,
        ply: i32,
    ) -> Option<i32> {
        if depth == 0 {
            return self.quiet(p, alpha, beta, ply, 5);
        }
        if Instant::now() >= self.deadline {
            return None;
        }
        if let Some(v) = terminal(p, ply) {
            return Some(v);
        }
        let slot = p.zobrist_hash as usize % self.table.len();
        let hit = self.table[slot].filter(|e| e.hash == p.zobrist_hash);
        let history = p.history_key(depth + 6, ply);
        if let Some(e) = hit.filter(|e| e.history == history && e.depth >= depth) {
            match e.bound {
                Bound::Exact => return Some(e.value),
                Bound::Lower if e.value >= beta => return Some(e.value),
                Bound::Upper if e.value <= alpha => return Some(e.value),
                _ => {}
            }
        }
        let mut moves = p.legal_moves();
        if moves.is_empty() {
            return Some(ply - MATE);
        }
        moves.sort_by_cached_key(|&m| (-i32::from(hit.is_some_and(|e| e.best == m)), -order(p, m)));
        let original = alpha;
        let mut value = -MATE;
        let mut best = moves[0];
        for m in moves {
            let score = -self.node(&p.after(m), depth - 1, -beta, -alpha, ply + 1)?;
            if score > value {
                value = score;
                best = m
            }
            alpha = alpha.max(score);
            if alpha >= beta {
                break;
            }
        }
        let bound = if value <= original {
            Bound::Upper
        } else if value >= beta {
            Bound::Lower
        } else {
            Bound::Exact
        };
        self.table[slot] = Some(Entry {
            hash: p.zobrist_hash,
            history,
            depth,
            value,
            bound,
            best,
        });
        Some(value)
    }
}
/// Returns the best move from the last completed iteration. Levels are clamped to 1..=9.
pub fn best_move(p: &Position, level: u8) -> Option<Move> {
    let cfg = AiLevelConfig::from_level(level);
    best_move_with_budget(p, cfg, cfg.time_budget_ms)
}

/// Runs a configured level with an additional search time cap.
pub fn best_move_with_budget(p: &Position, cfg: AiLevelConfig, time_cap_ms: u64) -> Option<Move> {
    let mut search = Search {
        deadline: Instant::now() + Duration::from_millis(cfg.time_budget_ms.min(time_cap_ms)),
        table: vec![None; 16384],
    };
    let noise_for = |hash| (mix(hash) % (2 * cfg.noise_cp + 1) as u64) as i32 - cfg.noise_cp;
    let mut moves = p.legal_moves();
    moves.sort_by_cached_key(|&m| {
        let child = p.after(m);
        evaluate(&child) - noise_for(child.zobrist_hash)
    });
    let mut best = *moves.first()?;
    for depth in 1..=cfg.max_depth {
        let mut top = -MATE - 1000;
        let mut candidate = best;
        for &m in &moves {
            let child = p.after(m);
            let noise = noise_for(child.zobrist_hash);
            let Some(v) = search.node(
                &child,
                depth - 1,
                -MATE - 1000,
                (-top + noise).min(MATE + 1000),
                1,
            ) else {
                return Some(if depth == 1 { candidate } else { best });
            };
            if -v + noise > top {
                top = -v + noise;
                candidate = m
            }
        }
        best = candidate;
        if top >= MATE - 32 + cfg.noise_cp {
            break;
        }
        if let Some(i) = moves.iter().position(|&m| m == best) {
            moves.swap(0, i)
        }
    }
    Some(best)
}
