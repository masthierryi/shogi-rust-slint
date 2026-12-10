//! Run with cargo run --release -p shogi-core-engine --example bench_ai.
use shogi_core_engine::{
    mate::MateSolver, search::best_move_with_budget, AiLevelConfig, Color, Position, Repetition,
};
use std::time::Instant;

const SAMPLES: &str = include_str!("bench_ai_positions.tsv");
const GAMES: u32 = 10;
const MOVE_CAP: usize = 100;
const RAPID_BUDGET_MS: u64 = 18;

fn solve(mut position: Position, mut plies: u8, level: u8) -> bool {
    let attacker = position.side_to_move;
    let mut solver = MateSolver::new(attacker);
    while plies > 0 {
        let Some(action) = shogi_core_engine::best_move(&position, level) else {
            return false;
        };
        if position.play(action).is_err() {
            return false;
        }
        let Some(line) = solver.line(&position, plies - 1) else {
            return false;
        };
        if line.is_empty() {
            return true;
        }
        if position.play(line[0]).is_err() {
            return false;
        }
        plies = line.len() as u8 - 1;
    }
    false
}

fn opening(mut seed: u64) -> Position {
    let mut position = Position::default();
    for _ in 0..6 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let moves = position.legal_moves();
        position
            .play(moves[seed as usize % moves.len()])
            .expect("Legal opening move");
    }
    position
}

fn game(mut position: Position, strong: Color, higher: u8, lower: u8) -> Option<Color> {
    for ply in 0..=MOVE_CAP {
        if let Some(repetition) = position.repetition() {
            return match repetition {
                Repetition::Draw => None,
                Repetition::PerpetualCheckLoss(loser) => Some(loser.opposite()),
            };
        }
        let side = position.side_to_move;
        if position.legal_moves().is_empty() {
            return Some(side.opposite());
        }
        if ply == MOVE_CAP {
            break;
        }
        let level = if side == strong { higher } else { lower };
        let config = AiLevelConfig::from_level(level);
        let action = best_move_with_budget(&position, config, RAPID_BUDGET_MS)
            .expect("Position has legal moves");
        position.play(action).expect("Engine returned a legal move");
    }
    None
}

fn main() -> Result<(), String> {
    let samples = SAMPLES
        .lines()
        .map(|line| {
            let (plies, sfen) = line.split_once('\t').ok_or("Invalid benchmark fixture")?;
            let plies = plies.parse::<u8>().map_err(|e| e.to_string())?;
            Ok((plies, Position::from_sfen(sfen)?))
        })
        .collect::<Result<Vec<_>, String>>()?;

    println!("Level | 1-ply | 3-ply | 5-ply | Solve accuracy | Average time");
    for level in 1..=9 {
        let start = Instant::now();
        let mut totals = [(0, 0); 3];
        for (plies, position) in &samples {
            let (solved, total) = &mut totals[usize::from(*plies / 2)];
            *total += 1;
            *solved += usize::from(solve(position.clone(), *plies, level));
        }
        let solved: usize = totals.iter().map(|(solved, _)| solved).sum();
        let elapsed = start.elapsed().as_secs_f64() * 1000.0 / samples.len() as f64;
        println!(
            "{level}-Dan | {}/{} | {}/{} | {}/{} | {:.1}% | {elapsed:.1} ms",
            totals[0].0,
            totals[0].1,
            totals[1].0,
            totals[1].1,
            totals[2].0,
            totals[2].1,
            100.0 * solved as f64 / samples.len() as f64
        );
    }

    println!("Paired openings, {RAPID_BUDGET_MS} ms per move, {MOVE_CAP}-ply limit");
    for (higher, lower) in [(9, 5), (5, 1)] {
        let (mut win, mut draw, mut loss) = (0, 0, 0);
        for index in 0..GAMES {
            let strong = if index % 2 == 0 {
                Color::Sente
            } else {
                Color::Gote
            };
            let position = opening(0x67bb_8e41_72dc_049d ^ u64::from(index / 2));
            match game(position, strong, higher, lower) {
                Some(winner) if winner == strong => win += 1,
                Some(_) => loss += 1,
                None => draw += 1,
            }
        }
        // One prior draw keeps estimates finite even for a sweep.
        let score = (f64::from(win) + f64::from(draw) * 0.5 + 0.5) / f64::from(GAMES + 1);
        let elo = 400.0 * (score / (1.0 - score)).log10();
        println!(
            "{higher}-Dan vs {lower}-Dan | {win} W / {draw} D / {loss} L | estimated Elo {elo:+.0}"
        );
    }
    Ok(())
}
