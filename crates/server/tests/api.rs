//! The HTTP API, driven the way an agent drives it.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use server::{replay, router, team_log, Access, Log, Match, Options};
use sim::game::Game;
use sim::rules::Rules;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;
use tower::ServiceExt;

const TEAMS: usize = 5;

struct Server {
    api: Router,
    log: PathBuf,
}

/// A match of five teams that waits for the organizers to start it.
fn server(name: &str, fast: bool, edit: impl Fn(&mut Rules)) -> Server {
    let mut rules = Rules::from_toml(include_str!("../../../config/rules.toml")).unwrap();
    edit(&mut rules);
    let mut access = Access::for_practice(TEAMS);
    access.names.insert("team_02".into(), "Nova Squad".into());
    let teams: Vec<String> = access.teams.keys().cloned().collect();
    let log = std::env::temp_dir().join(format!("galactic-{name}-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let writer = Log::create(&log, &rules, "seed", &teams).unwrap();
    let game = Game::new(rules, &teams, "seed").unwrap();
    let options = Options { fast, start_when_ready: false, poll_limit: Duration::from_millis(600) };
    let running = Match::new(game, "seed".into(), access, Some(writer), options);
    tokio::spawn(running.clone().run());
    Server { api: router(running), log }
}

impl Server {
    async fn call(&self, method: &str, path: &str, token: &str, body: &str) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"))
            .header("Authorization", format!("Bearer {token}"))
            .body(Body::from(body.to_owned()))
            .unwrap();
        let response = self.api.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        self.call("GET", path, "practice-01", "").await
    }

    async fn act(&self, team: usize, tick: u64, actions: Value) -> (StatusCode, Value) {
        let body = json!({"tick": tick, "actions": actions}).to_string();
        self.call("POST", "/actions", &format!("practice-0{team}"), &body).await
    }

    async fn admin(&self, what: &str) -> StatusCode {
        self.call("POST", &format!("/admin/{what}"), "practice-admin", "").await.0
    }
}

fn slow(rules: &mut Rules) {
    (rules.clock.tick_ms, rules.clock.orders_ms) = (400, 300);
}

#[tokio::test]
async fn every_endpoint_needs_the_right_token() {
    let s = server("auth", false, slow);
    for path in ["/rules", "/match", "/state", "/report?tick=1"] {
        assert_eq!(s.call("GET", path, "nope", "").await.0, StatusCode::UNAUTHORIZED, "{path}");
    }
    for path in ["/spectate/map", "/spectate/tick"] {
        assert_eq!(s.get(path).await.0, StatusCode::UNAUTHORIZED, "agents can't watch");
        assert_eq!(s.call("GET", path, "practice-spectator", "").await.0, StatusCode::OK);
    }
    let (_, map) = s.call("GET", "/spectate/map", "practice-spectator", "").await;
    let names: Vec<_> = map["civs"].as_array().unwrap().iter().map(|c| &c["name"]).collect();
    assert_eq!(names[..2], ["team_01", "Nova Squad"]);
    let start = s.call("POST", "/admin/resume", "practice-01", "").await.0;
    assert_eq!(start, StatusCode::UNAUTHORIZED);
}

#[test]
fn event_tokens_must_be_safe() {
    let access = |tokens: [&str; 4]| {
        let [admin_token, spectator_token, a, b] = tokens.map(String::from);
        let teams = [("team_01".into(), a), ("team_02".into(), b)].into();
        Access { admin_token, spectator_token, teams, names: Default::default() }
    };
    assert_eq!(access(["w", "x", "y", "z"]).check(), Ok(()));
    assert!(access(["w", "x", "y", "y"]).check().is_err(), "shared");
    assert!(access(["w", "", "y", "z"]).check().is_err(), "empty");
    assert!(access(["w", "x", "practice-01", "z"]).check().is_err(), "easy to guess");
    assert!(access(["practice-admin", "x", "y", "z"]).check().is_err(), "easy to guess");
}

#[tokio::test]
async fn teams_choose_their_type_before_the_match() {
    let s = server("types", true, |r| r.clock.ticks = 4);
    let choose = |team: usize, body: Value| {
        let (s, token, body) = (&s, format!("practice-0{team}"), body.to_string());
        async move { s.call("POST", "/civ_type", &token, &body).await }
    };
    let warlord = json!({"type": "warlord"});
    assert_eq!(choose(1, json!({"type": "populist"})).await.0, StatusCode::OK);
    assert_eq!(choose(1, warlord.clone()).await, (StatusCode::OK, warlord.clone()), "changed");
    assert_eq!(choose(2, warlord.clone()).await.0, StatusCode::OK, "taken types are fine");
    for (body, error) in
        [(json!({"type": "wizard"}), "unknown_type"), (json!({"kind": 1}), "schema_violation")]
    {
        assert_eq!(choose(3, body).await, (StatusCode::BAD_REQUEST, json!({"error": error})));
    }

    s.admin("resume").await;
    let (_, state) = s.get("/state").await;
    assert_eq!(state["you"]["type"], "warlord");
    assert_eq!(state["fleets"][0]["strength"], 2471);
    let (_, map) = s.call("GET", "/spectate/map", "practice-spectator", "").await;
    let types: Vec<_> = map["civs"].as_array().unwrap().iter().map(|c| &c["type"]).collect();
    assert_eq!(types, ["warlord", "warlord", "balanced", "balanced", "balanced"]);
    let late = choose(3, warlord).await;
    assert_eq!(late, (StatusCode::CONFLICT, json!({"error": "match_started"})));

    play(&s, 1, 4).await;
    s.get("/state?after=4").await;
    let game = replay(&s.log, |_, _| ()).unwrap();
    let warlords = game.civs.iter().filter(|c| game.rules.civ_types[c.civ_type].name == "warlord");
    assert_eq!(warlords.count(), 2, "the log has the choices");
    std::fs::remove_file(&s.log).unwrap();
}

#[tokio::test]
async fn a_bot_that_crashed_misses_its_ticks_and_comes_back() {
    let s = server("absent", false, slow);
    s.admin("resume").await;
    let build = |state: &Value| {
        json!([{"type": "build", "planet": state["you"]["homeworld"],
                "unit": "warship", "quantity": 1}])
    };
    let (_, first) = s.get("/state").await;
    assert_eq!(s.act(1, 1, build(&first)).await.0, StatusCode::OK);
    // It is gone for ticks 2 and 3, and the match goes on without it.
    s.call("GET", "/state?after=3", "practice-02", "").await;
    s.call("GET", "/state?after=3", "practice-02", "").await;
    let (_, back) = s.get("/state").await;
    let tick = back["tick"].as_u64().unwrap();
    assert!(tick >= 3 && back["you"]["status"] == "active", "{tick}");
    assert_eq!(s.act(1, tick, build(&back)).await.0, StatusCode::OK);
}

#[tokio::test]
async fn an_agent_plays_a_tick() {
    let s = server("tick", false, slow);
    assert_eq!(s.get("/state").await.0, StatusCode::NO_CONTENT, "not started");
    assert_eq!(s.get("/match").await.1["state"], "waiting");
    assert_eq!(s.admin("resume").await, StatusCode::OK);

    let (_, state) = s.get("/state").await;
    assert_eq!((&state["tick"], &state["you"]["id"]), (&json!(1), &json!("team_01")));
    assert!(state["deadline_ms"].as_u64().unwrap() <= 300);

    let actions = json!([
        {"type": "invest", "track": "tech", "amount": 100},
        {"type": "invest", "track": "tech", "amount": 9999},
        {"type": "dance"},
    ]);
    let (status, reply) = s.act(1, 1, actions).await;
    assert_eq!(status, StatusCode::OK);
    let expected = json!([
        {"index": 0, "status": "accepted"},
        {"index": 1, "status": "rejected", "code": "insufficient_credits"},
        {"index": 2, "status": "rejected", "code": "unknown_action"},
    ]);
    assert_eq!(reply["orders"], expected);

    let (_, state) = s.get("/state?after=1").await;
    assert_eq!((&state["tick"], &state["last_orders"]), (&json!(2), &expected));
    assert_eq!(state["you"]["invested"]["tech"], 100);
    assert_eq!(s.get("/report?tick=1").await.1["orders"], expected);
    assert_eq!(s.get("/report?tick=9").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_last_valid_message_counts() {
    let s = server("resend", false, slow);
    s.admin("resume").await;
    s.get("/state").await;
    let invest = |n| json!([{"type": "invest", "track": "tech", "amount": n}]);
    s.act(1, 1, invest(10)).await;
    s.act(1, 1, invest(20)).await;
    let broken = s.call("POST", "/actions", "practice-01", "{").await;
    assert_eq!(broken, (StatusCode::BAD_REQUEST, json!({"error": "malformed_json"})));
    let early = s.act(1, 7, invest(30)).await;
    assert_eq!(early, (StatusCode::CONFLICT, json!({"error": "wrong_tick"})));

    let (_, state) = s.get("/state?after=1").await;
    assert_eq!(state["you"]["invested"]["tech"], 20);
    let late = s.act(1, 1, invest(30)).await;
    assert_eq!(late, (StatusCode::CONFLICT, json!({"error": "late_submission"})));
}

#[tokio::test]
async fn silent_agents_do_not_hold_up_a_tick_and_a_pause_does() {
    let s = server("pause", false, |r| (r.clock.tick_ms, r.clock.orders_ms) = (100, 60));
    s.admin("resume").await;
    let began = std::time::Instant::now();
    let third = s.call("GET", "/spectate/tick?after=2", "practice-admin", "").await.1;
    assert_eq!(third["tick"], 3);
    let took = began.elapsed().as_millis();
    assert!((255..500).contains(&took), "three ticks of 100 ms took {took} ms");

    s.admin("pause").await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let tick = s.get("/match").await.1["tick"].as_u64().unwrap();
    assert_eq!(s.get("/match").await.1["state"], "paused");
    assert_eq!(s.get(&format!("/state?after={}", tick - 1)).await.0, StatusCode::NO_CONTENT);
    s.admin("resume").await;
    assert_eq!(s.get(&format!("/state?after={}", tick - 1)).await.1["tick"], tick);
}

#[tokio::test]
async fn a_whole_match_runs_and_its_log_replays_exactly() {
    let s = server("whole", true, |r| {
        r.clock.ticks = 30;
        r.clock.audience_delay_ticks = 3;
        r.clock.tick_ms = 40;
    });
    s.admin("resume").await;
    for tick in 1..=30 {
        for team in 1..=TEAMS {
            let (status, state) = s
                .call(
                    "GET",
                    &format!("/state?after={}", tick - 1),
                    &format!("practice-0{team}"),
                    "",
                )
                .await;
            assert_eq!((status, &state["tick"]), (StatusCode::OK, &json!(tick)));
            let planet = &state["you"]["homeworld"];
            let build =
                json!([{"type": "build", "planet": planet, "unit": "warship", "quantity": 2}]);
            assert_eq!(s.act(team, tick, build).await.0, StatusCode::OK);
        }
    }
    let (_, last) = s.get("/state?after=30").await;
    assert_eq!(last["match"]["state"], "finished");
    let (_, info) = s.get("/match").await;
    assert_eq!((&info["state"], &info["seed"]), (&json!("finished"), &json!("seed")));
    assert_eq!(info["standings"].as_array().unwrap().len(), TEAMS);

    let path = "/spectate/tick?after=0";
    let (_, end) = s.call("GET", path, "practice-spectator", "").await;
    assert_eq!((&end["tick"], &end["state"]), (&json!(30), &json!("finished")));

    let mut ticks = 0;
    let game = replay(&s.log, |_, _| ticks += 1).unwrap();
    assert_eq!((ticks, game.tick), (31, 31));

    // Each team can study its own side of the match, and nobody else's.
    let lines = team_log(&s.log, "team_01").unwrap();
    assert_eq!(lines.len(), 31, "every tick, and the final state");
    assert_eq!(lines[4]["state"]["tick"], 5);
    assert_eq!(lines[4]["sent"][0]["type"], "build");
    assert_eq!(lines[4]["report"]["orders"][0]["status"], "accepted");
    assert_eq!(lines[30]["state"]["match"]["state"], "finished");
    assert_eq!((&lines[30]["sent"], &lines[30]["report"]), (&Value::Null, &Value::Null));
    let text = serde_json::to_string(&lines).unwrap();
    assert!(!text.contains("seed") && !text.contains("team_02"));
    assert!(team_log(&s.log, "nobody").is_err());

    // A changed order doesn't go unnoticed.
    let log = std::fs::read_to_string(&s.log).unwrap();
    std::fs::write(&s.log, log.replacen("\"quantity\":2", "\"quantity\":3", 1)).unwrap();
    assert!(replay(&s.log, |_, _| ()).err().unwrap().contains("tick 1 "));
    std::fs::remove_file(&s.log).unwrap();
}

#[tokio::test]
async fn the_audience_watches_a_few_ticks_behind_until_the_end() {
    let s = server("audience", false, |r| {
        (r.clock.ticks, r.clock.audience_delay_ticks) = (6, 3);
        (r.clock.tick_ms, r.clock.orders_ms) = (60, 30);
    });
    s.admin("resume").await;
    let live = s.call("GET", "/spectate/tick?after=5", "practice-admin", "").await.1;
    assert_eq!((&live["tick"], &live["state"]), (&json!(6), &json!("finished")));
    let mut seen = vec![];
    while seen.last() != Some(&6) {
        let path = format!("/spectate/tick?after={}", seen.last().unwrap_or(&0));
        let frame = s.call("GET", &path, "practice-spectator", "").await.1;
        seen.push(frame["tick"].as_u64().unwrap());
    }
    assert_eq!(seen, [3, 4, 5, 6]);
}

/// Every team builds two warships a tick, from `first` to `last`.
async fn play(s: &Server, first: u64, last: u64) {
    for tick in first..=last {
        for team in 1..=TEAMS {
            let path = format!("/state?after={}", tick - 1);
            let (_, state) = s.call("GET", &path, &format!("practice-0{team}"), "").await;
            let planet = &state["you"]["homeworld"];
            let build =
                json!([{"type": "build", "planet": planet, "unit": "warship", "quantity": 2}]);
            assert_eq!(s.act(team, tick, build).await.0, StatusCode::OK);
        }
    }
}

#[tokio::test]
async fn a_match_carries_on_after_a_crash() {
    let short = |r: &mut Rules| r.clock.ticks = 20;
    let whole = server("uninterrupted", true, short);
    whole.admin("resume").await;
    play(&whole, 1, 20).await;
    whole.get("/state?after=20").await;

    let crashed = server("crashed", true, short);
    crashed.admin("resume").await;
    play(&crashed, 1, 10).await;
    crashed.get("/state?after=10").await;
    // The server died while it was writing the next tick.
    let mut saved = std::fs::read(&crashed.log).unwrap();
    saved.extend(b"{\"tick\":11,\"ord");
    let log = crashed.log.with_extension("restored.jsonl");
    std::fs::write(&log, saved).unwrap();

    let options =
        Options { fast: true, start_when_ready: false, poll_limit: Duration::from_millis(600) };
    let running = Match::resume(&log, Access::for_practice(TEAMS), options).unwrap();
    tokio::spawn(running.clone().run());
    let restored = Server { api: router(running), log };
    let (_, info) = restored.get("/match").await;
    assert_eq!((&info["state"], &info["tick"]), (&json!("paused"), &json!(11)));
    assert_eq!(restored.get("/report?tick=3").await.1["orders"][0]["status"], "accepted");

    restored.admin("resume").await;
    play(&restored, 11, 20).await;
    restored.get("/state?after=20").await;
    let end = |s: &Server| replay(&s.log, |_, _| ()).unwrap().fingerprint();
    assert_eq!(end(&whole), end(&restored));

    let strangers = Access::for_practice(TEAMS + 1);
    let options = Options { fast: true, start_when_ready: false, poll_limit: Duration::ZERO };
    assert!(Match::resume(&restored.log, strangers, options).is_err(), "not the same teams");
    for s in [whole, crashed, restored] {
        std::fs::remove_file(s.log).unwrap();
    }
}

#[tokio::test]
async fn teams_are_held_to_ten_requests_a_second() {
    let s = server("rate", false, slow);
    let mut refused = 0;
    for _ in 0..20 {
        refused += (s.get("/match").await.0 == StatusCode::TOO_MANY_REQUESTS) as usize;
    }
    assert!((8..=10).contains(&refused), "{refused} of 20 refused");
    assert_eq!(s.call("GET", "/match", "practice-02", "").await.0, StatusCode::OK);
}

#[tokio::test]
async fn answers_are_compressed_only_for_bots_that_ask() {
    let s = server("gzip", true, |r| r.clock.ticks = 4);
    s.admin("resume").await;
    let get = |accept: Option<&'static str>| {
        let mut request = Request::builder()
            .uri("/api/v1/state")
            .header("Authorization", "Bearer practice-01")
            .body(Body::empty())
            .unwrap();
        if let Some(accept) = accept {
            request.headers_mut().insert("Accept-Encoding", accept.parse().unwrap());
        }
        let api = s.api.clone();
        async move {
            let response = api.oneshot(request).await.unwrap();
            let encoding = response.headers().get("Content-Encoding").cloned();
            (encoding, response.into_body().collect().await.unwrap().to_bytes())
        }
    };
    let state = |json: &[u8]| {
        let mut state: Value = serde_json::from_slice(json).unwrap();
        state.as_object_mut().unwrap().remove("deadline_ms").expect("a deadline");
        state
    };

    let (encoding, plain) = get(None).await;
    assert_eq!(encoding, None, "a bot that can't unpack it must still be able to play");
    let (encoding, small) = get(Some("gzip")).await;
    assert_eq!(encoding.unwrap(), "gzip");
    assert!(small.len() < plain.len(), "{} of {} bytes", small.len(), plain.len());
    let mut unpacked = vec![];
    flate2::read::GzDecoder::new(&small[..]).read_to_end(&mut unpacked).unwrap();
    assert_eq!(state(&unpacked), state(&plain));
    std::fs::remove_file(s.log).unwrap();
}
