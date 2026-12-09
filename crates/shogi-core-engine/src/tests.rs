use super::*;
fn position(s: &str) -> Position {
    Position::from_sfen(s).unwrap()
}
fn play(p: &mut Position, s: &str) {
    let m = p.parse_usi(s).unwrap();
    assert_eq!(m.to_usi(), s);
    p.play(m).unwrap();
    assert_eq!(position(&p.to_sfen()).zobrist_hash, p.zobrist_hash)
}
#[test]
fn bitboard_edges() {
    let mut b = Bitboard((1 << 100) | 1 | (1 << 40) | (1 << 80));
    for s in [0, 40, 80] {
        assert_eq!(b.pop_lsb(), Some(s))
    }
    assert_eq!(b.pop_lsb(), None);
    assert!(b.is_empty())
}
#[test]
fn opening_perft() {
    let p = Position::default();
    for (d, n) in [(0, 1), (1, 30), (2, 900), (3, 25470)] {
        assert_eq!(movegen::perft(&p, d), n)
    }
}
#[test]
fn notation_and_hash() {
    let s = "4k4/1+r7/9/9/4+p4/9/9/7+B1/4K4 w R2P3p 143";
    let p = position(s);
    assert_eq!(p.to_sfen(), s);
    let hash = p.zobrist_hash;
    assert_ne!(hash, position(&s.replace(" w ", " b ")).zobrist_hash);
    assert_ne!(hash, position(&s.replace("2P", "P")).zobrist_hash);
    assert_eq!(hash, position(&s.replace("143", "1")).zobrist_hash);
    for s in [
        "",
        "9/9/9/9/9/9/9/9/9 w 256p 1",
        "4+k4/9/9/9/9/9/9/9/9 b - 1",
    ] {
        assert!(Position::from_sfen(s).is_err())
    }
}
#[test]
fn drops_and_promoted_pawns() {
    let p = position("4k4/9/9/9/4P+p3/3+P5/9/9/4K4 b NLP 1");
    for s in ["P*5g", "P*2a", "L*2a", "N*2b", "N*2a", "p*2c", "G*2c"] {
        assert!(p.parse_usi(s).is_err(), "{s}")
    }
    for s in ["P*6g", "P*4g", "N*2c", "L*2b"] {
        assert!(p.parse_usi(s).is_ok(), "{s}")
    }
}
#[test]
fn pawn_drop_mate_and_escape() {
    let p = position("3lkl3/3p1p3/4G4/9/9/9/9/9/K8 b P 1");
    assert!(p.parse_usi("P*5b").is_err());
    let p = position("4kl3/3p1p3/4G4/9/9/9/9/9/K8 b P 1");
    assert!(p.parse_usi("P*5b").is_ok())
}
#[test]
fn promotions() {
    let p = position("k8/2PL5/6N2/1S7/9/9/9/9/K8 b - 1");
    for s in ["7b7a", "6b6a", "3c2a", "3c4a"] {
        assert!(p.parse_usi(s).is_err());
        assert!(p.parse_usi(&format!("{s}+")).is_ok())
    }
    assert!(p.parse_usi("8d8c").is_ok());
    assert!(p.parse_usi("8d8c+").is_ok());
    let p = position("k8/9/9/9/9/9/5n3/9/K8 w - 1");
    assert!(p.parse_usi("4g3i").is_err());
    assert!(p.parse_usi("4g3i+").is_ok())
}
#[test]
fn captures_demote_and_drops_block_check() {
    let mut p = position("4k4/9/9/9/4+p4/4R4/9/9/4K4 b - 1");
    play(&mut p, "5f5e");
    assert_eq!(p.hands[0][0], 1);
    let p = position("k3r4/9/9/9/9/9/9/9/4K4 b G 1");
    assert!(p.in_check(Color::Sente));
    assert!(p.parse_usi("G*5h").is_ok());
    assert!(p.parse_usi("G*4h").is_err())
}
#[test]
fn repetition_and_perpetual_check() {
    for (s, cycle, result) in [
        (
            "k8/9/9/9/9/9/9/9/8K b - 1",
            ["1i2i", "9a8a", "2i1i", "8a9a"],
            Repetition::Draw,
        ),
        (
            "4k4/5R3/9/9/9/9/9/9/K8 b - 1",
            ["4b5b", "5a4a", "5b4b", "4a5a"],
            Repetition::PerpetualCheckLoss(Color::Sente),
        ),
    ] {
        let mut p = position(s);
        for _ in 0..3 {
            assert_eq!(p.repetition(), None);
            for m in cycle {
                play(&mut p, m)
            }
        }
        assert_eq!(p.repetition(), Some(result));
        assert!(best_move(&p, 9).is_none())
    }
}
#[test]
fn all_nine_levels_return_legal_moves() {
    let p = Position::default();
    let moves = p.legal_moves();
    for level in 1..=9 {
        assert!(moves.contains(&best_move(&p, level).unwrap()))
    }
}

#[test]
fn knight_cannot_land_unpromoted_on_penultimate_rank() {
    let p = position("k8/9/9/4N4/9/9/9/9/K8 b - 1");
    assert!(p.parse_usi("5d4b").is_err());
    assert!(p.parse_usi("5d4b+").is_ok());
}

#[test]
fn strongest_level_finds_head_gold_mate() {
    let p = position("4k4/9/4P4/9/9/9/9/9/K8 b G 1");
    let child = p.after(best_move(&p, 9).unwrap());
    assert!(child.in_check(child.side_to_move));
    assert!(child.legal_moves().is_empty());
}
