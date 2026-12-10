"""Rebuild the offline catalog with the engine's exact-mate verifier.

The sampled positions are from Generated Tsume-Shogi v2 by Shinta Nakayama,
CC BY 4.0: https://huggingface.co/datasets/tokoroten-jp/generated-tsume-shogi/tree/v2
The fixed sample retains source IDs and original SFEN/USI; verified diagrams
are normalized and classified using the English Shogi Gym guides:
https://shogi-gym.com/en/tsumeshogi/

The included historical Gold street puzzle is documented at
https://shogi-gym.com/en/tsumeshogi/daido/. Endgame adaptations use positions
from https://github.com/koba-e964/shogi-mate-problems/tree/d58d61336dd82096856bc3ac0ba372e5cd722bc8/2022-05-18.
"""
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import os
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = Path(__file__).resolve().parent
MOTIFS = {int(n): motifs for n, motifs in json.loads(
    (SCRIPTS / "shogi_gym_patterns.json").read_text(encoding="utf8")
).items()}
UNCATEGORIZED = "Uncategorized"
FIVE = ("3g1ks2/6g2/4S4/7B1/9/9/9/9/9 b G2rbg2s4n4l18p 1",
        "G*5a 6a5a 2d5a+ 4a5a G*5b")
NINE = ("5kgnl/9/4+B1pp1/8p/9/9/9/9/9 b 2S2rb3g2s3n3l15p 1",
        "S*5b 4a3b 5b4c 3b2b 5c3a 2b1b S*1c 2a1c G*2b")
STREET = ("1n1l5/SS7/1p7/p1pP5/k2p5/9/+Bl7/9/1L7 b G2rb3g2s3nl13p 1",
          "G*9f 9e8d 8i8g R*8f 9f8e 8f8e 8g8e 8d8e R*8f 8e7e 8f5f 7e8d "
          "L*8i B*8e 8i8e 8d8e 9g8f 8e8d B*5a G*7c 5a7c 8a7c 8b7c 8d7c "
          "5f5c+ R*6c 6d6c+ 6a6c 9b8c+ 7c8c R*8a G*8b 5c6c L*7c L*8e P*8d "
          "N*7e 8c9b G*9a 9b9c 8a8b+ 9c8b P*8c 8b7a G*6b")


def reflected(sfen, moves):
    board, *rest = sfen.split()
    board = "/".join("".join(reversed(re.findall(r"\+?[A-Za-z]|[1-9]", rank)))
                     for rank in board.split("/"))
    return " ".join([board, *rest]), re.sub(r"[1-9]", lambda m: str(10 - int(m[0])), moves)



def candidates():
    for record in (SCRIPTS / "tsume_samples.tsv").read_text(encoding="utf8").splitlines():
        _, sfen, line = record.split("\t")
        yield sfen, 0, line, "Mate"
    for skip in (40, 42):
        for sfen, line in (STREET, reflected(*STREET)):
            yield sfen, skip, line, "Daido"
    for sfen, line in (FIVE, NINE):
        yield sfen.replace("/9 b", "/K8 b"), 0, line, "Endgame"


