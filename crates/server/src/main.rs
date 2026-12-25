use clap::{Args, Parser, Subcommand};
use serde_json::json;
use server::{replay, router, team_log, views, Access, Log, Match, Options};
use sim::game::Game;
use sim::rules::Rules;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Parser)]
#[command(about = "The Galactic Hackathon game engine")]
enum Cli {
    /// Run a match.
    Serve(Serve),
    /// Play a match log again and check that every tick gives the same result.
    #[command(subcommand)]
    Replay(Replay),
}

#[derive(Args)]
struct Serve {
    #[arg(long, default_value = "config/rules.toml")]
    rules: PathBuf,
    /// JSON file with the teams and their tokens.
    #[arg(long, conflicts_with = "practice", required_unless_present = "practice")]
    teams: Option<PathBuf>,
    /// Make up this many teams instead, with tokens practice-01, practice-02...
    #[arg(long)]
    practice: Option<usize>,
    /// Only this computer can connect unless you pass 0.0.0.0:8080.
    #[arg(long, default_value = "127.0.0.1:8080")]
    listen: String,
    /// The secret seed. Random if left out.
    #[arg(long)]
    seed: Option<String>,
    /// Match length in ticks, instead of the one in the rules file.
    #[arg(long)]
    ticks: Option<u32>,
    /// Milliseconds per tick, instead of the number in the rules file.
    #[arg(long)]
    tick_ms: Option<u64>,
    /// Close each tick as soon as every agent has sent orders. For testing.
    #[arg(long)]
    fast: bool,
    /// Start once every team is connected, instead of waiting for an organizer.
    #[arg(long)]
    start_when_ready: bool,
    /// Stop the server when the match ends.
    #[arg(long)]
    exit_at_end: bool,
    /// Where to save the match log. It must not exist yet.
    #[arg(long)]
    log: PathBuf,
    /// Carry on with the match in --log after a crash, with its own rules.
    #[arg(long, conflicts_with_all = ["rules", "seed", "ticks", "tick_ms"])]
    resume: bool,
}

#[derive(Subcommand)]
enum Replay {
    /// Check the log and print the final standings.
    Check { log: PathBuf },
    /// Print what one team's agent received on one tick.
    State { log: PathBuf, team: String, tick: u32 },
    /// Write one log per team, with only what its own bot saw, sent and got back.
    Teams { log: PathBuf, folder: PathBuf },
    /// Measure how fast the engine works out this match.
    Speed { log: PathBuf },
    /// Write the dashboard's feed: the map on line 1, then one tick per line.
    Record { log: PathBuf, out: PathBuf },
}

fn main() {
    let result = match Cli::parse() {
        Cli::Serve(args) => serve(args),
        Cli::Replay(Replay::Check { log }) => replay(&log, |_, _| ()).map(|game| {
            println!("{} ticks replayed exactly", game.tick - 1);
            print_standings(&game);
        }),
        Cli::Replay(Replay::State { log, team, tick }) => print_state(&log, &team, tick),
        Cli::Replay(Replay::Teams { log, folder }) => write_team_logs(&log, &folder),
        Cli::Replay(Replay::Speed { log }) => speed(&log),
        Cli::Replay(Replay::Record { log, out }) => record(&log, &out),
    };
    if let Err(message) = result {
        eprintln!("error: {message}");
        std::process::exit(1);
    }
}

fn print_standings(game: &Game) {
    for s in game.standings() {
        let fell = s.fallen.map_or(String::new(), |t| format!("  fell on tick {t}"));
        let kind = &game.rules.civ_types[game.civs[s.civ].civ_type].name;
        let score = format!("{:.3}", s.score as f64 / 1000.0);
        println!(
            "{:>2}. {:<12} {kind:<14} {score:>10}  {:>3} planets{fell}",
            s.rank, s.name, s.planets
        );
    }
}

fn print_state(log: &Path, team: &str, tick: u32) -> Result<(), String> {
    let mut state = None;
    replay(log, |game, _| {
        let civ = game.civs.iter().position(|c| c.name == team);
        if let (true, Some(civ)) = (game.tick == tick, civ) {
            state = Some(json!(game.view(civ)));
        }
    })?;
    let state = state.ok_or("no such team or tick in this log")?;
    println!("{}", serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?);
    Ok(())
}

