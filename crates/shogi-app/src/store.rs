use rusqlite::{params, Connection, OpenFlags};
use std::{fs, path::Path};

const BUNDLED: &[u8] = include_bytes!("../../../assets/shogi_puzzles.db");
pub const MOVE_COUNTS: [usize; 5] = [1, 3, 5, 7, 9];
pub fn pattern_display_name(tag: &str) -> String {
    let named = match tag {
        "Head gold" => "Head Gold (Atama-kin)",
        "Side gold" => "Belly Gold (Hara-kin)",
        "Rear gold" => "Tail Gold (Shiri-kin)",
        "Shoulder gold" => "Shoulder Gold (Kata-kin)",
        "Hip gold" => "Waist Gold (Koshi-kin)",
        "Head silver" => "Head Silver (Atama-gin)",
        "Side silver" => "Belly Silver (Hara-gin)",
        "Forking silver" => "Splitting Silver (Waru-gin)",
        "One-space dragon" => "One-Square Dragon (Ikken-ryu)",
        "Rear dragon" => "Rear Dragon (Okuri-ryu)",
        "One-space horse" => "One-Square Horse (Ikken-uma)",
        "Hanging knight" => "Hanging Knight (Tsurushi-kei)",
        "Forking knight" => "Loincloth Knight (Fundoshi-kei)",
        "Bottom knight" => "Bottom Knight (Soko-kei)",
        "Bishop drop" => "Bishop Drop (Kaku-uchi)",
        "Rook drop" => "Rook Drop (Hi-uchi)",
        "Lance drop" => "Lance Drop (Kyo-uchi)",
        "Discovered check" => "Discovered Check (Aki-ote)",
        "Double check" => "Double Check (Ryo-ote)",
        "Sacrifice decoy" => "Sacrifice Decoy (Sute-goma)",
        "Pin mate" => "Pin Mate (Shibari)",
        "Edge mate" => "Edge Mate (Hashi-zume)",
        "Promoted minor mate" => "Promoted Minor Mate (Nari-goma)",
        _ => return tag.to_owned(),
    };
    named.to_owned()
}
pub const CHALLENGE_TAB: usize = 8;
pub const LONG_MATE_TAB: usize = 9;
// Shogi Gym's public tsume-rate.js, December 2026.
const BANDS: [i32; 28] = [
    0, 60, 120, 180, 240, 300, 360, 420, 480, 540, 600, 660, 730, 810, 900, 1000, 1100, 1210, 1320,
    1440, 1560, 1690, 1820, 1960, 2100, 2250, 2400, 2560,
];
const LIMIT: f64 = 2719.;
pub const RULES: &str = "• Starting Rank: Begins at 10-Kyu (320 pts). Ranks span 15-Kyu to 7-Dan (with half-ranks above 1-Dan).\n\n• Puzzle Difficulty: 1, 3, 5, 7, and 9 plies correspond to 8-Kyu, 5-Kyu, 2-Kyu, 1-Dan, and 2-Dan.\n\n• Rating Formula: For band difference d = puzzle − player and E = 1 / (1 + 10^(0.4d)), a first-try solve gains 12.5 × (1 − E)% of the band; a wrong move loses 12.5 × E% (±6.25% at equal rank).\n\n• Hints, Retries & Streaks: Hints have no immediate penalty; using a hint or retrying each halves the final solve gain once. Repeat solves on the same rated puzzle and streaks give no bonus.\n\n• Promotion & Demotion: Reaching 100% promotes to the next rank at 0%. Dropping below 0% demotes to the previous rank while retaining remaining points (floor at 15-Kyu).";
fn band(r: f64) -> usize {
    BANDS
        .partition_point(|&lo| lo as f64 <= r)
        .saturating_sub(1)
}
fn width(i: usize) -> f64 {
    BANDS.get(i + 1).map_or(LIMIT, |&v| v as f64) - BANDS[i] as f64
}
pub fn rank_display(r: f64) -> (String, f64) {
    let i = band(r);
    let name = if i < 15 {
        format!("{}-Kyu", 15 - i)
    } else {
        format!(
            "{}-Dan{}",
            1 + (i - 15) / 2,
            if i % 2 == 0 { "+" } else { "" }
        )
    };
    (
        name,
        (((r - BANDS[i] as f64) / width(i) * 1000. + 1e-9).floor() / 10.).clamp(0., 100.),
    )
}
#[derive(Clone)]
pub struct Puzzle {
    pub id: i64,
    pub sfen: String,
    pub line: Vec<String>,
    pub plies: usize,
    pub pattern: String,
}
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ProgressBackup {
    records: Vec<(String, i32)>,
    events: Vec<(i64, i32, String, String, String)>,
    attempts: Vec<(i64, bool, bool)>,
    rating: f64,
}

