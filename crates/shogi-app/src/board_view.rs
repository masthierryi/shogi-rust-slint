use crate::{BoardCell, InHand, PieceFace};
use shogi_core_engine::{Color, Move, PieceKind, Position};
use slint::{ModelRc, VecModel};
use std::rc::Rc;

pub const HAND: [PieceKind; 7] = [
    PieceKind::Pawn,
    PieceKind::Lance,
    PieceKind::Knight,
    PieceKind::Silver,
    PieceKind::Gold,
    PieceKind::Bishop,
    PieceKind::Rook,
];
const PIECES: [(&str, &str, &str, &str, &str, &str, u8, i32); 14] = [
    ("Pawn", "歩", "歩", "兵", "P", "Fu", 0b00000001, 0),
    ("Lance", "香", "香", "車", "L", "Kyo", 0b00000001, 1),
    ("Knight", "桂", "桂", "馬", "N", "Kei", 0b10000010, 2),
    ("Silver", "銀", "銀", "将", "S", "Gin", 0b10101011, 3),
    ("Gold", "金", "金", "将", "G", "Kin", 0b11010111, 4),
    ("Bishop", "角", "角", "行", "B", "Kaku", 0b10101010, 5),
    ("Rook", "飛", "飛", "車", "R", "Hi", 0b01010101, 6),
    ("King", "玉", "玉", "将", "K", "Gyoku", 0b11111111, 7),
    (
        "Promoted Pawn",
        "と",
        "と",
        "金",
        "+P",
        "Tokin",
        0b11010111,
        0,
    ),
    (
        "Promoted Lance",
        "杏",
        "成",
        "香",
        "+L",
        "Nari-kyo",
        0b11010111,
        1,
    ),
    (
        "Promoted Knight",
        "圭",
        "成",
        "桂",
        "+N",
        "Nari-kei",
        0b11010111,
        2,
    ),
    (
        "Promoted Silver",
        "全",
        "成",
        "銀",
        "+S",
        "Nari-gin",
        0b11010111,
        3,
    ),
    ("Horse", "馬", "龍", "馬", "+B", "Uma", 0b11111111, 5),
    ("Dragon", "龍", "龍", "王", "+R", "Ryu", 0b11111111, 6),
];
pub fn name(c: Color) -> &'static str {
    if c == Color::Sente {
        "Sente"
    } else {
        "Gote"
    }
}
pub fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(rows)))
}
fn face(piece: PieceKind, c: Color, reversed: bool) -> PieceFace {
    let (_, single, upper, lower, letter, _, directions, animal) = PIECES[piece as usize];
    let upper = if piece == PieceKind::King && c == Color::Gote {
        "王"
    } else {
        upper
    };
    PieceFace {
        kind: animal,
        glyph_index: if piece == PieceKind::King && c == Color::Sente {
            14
        } else {
            piece as i32
        },
        single: single.into(),
        upper: upper.into(),
        lower: lower.into(),
        letter: letter.into(),
        directions: model((0..8).map(|i| directions & (1 << i) != 0).collect()),
        promoted: piece as usize >= 8,
        reversed,
    }
}
pub fn cells(
    p: &Position,
    flipped: bool,
    source: Option<u8>,
    moves: &[Move],
) -> ModelRc<BoardCell> {
    let rows = (0..81)
        .map(|i| {
            let s = if flipped { 80 - i } else { i };
            let piece = p.piece_at(s);
            let notation = format!("{}{}", 9 - s % 9, s / 9 + 1);
            let description = piece.map_or_else(
                || format!("{notation}, empty"),
                |(c, k)| format!("{notation}, {} {}", name(c), PIECES[k as usize].0),
            );
            BoardCell {
                square: i32::from(s),
                face: piece.map_or_else(
                    || PieceFace {
                        kind: -1,
                        glyph_index: -1,
                        ..Default::default()
                    },
                    |(c, k)| face(k, c, (c == Color::Gote) ^ flipped),
                ),
                marker: if moves.iter().any(|m| m.to == s) {
                    if piece.is_some() {
                        2
                    } else {
                        1
                    }
                } else {
                    0
                },
                selected: source == Some(s),
                description: description.into(),
            }
        })
        .collect();
    model(rows)
}
pub fn hand(
    p: &Position,
    c: Color,
    reversed: bool,
    selected: Option<PieceKind>,
) -> ModelRc<InHand> {
    model(
        HAND.iter()
            .enumerate()
            .filter_map(|(i, &k)| {
                let count = p.hands[c as usize][i];
                (count > 0).then(|| InHand {
                    kind: i as i32,
                    face: face(k, c, reversed),
                    count: i32::from(count),
                    selected: selected == Some(k),
                    description: format!("{} {} in hand", count, PIECES[k as usize].0).into(),
                })
            })
            .collect(),
    )
}
pub fn demo(kind: usize, promote: bool) -> (Position, String) {
    let i = if promote {
        [8, 9, 10, 11, 4, 12, 13, 7][kind.min(7)]
    } else {
        kind.min(7)
    };
    let (name, _, _, _, _, romaji, _, _) = PIECES[i];
    let piece = [
        "P", "L", "N", "S", "G", "B", "R", "K", "+P", "+L", "+N", "+S", "+B", "+R",
    ][i];
    let p = Position::from_sfen(&format!("k8/9/9/9/4{piece}4/3p1p3/9/9/9 b - 1"))
        .expect("tutorial diagram");
    (p, format!("{name} ({romaji})"))
}
