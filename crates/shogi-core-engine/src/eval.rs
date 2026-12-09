use crate::position::KINDS;
use crate::{Bitboard, Color, PieceKind, Position};
use PieceKind::*;
pub(crate) const VALUE: [i32; 14] = [
    100, 300, 325, 450, 540, 800, 1000, 0, 555, 555, 555, 555, 1030, 1240,
];
/// Taper material and square bonuses by the amount of unpromoted major and minor material on board.
pub fn evaluate(p: &Position) -> i32 {
    let mut opening = 0;
    let mut ending = 0;
    let mut phase = 0;
    for c in [Color::Sente, Color::Gote] {
        let sign = if c == Color::Sente { 1 } else { -1 };
        for k in KINDS {
            let i = k as usize;
            let mut men = Bitboard(p.pieces[i].0 & p.occupied[c as usize].0);
            while let Some(s) = men.pop_lsb() {
                let advance = if c == Color::Sente { 8 - s / 9 } else { s / 9 } as i32;
                let center = 4 - (4 - (s % 9) as i32).abs();
                let (early, late) = match k {
                    King => (-advance * 9 - center * 6, center * 4 - advance * 3),
                    Rook | Dragon => (advance * 2 + center, advance * 7 + center * 3),
                    Bishop | Horse => (center * 5 + advance * 2, advance * 5 + center * 4),
                    Gold | Silver => (
                        center * 4 - (advance - 2).abs() * 3,
                        advance * 7 + center * 4,
                    ),
                    _ => (advance * 4 + center * 2, advance * 8 + center * 3),
                };
                opening += sign * (VALUE[i] + early);
                ending += sign * (VALUE[i] + late);
                phase += match k {
                    Rook | Bishop => 4,
                    Gold | Silver => 2,
                    Knight | Lance => 1,
                    _ => 0,
                }
            }
            if i < 7 {
                let n = p.hands[c as usize][i] as i32;
                opening += sign * n * (VALUE[i] + 12);
                ending += sign * n * (VALUE[i] + 30)
            }
        }
    }
    let weight = phase.min(40);
    let score = (opening * weight + ending * (40 - weight)) / 40;
    if p.side_to_move == Color::Sente {
        score
    } else {
        -score
    }
}
