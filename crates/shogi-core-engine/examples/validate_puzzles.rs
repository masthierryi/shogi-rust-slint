//! Offline proof checker used by scripts/build_puzzles_db.py.
use shogi_core_engine::{Color, Position};
use std::{
    collections::HashMap,
    io::{self, BufRead},
};

/// With at most nine plies, a fourfold cycle cannot occur from a fresh position.
fn forces(p: &Position, attacker: Color, left: u8, cache: &mut HashMap<(u64, u8), bool>) -> bool {
    let key = (p.zobrist_hash, left);
    if let Some(&v) = cache.get(&key) {
        return v;
    }
    let answer = if p.side_to_move == attacker {
        left > 0
            && p.legal_successors().any(|(_, child)| {
                child.in_check(child.side_to_move) && forces(&child, attacker, left - 1, cache)
            })
    } else {
        p.in_check(p.side_to_move)
            && p.legal_successors()
                .all(|(_, child)| left > 0 && forces(&child, attacker, left - 1, cache))
    };
    cache.insert(key, answer);
    answer
}
fn validate(line: &str) -> Result<(), String> {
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
    let mut cache = HashMap::new();
    if p.in_check(attacker.opposite()) || words.len() > 9 || words.len() % 2 == 0 {
        return Err("Invalid starting diagram or length".into());
    }
    // Reset history to the stored standalone diagram before proving the exercise.
    p = Position::from_sfen(&start)?;
    if words.len() > 1 && forces(&p, attacker, words.len() as u8 - 2, &mut cache) {
        return Err(format!("Shorter mate in {start}"));
    }
    for (i, word) in words.iter().enumerate() {
        let m = p
            .parse_usi(word)
            .map_err(|e| format!("{word} in {}: {e}", p.to_sfen()))?;
        p.play(m)?;
        if i % 2 == 0 && !forces(&p, attacker, (words.len() - i - 1) as u8, &mut cache) {
            return Err(format!("Unproved check after {word} in {start}"));
        }
    }
    println!("{start}\t{}", words.join(" "));
    Ok(())
}
fn main() {
    for line in io::stdin().lock().lines() {
        if let Err(e) = validate(&line.unwrap()) {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}
