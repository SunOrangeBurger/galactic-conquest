//! The real game engine and match server, for Python. No game logic here.

use contract::{parse_order, ParsedOrder};
use pyo3::exceptions::{PyIndexError, PyOSError, PyValueError};
use pyo3::prelude::*;
use pythonize::pythonize;
use serde_json::{json, Value};
use server::{router, Access, Match, Options};
use sim::game::{Event, Game};
use sim::rules::Rules;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Runtime;

fn read_rules(rules: &str) -> PyResult<Rules> {
    serde_json::from_str(rules).map_err(|e| PyValueError::new_err(format!("rules: {e}")))
}

/// The event's rules, as JSON.
#[pyfunction]
fn event_rules() -> PyResult<String> {
    let rules = Rules::from_toml(include_str!("../../config/rules.toml"));
    Ok(json!(rules.map_err(PyValueError::new_err)?).to_string())
}

/// One match in memory. Civs are numbered in the order of `names`.
#[pyclass]
struct Engine {
    game: Game,
    events: Vec<Event>,
}

impl Engine {
    fn check(&self, civ: usize) -> PyResult<usize> {
        match civ < self.game.civs.len() {
            true => Ok(civ),
            false => Err(PyIndexError::new_err("no such civ")),
        }
    }
}

#[pymethods]
impl Engine {
    /// `types` maps a civ to its starting type. The others get the default.
    #[new]
    fn new(
        py: Python<'_>,
        rules: &str,
        names: Vec<String>,
        seed: &str,
        types: BTreeMap<usize, String>,
    ) -> PyResult<Engine> {
        let rules = read_rules(rules)?;
        let mut game =
            py.detach(|| Game::new(rules, &names, seed)).map_err(PyValueError::new_err)?;
        for (civ, name) in types {
            let civ_type = game.rules.civ_type(&name);
            let civ_type = civ_type.filter(|_| civ < names.len()).ok_or_else(|| {
                PyValueError::new_err(format!("there is no starting type called {name:?}"))
            })?;
            game.choose_type(civ, civ_type);
        }
        Ok(Engine { game, events: vec![] })
    }

    /// Plays one tick. `orders` maps a civ to its list of orders, as JSON.
    fn step(&mut self, py: Python<'_>, orders: BTreeMap<usize, String>) -> PyResult<()> {
        let mut parsed: BTreeMap<usize, Vec<ParsedOrder>> = BTreeMap::new();
        for (civ, text) in orders {
            let list: Vec<Value> =
                serde_json::from_str(&text).map_err(|e| PyValueError::new_err(e.to_string()))?;
            parsed.insert(self.check(civ)?, list.iter().map(parse_order).collect());
        }
        self.events = py.detach(|| self.game.step(&parsed));
        Ok(())
    }

    #[getter]
    fn tick(&self) -> u32 {
        self.game.tick
    }

    /// Why the match ended, or None while it is running.
    #[getter]
    fn ended<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(pythonize(py, &self.game.ended)?)
    }

    /// What a civ's agent receives.
    fn view<'py>(&self, py: Python<'py>, civ: usize) -> PyResult<Bound<'py, PyAny>> {
        // By way of JSON values, so that lists stay lists instead of becoming tuples.
        Ok(pythonize(py, &json!(self.game.view(self.check(civ)?)))?)
    }

    /// CivScore, in thousandths.
    fn score(&self, civ: usize) -> PyResult<i64> {
        Ok(self.game.civs[self.check(civ)?].score)
    }

    fn fallen(&self, civ: usize) -> PyResult<Option<u32>> {
        Ok(self.game.civs[self.check(civ)?].fallen)
    }

    /// What happened to a civ on the last tick.
    fn report<'py>(&self, py: Python<'py>, civ: usize) -> PyResult<Bound<'py, PyAny>> {
        let civ = self.check(civ)?;
        let mine: Vec<Value> =
            self.events.iter().filter_map(|e| self.game.report_event(civ, e)).collect();
        let report = json!({
            "tick": self.game.tick - 1,
            "orders": self.game.civs[civ].last_orders,
            "events": mine,
        });
        Ok(pythonize(py, &report)?)
    }

    fn standings<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(pythonize(py, &self.game.standings())?)
    }

    fn civ_type(&self, civ: usize) -> PyResult<String> {
        let civ = &self.game.civs[self.check(civ)?];
        Ok(self.game.rules.civ_types[civ.civ_type].name.clone())
    }

    /// The first line of a dashboard recording.
    fn recording_map(&self) -> String {
        json!(self.game.spectate_map()).to_string()
    }

    /// One later line of a dashboard recording: the position now.
    fn recording_tick(&self) -> String {
        json!(self.game.spectate_tick(&self.events)).to_string()
    }

    fn fingerprint(&self) -> String {
        self.game.fingerprint()
    }
}

/// The event's match server, on this computer only.
#[pyclass]
struct PracticeServer {
    running: Arc<Match>,
    runtime: Option<Runtime>,
}

#[pymethods]
impl PracticeServer {
    /// Starts at once. The first tick opens when every team has connected.
    #[new]
    #[allow(clippy::too_many_arguments)]
    fn new(
        rules: &str,
        tokens: BTreeMap<String, String>,
        spectator_token: String,
        seed: String,
        port: u16,
        real_time: bool,
        names: BTreeMap<String, String>,
        dashboard: String,
    ) -> PyResult<PracticeServer> {
        let ids: Vec<String> = tokens.keys().cloned().collect();
        let game = Game::new(read_rules(rules)?, &ids, &seed).map_err(PyValueError::new_err)?;
        let access =
            Access { admin_token: "practice-admin".into(), spectator_token, teams: tokens, names };
        let options = Options {
            fast: !real_time,
            start_when_ready: true,
            poll_limit: Duration::from_secs(30),
        };
        let running = Match::new(game, seed, access, None, options);
        let app = router(running.clone())
            .fallback_service(tower_http::services::ServeDir::new(dashboard));

        let runtime = Runtime::new()?;
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind(("127.0.0.1", port)))
            .map_err(|e| PyOSError::new_err(format!("can't use port {port}: {e}")))?;
        runtime.spawn(async move { axum::serve(listener, app).await });
        runtime.spawn(running.clone().run());
        Ok(PracticeServer { running, runtime: Some(runtime) })
    }

    #[getter]
    fn finished(&self) -> bool {
        self.running.finished()
    }

    fn stop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

#[pymodule]
fn _engine(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(event_rules, m)?)?;
    m.add_class::<Engine>()?;
    m.add_class::<PracticeServer>()
}
