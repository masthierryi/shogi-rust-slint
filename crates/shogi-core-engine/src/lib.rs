//! Motor de regras e IA de Shogi 100% Rust (zero dependências externas).

/// Representa um conjunto de casas no tabuleiro 9x9 usando os primeiros 81 bits de um u128.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Bitboard(pub u128);

impl Bitboard {
    pub const BOARD_MASK: u128 = (1u128 << 81) - 1;

    #[inline(always)]
    pub fn from_sq(sq: u8) -> Self {
        debug_assert!(sq < 81);
        Self(1u128 << sq)
    }

    #[inline(always)]
    pub fn is_empty(self) -> bool {
        (self.0 & Self::BOARD_MASK) == 0
    }

    #[inline(always)]
    pub fn pop_lsb(&mut self) -> Option<u8> {
        let masked = self.0 & Self::BOARD_MASK;
        if masked == 0 {
            return None;
        }
        let sq = masked.trailing_zeros() as u8;
        self.0 &= self.0 - 1;
        Some(sq)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Color {
    Sente = 0, // Pretas / Jogador de baixo
    Gote = 1,  // Brancas / Jogador de cima
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PieceKind {
    Pawn = 0,
    Lance = 1,
    Knight = 2,
    Silver = 3,
    Gold = 4,
    Bishop = 5,
    Rook = 6,
    King = 7,
    PromPawn = 8,
    PromLance = 9,
    PromKnight = 10,
    PromSilver = 11,
    Horse = 12,
    Dragon = 13,
}

/// Estado completo da partida em memória compacta.
#[derive(Clone, Debug)]
pub struct Position {
    pub pieces: [Bitboard; 14],
    pub occupied: [Bitboard; 2],
    /// Peças capturadas na mão [Color][0..7] (Pawn..Rook)
    pub hands: [[u8; 7]; 2],
    pub side_to_move: Color,
    pub zobrist_hash: u64,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub from: Option<u8>, // None indica drop da mão (uchi)
    pub to: u8,
    pub piece: PieceKind,
    pub promote: bool,
}

/// Configuração dos 9 níveis de força (1 = iniciante, 9 = 9-Dan).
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
            1 => Self { level: 1, max_depth: 1, time_budget_ms: 50,   noise_cp: 250 },
            2 => Self { level: 2, max_depth: 2, time_budget_ms: 80,   noise_cp: 180 },
            3 => Self { level: 3, max_depth: 2, time_budget_ms: 120,  noise_cp: 120 },
            4 => Self { level: 4, max_depth: 3, time_budget_ms: 200,  noise_cp: 80 },
            5 => Self { level: 5, max_depth: 4, time_budget_ms: 350,  noise_cp: 45 },
            6 => Self { level: 6, max_depth: 5, time_budget_ms: 500,  noise_cp: 20 },
            7 => Self { level: 7, max_depth: 6, time_budget_ms: 800,  noise_cp: 8 },
            8 => Self { level: 8, max_depth: 7, time_budget_ms: 1200, noise_cp: 0 },
            _ => Self { level: 9, max_depth: 9, time_budget_ms: 1800, noise_cp: 0 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitboard_81_squares_lsb_iteration() {
        let mut bb = Bitboard(Bitboard::from_sq(0).0 | Bitboard::from_sq(40).0 | Bitboard::from_sq(80).0);
        assert_eq!(bb.pop_lsb(), Some(0));
        assert_eq!(bb.pop_lsb(), Some(40));
        assert_eq!(bb.pop_lsb(), Some(80));
        assert_eq!(bb.pop_lsb(), None);
    }
}