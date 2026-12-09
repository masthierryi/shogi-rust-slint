use crate::position::KINDS;
use crate::{Bitboard, Color, Move, PieceKind, Position};
use PieceKind::*;
const KING: &[(i8, i8)] = &[
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];
const ORTHO: &[(i8, i8)] = &[(0, -1), (-1, 0), (1, 0), (0, 1)];
const DIAG: &[(i8, i8)] = &[(-1, -1), (1, -1), (-1, 1), (1, 1)];
fn targets(s: u8, c: Color, k: PieceKind, occupied: u128) -> u128 {
    let forward = if c == Color::Sente { 1 } else { -1 };
    let (steps, rays): (&[(i8, i8)], &[(i8, i8)]) = match k {
        King => (KING, &[]),
        Pawn => (&[(0, -1)], &[]),
        Lance => (&[], &[(0, -1)]),
        Knight => (&[(-1, -2), (1, -2)], &[]),
        Silver => (&[(-1, -1), (0, -1), (1, -1), (-1, 1), (1, 1)], &[]),
        Gold | PromPawn | PromLance | PromKnight | PromSilver => {
            (&[(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (0, 1)], &[])
        }
        Rook => (&[], ORTHO),
        Bishop => (&[], DIAG),
        Horse => (ORTHO, DIAG),
        Dragon => (DIAG, ORTHO),
    };
    let mut out = 0;
    for (dirs, sliding) in [(steps, false), (rays, true)] {
        for &(dx, dy) in dirs {
            let (mut x, mut y) = ((s % 9) as i8, (s / 9) as i8);
            loop {
                x += dx;
                y += dy * forward;
                if !(0..9).contains(&x) || !(0..9).contains(&y) {
                    break;
                }
                let bit = 1u128 << (9 * y + x);
                out |= bit;
                if !sliding || occupied & bit != 0 {
                    break;
                }
            }
        }
    }
    out
}
fn relative_rank(c: Color, s: u8) -> u8 {
    if c == Color::Sente {
        s / 9
    } else {
        8 - s / 9
    }
}
fn dead(k: PieceKind, rank: u8) -> bool {
    matches!(k, Pawn | Lance) && rank == 0 || k == Knight && rank < 2
}
impl Position {
    pub fn attacks_from(&self, square: u8) -> Bitboard {
        self.piece_at(square).map_or(Bitboard(0), |(color, kind)| {
            Bitboard(targets(
                square,
                color,
                kind,
                self.occupied[0].0 | self.occupied[1].0,
            ))
        })
    }

    pub fn in_check(&self, side: Color) -> bool {
        let enemy = side.opposite();
        let king = self.pieces[King as usize].0 & self.occupied[side as usize].0;
        if king == 0 {
            return false;
        }
        let occupied = self.occupied[0].0 | self.occupied[1].0;
        KINDS.iter().any(|&k| {
            let attackers = self.occupied[enemy as usize].0 & self.pieces[k as usize].0;
            attackers != 0
                && targets(king.trailing_zeros() as u8, side, k, occupied) & attackers != 0
        })
    }
    fn candidates(&self) -> Vec<Move> {
        let c = self.side_to_move;
        let own = self.occupied[c as usize].0;
        let occupied = own | self.occupied[c.opposite() as usize].0;
        let mut moves = Vec::with_capacity(96);
        for k in KINDS {
            let mut men = Bitboard(self.pieces[k as usize].0 & own);
            while let Some(from) = men.pop_lsb() {
                let mut dest =
                    Bitboard(targets(from, c, k, occupied) & !own & !self.pieces[King as usize].0);
                while let Some(to) = dest.pop_lsb() {
                    let rank = relative_rank(c, to);
                    let m = Move {
                        from: Some(from),
                        to,
                        piece: k,
                        promote: false,
                    };
                    if !dead(k, rank) {
                        moves.push(m)
                    }
                    if k.promoted().is_some() && (rank < 3 || relative_rank(c, from) < 3) {
                        moves.push(Move { promote: true, ..m })
                    }
                }
            }
        }
        const FILE: u128 = Bitboard::BOARD_MASK / 511; // One bit per rank, starting at column zero.
        for &k in &KINDS[..7] {
            if self.hands[c as usize][k as usize] == 0 {
                continue;
            }
            let mut dest = Bitboard(!occupied);
            while let Some(to) = dest.pop_lsb() {
                if dead(k, relative_rank(c, to)) {
                    continue;
                }
                if k == Pawn && (FILE << (to % 9)) & own & self.pieces[Pawn as usize].0 != 0 {
                    continue;
                }
                moves.push(Move {
                    from: None,
                    to,
                    piece: k,
                    promote: false,
                })
            }
        }
        moves
    }
    fn allowed(&self, m: Move, p: &Position) -> bool {
        if p.in_check(self.side_to_move) {
            return false;
        }
        // A contact pawn check can only be answered by a board move.
        if m.from.is_none()
            && m.piece == Pawn
            && targets(m.to, self.side_to_move, Pawn, 0)
                & p.pieces[King as usize].0
                & p.occupied[p.side_to_move as usize].0
                != 0
        {
            return p
                .candidates()
                .into_iter()
                .any(|reply| reply.from.is_some() && !p.after(reply).in_check(p.side_to_move));
        }
        true
    }
    pub fn legal_successors(&self) -> impl Iterator<Item = (Move, Position)> + '_ {
        let moves = if self.repetition().is_some() {
            Vec::new()
        } else {
            self.candidates()
        };
        moves.into_iter().filter_map(|m| {
            let p = self.after(m);
            self.allowed(m, &p).then_some((m, p))
        })
    }
    pub fn legal_moves(&self) -> Vec<Move> {
        self.legal_successors().map(|(m, _)| m).collect()
    }
}
pub fn perft(p: &Position, depth: u8) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = p.legal_moves();
    if depth == 1 {
        return moves.len() as u64;
    }
    moves
        .into_iter()
        .map(|m| perft(&p.after(m), depth - 1))
        .sum()
}
