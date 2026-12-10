//! Offline proof checker used by scripts/build_puzzles_db.py.
use shogi_core_engine::{mate::MateSolver, Color, Move, PieceKind, Position};
use std::{
    collections::BTreeSet,
    io::{self, BufRead},
};

fn distance(a: u8, b: u8) -> u8 {
    (a % 9).abs_diff(b % 9).max((a / 9).abs_diff(b / 9))
}

fn king(position: &Position, color: Color) -> u8 {
    (position.pieces[PieceKind::King as usize].0 & position.occupied[color as usize].0)
        .trailing_zeros() as u8
}

fn attackers(position: &Position, color: Color, square: u8) -> impl Iterator<Item = u8> + '_ {
    (0..81).filter(move |&from| {
        position
            .piece_at(from)
            .is_some_and(|(side, _)| side == color)
            && position.attacks_from(from).0 & (1 << square) != 0
    })
}

fn classify(positions: &[Position], moves: &[Move]) -> BTreeSet<&'static str> {
    use PieceKind::*;
    let mut tags = BTreeSet::new();
    let attacker = positions[0].side_to_move;
    let defender = attacker.opposite();
    let initial_king = king(&positions[0], defender);
    let mut last_sacrifice = None;
    let mut prior_drops = Vec::new();
    let mut captured = Vec::new();
    let mut solver = MateSolver::new(attacker);
    let zone = |square: u8| {
        if attacker == Color::Sente {
            square / 9 < 3
        } else {
            square / 9 >= 6
        }
    };
    for i in (0..moves.len()).step_by(2) {
        let before = &positions[i];
        let after = &positions[i + 1];
        let action = moves[i];
        let target = king(before, defender);
        let gap = distance(action.to, target);
        let (_, landed) = after
            .piece_at(action.to)
            .expect("Validated move landed on the board");
        let checks: Vec<_> = attackers(after, attacker, target).collect();
        if checks.iter().any(|&square| square != action.to) {
            tags.insert("k-a1");
        }
        if checks.len() > 1 {
            tags.insert("k-a2");
            if checks.iter().all(|&square| {
                distance(square, target) > 1
                    && after.piece_at(square).is_some_and(|(_, kind)| {
                        matches!(kind, Bishop | Horse | Rook | Dragon | Lance)
                    })
            }) {
                tags.insert("k-a3");
            }
        }
        if landed == Dragon
            && gap == 2
            && (action.to % 9 == target % 9 || action.to / 9 == target / 9)
            && checks.contains(&action.to)
        {
            tags.insert("k-b14");
        }
        if action.piece == Pawn && action.from.is_some() && i + 1 == moves.len() {
            tags.insert("k-f30");
        }
        if let Some(origin) = action.from {
            if action.promote && zone(origin) && !zone(action.to) {
                tags.insert("k-f32");
            }
            if matches!(action.piece, Pawn | Lance | Knight | Silver | Bishop | Rook)
                && (zone(origin) || zone(action.to))
            {
                let mut alternate = before.clone();
                let alternative = Move {
                    promote: !action.promote,
                    ..action
                };
                if alternate.play(alternative).is_ok()
                    && !solver.forces_mate(&alternate, (moves.len() - i - 1) as u8)
                {
                    tags.insert(if action.promote { "k-f29" } else { "k-f28" });
                }
            }
        }
        if action.from.is_none() {
            if gap == 1 {
                tags.insert("k-b8");
            }
            if gap >= 3 && checks.contains(&action.to) {
                tags.insert("k-b7");
            }
            if prior_drops.contains(&action.piece) {
                tags.insert("k-b11");
            }
            prior_drops.push(action.piece);
            if i + 1 == moves.len() && captured.contains(&action.piece) {
                tags.insert("k-t11");
            }
            if moves
                .get(i + 2)
                .is_some_and(|next| next.from == Some(action.to) && next.promote)
            {
                tags.insert("k-b10");
            }
        } else if let Some((_, kind)) = before.piece_at(action.to) {
            captured.push(match kind {
                PromPawn => Pawn,
                PromLance => Lance,
                PromKnight => Knight,
                PromSilver => Silver,
                Dragon => Rook,
                Horse => Bishop,
                other => other,
            });
        }
        if i + 1 == moves.len() && action.from.is_none() && gap == 1 {
            tags.insert("k-b12");
        }
        if let Some(&reply) = moves.get(i + 1) {
            let next = moves[i + 2];
            if reply.to == action.to {
                if last_sacrifice == i.checked_sub(2) && last_sacrifice.is_some() {
                    tags.insert("k-t12");
                }
                last_sacrifice = Some(i);
                if attackers(after, defender, action.to).count() >= 2 {
                    tags.insert("k-t10");
                }
                if reply.piece == King {
                    let forward = if attacker == Color::Sente {
                        reply.to / 9 > initial_king / 9
                    } else {
                        reply.to / 9 < initial_king / 9
                    };
                    if forward || distance(reply.to, initial_king) >= 2 {
                        tags.insert("k-t1");
                    }
                } else if let Some(defender_origin) = reply.from {
                    let defended_drop = next.from.is_none()
                        && after.attacks_from(defender_origin).0 & (1 << next.to) != 0
                        && positions[i + 2].attacks_from(reply.to).0 & (1 << next.to) == 0;
                    if defended_drop {
                        tags.insert("k-t6");
                        tags.insert("k-t2");
                    }
                    if distance(reply.to, target) == 1 && !checks.contains(&action.to) {
                        tags.insert("k-t3");
                    }
                }
                if let Some(origin) = action.from {
                    if next.to == origin
                        || next.from.is_some_and(|square| {
                            before.attacks_from(square).0 & (1 << next.to) == 0
                                && positions[i + 2].attacks_from(square).0 & (1 << next.to) != 0
                        })
                    {
                        tags.insert("k-t5");
                    }
                }
            } else if reply.piece != King && after.piece_at(reply.to).is_none() {
                tags.insert("k-t8");
                if next.to == reply.to && i + 3 == moves.len() {
                    tags.insert("k-h37");
                }
                if reply.from.is_some() {
                    tags.insert("k-h39");
                }
                if distance(reply.to, target) > 1 {
                    tags.insert("k-h39d");
                    if matches!(moves.len(), 5 | 7) {
                        tags.insert("k-h39");
                    }
                }
            }
        } else {
            // A defender geometrically able to take the checking piece cannot legally do so.
            if checks.len() == 1
                && checks[0] == action.to
                && attackers(after, defender, action.to).any(|from| from != target)
            {
                tags.insert("k-d20");
            }
        }
    }
    if moves.len() == 7 && tags.contains("k-a1") {
        tags.insert("k-a2");
    }
    tags
}

