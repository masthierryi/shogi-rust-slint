use crate::Bitboard;
use PieceKind::*;

/// Squares run from 9a (0) through 1i (80), in SFEN order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Sente,
    Gote,
}
impl Color {
    pub fn opposite(self) -> Self {
        match self {
            Self::Sente => Self::Gote,
            Self::Gote => Self::Sente,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceKind {
    Pawn,
    Lance,
    Knight,
    Silver,
    Gold,
    Bishop,
    Rook,
    King,
    PromPawn,
    PromLance,
    PromKnight,
    PromSilver,
    Horse,
    Dragon,
}
pub(crate) const KINDS: [PieceKind; 14] = [
    Pawn, Lance, Knight, Silver, Gold, Bishop, Rook, King, PromPawn, PromLance, PromKnight,
    PromSilver, Horse, Dragon,
];
impl PieceKind {
    pub(crate) fn base(self) -> Self {
        match self {
            PromPawn => Pawn,
            PromLance => Lance,
            PromKnight => Knight,
            PromSilver => Silver,
            Horse => Bishop,
            Dragon => Rook,
            k => k,
        }
    }
    pub(crate) fn promoted(self) -> Option<Self> {
        Some(match self {
            Pawn => PromPawn,
            Lance => PromLance,
            Knight => PromKnight,
            Silver => PromSilver,
            Bishop => Horse,
            Rook => Dragon,
            _ => return None,
        })
    }
    fn symbol(self) -> char {
        b"PLNSGBRK"[self.base() as usize] as char
    }
    fn parse(c: u8) -> Option<Self> {
        b"PLNSGBRK"
            .iter()
            .position(|v| *v == c.to_ascii_uppercase())
            .map(|i| KINDS[i])
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub from: Option<u8>,
    pub to: u8,
    pub piece: PieceKind,
    pub promote: bool,
}
fn square(s: &[u8]) -> Option<u8> {
    match s {
        [f @ b'1'..=b'9', r @ b'a'..=b'i'] => Some((r - b'a') * 9 + b'9' - f),
        _ => None,
    }
}
fn coord(s: u8) -> String {
    format!("{}{}", (b'9' - s % 9) as char, (b'a' + s / 9) as char)
}
impl Move {
    pub fn to_usi(self) -> String {
        let head = self
            .from
            .map(coord)
            .unwrap_or_else(|| format!("{}*", self.piece.symbol()));
        format!(
            "{head}{}{}",
            coord(self.to),
            if self.promote { "+" } else { "" }
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repetition {
    Draw,
    PerpetualCheckLoss(Color),
}
#[derive(Clone, Debug)]
pub struct Position {
    pub pieces: [Bitboard; 14],
    pub occupied: [Bitboard; 2],
    pub hands: [[u8; 7]; 2],
    pub side_to_move: Color,
    pub zobrist_hash: u64,
    number: u32,
    history: Vec<(u64, bool)>,
}
pub(crate) fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
impl Default for Position {
    fn default() -> Self {
        Self::from_sfen("lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1").unwrap()
    }
}
impl Position {
    pub fn piece_at(&self, s: u8) -> Option<(Color, PieceKind)> {
        if s >= 81 {
            return None;
        }
        let bit = 1u128 << s;
        let side = if self.occupied[0].0 & bit != 0 {
            Color::Sente
        } else if self.occupied[1].0 & bit != 0 {
            Color::Gote
        } else {
            return None;
        };
        KINDS
            .iter()
            .copied()
            .find(|k| self.pieces[*k as usize].0 & bit != 0)
            .map(|k| (side, k))
    }
    fn toggle(&mut self, c: Color, k: PieceKind, s: u8) {
        let b = 1u128 << s;
        self.pieces[k as usize].0 ^= b;
        self.occupied[c as usize].0 ^= b;
        self.zobrist_hash ^= mix(1 + (c as u64 * 14 + k as u64) * 81 + s as u64);
    }
    fn hand_key(c: Color, k: usize, n: u8) -> u64 {
        mix(3000 + ((c as usize * 7 + k) * 256 + n as usize) as u64)
    }
    fn set_hand(&mut self, c: Color, k: usize, n: u8) {
        let v = &mut self.hands[c as usize][k];
        if *v > 0 {
            self.zobrist_hash ^= Self::hand_key(c, k, *v)
        }
        *v = n;
        if n > 0 {
            self.zobrist_hash ^= Self::hand_key(c, k, n)
        }
    }
    pub fn from_sfen(s: &str) -> Result<Self, String> {
        let fields: Vec<_> = s.split_whitespace().collect();
        let [board, turn, hand, number] = fields.as_slice() else {
            return Err("Expected four SFEN fields".into());
        };
        let side = match *turn {
            "b" => Color::Sente,
            "w" => Color::Gote,
            _ => return Err("Invalid side".into()),
        };
        let mut p = Self {
            pieces: [Bitboard(0); 14],
            occupied: [Bitboard(0); 2],
            hands: [[0; 7]; 2],
            side_to_move: side,
            zobrist_hash: if side == Color::Gote { mix(0) } else { 0 },
            number: number.parse().map_err(|_| "Invalid move number")?,
            history: vec![],
        };
        if p.number == 0 || board.split('/').count() != 9 {
            return Err("Invalid board or move number".into());
        }
        let mut inventory = [0u16; 8];
        for (row, line) in board.split('/').enumerate() {
            let mut col = 0;
            let mut chars = line.bytes();
            while let Some(mut c) = chars.next() {
                if (b'1'..=b'9').contains(&c) {
                    col += (c - b'0') as usize;
                    continue;
                }
                let promoted = c == b'+';
                if promoted {
                    c = chars.next().ok_or("Missing promoted piece")?
                }
                let mut k = PieceKind::parse(c).ok_or("Invalid board piece")?;
                inventory[k as usize] += 1;
                if promoted {
                    k = k.promoted().ok_or("Invalid promotion")?
                }
                if col >= 9 {
                    return Err("Rank overflow".into());
                }
                let color = if c.is_ascii_uppercase() {
                    Color::Sente
                } else {
                    Color::Gote
                };
                if k == King && p.pieces[King as usize].0 & p.occupied[color as usize].0 != 0 {
                    return Err("Duplicate king".into());
                }
                p.toggle(color, k, (row * 9 + col) as u8);
                col += 1;
            }
            if col != 9 {
                return Err("Invalid rank width".into());
            }
        }
        if *hand != "-" {
            let mut count = None::<u8>;
            for c in hand.bytes() {
                if c.is_ascii_digit() {
                    if count.is_none() && c == b'0' {
                        return Err("Invalid hand count".into());
                    }
                    count = Some(
                        count
                            .unwrap_or(0)
                            .checked_mul(10)
                            .and_then(|n| n.checked_add(c - b'0'))
                            .ok_or("Hand overflow")?,
                    );
                    continue;
                }
                let k = PieceKind::parse(c)
                    .filter(|k| *k != King)
                    .ok_or("Invalid hand piece")? as usize;
                let color = if c.is_ascii_uppercase() {
                    Color::Sente
                } else {
                    Color::Gote
                };
                if p.hands[color as usize][k] != 0 {
                    return Err("Duplicate hand piece".into());
                }
                let n = count.take().unwrap_or(1);
                inventory[k] += n as u16;
                p.set_hand(color, k, n)
            }
            if count.is_some() {
                return Err("Missing hand piece".into());
            }
        }
        if inventory
            .iter()
            .zip([18, 4, 4, 4, 4, 2, 2, 2])
            .any(|(n, max)| *n > max)
        {
            return Err("Too many pieces".into());
        }
        p.history.push((p.zobrist_hash, false));
        Ok(p)
    }
    pub fn to_sfen(&self) -> String {
        let mut b = String::new();
        for row in 0..9 {
            if row > 0 {
                b.push('/')
            }
            let mut empty = 0;
            for col in 0..9 {
                if let Some((c, k)) = self.piece_at(row * 9 + col) {
                    if empty > 0 {
                        b.push((b'0' + empty) as char);
                        empty = 0
                    }
                    if k != k.base() {
                        b.push('+')
                    }
                    let ch = k.symbol();
                    b.push(if c == Color::Gote {
                        ch.to_ascii_lowercase()
                    } else {
                        ch
                    })
                } else {
                    empty += 1
                }
            }
            if empty > 0 {
                b.push((b'0' + empty) as char)
            }
        }
        let mut h = String::new();
        for c in [Color::Sente, Color::Gote] {
            for k in [Rook, Bishop, Gold, Silver, Knight, Lance, Pawn] {
                let n = self.hands[c as usize][k as usize];
                if n == 0 {
                    continue;
                }
                if n > 1 {
                    h.push_str(&n.to_string())
                }
                let ch = k.symbol();
                h.push(if c == Color::Gote {
                    ch.to_ascii_lowercase()
                } else {
                    ch
                })
            }
        }
        if h.is_empty() {
            h.push('-')
        }
        format!(
            "{b} {} {h} {}",
            if self.side_to_move == Color::Sente {
                "b"
            } else {
                "w"
            },
            self.number
        )
    }
    /// Resolves a USI move against the current legal move list.
    pub fn parse_usi(&self, s: &str) -> Result<Move, String> {
        let bytes = s.as_bytes();
        let m = match bytes {
            [p, b'*', f, r] if p.is_ascii_uppercase() => Move {
                from: None,
                to: square(&[*f, *r]).ok_or("Invalid target")?,
                piece: PieceKind::parse(*p).ok_or("Invalid drop")?,
                promote: false,
            },
            [_, _, _, _] | [_, _, _, _, b'+'] => {
                let from = square(&bytes[..2]).ok_or("Invalid source")?;
                Move {
                    from: Some(from),
                    to: square(&bytes[2..4]).ok_or("Invalid target")?,
                    piece: self.piece_at(from).ok_or("Empty source")?.1,
                    promote: bytes.len() == 5,
                }
            }
            _ => return Err("Invalid USI syntax".into()),
        };
        self.legal_moves()
            .contains(&m)
            .then_some(m)
            .ok_or_else(|| "Illegal move".into())
    }
    pub fn play(&mut self, m: Move) -> Result<(), String> {
        if !self.legal_moves().contains(&m) {
            return Err("Illegal move".into());
        }
        *self = self.after(m);
        Ok(())
    }
    pub(crate) fn after(&self, m: Move) -> Self {
        let mut p = self.clone();
        let c = p.side_to_move;
        let hand = p.hands[c as usize];
        if let Some(s) = m.from {
            p.toggle(c, m.piece, s);
            if let Some((enemy, k)) = p.piece_at(m.to) {
                let base = k.base() as usize;
                p.toggle(enemy, k, m.to);
                p.set_hand(c, base, hand[base] + 1)
            }
        } else {
            let k = m.piece as usize;
            p.set_hand(c, k, hand[k] - 1)
        }
        p.toggle(
            c,
            if m.promote {
                m.piece.promoted().unwrap()
            } else {
                m.piece
            },
            m.to,
        );
        p.number = p.number.saturating_add(1);
        p.side_to_move = c.opposite();
        p.zobrist_hash ^= mix(0);
        p.history.push((p.zobrist_hash, p.in_check(p.side_to_move)));
        p
    }
    pub fn repetition(&self) -> Option<Repetition> {
        let start = self
            .history
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, e)| e.0 == self.zobrist_hash)
            .nth(3)?
            .0;
        let end = self.history.len() - 1;
        for side in [self.side_to_move, self.side_to_move.opposite()] {
            let offset = if side == self.side_to_move { 1 } else { 2 };
            if (start + offset..=end).step_by(2).all(|i| self.history[i].1) {
                return Some(Repetition::PerpetualCheckLoss(side));
            }
        }
        Some(Repetition::Draw)
    }
    pub(crate) fn history_key(&self, horizon: u8, ply: i32) -> u64 {
        // A position needs at least four plies to recur. With no previous
        // duplicates, three new occurrences require at least nine more plies.
        // Keeping the ply in this key preserves root-relative mate distances.
        if horizon < 9
            && self
                .history
                .iter()
                .enumerate()
                .all(|(i, entry)| self.history[..i].iter().all(|earlier| earlier.0 != entry.0))
        {
            return mix(ply as u64);
        }
        self.history.iter().fold(0u64, |key, (hash, check)| {
            key.rotate_left(9) ^ mix(hash.wrapping_add(*check as u64))
        })
    }
}