impl ProgressBackup {
    pub fn validate(&self) -> bool {
        let keys: std::collections::HashSet<_> = self.records.iter().map(|r| &r.0).collect();
        let ids: std::collections::HashSet<_> = self.attempts.iter().map(|r| r.0).collect();
        (0.0..=2719.0).contains(&self.rating)
            && keys.len() == self.records.len()
            && ids.len() == self.attempts.len()
            && self.records.iter().all(|(key, value)| !key.is_empty() && key.len() < 128 && *value >= 0)
            && self.attempts.iter().all(|(id, _, _)| *id > 0)
            && self.events.iter().all(|(id, mode, pattern, result, day)| {
                *id >= 0 && (0..=9).contains(mode) && !pattern.is_empty()
                    && matches!(result.as_str(), "win" | "loss" | "hint")
                    && day.len() == 10 && day.bytes().enumerate().all(|(i, c)| {
                        if i == 4 || i == 7 { c == b'-' } else { c.is_ascii_digit() }
                    })
            })
    }
}

pub struct Store {
    directory: std::path::PathBuf,
    db: Connection,
    progress: Connection,
}
impl Store {
    pub fn active_session(&self) -> Option<crate::session::ActiveSession> {
        serde_json::from_slice(&fs::read(self.directory.join("active-session.json")).ok()?).ok()
    }

    pub fn save_active(&self, session: Option<&crate::session::ActiveSession>) -> std::io::Result<()> {
        let path = self.directory.join("active-session.json");
        if let Some(session) = session {
            let bytes = serde_json::to_vec(session).map_err(std::io::Error::other)?;
            let staging = path.with_extension("tmp");
            fs::write(&staging, bytes)?;
            fs::rename(staging, path)
        } else {
            match fs::remove_file(path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                result => result,
            }
        }
    }

    pub fn puzzle_by_id(&self, id: i64) -> rusqlite::Result<Puzzle> {
        self.db.query_row("SELECT sfen, solution_usi, move_count, pattern_tag, category FROM puzzles WHERE id=?1", [id], |row| {
            let line: String = row.get(1)?;
            let category: String = row.get(4)?;
            Ok(Puzzle { id, sfen: row.get(0)?, plies: row.get(2)?, pattern: row.get(3)?,
                line: if category == "Endgame" { vec![] } else { line.split_whitespace().map(str::to_owned).collect() } })
        })
    }