fn validate(line: &str) -> Result<(String, String, String), String> {
    let fields: Vec<_> = line.split('\t').collect();
    let [sfen, skip, moves] = fields.as_slice() else {
        return Err("Expected SFEN, prefix length and line".into());
    };
    let mut p = Position::from_sfen(sfen)?;
    let words: Vec<_> = moves.split_whitespace().collect();
    let skip: usize = skip.parse().map_err(|_| "Invalid prefix")?;
    if skip >= words.len() || skip % 2 != 0 {
        return Err("Invalid puzzle prefix".into());
    }
    for &word in &words[..skip] {
        p.play(p.parse_usi(word)?)?
    }
    let start = p.to_sfen();
    let attacker = p.side_to_move;
    let words = &words[skip..];
    let mut solver = MateSolver::new(attacker);
    if p.in_check(attacker.opposite()) || words.len() > 9 || words.len() % 2 == 0 {
        return Err("Invalid starting diagram or length".into());
    }
    // Reset history to the stored standalone diagram before proving the exercise.
    p = Position::from_sfen(&start)?;
    if words.len() > 1 && solver.forces_mate(&p, words.len() as u8 - 2) {
        return Err(format!("Shorter mate in {start}"));
    }
    let mut positions = vec![p.clone()];
    let mut actions = Vec::new();
    for (i, word) in words.iter().enumerate() {
        let m = p
            .parse_usi(word)
            .map_err(|e| format!("{word} in {}: {e}", p.to_sfen()))?;
        p.play(m)?;
        positions.push(p.clone());
        actions.push(m);
        if i % 2 == 0 && !solver.forces_mate(&p, (words.len() - i - 1) as u8) {
            return Err(format!("Unproved check after {word} in {start}"));
        }
    }
    let tags = classify(&positions, &actions)
        .into_iter()
        .collect::<Vec<_>>();
    Ok((start, words.join(" "), tags.join(",")))
}
fn main() -> io::Result<()> {
    let mut rejected = 0;
    for (index, line) in io::stdin().lock().lines().enumerate() {
        if index > 0 && index % 500 == 0 {
            eprintln!("Validated {} of {index} candidates", index - rejected);
        }
        match validate(&line?) {
            Ok((sfen, line, tags)) => println!("{sfen}\t{line}\t{tags}"),
            Err(_) => {
                rejected += 1;
                println!();
            }
        }
    }
    eprintln!("Rejected {rejected} candidates during exact-mate validation");
    Ok(())
}
