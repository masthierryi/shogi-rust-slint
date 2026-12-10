//! Bounded checking-mate verification for offline puzzle positions.
use crate::{Color, Move, Position};
use std::collections::HashMap;

/// Searches checking moves only and requires mate against every legal defense.
/// The proof horizon is capped at nine plies, below a fourfold cycle.
pub struct MateSolver {
    attacker: Color,
    cache: HashMap<(u64, u8), bool>,
}

impl MateSolver {
    pub fn new(attacker: Color) -> Self {
        Self {
            attacker,
            cache: HashMap::new(),
        }
    }

    pub fn forces_mate(&mut self, position: &Position, plies: u8) -> bool {
        assert!(plies <= 9);
        let key = (position.zobrist_hash, plies);
        if let Some(&answer) = self.cache.get(&key) {
            return answer;
        }
        let answer = if position.side_to_move == self.attacker {
            plies > 0
                && position
                    .legal_successors()
                    .any(|(_, child)| self.forces_mate(&child, plies - 1))
        } else {
            position.in_check(position.side_to_move)
                && position
                    .legal_successors()
                    .all(|(_, child)| plies > 0 && self.forces_mate(&child, plies - 1))
        };
        self.cache.insert(key, answer);
        answer
    }

    /// Returns a fastest forced continuation with the defender taking the longest route.
    pub fn line(&mut self, position: &Position, plies: u8) -> Option<Vec<Move>> {
        let mut position = position.clone();
        let mut left = (0..=plies).find(|&limit| self.forces_mate(&position, limit))?;
        let mut line = Vec::with_capacity(left as usize);
        while left > 0 {
            let attack = position.side_to_move == self.attacker;
            let (action, child) = position.legal_successors().find(|(_, child)| {
                if attack {
                    self.forces_mate(child, left - 1)
                } else {
                    left == 1 || !self.forces_mate(child, left - 2)
                }
            })?;
            line.push(action);
            position = child;
            left -= 1;
        }
        Some(line)
    }
}