def verified_rows():
    exercises = list(candidates())
    subprocess.run(["cargo", "build", "--offline", "--quiet", "--release", "-p",
                    "shogi-core-engine", "--example", "validate_puzzles"], cwd=ROOT, check=True)
    metadata = subprocess.check_output(["cargo", "metadata", "--offline", "--no-deps",
                                        "--format-version=1"], cwd=ROOT, text=True)
    binary = Path(json.loads(metadata)["target_directory"]) / "release" / "examples" / (
        "validate_puzzles.exe" if os.name == "nt" else "validate_puzzles")

    def prove(batch):
        payload = "".join(f"{sfen}\t{skip}\t{line}\n" for sfen, skip, line, _ in batch)
        return subprocess.run([binary], input=payload, text=True, encoding="utf8",
                              capture_output=True, check=True).stdout.splitlines()

    batches = [exercises[start:start + 16] for start in range(0, len(exercises), 16)]
    with ThreadPoolExecutor(max_workers=min(6, os.cpu_count() or 1)) as workers:
        proofs = [line for batch in workers.map(prove, batches) for line in batch]
    eligible = []
    seen = set()
    for output, (_, _, _, category) in zip(proofs, exercises, strict=True):
        if not output:
            if category != "Mate":
                raise ValueError(f"Invalid {category} exercise")
            continue
        sfen, line, tags = output.split("\t")
        board, turn, hand, _ = sfen.split()
        diagram = (category, board, turn, hand)
        if diagram in seen:
            continue
        seen.add(diagram)
        plies = len(line.split())
        motifs = MOTIFS[plies] if category == "Mate" else {}
        options = {motifs[key] for key in tags.split(",") if key in motifs}
        eligible.append((sfen, line, plies, category, options))

    # Prefer rare supported tags where several distinct motifs occur in one line.
    occurrences = Counter((plies, tag) for _, _, plies, _, tags in eligible for tag in tags)
    for sfen, line, plies, category, tags in eligible:
        tag = min(tags, key=lambda tag: (occurrences[plies, tag], tag), default=UNCATEGORIZED)
        identifier = int.from_bytes(hashlib.sha256(sfen.encode()).digest()[:7], "big")
        yield identifier, sfen, line, plies, category, tag, ""


def build():
    rows = list(verified_rows())
    counts = Counter((category, plies, tag) for _, _, _, plies, category, tag, _ in rows)
    for plies in MOTIFS:
        if not counts["Mate", plies, UNCATEGORIZED] or not any(
            category == "Mate" and n == plies and tag != UNCATEGORIZED
            for category, n, tag in counts
        ):
            raise ValueError(f"Need classified and uncategorized mates for {plies} plies")

    target = ROOT / "assets" / "shogi_puzzles.db"
    with tempfile.TemporaryDirectory(dir=target.parent) as temp:
        staged = Path(temp) / target.name
        connection = sqlite3.connect(staged)
        try:
            with connection:
                connection.executescript("""CREATE TABLE puzzles (
                    id INTEGER PRIMARY KEY, sfen TEXT NOT NULL UNIQUE,
                    solution_usi TEXT NOT NULL, move_count INTEGER NOT NULL,
                    category TEXT NOT NULL, pattern_tag TEXT NOT NULL, rank_tier TEXT NOT NULL);
                    CREATE TABLE puzzle_patterns (
                    move_count INTEGER NOT NULL, tag TEXT NOT NULL, PRIMARY KEY(move_count, tag)
                    ) WITHOUT ROWID;
                    CREATE INDEX puzzle_filter ON puzzles(category, move_count, pattern_tag);""")
                connection.executemany("INSERT INTO puzzles VALUES(?,?,?,?,?,?,?)", rows)
                connection.executemany("INSERT INTO puzzle_patterns VALUES(?,?)", [
                    (plies, tag) for plies, tags in MOTIFS.items()
                    for tag in (*tags.values(), UNCATEGORIZED)
                ])
            if connection.execute("PRAGMA integrity_check").fetchone() != ("ok",):
                raise ValueError("Database integrity check failed")
        finally:
            connection.close()
        subprocess.run(["cargo", "run", "--offline", "--quiet", "--release", "-p", "shogi-core-engine", "--example", "classify_puzzles", "--", str(staged)], cwd=ROOT, check=True)
        staged.replace(target)
    with sqlite3.connect(target) as catalog:
        counts = {(category, plies, tag): count for category, plies, tag, count in catalog.execute(
            "SELECT category, move_count, pattern_tag, count(*) FROM puzzles GROUP BY 1,2,3")}
    for (category, plies, pattern), count in sorted(counts.items()):
        print(f"{category} | {plies} | {pattern} | {count}")
    print(f"Verified and stored {len(rows)} exercises")


if __name__ == "__main__":
    build()
