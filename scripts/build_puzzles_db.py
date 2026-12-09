"""Rebuild the bundled exercises offline. Requires Python 3 and Cargo.

The May 18 compositions and their continuations are from
https://github.com/koba-e964/shogi-mate-problems/tree/d58d61336dd82096856bc3ac0ba372e5cd722bc8/2022-05-18
The street-puzzle continuations are from the historical Gold puzzle at
https://shogi-gym.com/en/tsumeshogi/daido/ (45-ply line starting G*9f).
Other diagrams are original teaching positions or two-king endgame adaptations.
Rank tiers are editorial training estimates. Move counts are individual plies.
"""
from pathlib import Path
import sqlite3
import subprocess
import tempfile

PATTERNS = ["Head Gold","Side Gold","Rear Gold","Shoulder Gold","Waist Gold","One-Square Dragon","Rear Dragon","One-Square Horse","Side Silver","Head Silver","Split Silver","Hanging Knight","Forking Knight","Bottom Knight","Pawn Mate","Promoted Pawn Mate","Bishop Drop","Rook Drop","Lance Drop","Discovered Check","Double Check","Decoy Sacrifice","Pin Mate","Edge Mate","Promoted Minor Mate","Uncategorized"]
RANKS = [f"{n}-Kyu" for n in range(9, 0, -1)] + [f"{n}-Dan" for n in range(1, 10)]

ROOT = Path(__file__).resolve().parents[1]
FIVE = ("3g1ks2/6g2/4S4/7B1/9/9/9/9/9 b G2rbg2s4n4l18p 1",
        "G*5a 6a5a 2d5a+ 4a5a G*5b")
NINE = ("5kgnl/9/4+B1pp1/8p/9/9/9/9/9 b 2S2rb3g2s3n3l15p 1",
        "S*5b 4a3b 5b4c 3b2b 5c3a 2b1b S*1c 2a1c G*2b")
STREET = ("1n1l5/SS7/1p7/p1pP5/k2p5/9/+Bl7/9/1L7 b G2rb3g2s3nl13p 1",
          "G*9f 9e8d 8i8g R*8f 9f8e 8f8e 8g8e 8d8e R*8f 8e7e 8f5f 7e8d "
          "L*8i B*8e 8i8e 8d8e 9g8f 8e8d B*5a G*7c 5a7c 8a7c 8b7c 8d7c "
          "5f5c+ R*6c 6d6c+ 6a6c 9b8c+ 7c8c R*8a G*8b 5c6c L*7c L*8e P*8d "
          "N*7e 8c9b G*9a 9b9c 8a8b+ 9c8b P*8c 8b7a G*6b")

# Each prefix is replayed before storing the independent exercise.
EXERCISES = [
    (("4k4/9/4P4/9/9/9/9/9/K8 b G 1", "G*5b"), 0, "Mate", "Atama-kin", "9k"),
    (("9/8k/6Bpp/9/9/9/9/9/K8 b G 1", "G*2b"), 0, "Mate", "Hara-kin", "8k"),
    (("8k/6G2/6+R2/9/9/9/9/9/K8 b - 1", "3c1c"), 0, "Mate", "Ikken-ryu", "7k"),
    (FIVE, 4, "Mate", "Atama-kin", "6k"),
    (NINE, 6, "Mate", "Sacrifice", "5k"),
    (FIVE, 2, "Mate", "Sacrifice", "4k"),
    (FIVE, 0, "Mate", "Sacrifice", "3k"),
    (NINE, 4, "Mate", "Castle Break", "2d"),
    ((FIVE[0].replace("/9 b", "/K8 b"), FIVE[1]), 0, "Endgame", "Sacrifice", "1k"),
    (NINE, 2, "Mate", "Castle Break", "3d"),
    (STREET, 42, "Daido", "Sacrifice", "2k"),
    (NINE, 0, "Mate", "Castle Break", "5d"),
    ((NINE[0].replace("/9 b", "/K8 b"), NINE[1]), 0, "Endgame", "Castle Break", "4d"),
    (STREET, 40, "Daido", "Sacrifice", "1d"),
]