fn write_team_logs(log: &Path, folder: &Path) -> Result<(), String> {
    let game = replay(log, |_, _| ())?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    for civ in &game.civs {
        let path = folder.join(format!("{}.jsonl", civ.name));
        let lines: String =
            team_log(log, &civ.name)?.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(&path, lines).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("{}", path.display());
    }
    Ok(())
}

fn speed(log: &Path) -> Result<(), String> {
    let mut ticks: Vec<(Duration, Duration)> = vec![];
    let mut last = std::time::Instant::now();
    let game = replay(log, |game, _| {
        let rules = last.elapsed();
        let started = std::time::Instant::now();
        views(game);
        ticks.push((rules, started.elapsed()));
        last = std::time::Instant::now();
    })?;
    // The first one is the starting position, not a tick.
    ticks.remove(0);
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    let mean = |times: Duration| ms(times) / ticks.len() as f64;
    println!("{} civs, {} planets, {} ticks", game.civs.len(), game.planets.len(), ticks.len());
    println!("rules and log check  {:.2} ms a tick", mean(ticks.iter().map(|t| t.0).sum()));
    println!("all agents' views    {:.2} ms a tick", mean(ticks.iter().map(|t| t.1).sum()));
    let slowest = ticks.iter().map(|t| t.0 + t.1).max().unwrap_or_default();
    println!("slowest tick         {:.2} ms", ms(slowest));
    Ok(())
}

fn record(log: &Path, out: &Path) -> Result<(), String> {
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut out = BufWriter::new(file);
    let mut failed = None;
    let mut first = true;
    replay(log, |game, events| {
        let mut write = |line: serde_json::Value| writeln!(out, "{line}");
        let map = if first { write(json!(game.spectate_map())) } else { Ok(()) };
        first = false;
        if let Err(e) = map.and_then(|_| write(json!(game.spectate_tick(events)))) {
            failed = Some(e.to_string());
        }
    })?;
    out.flush().map_err(|e| e.to_string())?;
    failed.map_or(Ok(()), Err)
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

#[tokio::main]
async fn serve(args: Serve) -> Result<(), String> {
    let mut rules = Rules::from_toml(&read(&args.rules)?)?;
    rules.clock.ticks = args.ticks.unwrap_or(rules.clock.ticks);
    if let Some(tick_ms) = args.tick_ms {
        rules.clock.set_tick_ms(tick_ms)?;
    }
    let access: Access = match (&args.teams, args.practice) {
        (Some(path), _) => {
            let wrong = |e| format!("{}: {e}", path.display());
            let access: Access =
                serde_json::from_str(&read(path)?).map_err(|e| wrong(e.to_string()))?;
            access.check().map_err(wrong)?;
            access
        }
        (None, count) => Access::for_practice(count.unwrap_or_default()),
    };
    let options = Options {
        fast: args.fast,
        start_when_ready: args.start_when_ready,
        poll_limit: Duration::from_secs(30),
    };
    let running = if args.resume {
        let running = Match::resume(&args.log, access, options)?;
        println!("the match is restored, and paused until POST /api/v1/admin/resume");
        running
    } else {
        let teams: Vec<String> = access.teams.keys().cloned().collect();
        let seed = args.seed.unwrap_or_else(|| format!("{:032x}", rand::random::<u128>()));
        let log = Log::create(&args.log, &rules, &seed, &teams)
            .map_err(|e| format!("{}: {e}", args.log.display()))?;
        println!("seed hash {}", blake3::hash(seed.as_bytes()).to_hex());
        Match::new(Game::new(rules, &teams, &seed)?, seed, access, Some(log), options)
    };

    // The dashboard is plain files, with no secrets in them.
    let app =
        router(running.clone()).fallback_service(tower_http::services::ServeDir::new("dashboard"));
    let listener = tokio::net::TcpListener::bind(&args.listen)
        .await
        .map_err(|e| format!("can't listen on {}: {e}", args.listen))?;
    println!("listening on http://{}", args.listen);

    let server = tokio::spawn(async move { axum::serve(listener, app).tcp_nodelay(true).await });
    running.clone().run().await;
    println!("match finished");
    if args.exit_at_end {
        // Let agents fetch the final state.
        tokio::time::sleep(Duration::from_secs(1)).await;
        return Ok(());
    }
    server.await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}
