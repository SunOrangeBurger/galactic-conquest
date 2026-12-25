//! The running match: when ticks open and close, and who has sent what.

use crate::{Access, Log};
use contract::{parse_order, MatchState, MessageError, OrderStatus};
use serde_json::{json, Value};
use sim::game::{Event, Game};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::{sleep_until, timeout, Instant};

/// How many major events a freshly loaded dashboard gets.
const OLD_EVENTS: usize = 50;

pub struct Options {
    /// Skip the waiting: close a tick as soon as every agent has sent orders.
    /// For testing only, since a slow agent then costs its rivals nothing.
    pub fast: bool,
    /// Start once every team has asked for the state, without an organizer.
    pub start_when_ready: bool,
    /// How long a request may wait for something new.
    pub poll_limit: Duration,
}

pub struct Match {
    pub(crate) access: Access,
    pub(crate) teams: Vec<String>,
    pub(crate) options: Options,
    pub(crate) rules: Value,
    seed: String,
    live: Mutex<Live>,
    changed: watch::Sender<u64>,
}

struct Live {
    game: Game,
    state: MatchState,
    /// When the open tick opened. None between ticks and during a pause.
    opened: Option<Instant>,
    /// Each civ's view of the open tick, as JSON.
    views: Vec<String>,
    orders: BTreeMap<usize, Vec<Value>>,
    ready: BTreeSet<usize>,
    past: Past,
    /// Ticks since the end, while the audience catches up.
    after_end: u32,
    log: Option<Log>,
}

/// What every agent is about to receive, as JSON. With many teams this is most of
/// the work of a tick, so it is shared between all processor cores.
pub fn views(game: &Game) -> Vec<String> {
    let civs: Vec<usize> = (0..game.civs.len()).collect();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let view = |&c: &usize| serde_json::to_string(&game.view(c)).expect("a view is serializable");
    std::thread::scope(|scope| {
        let workers: Vec<_> = civs
            .chunks(civs.len().div_ceil(cores))
            .map(|part| scope.spawn(move || part.iter().map(view).collect::<Vec<_>>()))
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("a view failed")).collect()
    })
}

/// What agents and dashboards can still ask about finished ticks.
#[derive(Default)]
struct Past {
    /// Per finished tick, per civ: the results of its orders and what happened.
    reports: Vec<Vec<Value>>,
    /// The latest dashboard frames, oldest first.
    frames: VecDeque<(u32, Value)>,
    /// Every major event so far, with its tick.
    history: Vec<(u32, Value)>,
}

impl Match {
    pub fn new(
        game: Game,
        seed: String,
        access: Access,
        log: Option<Log>,
        options: Options,
    ) -> Arc<Match> {
        let mut past = Past::default();
        past.add_frame(&game, &[]);
        Match::with_past(game, past, MatchState::Waiting, seed, access, log, options)
    }

    /// Goes on with a match that broke off, from its log. It stays paused until
    /// an organizer resumes it, so that every agent can connect again.
    pub fn resume(path: &Path, access: Access, options: Options) -> Result<Arc<Match>, String> {
        let teams: Vec<String> = access.teams.keys().cloned().collect();
        let mut past = Past::default();
        let mut started = false;
        let (log, game, seed) = Log::reopen(path, &teams, |game, events| {
            if started {
                past.add_reports(game, events);
            }
            started = true;
            past.add_frame(game, events);
        })?;
        let state = match game.ended {
            Some(_) => MatchState::Finished,
            None => MatchState::Paused,
        };
        Ok(Match::with_past(game, past, state, seed, access, Some(log), options))
    }

    fn with_past(
        game: Game,
        past: Past,
        state: MatchState,
        seed: String,
        access: Access,
        log: Option<Log>,
        options: Options,
    ) -> Arc<Match> {
        let to_json = |r: Result<Value, _>| r.expect("game data is always serializable");
        let mut live = Live {
            state,
            opened: None,
            views: vec![],
            orders: BTreeMap::new(),
            ready: BTreeSet::new(),
            past,
            after_end: 0,
            log,
            game,
        };
        live.prepare_views();
        Arc::new(Match {
            access,
            teams: live.game.civs.iter().map(|c| c.name.clone()).collect(),
            options,
            rules: to_json(serde_json::to_value(&live.game.rules)),
            seed,
            live: Mutex::new(live),
            changed: watch::Sender::new(0),
        })
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().expect("a tick panicked")
    }

