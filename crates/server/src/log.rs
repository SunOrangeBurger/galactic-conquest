//! The match log: enough to replay every tick exactly.

use contract::parse_order;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sim::game::{Event, Game};
use sim::rules::Rules;
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Header {
    rules: Rules,
    seed: String,
    teams: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    tick: u32,
    /// What each civ sent, by its place in the header's team list.
    orders: BTreeMap<usize, Vec<Value>>,
    /// A hash of the whole state after the tick.
    fingerprint: String,
}

/// A team's choice of starting type, before the first tick.
#[derive(Serialize, Deserialize)]
struct Choice {
    civ: usize,
    civ_type: String,
}

pub struct Log(File);

impl Log {
    pub fn create(path: &Path, rules: &Rules, seed: &str, teams: &[String]) -> io::Result<Log> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let file = File::create_new(path)?;
        file.try_lock()?;
        let mut log = Log(file);
        log.line(&Header { rules: rules.clone(), seed: seed.into(), teams: teams.to_vec() })?;
        Ok(log)
    }

    /// Opens the log of a match that broke off, to go on with it. `watch` sees
    /// the match so far, as in `replay`. Also returns the seed.
    pub fn reopen(
        path: &Path,
        teams: &[String],
        watch: impl FnMut(&Game, &[Event]),
    ) -> Result<(Log, Game, String), String> {
        let wrong = |e: String| format!("{}: {e}", path.display());
        let header = read_header(path)?;
        if header.teams != teams {
            return Err(wrong("this match has other teams".into()));
        }
        let file = OpenOptions::new().append(true).open(path).map_err(|e| wrong(e.to_string()))?;
        file.try_lock().map_err(|_| wrong("another server is still using this log".into()))?;

        // A crash can cut the last line short. That tick never counted.
        let saved = std::fs::read(path).map_err(|e| wrong(e.to_string()))?;
        let whole = saved.iter().rposition(|&b| b == b'\n').map_or(0, |end| end + 1);
        if whole == 0 {
            return Err(wrong("not even the first line was saved, start a new match".into()));
        }
        file.set_len(whole as u64).map_err(|e| wrong(e.to_string()))?;
        Ok((Log(file), replay(path, watch)?, header.seed))
    }

    pub fn choice(&mut self, civ: usize, civ_type: &str) -> io::Result<()> {
        self.line(&Choice { civ, civ_type: civ_type.into() })
    }

    /// Saves a finished tick to disk before the next one opens.
    pub fn tick(
        &mut self,
        tick: u32,
        orders: BTreeMap<usize, Vec<Value>>,
        fingerprint: String,
    ) -> io::Result<()> {
        self.line(&Entry { tick, orders, fingerprint })
    }

    fn line(&mut self, value: &impl Serialize) -> io::Result<()> {
        let mut line = serde_json::to_vec(value)?;
        line.push(b'\n');
        self.0.write_all(&line)?;
        self.0.sync_data()
    }
}

/// Plays a log again, checking every tick, and returns the final state.
/// `watch` sees the starting position and then the result of every tick.
pub fn replay(path: &Path, mut watch: impl FnMut(&Game, &[Event])) -> Result<Game, String> {
    play_again(path, |game, events, _| watch(game, events))
}

fn read_header(path: &Path) -> Result<Header, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut line = String::new();
    BufReader::new(file).read_line(&mut line).map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|e| format!("{}: header: {e}", path.display()))
}

type SentOrders = BTreeMap<usize, Vec<Value>>;

fn play_again(
    path: &Path,
    mut watch: impl FnMut(&Game, &[Event], &SentOrders),
) -> Result<Game, String> {
    let header = read_header(path)?;
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lines = BufReader::new(file).lines().skip(1);
    let mut next = || lines.next().transpose().map_err(|e| e.to_string());

    let mut game = Game::new(header.rules, &header.teams, &header.seed)?;
    let mut started = false;
    while let Some(line) = next()? {
        if let (false, Ok(Choice { civ, civ_type })) = (started, serde_json::from_str(&line)) {
            let known = game.rules.civ_type(&civ_type).filter(|_| civ < game.civs.len());
            game.choose_type(civ, known.ok_or(format!("civ {civ} can't be {civ_type}"))?);
            continue;
        }
        let entry: Entry = serde_json::from_str(&line)
            .map_err(|e| format!("after tick {}: {e}", game.tick - 1))?;
        if !started {
            watch(&game, &[], &SentOrders::new());
            started = true;
        }
        if entry.tick != game.tick {
            return Err(format!("expected tick {}, found {}", game.tick, entry.tick));
        }
        let orders = entry
            .orders
            .iter()
            .map(|(&civ, orders)| (civ, orders.iter().map(parse_order).collect()))
            .collect();
        let events = game.step(&orders);
        if game.fingerprint() != entry.fingerprint {
            return Err(format!("tick {} gives a different result", entry.tick));
        }
        watch(&game, &events, &entry.orders);
    }
    if !started {
        watch(&game, &[], &SentOrders::new());
    }
    Ok(game)
}

/// One team's side of a match, for studying it afterwards: per tick, the state
/// its agent received, the orders it sent and the report it could ask for.
/// Nothing here goes beyond what the agent itself was told.
pub fn team_log(path: &Path, team: &str) -> Result<Vec<Value>, String> {
    let mut ticks: Vec<Value> = vec![];
    let mut found = false;
    play_again(path, |game, events, orders| {
        let Some(civ) = game.civs.iter().position(|c| c.name == team) else { return };
        found = true;
        // After its fall the agent hears nothing more.
        let gone = ticks.last().is_some_and(|last| last["state"]["you"]["status"] == "fallen");
        if gone {
            return;
        }
        if let Some(last) = ticks.last_mut() {
            last["sent"] = json!(orders.get(&civ));
            last["report"] = game.report(civ, events);
        }
        ticks.push(json!({ "state": game.view(civ), "sent": null, "report": null }));
    })?;
    if found {
        Ok(ticks)
    } else {
        Err(format!("there is no team {team} in this log"))
    }
}
