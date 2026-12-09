use shogi_core_engine::{Color, Move, PieceKind::*, Position};

fn pattern(before: &Position, after: &Position, action: Move, king: u8) -> Vec<usize> {
    let checkers: Vec<_> = (0..81)
        .filter(|&s| {
            after.piece_at(s).is_some_and(|(c, _)| c == Color::Sente)
                && after.attacks_from(s).0 & (1 << king) != 0
        })
        .collect();
    let dx = (action.to % 9).abs_diff(king % 9);
    let dy = action.to as i16 / 9 - king as i16 / 9;
    let kind = after.piece_at(action.to).unwrap().1;
    let mut tags = Vec::new();
    if checkers.len() > 1 {
        tags.push(20);
    }
    if checkers.iter().any(|&s| s != action.to) {
        tags.push(19);
    }
    if checkers.contains(&action.to) {
        match (kind, dx, dy) {
            (Gold, 0, 1) => tags.push(0),
            (Gold, 1, 0) => tags.push(1),
            (Gold, 0, -1) => tags.push(2),
            (Gold, 1, 1) => tags.push(3),
            (Dragon, 2, 0) | (Dragon, 0, 2 | -2) => tags.push(5),
            (Dragon, _, -8..=-1) => tags.push(6),
            (Horse, 2, 2 | -2) => tags.push(7),
            (Silver, 0, 1) => tags.push(9),
            (Silver, 1, 1 | -1) => tags.push(10),
            (Knight, _, _) => {
                if after.attacks_from(action.to).0
                    & after.occupied[Color::Gote as usize].0
                    & !(1 << king)
                    != 0
                {
                    tags.push(12);
                }
                if action.to / 9 == 8 {
                    tags.push(13);
                }
                tags.push(11);
            }
            (Pawn, _, _) => tags.push(14),
            (PromPawn, _, _) => tags.push(15),
            (Bishop, _, _) if action.from.is_none() => tags.push(16),
            (Rook, _, _) if action.from.is_none() => tags.push(17),
            (Lance, _, _) if action.from.is_none() => tags.push(18),
            (PromKnight | PromLance | PromSilver, _, _) => tags.push(24),
            _ => {}
        }
    }
    // A supporting general is essential if removing it leaves a legal defense.
    for s in 0..81 {
        let Some((color, piece)) = after.piece_at(s) else {
            continue;
        };
        if color == Color::Sente
            && s != action.to
            && (s % 9).abs_diff(king % 9) == 1
            && ((piece == Silver && s / 9 == king / 9) || (piece == Gold && s / 9 + 1 == king / 9))
        {
            let mut test = after.clone();
            test.occupied[color as usize].0 &= !(1 << s);
            test.pieces[piece as usize].0 &= !(1 << s);
            if test.legal_successors().next().is_some() {
                tags.push(if piece == Gold { 4 } else { 8 });
            }
        }
        if color == Color::Gote && piece != King && after.attacks_from(s).0 & (1 << action.to) != 0
        {
            let mut test = before.clone();
            test.occupied[color as usize].0 &= !(1 << s);
            test.pieces[piece as usize].0 &= !(1 << s);
            if test.in_check(color) {
                tags.push(22);
            }
        }
    }
    if matches!(king % 9, 0 | 8) || matches!(king / 9, 0 | 8) {
        tags.push(23);
    }
    tags
}

fn main() {
    let mut seed = 0x7132_3456u64;
    let mut random = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut counts = [0; 26];
    for _ in 0..280_000 {
        let king = random(7) * 9 + random(9);
        let mut board = [""; 81];
        board[king] = "k";
        for _ in 0..7 {
            let row = king / 9 + random(6);
            let col = king % 9 + random(7);
            if !(2..11).contains(&row) || !(3..12).contains(&col) {
                continue;
            }
            let s = (row - 2) * 9 + col - 3;
            if board[s].is_empty() {
                let choices = [
                    "G", "S", "P", "N", "L", "B", "R", "+P", "+L", "+N", "+S", "+B", "+R", "g",
                    "s", "p", "l", "n",
                ];
                board[s] = choices[random(choices.len())];
            }
        }
        // Keep unpromoted pieces on ranks from which they can move.
        if board.iter().enumerate().any(|(s, p)| match *p {
            "P" | "L" => s < 9,
            "N" => s < 18,
            "p" | "l" => s >= 72,
            "n" => s >= 63,
            _ => false,
        }) {
            continue;
        }
        if (0..9).any(|file| {
            ["P", "p"]
                .iter()
                .any(|p| (0..9).filter(|r| board[r * 9 + file] == *p).count() > 1)
        }) {
            continue;
        }
        let diagram = board
            .chunks(9)
            .map(|row| {
                let mut out = String::new();
                let mut blanks = 0;
                for &piece in row {
                    if piece.is_empty() {
                        blanks += 1;
                    } else {
                        if blanks != 0 {
                            out.push(char::from(b'0' + blanks));
                            blanks = 0;
                        }
                        out.push_str(piece);
                    }
                }
                if blanks != 0 {
                    out.push(char::from(b'0' + blanks));
                }
                out
            })
            .collect::<Vec<_>>()
            .join("/");
        let hand = ["G", "S", "N", "L", "B", "R", "-", "-"][random(8)];
        let sfen = format!("{diagram} b {hand} 1");
        let Ok(p) = Position::from_sfen(&sfen) else {
            continue;
        };
        if p.in_check(Color::Gote) {
            continue;
        }
        for (m, child) in p.legal_successors() {
            if !child.in_check(Color::Gote) || child.legal_successors().next().is_some() {
                continue;
            }
            let tags = pattern(&p, &child, m, king as u8);
            let tag = if tags.is_empty() {
                25
            } else {
                *tags.iter().min_by_key(|&&tag| counts[tag]).unwrap()
            };
            if counts[tag] >= 12 {
                continue;
            }
            counts[tag] += 1;
            println!("{sfen}\t{}\t{tag}", m.to_usi());
            break;
        }
        if counts.iter().enumerate().all(|(i, &n)| i == 21 || n >= 12) {
            break;
        }
    }
    eprintln!("Generated pattern counts: {counts:?}");
}
