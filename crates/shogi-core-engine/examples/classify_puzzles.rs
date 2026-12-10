//! Assign English geometry tags to verified mate puzzles without an existing motif.
use rusqlite::{params, Connection};
use shogi_core_engine::{Color, PieceKind::*, Position};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
};

fn classify(sfen: &str, line: &str) -> Result<BTreeSet<&'static str>, String> {
    let mut p = Position::from_sfen(sfen)?;
    let attack = p.side_to_move;
    let defense = attack.opposite();
    let mut tags = BTreeSet::new();
    let moves = line.split_whitespace().collect::<Vec<_>>();
    let mut offered = None;
    for (i, word) in moves.iter().enumerate() {
        let m = p.parse_usi(word)?;
        let before = p.clone();
        p.play(m)?;
        if i % 2 == 1 {
            if m.piece == King && offered == Some(m.to) {
                tags.insert("Sacrifice decoy");
            }
            continue;
        }
        offered = Some(m.to);
        let king =
            (p.pieces[King as usize].0 & p.occupied[defense as usize].0).trailing_zeros() as u8;
        if king >= 81 {
            return Err("Missing defending king".into());
        }
        let checkers: Vec<_> = (0..81)
            .filter(|&s| {
                p.piece_at(s).is_some_and(|(c, _)| c == attack)
                    && p.attacks_from(s).0 & (1 << king) != 0
            })
            .collect();
        for &from in &checkers {
            if !p
                .piece_at(from)
                .is_some_and(|(_, k)| matches!(k, Rook | Dragon | Bishop | Horse | Lance))
            {
                continue;
            }
            let dx = king as i32 % 9 - from as i32 % 9;
            let dy = king as i32 / 9 - from as i32 / 9;
            let beyond = (king as i32 % 9 + dx.signum(), king as i32 / 9 + dy.signum());
            if dx.abs().max(dy.abs()) >= 2
                && (0..9).contains(&beyond.0)
                && (0..9).contains(&beyond.1)
                && p.piece_at((9 * beyond.1 + beyond.0) as u8).is_none()
            {
                tags.insert("Leaving a gap");
            }
        }
        if checkers.len() > 1 {
            tags.insert("Double check");
        }
        if checkers.iter().any(|&s| s != m.to) {
            tags.insert("Discovered check");
        }
        let file_gap = (king % 9).abs_diff(m.to % 9);
        let rank_gap = (king / 9).abs_diff(m.to / 9);
        let gap = file_gap.max(rank_gap);
        if m.from.is_none() && checkers.contains(&m.to) {
            if gap == 2 {
                tags.insert("Drop one square off");
            }
            if gap >= 3 {
                tags.insert("Play away from the king");
            }
            if gap == 2 && matches!(m.piece, Rook | Bishop | Lance) {
                tags.insert("Not too close, not too far");
            }
        }
        if m.from.is_none()
            && matches!(m.piece, Rook | Lance)
            && (0..81).any(|sq| {
                sq != m.to
                    && sq % 9 == m.to % 9
                    && p.piece_at(sq) == Some((attack, m.piece))
                    && p.attacks_from(sq).0 & (1 << m.to) != 0
            })
        {
            tags.insert("Stack drops of the same piece");
        }
        if let Some(origin) = m.from {
            for major in 0..81 {
                if !before.piece_at(major).is_some_and(|(c, k)| {
                    c == defense && matches!(k, Rook | Bishop | Dragon | Horse | Lance)
                }) {
                    continue;
                }
                if before.attacks_from(major).0 & (1 << m.to) != 0
                    && p.attacks_from(major).0 & (1 << m.to) == 0
                    && origin != m.to
                {
                    tags.insert("Watch the opponent's major-piece lines");
                }
                if p.attacks_from(major).0 & (1 << king) != 0 && checkers.len() == 1 {
                    let checker = checkers[0];
                    let dx = king as i32 % 9 - major as i32 % 9;
                    let dy = king as i32 / 9 - major as i32 / 9;
                    let cx = checker as i32 % 9 - king as i32 % 9;
                    let cy = checker as i32 / 9 - king as i32 / 9;
                    if dx * cy == dy * cx
                        && dx * cx + dy * cy > 0
                        && (1..cx.abs().max(cy.abs())).all(|step| {
                            let between = (king as i32 / 9 + step * cy.signum()) * 9
                                + king as i32 % 9
                                + step * cx.signum();
                            p.piece_at(between as u8).is_none()
                        })
                    {
                        tags.insert("The king blocks its own side's line");
                    }
                }
            }
        }
        if checkers.contains(&m.to) {
            for nearby in 0..81 {
                if nearby == king || p.piece_at(nearby).is_none_or(|(c, _)| c != defense) {
                    continue;
                }
                if (nearby % 9)
                    .abs_diff(m.to % 9)
                    .max((nearby / 9).abs_diff(m.to / 9))
                    == 1
                    && p.attacks_from(nearby).0 & (1 << m.to) == 0
                {
                    tags.insert("Hit the piece's blind spot");
                }
            }
        }
        if checkers.iter().any(|&sq| sq != m.to) {
            if before.legal_successors().any(|(alt, child)| {
                alt != m
                    && alt.from == m.from
                    && child.in_check(defense)
                    && child.legal_moves().iter().any(|r| checkers.contains(&r.to))
            }) {
                tags.insert("Discovered check: where to move");
                if checkers
                    .iter()
                    .any(|&sq| sq != m.to && p.attacks_from(m.to).0 & (1 << sq) != 0)
                {
                    tags.insert("Protect the key piece");
                }
            }
        }
        for major in 0..81 {
            if !before.piece_at(major).is_some_and(|(c, k)| {
                c == defense && matches!(k, Rook | Bishop | Horse | Dragon | Lance)
            }) || p.piece_at(major) != before.piece_at(major)
            {
                continue;
            }
            if before.attacks_from(major).0
                & !p.attacks_from(major).0
                & before.occupied[attack as usize].0
                & p.occupied[attack as usize].0
                != 0
            {
                tags.insert("Check and cut the line");
                tags.insert("Watch the opponent's major-piece lines");
            }
        }
        if let Some(word) = moves.get(i + 1) {
            let reply = p.parse_usi(word)?;
            if reply.to == m.to && reply.piece != King && gap == 1 && moves.get(i + 2).is_some() {
                tags.insert("Make them fill the escape square");
            }
            if i == 0 && moves.len() == 3 {
                let mut child = p.clone();
                child.play(reply)?;
                let finish = child.parse_usi(moves[2])?;
                if let Ok(early) = before.parse_usi(moves[2]) {
                    let mut trial = before.clone();
                    if early.piece == finish.piece
                        && trial.play(early).is_ok()
                        && trial.in_check(defense)
                        && !shogi_core_engine::mate::MateSolver::new(attack).forces_mate(&trial, 2)
                    {
                        tags.insert("Wrong move order");
                    }
                }
                let escapes = before
                    .legal_successors()
                    .filter(|(a, c)| *a != m && c.in_check(defense))
                    .any(|(_, c)| {
                        c.legal_moves().iter().any(|r| {
                            r.piece == King
                                && p.attacks_from(m.to).0 & (1 << r.to) != 0
                                && m.from.is_none_or(|origin| {
                                    before.attacks_from(origin).0 & (1 << r.to) == 0
                                })
                        })
                    });
                if escapes {
                    tags.insert("Block the escape in advance");
                }
                for (alternative, branch) in p.legal_successors() {
                    if alternative == reply {
                        continue;
                    }
                    let mut trial = branch.clone();
                    let same_mates = trial.parse_usi(moves[2]).is_ok_and(|a| {
                        trial.play(a).is_ok()
                            && trial.in_check(defense)
                            && trial.legal_moves().is_empty()
                    });
                    if !same_mates
                        && shogi_core_engine::mate::MateSolver::new(attack).forces_mate(&branch, 1)
                    {
                        tags.insert("Change the mate to fit the defense");
                        break;
                    }
                }
            }
        }
        if m.from.is_none() && m.piece == Silver {
            let back = m.to as i32 / 9 + if attack == Color::Sente { 1 } else { -1 };
            let file = m.to as i32 % 9;
            if (0..9).contains(&back)
                && (1..8).contains(&file)
                && [-1, 1].iter().all(|dx| {
                    p.piece_at((back * 9 + file + dx) as u8)
                        .is_some_and(|(c, _)| c == defense)
                })
            {
                tags.insert("Forking silver");
            }
        }
        if i + 1 != moves.len() {
            continue;
        }
        if checkers.is_empty() || !p.legal_moves().is_empty() {
            return Err("Line does not end in mate".into());
        }
        if king % 9 == 0 || king % 9 == 8 || king / 9 == 0 || king / 9 == 8 {
            tags.insert("Edge mate");
        }
        // Compare other legal checks at the mating ply. A failed alternative has
        // at least one legal defense, whereas the played move has none.
        let mut wrong_checks = 0;
        for (alternative, child) in before.legal_successors() {
            if alternative == m || !child.in_check(defense) {
                continue;
            }
            let replies = child.legal_moves();
            if replies.is_empty() {
                continue;
            }
            if alternative.from.is_none() && m.from.is_none() && alternative.piece == m.piece {
                for major in 0..81 {
                    if !before.piece_at(major).is_some_and(|(c, k)| {
                        c == attack && matches!(k, Rook | Bishop | Horse | Dragon | Lance)
                    }) {
                        continue;
                    }
                    if replies.iter().any(|r| {
                        r.piece == King
                            && before.attacks_from(major).0 & (1 << r.to) != 0
                            && child.attacks_from(major).0 & (1 << r.to) == 0
                            && p.attacks_from(major).0 & (1 << r.to) != 0
                    }) {
                        tags.insert("Don't block your own major piece");
                    }
                }
            }
            wrong_checks += 1;
            if alternative.from.is_none()
                && m.from.is_none()
                && alternative.to == m.to
                && alternative.piece != m.piece
            {
                tags.insert("Choose the piece to drop");
            }
            if alternative.from.is_some() && m.from.is_some() && alternative.from != m.from {
                tags.insert("Choose the piece to move");
            }
            if alternative.piece == m.piece
                && alternative.to == m.to
                && m.from.is_none()
                && alternative.from.is_some()
            {
                tags.insert("Drop instead of moving the board piece");
            }
            if before.piece_at(alternative.to).is_some() && before.piece_at(m.to).is_none() {
                tags.insert("Don't take the piece you can take");
            }
            if replies
                .iter()
                .any(|r| r.piece != King && child.piece_at(r.to).is_none())
            {
                tags.insert("Moves that allow interposing and moves that don't");
            }
            if let Some(origin) = alternative.from {
                if replies.iter().any(|r| {
                    r.piece == King
                        && before.attacks_from(origin).0 & (1 << r.to) != 0
                        && p.piece_at(origin).is_some()
                        && p.attacks_from(origin).0 & (1 << r.to) != 0
                }) {
                    tags.insert("The piece that opens an escape if it moves");
                }
                if replies.iter().any(|r| {
                    matches!(r.piece, Bishop | Horse | Rook | Dragon)
                        && r.from
                            .is_some_and(|from| before.attacks_from(from).0 & (1 << r.to) == 0)
                }) {
                    tags.insert("Moving it activates the opponent's major piece");
                }
            }
        }
        if wrong_checks >= 3 {
            tags.insert("Count every check and rule them out");
        }
        let gap = (king % 9)
            .abs_diff(m.to % 9)
            .max((king / 9).abs_diff(m.to / 9));
        if m.from.is_none() && gap == 2 && checkers.contains(&m.to) {
            tags.insert("Drop one square off");
        }
        if m.from.is_none()
            && matches!(m.piece, Rook | Bishop | Lance)
            && gap == 2
            && checkers.contains(&m.to)
        {
            tags.insert("Not too close, not too far");
        }
        let tail = if attack == Color::Sente {
            king.checked_sub(9)
        } else {
            king.checked_add(9).filter(|&v| v < 81)
        };
        if tail.is_some_and(|sq| {
            p.attacks_from(m.to).0 & (1 << sq) != 0
                && m.from
                    .is_none_or(|origin| before.attacks_from(origin).0 & (1 << sq) == 0)
        }) {
            tags.insert("Cover the king's tail square");
        }
        for adj in 0..81 {
            if (king % 9)
                .abs_diff(adj % 9)
                .max((king / 9).abs_diff(adj / 9))
                != 1
                || !p.piece_at(adj).is_some_and(|(c, _)| c == defense)
            {
                continue;
            }
            if !(0..81).any(|sq| {
                p.piece_at(sq).is_some_and(|(c, _)| c == attack)
                    && p.attacks_from(sq).0 & (1 << adj) != 0
            }) {
                tags.insert("The opponent's piece becomes a wall");
            }
        }
        for &sq in &checkers {
            let (_, kind) = p.piece_at(sq).ok_or("Missing checker")?;
            let x = (sq % 9).abs_diff(king % 9);
            let y = (sq as i32 / 9 - king as i32 / 9) * if attack == Color::Sente { 1 } else { -1 };
            let drop = m.from.is_none() && sq == m.to;
            let direct = match (kind, x, y) {
                (Gold, 0, 1) => Some("Head gold"),
                (Gold, 1, 0) => Some("Side gold"),
                (Gold, 0, -1) => Some("Rear gold"),
                (Gold, 1, 1) => Some("Shoulder gold"),
                (Silver, 0, 1) => Some("Head silver"),
                (Pawn, 0, 1) => Some("Pawn mate"),
                (PromPawn, _, _) => Some("Promoted pawn mate"),
                (Dragon, 0, y) if y < -1 => Some("Rear dragon"),
                (Dragon, 2, 0) | (Dragon, 0, 2) => Some("One-space dragon"),
                (Horse, 2, 2) | (Horse, 2, -2) => Some("One-space horse"),
                (PromLance | PromKnight | PromSilver, _, _) => Some("Promoted minor mate"),
                (Bishop, _, _) if drop => Some("Bishop drop"),
                (Rook, _, _) if drop => Some("Rook drop"),
                (Lance, _, _) if drop => Some("Lance drop"),
                _ => None,
            };
            tags.extend(direct);
            let targets = p.attacks_from(sq).0 & p.occupied[defense as usize].0 & !(1 << king);
            if kind == Knight && drop {
                tags.insert(if targets != 0 {
                    "Forking knight"
                } else if sq / 9 == if attack == Color::Sente { 8 } else { 0 } {
                    "Bottom knight"
                } else {
                    "Hanging knight"
                });
            }
            if checkers.len() == 1
                && (0..81).any(|s| {
                    s != king
                        && p.piece_at(s).is_some_and(|(c, _)| c == defense)
                        && p.attacks_from(s).0 & (1 << sq) != 0
                })
            {
                tags.insert("Pin mate");
            }
        }
        // A supporting piece can seal a flight square without giving the check itself.
        for sq in 0..81 {
            let Some((side, kind)) = p.piece_at(sq) else {
                continue;
            };
            if side != attack || checkers.contains(&sq) || (sq % 9).abs_diff(king % 9) != 1 {
                continue;
            }
            let y = (sq as i32 / 9 - king as i32 / 9) * if attack == Color::Sente { 1 } else { -1 };
            let tag = match (kind, y) {
                (Gold, -1) => "Hip gold",
                (Silver, 0) => "Side silver",
                _ => continue,
            };
            // Require at least one otherwise unguarded flight square.
            if (0..81).any(|flight| {
                (king % 9)
                    .abs_diff(flight % 9)
                    .max((king / 9).abs_diff(flight / 9))
                    == 1
                    && p.piece_at(flight).is_none()
                    && p.attacks_from(sq).0 & (1 << flight) != 0
                    && !(0..81).any(|other| {
                        other != sq
                            && p.piece_at(other).is_some_and(|(c, _)| c == attack)
                            && p.attacks_from(other).0 & (1 << flight) != 0
                    })
            }) {
                tags.insert(tag);
            }
        }
    }
    Ok(tags)
}

