use rusqlite::{params, Connection, OpenFlags};
use std::{fs, path::Path};

const BUNDLED: &[u8] = include_bytes!("../../../assets/shogi_puzzles.db");
pub const RANKS: [&str; 18] = [
    "9-Kyu", "8-Kyu", "7-Kyu", "6-Kyu", "5-Kyu", "4-Kyu", "3-Kyu", "2-Kyu", "1-Kyu", "1-Dan",
    "2-Dan", "3-Dan", "4-Dan", "5-Dan", "6-Dan", "7-Dan", "8-Dan", "9-Dan",
];
pub const PATTERNS: [&str; 26] = [
    "Head Gold",
    "Side Gold",
    "Rear Gold",
    "Shoulder Gold",
    "Waist Gold",
    "One-Square Dragon",
    "Rear Dragon",
    "One-Square Horse",
    "Side Silver",
    "Head Silver",
    "Split Silver",
    "Hanging Knight",
    "Forking Knight",
    "Bottom Knight",
    "Pawn Mate",
    "Promoted Pawn Mate",
    "Bishop Drop",
    "Rook Drop",
    "Lance Drop",
    "Discovered Check",
    "Double Check",
    "Decoy Sacrifice",
    "Pin Mate",
    "Edge Mate",
    "Promoted Minor Mate",
    "Uncategorized",
];
pub const PATTERN_LABELS: [&str; 26] = PATTERNS;