    fn notify(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    /// Waits until `check` finds something, for as long as a request may wait.
    async fn wait_for<T>(&self, mut check: impl FnMut(&mut Live) -> Option<T>) -> Option<T> {
        let mut changes = self.changed.subscribe();
        let deadline = Instant::now() + self.options.poll_limit;
        loop {
            changes.borrow_and_update();
            if let Some(found) = check(&mut self.live()) {
                return Some(found);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            timeout(left, changes.changed()).await.ok()?.ok()?;
        }
    }

    async fn wait_until(&self, check: impl Fn(&Live) -> bool) {
        let mut changes = self.changed.subscribe();
        loop {
            changes.borrow_and_update();
            if check(&self.live()) {
                return;
            }
            changes.changed().await.expect("the match outlives its clock");
        }
    }

    /// Plays the match from start to finish.
    pub async fn run(self: Arc<Self>) {
        let clock = self.live().game.rules.clock.clone();
        let tick_length = Duration::from_millis(clock.tick_ms);
        while !self.finished() {
            // Paused time doesn't count, so the tick is timed from here.
            self.wait_until(|live| live.state == MatchState::Running).await;
            let opened = Instant::now();
            self.live().opened = Some(opened);
            self.notify();

            let deadline = opened + Duration::from_millis(clock.orders_ms);
            if self.options.fast {
                let all_in = self.wait_until(|l| l.game.alive().all(|c| l.orders.contains_key(&c)));
                let _ = tokio::time::timeout_at(deadline, all_in).await;
            } else {
                sleep_until(deadline).await;
            }

            self.live().opened = None;
            // Working out a tick takes a while, so keep it off the threads
            // that answer requests.
            let this = self.clone();
            tokio::task::spawn_blocking(move || this.live().finish_tick())
                .await
                .expect("a tick panicked");
            if !self.options.fast {
                sleep_until(opened + tick_length).await;
            }
        }
        self.notify();
        for _ in 0..clock.audience_delay_ticks {
            if !self.options.fast {
                tokio::time::sleep(tick_length).await;
            }
            self.live().after_end += 1;
            self.notify();
        }
    }

    pub fn finished(&self) -> bool {
        self.live().state == MatchState::Finished
    }

    /// Starts, pauses or resumes. A pause lets the current tick finish.
    pub(crate) fn set_running(&self, run: bool) -> MatchState {
        let mut live = self.live();
        live.state = match (live.state, run) {
            (MatchState::Finished, _) => MatchState::Finished,
            (MatchState::Waiting, false) => MatchState::Waiting,
            (_, true) => MatchState::Running,
            (_, false) => MatchState::Paused,
        };
        let state = live.state;
        drop(live);
        self.notify();
        state
    }

    pub(crate) fn info(&self) -> Value {
        let live = self.live();
        let total = live.game.rules.clock.ticks;
        let mut info = json!({
            "api_version": contract::API_VERSION,
            "state": live.state,
            "tick": live.game.tick.min(total),
            "ticks_total": total,
            "ticks_left": (total + 1).saturating_sub(live.game.tick),
            "teams": self.teams.len(),
            "seed_hash": blake3::hash(self.seed.as_bytes()).to_hex().to_string(),
        });
        if live.state == MatchState::Finished {
            // Now anyone can check that the seed wasn't changed.
            info["seed"] = json!(self.seed);
            info["standings"] = live.newest_frame()["civs"].clone();
            info["result"] = live.newest_frame()["result"].clone();
        }
        info
    }

    /// The state for the first open tick after `after`, as JSON.
    pub(crate) async fn state(&self, civ: usize, after: u32) -> Option<String> {
        if self.live().ready.insert(civ) {
            let all_ready = self.live().ready.len() == self.teams.len();
            let waiting = self.live().state == MatchState::Waiting;
            if self.options.start_when_ready && all_ready && waiting {
                self.set_running(true);
            }
        }
        self.wait_for(|live| {
            let finished = live.state == MatchState::Finished;
            let ms_left = match live.opened {
                _ if finished => 0,
                Some(opened) if live.game.tick > after => {
                    let window = Duration::from_millis(live.game.rules.clock.orders_ms);
                    window.saturating_sub(opened.elapsed()).as_millis()
                }
                _ => return None,
            };
            // Only the time left changes between requests, so add just that.
            Some(format!("{{\"deadline_ms\":{ms_left},{}", &live.views[civ][1..]))
        })
        .await
    }

    /// Everything on the dashboard's map that stays the same once the match starts.
    pub(crate) fn map(&self) -> Value {
        let live = self.live();
        let mut map = json!(live.game.spectate_map());
        for (civ, info) in live.game.civs.iter().zip(map["civs"].as_array_mut().unwrap()) {
            info["name"] = json!(self.access.names.get(&civ.name).unwrap_or(&civ.name));
        }
        map
    }

    /// Gives a civ the starting type its team wants. The last choice counts.
    pub(crate) fn choose_type(&self, civ: usize, name: &str) -> Result<(), MessageError> {
        let mut live = self.live();
        let civ_type = live.game.rules.civ_type(name).ok_or(MessageError::UnknownType)?;
        if live.game.tick > 1 || live.state == MatchState::Running || live.opened.is_some() {
            return Err(MessageError::MatchStarted);
        }
        live.game.choose_type(civ, civ_type);
        if let Some(log) = &mut live.log {
            log.choice(civ, name).expect("can't write the match log");
        }
        live.past = Past::default();
        let Live { game, past, .. } = &mut *live;
        past.add_frame(game, &[]);
        live.prepare_views();
        Ok(())
    }

    pub(crate) fn submit(
        &self,
        civ: usize,
        tick: u32,
        actions: Vec<Value>,
    ) -> Result<Vec<OrderStatus>, MessageError> {
        let mut live = self.live();
        if live.game.civs[civ].fallen.is_some() {
            return Err(MessageError::CivFallen);
        }
        if tick > live.game.tick {
            return Err(MessageError::WrongTick);
        }
        let window = Duration::from_millis(live.game.rules.clock.orders_ms);
        let in_time = live.opened.is_some_and(|opened| opened.elapsed() < window);
        if tick < live.game.tick || !in_time {
            return Err(MessageError::LateSubmission);
        }
        let orders: Vec<_> = actions.iter().map(parse_order).collect();
        let (statuses, _) = live.game.check(civ, &orders);
        live.orders.insert(civ, actions);
        drop(live);
        self.notify();
        Ok(statuses)
    }

    pub(crate) fn report(&self, civ: usize, tick: u32) -> Option<Value> {
        let live = self.live();
        live.past.reports.get((tick as usize).checked_sub(1)?)?.get(civ).cloned()
    }

    /// The newest dashboard frame after `after`, with every major event since
    /// then. The audience's feed runs behind, but the organizers' doesn't.
    pub(crate) async fn watch(&self, after: Option<u32>, is_live: bool) -> Option<Value> {
        self.wait_for(|live| {
            let newest = live.past.frames.back()?.0;
            let delay = match is_live {
                true => 0,
                false => live.game.rules.clock.audience_delay_ticks - live.after_end,
            };
            let visible = newest.saturating_sub(delay);
            if after.is_some_and(|after| visible <= after) {
                return None;
            }
            let mut frame = live.past.frames.iter().find(|f| f.0 == visible)?.1.clone();
            let shown = live.past.history.iter().filter(|e| e.0 <= visible);
            let events: Vec<&Value> = match after {
                Some(after) => shown.filter(|e| e.0 > after).map(|e| &e.1).collect(),
                None => {
                    let mut last: Vec<_> = shown.rev().take(OLD_EVENTS).map(|e| &e.1).collect();
                    last.reverse();
                    last
                }
            };
            frame["events"] = json!(events);
            if live.state != MatchState::Finished {
                frame["state"] = json!(live.state);
            }
            Some(frame)
        })
        .await
    }
}

impl Live {
    fn finish_tick(&mut self) {
        let raw = std::mem::take(&mut self.orders);
        let orders = raw
            .iter()
            .map(|(&civ, actions)| (civ, actions.iter().map(parse_order).collect()))
            .collect();
        let tick = self.game.tick;
        let events = self.game.step(&orders);
        if let Some(log) = &mut self.log {
            // Going on without a log would make the result impossible to check.
            log.tick(tick, raw, self.game.fingerprint()).expect("can't write the match log");
        }
        self.past.add_reports(&self.game, &events);
        self.past.add_frame(&self.game, &events);
        self.prepare_views();
        if self.game.ended.is_some() {
            self.state = MatchState::Finished;
        }
    }

    fn prepare_views(&mut self) {
        self.views = views(&self.game);
    }

    fn newest_frame(&self) -> &Value {
        &self.past.frames.back().expect("there is always a frame").1
    }
}

impl Past {
    fn add_reports(&mut self, game: &Game, events: &[Event]) {
        let civs = 0..game.civs.len();
        self.reports.push(civs.map(|civ| json!(game.report(civ, events))).collect());
    }

    fn add_frame(&mut self, game: &Game, events: &[Event]) {
        let frame = game.spectate_tick(events);
        for event in &frame.events {
            self.history.push((event.tick, json!(event)));
        }
        self.frames.push_back((frame.tick, json!(frame)));
        if self.frames.len() > game.rules.clock.audience_delay_ticks as usize + 1 {
            self.frames.pop_front();
        }
    }
}