/// Select additional source records for scarce groups before the more expensive proof.
fn screen(path: &str) -> Result<(), Box<dyn Error>> {
    use std::io::{self, BufRead};
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt=db.prepare("SELECT pp.move_count,tag,count(p.id) FROM puzzle_patterns pp LEFT JOIN puzzles p ON p.category='Mate' AND p.move_count=pp.move_count AND p.pattern_tag=pp.tag GROUP BY 1,2")?;
    let mut counts = stmt
        .query_map([], |r| {
            Ok((
                (r.get::<_, usize>(0)?, r.get::<_, String>(1)?),
                r.get::<_, usize>(2)?,
            ))
        })?
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let fields = line.split('\t').collect::<Vec<_>>();
        let [_, sfen, moves] = fields.as_slice() else {
            return Err("Expected source ID, SFEN and USI line".into());
        };
        let n = moves.split_whitespace().count();
        let Ok(tags) = classify(sfen, moves) else {
            continue;
        };
        let mut options = tags
            .iter()
            .filter_map(|t| counts.get_key_value(&(n, t.to_string())))
            .collect::<Vec<_>>();
        if options.is_empty() {
            options.extend(counts.get_key_value(&(n, "Uncategorized".into())));
        }
        if let Some((key, count)) = options.into_iter().min_by_key(|(k, c)| (**c, *k)) {
            if *count < 30 {
                let key = key.clone();
                *counts.get_mut(&key).unwrap() += 1;
                println!("{line}");
            }
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "assets/shogi_puzzles.db".into());
    if path == "--screen" {
        return screen(
            &std::env::args()
                .nth(2)
                .unwrap_or_else(|| "assets/shogi_puzzles.db".into()),
        );
    }
    let mut db = Connection::open(path)?;
    let tx = db.transaction()?;
    let mut counts = BTreeMap::new();
    let legacy: BTreeSet<(u8, String)> = {
        let mut stmt = tx.prepare("SELECT move_count,tag FROM puzzle_patterns")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    let canonical = [
        "Head gold",
        "Side gold",
        "Rear gold",
        "Shoulder gold",
        "Hip gold",
        "Head silver",
        "Side silver",
        "Forking silver",
        "One-space dragon",
        "Rear dragon",
        "One-space horse",
        "Hanging knight",
        "Forking knight",
        "Bottom knight",
        "Pawn mate",
        "Promoted pawn mate",
        "Bishop drop",
        "Rook drop",
        "Lance drop",
        "Discovered check",
        "Double check",
        "Sacrifice decoy",
        "Pin mate",
        "Edge mate",
        "Promoted minor mate",
    ];
    for n in [1, 3, 5, 7, 9] {
        for tag in canonical {
            tx.execute(
                "INSERT OR IGNORE INTO puzzle_patterns VALUES(?1,?2)",
                params![n, tag],
            )?;
        }
    }
    let mut candidates = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT id,sfen,solution_usi,move_count,category,pattern_tag FROM puzzles ORDER BY id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let n: u8 = row.get(3)?;
            let tag: String = row.get(5)?;
            let mut options = classify(&row.get::<_, String>(1)?, &row.get::<_, String>(2)?)
                .map_err(|e| format!("Puzzle {id}: {e}"))?;
            if row.get::<_, String>(4)? != "Mate" {
                continue;
            }
            options.retain(|t| canonical.contains(t) || legacy.contains(&(n, t.to_string())));
            if !options.is_empty() {
                candidates.push((id, n, options, tag.clone()));
            }
            {
                *counts.entry((n, tag)).or_insert(0usize) += 1;
            }
        }
    }
    candidates.sort_by_key(|(id, _, tags, _)| (tags.len(), *id));
    for (id, n, options, old) in candidates {
        let tag = options
            .into_iter()
            .min_by_key(|tag| {
                (
                    counts.get(&(n, tag.to_string())).copied().unwrap_or(0),
                    *tag,
                )
            })
            .unwrap();
        if old == tag
            || (old != "Uncategorized"
                && (counts[&(n, old.clone())] <= 20
                    || counts.get(&(n, tag.to_string())).copied().unwrap_or(0) >= 20))
        {
            continue;
        }
        *counts.get_mut(&(n, old)).unwrap() -= 1;
        tx.execute(
            "UPDATE puzzles SET pattern_tag=?1 WHERE id=?2",
            params![tag, id],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO puzzle_patterns VALUES(?1,?2)",
            params![n, tag],
        )?;
        *counts.entry((n, tag.to_string())).or_default() += 1;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gold_geometry_is_relative_to_the_attacker() {
        let first = classify("9/9/9/7G1/5Pk2/9/6GL1/6L2/9 b 2r2b2g4s4n2l17p 1", "3g3f").unwrap();
        let second = classify("9/2l6/1lg6/9/2Kp5/1g7/9/9/9 w 2R2B2G4S4N2L17P 1", "7c7d").unwrap();
        assert!(first.contains("Head gold"));
        assert_eq!(first, second);
        assert!(!first.contains("Rear gold"));
    }

    #[test]
    fn sacrifice_requires_a_defending_capture() {
        let tags = classify(
            "9/5+pk1S/5p3/7+R1/9/9/9/9/9 b Gr2b3g3s4n4l16p 1",
            "G*3a 3b3a 2d2a",
        )
        .unwrap();
        assert!(tags.contains("Sacrifice decoy"));
        assert!(classify("9/5+pk1S/5p3/7+R1/9/9/9/9/9 b Gr2b3g3s4n4l16p 1", "G*3a").is_err());
    }
}