def reflected(sfen, moves):
    import re
    board, *rest = sfen.split()
    board = "/".join("".join(reversed(re.findall(r"\+?[A-Za-z]|[1-9]", rank)))
                     for rank in board.split("/"))
    return " ".join([board, *rest]), re.sub(r"[1-9]", lambda m: str(10 - int(m[0])), moves)


def catalog():
    entries = []
    for seq, skip, category, _, rank in EXERCISES:
        tag = "Decoy Sacrifice" if seq == FIVE and skip == 0 else "Uncategorized"
        tier = f"{rank[:-1]}-{'Kyu' if rank.endswith('k') else 'Dan'}"
        entries.append((seq, skip, category, tag, tier))
        entries.append((reflected(*seq), skip, category, tag, tier))
        if category != "Endgame" and seq[0].split()[0].endswith("/9"):
            for file in range(9):
                rank_board = (str(file) if file else "") + "K" + (str(8-file) if file < 8 else "")
                variant = (seq[0].replace("/9 b ", f"/{rank_board} b "), seq[1])
                entries.append((variant, skip, category, tag, tier))

    generated = subprocess.run(
        ["cargo", "run", "--offline", "--quiet", "--release", "-p", "shogi-core-engine",
         "--example", "generate_mates"], cwd=ROOT, text=True, capture_output=True, check=True)
    print(generated.stderr.strip())
    for i, line in enumerate(generated.stdout.splitlines()):
        sfen, move, tag = line.split("\t")
        entries.append(((sfen, move), 0, "Mate", PATTERNS[int(tag)], RANKS[i % len(RANKS)]))
    return entries


def build():
    exercises = catalog()
    payload = "".join(f"{sfen}\t{skip}\t{line}\n" for (sfen, line), skip, *_ in exercises)
    proof = subprocess.run(
        ["cargo", "run", "--offline", "--quiet", "--release", "-p", "shogi-core-engine",
         "--example", "validate_puzzles"], cwd=ROOT, input=payload, text=True,
        stdout=subprocess.PIPE, check=True,
    )
    rows = []
    for output, (_, _, category, pattern, rank) in zip(
            proof.stdout.splitlines(), exercises, strict=True):
        if not output:
            continue
        sfen, solution = output.split("\t")
        rows.append((sfen, solution, len(solution.split()), category, pattern, rank))

    # IDs follow canonical diagrams across rebuilds and catalog reordering.
    import hashlib
    unique = {}
    for row in rows:
        unique.setdefault(row[0], row)
    rows = list(unique.values())
    missing = set(PATTERNS) - {r[4] for r in rows}
    if missing:
        raise ValueError(f"Missing verified patterns: {sorted(missing)}")

    target = ROOT / "assets" / "shogi_puzzles.db"
    with tempfile.TemporaryDirectory(dir=target.parent) as temp:
        staged = Path(temp) / target.name
        connection = sqlite3.connect(staged)
        try:
            with connection:
                connection.execute("""CREATE TABLE puzzles (
                    id INTEGER PRIMARY KEY, sfen TEXT NOT NULL UNIQUE,
                    solution_usi TEXT NOT NULL, move_count INTEGER NOT NULL,
                    category TEXT NOT NULL, pattern_tag TEXT NOT NULL, rank_tier TEXT NOT NULL)""")
                connection.executemany("INSERT INTO puzzles VALUES(?,?,?,?,?,?,?)", [
                    (int.from_bytes(hashlib.sha256(row[0].encode()).digest()[:7], "big"), *row)
                    for row in rows])
                connection.execute("CREATE INDEX puzzle_filter ON puzzles(category, move_count, pattern_tag)")
            if connection.execute("PRAGMA integrity_check").fetchone() != ("ok",):
                raise ValueError("Database integrity check failed")
        finally:
            connection.close()
        staged.replace(target)
    print(f"Verified and stored {len(rows)} exercises")


if __name__ == "__main__":
    build()
