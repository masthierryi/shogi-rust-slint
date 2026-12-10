//! Rules, notation and search for standard nine-by-nine Shogi.
pub mod bitboard;
pub mod eval;
pub mod mate;
pub mod movegen;
pub mod position;
pub mod search;
pub use bitboard::Bitboard;
pub use position::{Color, Move, PieceKind, Position, Repetition};
pub use search::{best_move, AiLevelConfig};
#[cfg(test)]
mod tests;
