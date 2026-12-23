//! The match log: enough to replay every tick exactly.

use contract::parse_order;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sim::game::{Event, Game};
use sim::rules::Rules;
use std::collections::BTreeMap;
use std::fs::File;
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

pub struct Log(File);

impl Log {
    pub fn create(path: &Path, rules: &Rules, seed: &str, teams: &[String]) -> io::Result<Log> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut log = Log(File::create_new(path)?);
        log.line(&Header { rules: rules.clone(), seed: seed.into(), teams: teams.to_vec() })?;
        Ok(log)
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

type SentOrders = BTreeMap<usize, Vec<Value>>;

fn play_again(
    path: &Path,
    mut watch: impl FnMut(&Game, &[Event], &SentOrders),
) -> Result<Game, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lines = BufReader::new(file).lines();
    let mut next = || lines.next().transpose().map_err(|e| e.to_string());

    let header = next()?.ok_or("the log is empty")?;
    let header: Header = serde_json::from_str(&header).map_err(|e| format!("header: {e}"))?;
    let mut game = Game::new(header.rules, &header.teams, &header.seed)?;
    watch(&game, &[], &SentOrders::new());
    while let Some(line) = next()? {
        let entry: Entry = serde_json::from_str(&line)
            .map_err(|e| format!("after tick {}: {e}", game.tick - 1))?;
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