#[derive(Clone)]
pub struct Puzzle {
    pub id: i64,
    pub sfen: String,
    pub line: Vec<String>,
    pub plies: usize,
    pub pattern: String,
}
pub struct Store {
    db: Connection,
    progress: Connection,
}
impl Store {
    pub fn open(dir: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        fs::create_dir_all(dir)?;
        let seed = dir.join("shogi_puzzles-v2.db");
        if !seed.exists() {
            let temp = dir.join(format!("puzzles-{}.tmp", std::process::id()));
            fs::write(&temp, BUNDLED)?;
            fs::rename(temp, &seed)?;
        }
        let db = Connection::open_with_flags(seed, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let progress = Connection::open(dir.join("progress.db"))?;
        progress.execute_batch(
            "CREATE TABLE IF NOT EXISTS records (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS puzzle_events (
                 puzzle_id INTEGER NOT NULL, mode INTEGER NOT NULL, pattern TEXT NOT NULL,
                 result TEXT NOT NULL CHECK(result IN ('win','loss','hint')),
                 day TEXT NOT NULL DEFAULT (date('now','localtime'))
             );
             CREATE INDEX IF NOT EXISTS puzzle_event_results ON puzzle_events(result, puzzle_id);
             CREATE VIEW IF NOT EXISTS puzzle_accuracy AS
                 SELECT 'All' AS mode, 'All' AS pattern, count(*) FILTER (WHERE result='win') AS solves,
                     avg(result='win') AS accuracy FROM puzzle_events WHERE result != 'hint' AND puzzle_id != 0
                 UNION ALL SELECT CAST(mode AS TEXT), 'All', count(*) FILTER (WHERE result='win'),
                     avg(result='win') FROM puzzle_events WHERE result != 'hint' GROUP BY mode
                 UNION ALL SELECT 'All', pattern, count(*) FILTER (WHERE result='win'),
                     avg(result='win') FROM puzzle_events WHERE result != 'hint' GROUP BY pattern;
             CREATE VIEW IF NOT EXISTS gym_metrics AS
                 SELECT count(*) FILTER (WHERE result='win' AND puzzle_id != 0 AND day=date('now','localtime')) AS today_solved,
                     count(*) FILTER (WHERE result='win' AND day=date('now','localtime')) AS today_wins,
                     count(*) FILTER (WHERE result='loss' AND day=date('now','localtime')) AS today_losses,
                     count(*) FILTER (WHERE result='win') AS total_wins,
                     count(*) FILTER (WHERE result='loss') AS total_losses,
                     (WITH RECURSIVE streak(day, n) AS (
                         SELECT CASE WHEN EXISTS (
                             SELECT 1 FROM puzzle_events
                             WHERE result='win' AND puzzle_id != 0 AND day=date('now','localtime')
                         ) THEN date('now','localtime') ELSE date('now','localtime','-1 day') END, 0
                         UNION ALL SELECT date(streak.day,'-1 day'), n+1 FROM streak
                         WHERE EXISTS(SELECT 1 FROM puzzle_events WHERE result='win' AND puzzle_id != 0 AND day=streak.day)
                     ) SELECT max(n) FROM streak) AS daily_streak
                 FROM puzzle_events;",
        )?;
        Ok(Self { db, progress })
    }
    pub fn puzzles(&self, tab: usize, index: usize) -> rusqlite::Result<Vec<Puzzle>> {
        let (clause, value) = match tab {
            0 => (
                "category = 'Mate' AND move_count = CAST(?1 AS INTEGER)",
                [1, 3, 5, 7, 9][index.min(4)].to_string(),
            ),
            1 => ("rank_tier = ?1", RANKS[index.min(17)].into()),
            2 => (
                "category = 'Mate' AND pattern_tag = ?1",
                PATTERNS[index.min(25)].into(),
            ),
            3 => ("category = ?1", "Daido".into()),
            4 => ("category = ?1", "Endgame".into()),
            _ => ("category != 'Endgame' AND ?1 = ''", String::new()),
        };
        let sql = format!("SELECT sfen, solution_usi, move_count, id, pattern_tag, category FROM puzzles WHERE {clause} ORDER BY random()");
        let mut stmt = self.db.prepare(&sql)?;
        let mut result = stmt
            .query_map([value], |row| {
                let line: String = row.get(1)?;
                let category: String = row.get(5)?;
                Ok(Puzzle {
                    sfen: row.get(0)?,
                    line: if category == "Endgame" {
                        vec![]
                    } else {
                        line.split_whitespace().map(str::to_owned).collect()
                    },
                    plies: row.get(2)?,
                    id: row.get(3)?,
                    pattern: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut solved = self
            .progress
            .prepare("SELECT DISTINCT puzzle_id FROM puzzle_events WHERE result='win'")?;
        let solved = solved
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<std::collections::HashSet<_>>>()?;
        result.sort_by_key(|p| solved.contains(&p.id));
        Ok(result)
    }
    pub fn record(
        &self,
        puzzle: Option<&Puzzle>,
        result: &str,
        change: i32,
    ) -> rusqlite::Result<()> {
        let tx = self.progress.unchecked_transaction()?;
        let (id, mode, pattern) = puzzle.map_or((0, 0, "Uncategorized"), |p| {
            (p.id, p.plies, p.pattern.as_str())
        });
        let prior: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM puzzle_events WHERE puzzle_id=?1)",
            [id],
            |r| r.get(0),
        )?;
        let change = if change > 0 && prior { 0 } else { change };
        tx.execute(
            "INSERT INTO puzzle_events(puzzle_id,mode,pattern,result) VALUES (?1,?2,?3,?4)",
            params![id, mode, pattern, result],
        )?;
        if change != 0 {
            let mut rank = self.get("rank_tier").clamp(0, 17);
            let mut progress = self.get("rank_progress") + change;
            if progress >= 100 && rank < 17 {
                rank += 1;
                progress = 50;
            } else if progress <= 0 && change < 0 && rank > 0 {
                rank -= 1;
                progress = 50;
            }
            self.save("rank_tier", rank)?;
            self.save("rank_progress", progress.clamp(0, 100))?;
        }
        tx.commit()
    }

    pub fn dashboard(&self) -> [i32; 6] {
        self.progress.query_row(
            "SELECT today_solved, daily_streak, today_wins, today_losses, total_wins, total_losses FROM gym_metrics",
            [],
            |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?]),
        ).unwrap_or_default()
    }

    pub fn mode_accuracy(&self, plies: i32, pattern: Option<&str>) -> (i32, Option<i32>) {
        self.progress.query_row(
            "SELECT count(*) FILTER (WHERE result='win'), CAST(round(100 * avg(result='win')) AS INTEGER)
             FROM puzzle_events WHERE puzzle_id != 0 AND result != 'hint' AND mode = ?1
             AND (?2 IS NULL OR pattern = ?2)",
            params![plies, pattern],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap_or_default()
    }

    pub fn get(&self, key: &str) -> i32 {
        self.progress
            .query_row("SELECT value FROM records WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .unwrap_or(0)
    }
    pub fn save(&self, key: &str, value: i32) -> rusqlite::Result<()> {
        self.progress.execute("INSERT INTO records VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key,value])?;
        Ok(())
    }
}
