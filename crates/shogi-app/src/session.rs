use crate::{
    board_view::{self, HAND},
    store::{pattern_display_name, rank_display, Puzzle, Store, CHALLENGE_TAB, LONG_MATE_TAB, MOVE_COUNTS, RULES},
    AppWindow, PuzzlePattern,
};
use shogi_core_engine::{
    eval::evaluate, mate::MateSolver, search::best_move, Color, Move, PieceKind, Position,
    Repetition,
};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Board(u8),
    Hand(PieceKind),
}
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Mate,
    Challenge,
    Endgame,
    Computer,
    Local,
}
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum ClockRule {
    Off,
    Fischer,
    Byoyomi,
}
#[derive(Clone)]
struct Clock {
    rule: ClockRule,
    main: [Duration; 2],
    turn: Instant,
    stopped: Option<Instant>,
}
impl Clock {
    fn new(rule: ClockRule, minutes: u64) -> Self {
        Self {
            rule,
            main: [Duration::from_secs(minutes * 60); 2],
            turn: Instant::now(),
            stopped: None,
        }
    }
    fn remaining(&self, side: Color, current: Color, now: Instant) -> Duration {
        let extra = if matches!(self.rule, ClockRule::Byoyomi) {
            Duration::from_secs(30)
        } else {
            Duration::ZERO
        };
        let elapsed = if side == current {
            now.saturating_duration_since(self.turn)
        } else {
            Duration::ZERO
        };
        (self.main[side as usize] + extra).saturating_sub(elapsed)
    }
    fn move_played(&mut self, side: Color, now: Instant) {
        let main = &mut self.main[side as usize];
        *main = main.saturating_sub(now.saturating_duration_since(self.turn));
        if matches!(self.rule, ClockRule::Fischer) {
            *main += Duration::from_secs(5)
        }
        self.turn = now;
    }
    fn label(&self, current: Color, now: Instant) -> String {
        if matches!(self.rule, ClockRule::Off) {
            return String::new();
        }
        let now = self.stopped.unwrap_or(now);
        let time = |side: Color| {
            let elapsed = if side == current {
                now.saturating_duration_since(self.turn)
            } else {
                Duration::ZERO
            };
            let main = self.main[side as usize].saturating_sub(elapsed);
            let in_period = main.is_zero() && matches!(self.rule, ClockRule::Byoyomi);
            let left = if in_period {
                self.remaining(side, current, now)
            } else {
                main
            };
            let s = left.as_secs() + u64::from(left.subsec_nanos() > 0);
            let period = if in_period { " (period)" } else { "" };
            format!(
                "{} {:02}:{:02}{period}",
                board_view::name(side),
                s / 60,
                s % 60
            )
        };
        format!("{}   ·   {}", time(Color::Sente), time(Color::Gote))
    }
}
struct Challenge {
    until: Instant,
    score: i32,
    streak: i32,
    best_streak: i32,
    attempts: i32,
    active_attempt: bool,
    previous_best: i32,
    ended: bool,
}
struct Job {
    ticket: u64,
    position: Position,
    level: u8,
    hint: bool,
}
struct Reply {
    ticket: u64,
    action: Option<Move>,
    hint: bool,
}
struct Worker {
    ticket: Arc<AtomicU64>,
    jobs: mpsc::Sender<Job>,
    replies: mpsc::Receiver<Reply>,
}
impl Worker {
    fn new() -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        let (done, replies) = mpsc::channel();
        let ticket = Arc::new(AtomicU64::new(0));
        let active = ticket.clone();
        thread::spawn(move || {
            while let Ok(job) = queue.recv() {
                if job.ticket != active.load(Ordering::Relaxed) {
                    continue;
                }
                let action = best_move(&job.position, job.level);
                if done
                    .send(Reply {
                        ticket: job.ticket,
                        action,
                        hint: job.hint,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            ticket,
            jobs,
            replies,
        }
    }
    fn cancel(&self) {
        self.ticket.fetch_add(1, Ordering::Relaxed);
    }
    fn submit(&self, position: Position, level: u8, hint: bool) {
        self.cancel();
        let _ = self.jobs.send(Job {
            ticket: self.ticket.load(Ordering::Relaxed),
            position,
            level,
            hint,
        });
    }
}
struct Snapshot {
    action: Move,
    position: Position,
    clock: Clock,
    cursor: usize,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedClock {
    rule: ClockRule,
    main: [Duration; 2],
    elapsed: Duration,
}

impl SavedClock {
    fn capture(clock: &Clock, now: Instant) -> Self {
        Self { rule: clock.rule, main: clock.main, elapsed: clock.stopped.unwrap_or(now).saturating_duration_since(clock.turn) }
    }

    fn restore(self, now: Instant) -> Clock {
        Clock { rule: self.rule, main: self.main, turn: now.checked_sub(self.elapsed).unwrap_or(now), stopped: None }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ActiveSession {
    mode: Mode,
    initial_sfen: String,
    sfen: String,
    history: Vec<(String, SavedClock, usize)>,
    puzzle_id: Option<i64>,
    move_count: Option<usize>,
    pattern_filter: Option<String>,
    pool_key: Option<(usize, usize)>,
    line: Vec<String>,
    ply: usize,
    hint_used: bool,
    retried: bool,
    human_is_gote: bool,
    level: u8,
    alternate: bool,
    flipped: bool,
    initial_flip: bool,
    clock: SavedClock,
    initial_clock: SavedClock,
}

impl ActiveSession {
    fn label(&self) -> String {
        match (self.mode, self.puzzle_id, self.move_count) {
            (Mode::Mate, Some(id), Some(plies)) => format!("{plies}-Move Tsume #{id}"),
            (Mode::Endgame, Some(id), _) => format!("Endgame #{id}"),
            (Mode::Computer, _, _) => format!("Play vs AI • Move {}", self.history.len() + 1),
            _ => format!("Local Match • Move {}", self.history.len() + 1),
        }
    }
}

pub struct Session {
    pub store: Option<Store>,
    in_match: bool,
    mode: Mode,
    position: Position,
    initial: Position,
    puzzle_pool: Vec<Puzzle>,
    puzzle_index: usize,
    pool_key: Option<(usize, usize)>,
    line_cursor: usize,
    retried: bool,
    hint_used: bool,
    move_sound: Option<Box<dyn Fn()>>,
    completed: bool,
    ended: bool,
    source: Option<Source>,
    legal: Vec<Move>,
    targets: Vec<Move>,
    pending: Vec<Move>,
    undo: Vec<Snapshot>,
    human: Color,
    level: u8,
    alternate: bool,
    flipped: bool,
    initial_flip: bool,
    clock: Clock,
    initial_clock: Clock,
    challenge: Option<Challenge>,
    worker: Worker,
    thinking: bool,
    notice: String,
}
impl Session {
    pub fn new(store: Option<Store>) -> Self {
        let p = Position::default();
        let clock = Clock::new(ClockRule::Off, 0);
        Self {
            store,
            in_match: false,
            mode: Mode::Local,
            position: p.clone(),
            initial: p,
            puzzle_pool: vec![],
            puzzle_index: 0,
            pool_key: None,
            line_cursor: 0,
            retried: false,
            hint_used: false,
            move_sound: None,
            completed: false,
            ended: false,
            source: None,
            legal: vec![],
            targets: vec![],
            pending: vec![],
            undo: vec![],
            human: Color::Sente,
            level: 4,
            alternate: false,
            flipped: false,
            initial_flip: false,
            clock: clock.clone(),
            initial_clock: clock,
            challenge: None,
            worker: Worker::new(),
            thinking: false,
            notice: String::new(),
        }
    }
    pub fn home(&mut self, ui: &AppWindow) {
        self.in_match = false;
        self.stop_challenge();
        self.challenge = None;
        self.worker.cancel();
        self.thinking = false;
        self.clear_selection();
        self.pool_key = None;
        self.notice.clear();
        self.best(ui);
        self.browse(ui, 0, 0);
        let [solves, streak, today_wins, today_losses, _, _] =
            self.store.as_ref().map_or([0; 6], Store::dashboard);
        ui.set_today_solved(solves.to_string().into());
        ui.set_daily_streak(streak.to_string().into());
        ui.set_win_loss(format!("{today_wins}-{today_losses}").into());
        ui.set_challenge_finished(false);
        ui.set_drawer(false);
        ui.set_confirm_home(false);
        ui.set_promote_choice(false);
        ui.set_screen(0);
        self.refresh_continue(ui);
    }

    pub fn set_move_sound(&mut self, play: impl Fn() + 'static) {
        self.move_sound = Some(Box::new(play));
    }

    pub fn refresh_continue(&self, ui: &AppWindow) {
        let label = self.store.as_ref().and_then(Store::active_session).map(|active| active.label());
        ui.set_continue_label(label.unwrap_or_default().into());
        ui.set_continue_error("".into());
    }

    pub fn save_active(&self) {
        if !self.in_match || self.mode == Mode::Challenge {
            return;
        }
        let Some(store) = &self.store else { return };
        let result = if self.completed || self.ended {
            store.save_active(None)
        } else {
            let now = Instant::now();
            let puzzle = self.puzzle();
            let pattern_filter = self.pool_key.and_then(|(tab, index)| {
                let plies = *MOVE_COUNTS.get(tab.checked_sub(1)?)?;
                store.patterns(plies).ok()?.into_iter().nth(index.checked_sub(1)?).map(|(tag, _)| tag)
            });
            let active = ActiveSession {
                mode: self.mode, initial_sfen: self.initial.to_sfen(), sfen: self.position.to_sfen(),
                history: self.undo.iter().map(|entry| (entry.action.to_usi(), SavedClock::capture(&entry.clock, entry.clock.turn), entry.cursor)).collect(),
                puzzle_id: puzzle.map(|p| p.id), move_count: puzzle.map(|p| p.plies), pattern_filter,
                pool_key: self.pool_key, line: puzzle.map_or_else(Vec::new, |p| p.line.clone()),
                ply: self.line_cursor, hint_used: self.hint_used, retried: self.retried,
                human_is_gote: self.human == Color::Gote, level: self.level, alternate: self.alternate,
                flipped: self.flipped, initial_flip: self.initial_flip,
                clock: SavedClock::capture(&self.clock, now),
                initial_clock: SavedClock::capture(&self.initial_clock, self.initial_clock.turn),
            };
            store.save_active(Some(&active))
        };
        if let Err(error) = result {
            eprintln!("Could not save active session: {error}");
        }
    }

    pub fn resume(&mut self, ui: &AppWindow) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("Offline storage is unavailable.")?;
        let active = store.active_session().ok_or("No active session could be loaded.")?;
        let initial = Position::from_sfen(&active.initial_sfen)?;
        let mut position = initial.clone();
        let now = Instant::now();
        let mut undo = Vec::with_capacity(active.history.len());
        for (word, clock, cursor) in active.history {
            let action = position.parse_usi(&word)?;
            undo.push(Snapshot { action, position: position.clone(), clock: clock.restore(now), cursor });
            position.play(action)?;
        }
        if position.to_sfen() != active.sfen || active.mode == Mode::Challenge {
            return Err("The saved position is invalid.".into());
        }
        let mut pool = Vec::new();
        let mut pool_key = active.pool_key;
        if matches!(active.mode, Mode::Mate | Mode::Endgame) {
            let id = active.puzzle_id.ok_or("The saved puzzle ID is missing.")?;
            let mut puzzle = store.puzzle_by_id(id).map_err(|_| "The saved puzzle is unavailable.")?;
            if Some(puzzle.plies) != active.move_count || Position::from_sfen(&puzzle.sfen)?.to_sfen() != initial.to_sfen()
                || active.ply > active.line.len() {
                return Err("The saved puzzle position is invalid.".into());
            }
            if let (Some((tab, _)), Some(tag)) = (pool_key, &active.pattern_filter) {
                let index = store.patterns(puzzle.plies).ok().and_then(|patterns|
                    patterns.iter().position(|(candidate, _)| candidate == tag)).map_or(0, |i| i + 1);
                pool_key = Some((tab, index));
            }
            puzzle.line = active.line;
            pool.push(puzzle);
            if let Some((tab, index)) = pool_key {
                pool.extend(store.puzzles(tab, index).unwrap_or_default().into_iter().filter(|p| p.id != id));
            }
        }
        self.worker.cancel();
        self.thinking = false;
        self.mode = active.mode;
        self.in_match = true;
        self.initial = initial;
        self.position = position;
        self.undo = undo;
        self.clock = active.clock.restore(now);
        self.initial_clock = active.initial_clock.restore(now);
        self.puzzle_pool = pool;
        self.puzzle_index = 0;
        self.pool_key = pool_key;
        self.line_cursor = active.ply;
        self.hint_used = active.hint_used;
        self.retried = active.retried;
        self.human = if active.human_is_gote { Color::Gote } else { Color::Sente };
        self.level = active.level.clamp(1, 9);
        self.alternate = active.alternate;
        self.flipped = active.flipped;
        self.initial_flip = active.initial_flip;
        self.completed = false;
        self.ended = false;
        self.challenge = None;
        self.notice.clear();
        self.clear_selection();
        self.legal = self.position.legal_moves();
        ui.set_screen(3);
        self.schedule();
        self.render(ui);
        Ok(())
    }
    fn best(&self, ui: &AppWindow) {
        let best = self.store.as_ref().map_or(0, |db| db.challenge_best(0));
        ui.set_best_record(format!("Best score: {best} · 60 seconds").into());
        self.challenge_best(ui, ui.get_challenge_mode());
    }
    pub fn challenge_best(&self, ui: &AppWindow, mode: i32) {
        let best = self
            .store
            .as_ref()
            .map_or(0, |db| db.challenge_best(mode.max(0) as usize));
        ui.set_challenge_best(best);
    }
    fn render_rank(&self, ui: &AppWindow) {
        let (rank, score) = rank_display(self.store.as_ref().map_or(320.0, Store::rating));
        ui.set_rank_progress(score as f32 / 100.0);
        ui.set_current_rank(rank.as_str().into());
        let next_rank = if rank == "7-Dan" {
            "Highest Rank".into()
        } else {
            format!("{score:.1}% Progress to Next Rank")
        };
        ui.set_next_rank_progress(next_rank.into());
        ui.set_rank_progress_label(format!("{rank} · {score:.1}% progress").into());
        ui.set_ranking_rules_text(RULES.into());
    }

    pub fn browse(&self, ui: &AppWindow, tab: usize, _index: usize) {
        self.render_rank(ui);
        let rows = if let (Some(db), Some(&plies)) = (
            self.store.as_ref(),
            tab.checked_sub(1).and_then(|i| MOVE_COUNTS.get(i)),
        ) {
            db.patterns(plies)
                .unwrap_or_default()
                .into_iter()
                .map(|(tag, available)| {
                    let (solved, accuracy) = db.mode_accuracy(plies as i32, Some(&tag));
                    let accuracy =
                        accuracy.map_or_else(|| "—".into(), |percent| format!("{percent}%"));
                    PuzzlePattern {
                        label: if tag == "Uncategorized" {
                            format!("Uncategorized {plies}-Move").into()
                        } else {
                            pattern_display_name(&tag).into()
                        },
                        detail: format!(
                            "{available} puzzles · {solved} solved · {accuracy} accuracy"
                        )
                        .into(),
                        available: available > 0,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        ui.set_puzzle_patterns(board_view::model(rows));
        ui.set_status("".into());
    }
    pub fn start_game(
        &mut self,
        ui: &AppWindow,
        kind: i32,
        side: i32,
        level: i32,
        clock: i32,
        minutes: i32,
    ) {
        self.mode = if kind == 0 {
            Mode::Computer
        } else {
            Mode::Local
        };
        self.pool_key = None;
        self.human = if kind == 0 && side == 1 {
            Color::Gote
        } else {
            Color::Sente
        };
        self.level = level.clamp(1, 9) as u8;
        self.alternate = kind == 1 && side == 1;
        self.initial_flip = self.human == Color::Gote;
        let rule = match clock {
            1 => ClockRule::Fischer,
            2 => ClockRule::Byoyomi,
            _ => ClockRule::Off,
        };
        self.initial_clock = Clock::new(rule, [1, 3, 5, 10, 15][minutes.clamp(0, 4) as usize]);
        self.challenge = None;
        self.initial = Position::default();
        self.reset(ui);
    }
    pub fn start_puzzles(&mut self, ui: &AppWindow, tab: usize, index: usize) {
        let rows = self
            .store
            .as_ref()
            .and_then(|db| db.puzzles(tab, index).ok());
        let Some(rows) = rows.filter(|r| !r.is_empty()) else {
            ui.set_status("No offline puzzles are available for this selection.".into());
            return;
        };
        self.puzzle_index = 0;
        self.puzzle_pool = rows;
        self.pool_key = Some((tab, index));
        ui.set_drawer(false);
        ui.set_confirm_home(false);
        self.challenge = (tab == CHALLENGE_TAB).then(|| Challenge {
            until: Instant::now() + Duration::from_secs(60),
            score: 0,
            streak: 0,
            best_streak: 0,
            attempts: 0,
            active_attempt: false,
            previous_best: self.store.as_ref().map_or(0, |db| db.challenge_best(index)),
            ended: false,
        });
        self.load_puzzle(ui);
    }
    fn puzzle(&self) -> Option<&Puzzle> {
        matches!(self.mode, Mode::Mate | Mode::Challenge | Mode::Endgame)
            .then(|| self.puzzle_pool.get(self.puzzle_index))
            .flatten()
    }
    fn load_puzzle(&mut self, ui: &AppWindow) {
        let puzzle = &self.puzzle_pool[self.puzzle_index];
        let Ok(position) = Position::from_sfen(&puzzle.sfen) else {
            ui.set_status("The puzzle position could not be loaded.".into());
            return;
        };
        self.mode = if self.challenge.is_some() {
            Mode::Challenge
        } else if puzzle.line.is_empty() {
            Mode::Endgame
        } else {
            Mode::Mate
        };
        self.human = position.side_to_move;
        self.level = 5;
        self.alternate = false;
        self.initial_flip = self.human == Color::Gote;
        self.initial = position;
        self.initial_clock = Clock::new(ClockRule::Off, 0);
        self.reset(ui);
    }
    fn reset(&mut self, ui: &AppWindow) {
        self.in_match = true;
        self.worker.cancel();
        self.thinking = false;
        self.position = self.initial.clone();
        self.clock = self.initial_clock.clone();
        self.clock.turn = Instant::now();
        self.flipped = self.initial_flip;
        self.undo.clear();
        self.line_cursor = 0;
        self.retried = false;
        self.hint_used = false;
        self.completed = false;
        self.ended = false;
        self.notice.clear();
        self.clear_selection();
        self.legal = self.position.legal_moves();
        ui.set_screen(3);
        self.schedule();
        self.render(ui);
    }
    fn clear_selection(&mut self) {
        self.source = None;
        self.targets.clear();
        self.pending.clear();
    }
    fn selects(&mut self, source: Source) {
        if self.source == Some(source) {
            self.clear_selection();
            return;
        }
        self.source = Some(source);
        self.targets = self
            .legal
            .iter()
            .copied()
            .filter(|m| match source {
                Source::Board(s) => m.from == Some(s),
                Source::Hand(k) => m.from.is_none() && m.piece == k,
            })
            .collect();
    }
    fn can_play(&self) -> bool {
        !self.ended
            && !self.completed
            && (self.mode == Mode::Local || self.position.side_to_move == self.human)
    }
    pub fn square(&mut self, ui: &AppWindow, square: i32) {
        if !self.can_play() || !(0..81).contains(&square) {
            return;
        }
        let square = square as u8;
        let choices: Vec<_> = self
            .targets
            .iter()
            .filter(|m| m.to == square)
            .copied()
            .collect();
        match choices.as_slice() {
            [action] => self.human_move(ui, *action),
            [_, _] => {
                self.pending = choices;
                self.render(ui)
            }
            _ => {
                if self
                    .position
                    .piece_at(square)
                    .is_some_and(|(c, _)| c == self.position.side_to_move)
                {
                    self.selects(Source::Board(square))
                } else if self.source.is_some() && matches!(self.mode, Mode::Mate | Mode::Challenge)
                {
                    self.notice = "That move is not legal. Try again.".into();
                    self.clear_selection()
                } else {
                    self.clear_selection()
                }
                self.render(ui)
            }
        }
    }
    pub fn hand(&mut self, ui: &AppWindow, top: bool, index: i32) {
        let color = if top ^ self.flipped {
            Color::Gote
        } else {
            Color::Sente
        };
        let Some(&k) = HAND.get(index as usize) else {
            return;
        };
        if self.can_play() && color == self.position.side_to_move {
            self.selects(Source::Hand(k));
            self.render(ui)
        }
    }
    pub fn promotion(&mut self, ui: &AppWindow, choice: i32) {
        let selected = (choice >= 0)
            .then(|| {
                self.pending
                    .iter()
                    .find(|m| m.promote == (choice > 0))
                    .copied()
            })
            .flatten();
        self.pending.clear();
        if let Some(action) = selected {
            self.human_move(ui, action)
        } else {
            self.render(ui)
        }
    }
    fn record(&mut self, result: &str) {
        if let Some(db) = &self.store {
            if db
                .record(
                    self.puzzle(),
                    result,
                    self.mode == Mode::Mate
                        && self
                            .pool_key
                            .is_some_and(|(tab, _)| tab < 6 || tab == LONG_MATE_TAB),
                    self.retried,
                )
                .is_err()
            {
                self.notice = "Progress could not be saved.".into();
            }
        }
    }
    fn penalty(&mut self, result: &str) {
        if result == "hint" {
            self.hint_used = true;
        }
        if let Some(rush) = &mut self.challenge {
            rush.streak = 0;
            if result == "loss" && rush.active_attempt {
                rush.attempts += 1;
                rush.active_attempt = false;
            }
        }
        self.record(result);
    }
    fn human_move(&mut self, ui: &AppWindow, action: Move) {
        self.check_time(Instant::now());
        if !self.can_play() {
            self.render(ui);
            return;
        }
        if matches!(self.mode, Mode::Mate | Mode::Challenge) {
            if let Some(rush) = &mut self.challenge {
                rush.active_attempt = true;
            }
            let remaining = self
                .puzzle()
                .map_or(0, |p| p.line.len().saturating_sub(self.line_cursor + 1));
            let correct = self
                .puzzle()
                .and_then(|p| p.line.get(self.line_cursor))
                .is_some_and(|m| *m == action.to_usi());
            self.push(action);
            if !correct {
                let mut solver = MateSolver::new(self.human);
                if let Some(line) = solver.line(&self.position, remaining as u8) {
                    let solution = &mut self.puzzle_pool[self.puzzle_index].line;
                    solution.truncate(self.line_cursor);
                    solution.push(action.to_usi());
                    solution.extend(line.into_iter().map(Move::to_usi));
                } else {
                    let mut replies = self.legal.clone();
                    replies.sort_by_key(|reply| {
                        std::cmp::Reverse((
                            reply.to == action.to,
                            reply.piece == PieceKind::King,
                            self.position.piece_at(reply.to).is_some(),
                        ))
                    });
                    let defense = replies
                        .iter()
                        .copied()
                        .find(|&reply| {
                            if !self.position.in_check(self.position.side_to_move) || remaining == 0
                            {
                                return true;
                            }
                            let mut position = self.position.clone();
                            position.play(reply).is_ok()
                                && !solver.forces_mate(&position, remaining as u8 - 1)
                        })
                        .or_else(|| replies.first().copied());
                    if let Some(reply) = defense {
                        self.push(reply);
                    }
                    self.ended = true;
                    self.penalty("loss");
                    self.notice = "Wrong Move — King Escapes!".into();
                    self.render(ui);
                    return;
                }
            }
            self.line_cursor += 1;
            let defense = self
                .puzzle()
                .and_then(|p| p.line.get(self.line_cursor))
                .cloned();
            if let Some(defense) = defense {
                match self.position.parse_usi(&defense) {
                    Ok(reply) => {
                        self.push(reply);
                        self.line_cursor += 1;
                    }
                    Err(_) => {
                        self.ended = true;
                        self.notice = "The stored defense is invalid.".into();
                    }
                }
            } else {
                self.completed = true;
                self.record("win");
                if let Some(rush) = &mut self.challenge {
                    rush.score += 1;
                    rush.streak += 1;
                    rush.best_streak = rush.best_streak.max(rush.streak);
                    rush.attempts += 1;
                    rush.active_attempt = false;
                    if let (Some(db), Some((_, mode))) = (&self.store, self.pool_key) {
                        if rush.score > rush.previous_best
                            && db.save_challenge_best(mode, rush.score).is_err()
                        {
                            self.notice = "Best score could not be saved.".into();
                        }
                    }
                    if !self.notice.contains("could not be saved") {
                        self.notice = "Solved.".into()
                    }
                    self.next(ui);
                    return;
                }
                if !self.notice.contains("could not be saved") {
                    self.notice = "Solved.".into()
                }
            }
        } else {
            self.push(action);
            self.finish_game();
            self.schedule()
        }
        self.render(ui);
    }
    fn push(&mut self, action: Move) {
        let snapshot = Snapshot {
            action,
            position: self.position.clone(),
            clock: self.clock.clone(),
            cursor: self.line_cursor,
        };
        if self.position.play(action).is_err() {
            return;
        }
        if let Some(play) = &self.move_sound {
            play();
        }
        self.worker.cancel();
        self.undo.push(snapshot);
        self.clock
            .move_played(self.position.side_to_move.opposite(), Instant::now());
        if self.alternate {
            self.flipped = !self.flipped
        }
        self.notice.clear();
        self.clear_selection();
        self.legal = self.position.legal_moves();
    }
    fn finish_game(&mut self) {
        let winner = if let Some(repeat) = self.position.repetition() {
            match repeat {
                Repetition::Draw => {
                    self.ended = true;
                    self.clock.stopped = Some(Instant::now());
                    self.notice = "Draw by fourfold repetition.".into();
                    return;
                }
                Repetition::PerpetualCheckLoss(side) => {
                    self.notice = "Perpetual check. ".into();
                    side.opposite()
                }
            }
        } else if self.legal.is_empty() {
            self.position.side_to_move.opposite()
        } else {
            return;
        };
        self.ended = true;
        self.clock.stopped = Some(Instant::now());
        self.notice
            .push_str(&format!("{} wins.", board_view::name(winner)));
        if self.mode == Mode::Computer {
            self.record(if winner == self.human { "win" } else { "loss" });
        }
        if self.mode == Mode::Endgame && winner != self.human {
            self.penalty("loss");
        }
        if self.mode == Mode::Endgame && winner == self.human {
            self.completed = true;
            self.record("win");
        }
    }
    fn schedule(&mut self) {
        if !self.ended
            && matches!(self.mode, Mode::Computer | Mode::Endgame)
            && self.position.side_to_move != self.human
        {
            self.thinking = true;
            self.worker.submit(self.position.clone(), self.level, false)
        }
    }
    fn stop_challenge(&mut self) {
        if let Some(rush) = &mut self.challenge {
            rush.ended = true;
        }
    }
    fn next(&mut self, ui: &AppWindow) {
        if self.puzzle_pool.is_empty() || self.challenge.as_ref().is_some_and(|rush| rush.ended) {
            return;
        }
        self.puzzle_index += 1;
        if self.puzzle_index == self.puzzle_pool.len() {
            let Some((tab, filter)) = self.pool_key else {
                return;
            };
            if let Some(rows) = self
                .store
                .as_ref()
                .and_then(|db| db.puzzles(tab, filter).ok())
                .filter(|r| !r.is_empty())
            {
                self.puzzle_pool = rows;
            }
            self.puzzle_index = 0;
        }
        self.load_puzzle(ui);
    }
    pub fn action(&mut self, ui: &AppWindow, action: i32) {
        self.check_time(Instant::now());
        match action {
            0 if !matches!(self.mode, Mode::Challenge) && !self.undo.is_empty() => {
                self.worker.cancel();
                self.thinking = false;
                while let Some(snapshot) = self.undo.pop() {
                    self.position = snapshot.position;
                    self.clock = snapshot.clock;
                    self.line_cursor = snapshot.cursor;
                    if self.alternate {
                        self.flipped = !self.flipped
                    }
                    if self.mode == Mode::Local || self.position.side_to_move == self.human {
                        break;
                    }
                }
                self.clock.turn = Instant::now();
                self.ended = false;
                self.completed = false;
                self.retried = true;
                self.notice.clear();
                self.legal = self.position.legal_moves();
                self.clear_selection();
                self.schedule();
            }
            1 if self.can_play() => {
                if let Some(word) = self
                    .puzzle()
                    .and_then(|p| p.line.get(self.line_cursor))
                    .cloned()
                {
                    self.penalty("hint");
                    self.notice = format!("Hint: {}", numeric_move(&word));
                    if let Ok(action) = self.position.parse_usi(&word) {
                        self.clear_selection();
                        self.selects(
                            action
                                .from
                                .map_or(Source::Hand(action.piece), Source::Board),
                        );
                    }
                } else {
                    if self.mode == Mode::Endgame {
                        self.penalty("hint")
                    }
                    self.notice = format!(
                        "Evaluation: {:+} centipawns for {}. Finding a hint…",
                        evaluate(&self.position),
                        board_view::name(self.position.side_to_move)
                    );
                    self.worker.submit(self.position.clone(), 3, true)
                }
            }
            2 => self.flipped = !self.flipped,
            3 if self.mode != Mode::Challenge => {
                let retried = self.retried || self.line_cursor > 0 || !self.undo.is_empty();
                self.reset(ui);
                self.retried = retried;
                return;
            }
            3 => self.notice = "The challenge clock keeps running.".into(),
            4 => self.notice = "SFEN copied.".into(),
            5 if self.completed || (self.ended && self.puzzle().is_some()) => {
                self.next(ui);
                return;
            }
            6 if self.ended
                && !self.completed
                && matches!(self.mode, Mode::Mate | Mode::Challenge)
                && !self.challenge.as_ref().is_some_and(|rush| rush.ended) =>
            {
                self.reset(ui);
                self.retried = true;
                return;
            }
            7 if self.completed && self.mode == Mode::Mate => {
                let target = self.puzzle().and_then(|p| {
                    let tab = MOVE_COUNTS.iter().position(|&plies| plies == p.plies)? + 1;
                    let db = self.store.as_ref()?;
                    let index = db
                        .patterns(p.plies)
                        .ok()?
                        .iter()
                        .position(|(tag, _)| tag == &p.pattern)?
                        + 1;
                    Some((tab, index))
                });
                if let Some((tab, index)) = target {
                    self.start_puzzles(ui, tab, index);
                    return;
                }
            }
            _ => {}
        }
        self.render(ui)
    }
    fn check_time(&mut self, now: Instant) {
        if self
            .challenge
            .as_ref()
            .is_some_and(|rush| !rush.ended && now >= rush.until)
        {
            self.stop_challenge();
            self.ended = true;
            self.clear_selection();
            self.notice = "Time is up.".into();
        } else if !self.ended
            && !matches!(self.clock.rule, ClockRule::Off)
            && self
                .clock
                .remaining(self.position.side_to_move, self.position.side_to_move, now)
                .is_zero()
        {
            self.ended = true;
            self.clock.stopped = Some(now);
            self.thinking = false;
            self.worker.cancel();
            self.clear_selection();
            if self.mode == Mode::Computer {
                let result = if self.position.side_to_move == self.human {
                    "loss"
                } else {
                    "win"
                };
                self.record(result);
            }
            self.notice = format!(
                "Time is up. {} wins.",
                board_view::name(self.position.side_to_move.opposite())
            );
        }
    }
    pub fn tick(&mut self, ui: &AppWindow, now: Instant) {
        if !self.in_match || (ui.get_screen() != 3 && ui.get_screen() != 5) {
            return;
        }
        let was_ended = self.ended;
        self.check_time(now);
        let mut refresh = was_ended != self.ended;
        while let Ok(reply) = self.worker.replies.try_recv() {
            if reply.ticket != self.worker.ticket.load(Ordering::Relaxed) || self.ended {
                continue;
            }
            if reply.hint {
                if let Some(action) = reply.action.filter(|a| self.legal.contains(a)) {
                    self.notice = format!(
                        "Hint: {} · Evaluation: {:+} centipawns",
                        numeric_move(&action.to_usi()),
                        evaluate(&self.position)
                    );
                    self.clear_selection();
                    self.selects(
                        action
                            .from
                            .map_or(Source::Hand(action.piece), Source::Board),
                    );
                }
            } else {
                self.thinking = false;
                if let Some(action) = reply.action {
                    self.push(action);
                    self.finish_game()
                }
            }
            refresh = true;
        }
        if refresh {
            self.save_active();
            self.render(ui)
        } else {
            self.render_time(ui, now)
        }
    }
    fn render_time(&self, ui: &AppWindow, now: Instant) {
        let clocks = self.clock.label(self.position.side_to_move, now);
        ui.set_local_match(self.mode == Mode::Local);
        ui.set_local_perspective(self.mode == Mode::Local && !self.alternate && self.position.side_to_move == Color::Gote);
        if let Some((sente, gote)) = clocks.split_once("   ·   ") {
            let (top, bottom) = if self.flipped { (gote, sente) } else { (sente, gote) };
            ui.set_top_clock(top.into());
            ui.set_bottom_clock(bottom.into());
        }
        ui.set_clocks(clocks.into());
        let Some(rush) = &self.challenge else {
            ui.set_challenge_active(false);
            ui.set_challenge_finished(false);
            return;
        };
        ui.set_challenge_active(true);
        ui.set_challenge_finished(rush.ended);
        let left = rush.until.saturating_duration_since(now);
        let seconds = if rush.ended {
            0
        } else {
            left.as_secs() + u64::from(left.subsec_nanos() != 0)
        };
        ui.set_challenge_seconds(seconds as i32);
        ui.set_challenge_clock(format!("00:{seconds:02}").into());
        ui.set_challenge_score(rush.score);
        ui.set_challenge_streak(rush.streak);
        if rush.ended {
            let attempts = rush.attempts + i32::from(rush.active_attempt);
            ui.set_challenge_attempts(attempts);
            ui.set_challenge_accuracy(if attempts == 0 {
                0
            } else {
                (100 * rush.score + attempts / 2) / attempts
            });
            ui.set_challenge_streak(rush.best_streak);
            ui.set_challenge_best(rush.previous_best.max(rush.score));
            ui.set_challenge_record(rush.score > rush.previous_best);
        }
    }
    fn render(&self, ui: &AppWindow) {
        let last = self.undo.last().map(|snapshot| snapshot.action);
        ui.set_last_from(last.and_then(|action| action.from).map_or(-1, i32::from));
        ui.set_last_to(last.map_or(-1, |action| i32::from(action.to)));
        let selected = match self.source {
            Some(Source::Board(s)) => Some(s),
            _ => None,
        };
        let top = if self.flipped {
            Color::Sente
        } else {
            Color::Gote
        };
        ui.set_cells(board_view::cells(
            &self.position,
            self.flipped,
            selected,
            &self.targets,
        ));
        let hand_selection = |c| match self.source {
            Some(Source::Hand(k)) if c == self.position.side_to_move => Some(k),
            _ => None,
        };
        ui.set_top_hand(board_view::hand(
            &self.position,
            top,
            true,
            hand_selection(top),
        ));
        ui.set_bottom_hand(board_view::hand(
            &self.position,
            top.opposite(),
            false,
            hand_selection(top.opposite()),
        ));
        ui.set_flipped(self.flipped);
        ui.set_promote_choice(!self.pending.is_empty());
        ui.set_sfen(self.position.to_sfen().into());
        let wrong = self.ended
            && !self.completed
            && matches!(self.mode, Mode::Mate | Mode::Challenge)
            && !self.challenge.as_ref().is_some_and(|rush| rush.ended);
        ui.set_can_advance(wrong || (self.completed && self.mode != Mode::Challenge));
        ui.set_can_retry(wrong);
        ui.set_can_more(
            self.completed
                && self.mode == Mode::Mate
                && self.pool_key.is_some_and(|(tab, _)| tab < 6),
        );
        ui.set_rated_puzzle(
            self.mode == Mode::Mate
                && self
                    .pool_key
                    .is_some_and(|(tab, _)| tab < 6 || tab == LONG_MATE_TAB),
        );
        self.render_rank(ui);
        ui.set_can_undo(!self.undo.is_empty() && self.mode != Mode::Challenge);
        ui.set_session_title(
            match self.mode {
                Mode::Mate => "Tsume Shogi",
                Mode::Challenge => "1-Minute Challenge",
                Mode::Endgame => "Endgame",
                Mode::Computer => "Play vs AI",
                Mode::Local => "Local Match",
            }
            .into(),
        );
        ui.set_puzzle_info(
            self.puzzle()
                .map_or_else(String::new, |p| {
                    if self.mode == Mode::Endgame {
                        "Convert the winning position".into()
                    } else {
                        format!("Mate in {} · {}", p.plies, pattern_display_name(&p.pattern))
                    }
                })
                .into(),
        );
        ui.set_checkmate((self.ended && self.legal.is_empty() && self.position.in_check(self.position.side_to_move))
            || (self.completed && matches!(self.mode, Mode::Mate | Mode::Challenge)));
        ui.set_status(
            if !self.notice.is_empty() {
                self.notice.clone()
            } else if self.thinking {
                "AI is thinking…".into()
            } else {
                let turn = self.position.side_to_move;
                format!(
                    "{} to move{}",
                    board_view::name(turn),
                    if self.position.in_check(turn) {
                        " · Check"
                    } else {
                        ""
                    }
                )
            }
            .into(),
        );
        self.render_time(ui, Instant::now())
    }
}

fn numeric_move(usi: &str) -> String {
    let square = |bytes: &[u8]| format!("{}{}", char::from(bytes[0]), bytes[1] - b'a' + 1);
    let bytes = usi.as_bytes();
    let destination = square(&bytes[2..4]);
    if bytes[1] == b'*' {
        format!("{} drop on {destination}", char::from(bytes[0]))
    } else {
        let promotion = if bytes.len() == 5 { " (promote)" } else { "" };
        format!("{} to {destination}{promotion}", square(&bytes[..2]))
    }
}