    pub fn export_progress(&self) -> rusqlite::Result<(String, ProgressBackup)> {
        let tx = self.progress.unchecked_transaction()?;
        let records = tx.prepare("SELECT key,value FROM records ORDER BY key")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let events = tx.prepare("SELECT puzzle_id,mode,pattern,result,day FROM puzzle_events ORDER BY rowid")?
            .query_map([], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?.collect::<rusqlite::Result<_>>()?;
        let attempts = tx.prepare("SELECT puzzle_id,finished,hinted FROM rated_attempts ORDER BY puzzle_id")?
            .query_map([], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        let rating = tx.query_row("SELECT rating FROM gym_rating WHERE id=1", [], |r| r.get(0))?;
        let exported_at = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |r| r.get(0))?;
        tx.commit()?;
        Ok((exported_at, ProgressBackup { records, events, attempts, rating }))
    }

    pub fn replace_progress(&self, data: Option<&ProgressBackup>) -> rusqlite::Result<()> {
        let tx = self.progress.unchecked_transaction()?;
        tx.execute_batch("DELETE FROM records; DELETE FROM puzzle_events; DELETE FROM rated_attempts;")?;
        let rating = if let Some(data) = data {
            let mut records = tx.prepare("INSERT INTO records VALUES(?1,?2)")?;
            for (key, value) in &data.records { records.execute(params![key, value])?; }
            let mut events = tx.prepare("INSERT INTO puzzle_events(puzzle_id,mode,pattern,result,day) VALUES(?1,?2,?3,?4,?5)")?;
            for (id, mode, pattern, result, day) in &data.events { events.execute(params![id,mode,pattern,result,day])?; }
            let mut attempts = tx.prepare("INSERT INTO rated_attempts VALUES(?1,?2,?3)")?;
            for (id, finished, hinted) in &data.attempts { attempts.execute(params![id,finished,hinted])?; }
            data.rating
        } else {
            320.0
        };
        tx.execute("UPDATE gym_rating SET rating=?1 WHERE id=1", [rating])?;
        tx.commit()
    }

    pub fn open(dir: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        fs::create_dir_all(dir)?;
        let seed = dir.join("shogi_puzzles-v4.db");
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
        let tx = progress.unchecked_transaction()?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS gym_rating(id INTEGER PRIMARY KEY CHECK(id=1),rating REAL NOT NULL)")?;
        let created = !tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='rated_attempts')", [], |r| r.get::<_,bool>(0))?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS rated_attempts(puzzle_id INTEGER PRIMARY KEY, finished INTEGER NOT NULL, hinted INTEGER NOT NULL)")?;
        if created {
            tx.execute_batch("INSERT INTO rated_attempts SELECT puzzle_id, max(result!='hint'), max(result='hint') FROM puzzle_events WHERE puzzle_id!=0 GROUP BY puzzle_id")?;
        }
        let legacy: Option<i32> = tx.query_row(
            "SELECT max(value) FROM records WHERE key='rank_tier'",
            [],
            |r| r.get(0),
        )?;
        let mut initial = 320.;
        if let Some(t) = legacy {
            let tier = t.clamp(0, 17) as usize;
            let i = if tier < 9 {
                tier + 6
            } else {
                (15 + 2 * (tier - 9)).min(27)
            };
            let pct: i32 = tx.query_row(
                "SELECT coalesce(max(value),0) FROM records WHERE key='rank_progress'",
                [],
                |r| r.get(0),
            )?;
            initial = (BANDS[i] as f64 + width(i) * pct.clamp(0, 100) as f64 / 100.).min(LIMIT);
        }
        tx.execute("INSERT OR IGNORE INTO gym_rating VALUES(1,?1)", [initial])?;
        tx.commit()?;
        Ok(Self { directory: dir.into(), db, progress })
    }
    pub fn patterns(&self, plies: usize) -> rusqlite::Result<Vec<(String, i32)>> {
        let mut stmt=self.db.prepare("SELECT tag,count(p.id) FROM puzzle_patterns LEFT JOIN puzzles p ON p.category='Mate' AND p.move_count=puzzle_patterns.move_count AND p.pattern_tag=tag WHERE puzzle_patterns.move_count=?1 GROUP BY tag ORDER BY tag!='Uncategorized',tag")?;
        let rows = stmt.query_map([plies], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }
    pub fn puzzles(&self, tab: usize, index: usize) -> rusqlite::Result<Vec<Puzzle>> {
        let (category, plies) = match tab {
            0 => ("Mate", 0),
            1..=5 => ("Mate", MOVE_COUNTS[tab - 1]),
            6 => ("Daido", 0),
            7 => ("Endgame", 0),
            LONG_MATE_TAB => ("Mate", 0),
            CHALLENGE_TAB if index <= 5 => {
                ("Mate", index.checked_sub(1).map_or(0, |i| MOVE_COUNTS[i]))
            }
            _ => return Ok(vec![]),
        };
        let mut pattern = None;
        if matches!(tab, 1..=5) && index != 0 {
            let Some((tag, _)) = self.patterns(plies)?.into_iter().nth(index - 1) else {
                return Ok(vec![]);
            };
            pattern = Some(tag);
        }
        let mut stmt=self.db.prepare("SELECT sfen,solution_usi,move_count,id,pattern_tag,category FROM puzzles WHERE category=?1 AND (?2=0 OR move_count=?2) AND (?3 IS NULL OR pattern_tag=?3) AND (NOT ?4 OR move_count IN (5,7,9)) ORDER BY random()")?;
        let mut result = stmt
            .query_map(params![category, plies, pattern, tab == LONG_MATE_TAB], |row| {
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
        if result.iter().any(|p| !solved.contains(&p.id)) {
            result.retain(|p| !solved.contains(&p.id));
        }
        Ok(result)
    }
    fn challenge_key(mode: usize) -> String {
        mode.checked_sub(1)
            .and_then(|i| MOVE_COUNTS.get(i))
            .map_or_else(
                || "challenge-best".into(),
                |n| format!("challenge-best-{n}"),
            )
    }
    pub fn challenge_best(&self, mode: usize) -> i32 {
        self.get(&Self::challenge_key(mode))
    }
    pub fn save_challenge_best(&self, mode: usize, score: i32) -> rusqlite::Result<()> {
        self.progress.execute("INSERT INTO records VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=max(value,excluded.value)",params![Self::challenge_key(mode),score])?;
        Ok(())
    }
    pub fn rating(&self) -> f64 {
        self.progress
            .query_row("SELECT rating FROM gym_rating", [], |r| r.get(0))
            .unwrap_or(320.)
    }
    pub fn record(
        &self,
        puzzle: Option<&Puzzle>,
        result: &str,
        rated: bool,
        retried: bool,
    ) -> rusqlite::Result<()> {
        let tx = self.progress.unchecked_transaction()?;
        let (id, mode, pattern) = puzzle.map_or((0, 0, "Uncategorized"), |p| {
            (p.id, p.plies, p.pattern.as_str())
        });
        tx.execute(
            "INSERT INTO puzzle_events(puzzle_id,mode,pattern,result) VALUES (?1,?2,?3,?4)",
            params![id, mode, pattern, result],
        )?;
        if rated && result == "hint" {
            tx.execute("INSERT INTO rated_attempts VALUES(?1,0,1) ON CONFLICT(puzzle_id) DO UPDATE SET hinted=1",[id])?;
        }
        if rated && result!="hint" && tx.execute("INSERT INTO rated_attempts VALUES(?1,1,0) ON CONFLICT(puzzle_id) DO UPDATE SET finished=1 WHERE finished=0",[id])?==1 {
            let hinted:bool=tx.query_row("SELECT hinted FROM rated_attempts WHERE puzzle_id=?1",[id],|r|r.get(0))?;
            let r: f64 = tx.query_row("SELECT rating FROM gym_rating", [], |r| r.get(0))?;
            let i = band(r);
            let puzzle_rating = match mode {
                1 => 450.,
                3 => 630.,
                5 => 855.,
                7 => 1050.,
                _ => 1265.,
            };
            let d = band(puzzle_rating) as f64 - i as f64;
            let expected = 1.0 / (1.0 + 10_f64.powf(0.4 * d));
            let factor = if result == "win" {
                (1.0 - expected) * if hinted { 0.5 } else { 1.0 } * if retried { 0.5 } else { 1.0 }
            } else {
                -expected
            };
            let next = (r + 0.125 * width(i) * factor).clamp(0.0, LIMIT);
            let next = if band(next) > i {
                BANDS[band(next)] as f64
            } else {
                next
            };
            tx.execute("UPDATE gym_rating SET rating=?1", [next])?;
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
}

#[cfg(test)]
mod rating_tests {
    use super::*;

    #[test]
    fn rated_results_and_assistance_match_the_rank_bands() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = std::env::temp_dir().join(format!(
            "shogi-rating-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let store = Store::open(&dir)?;
        assert_eq!(rank_display(store.rating()), ("10-Kyu".into(), 33.3));
        let mut puzzle = Puzzle {
            id: 1,
            sfen: String::new(),
            line: vec![],
            plies: 1,
            pattern: String::new(),
        };
        store
            .progress
            .execute("UPDATE gym_rating SET rating=450", [])?;
        store.record(Some(&puzzle), "hint", true, false)?;
        assert_eq!(store.rating(), 450.);
        store.record(Some(&puzzle), "win", true, true)?;
        assert_eq!(store.rating(), 450.9375);
        store.record(Some(&puzzle), "loss", true, false)?;
        assert_eq!(store.rating(), 450.9375);
        puzzle.id = 2;
        store
            .progress
            .execute("UPDATE gym_rating SET rating=479", [])?;
        store.record(Some(&puzzle), "win", true, false)?;
        assert_eq!(rank_display(store.rating()), ("7-Kyu".into(), 0.));
        puzzle.id = 3;
        store.record(Some(&puzzle), "loss", true, false)?;
        assert_eq!(rank_display(store.rating()).0, "8-Kyu");
        assert_eq!(rank_display(2719.), ("7-Dan".into(), 100.));
        drop(store);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
