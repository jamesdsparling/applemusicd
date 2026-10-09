mod format;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use applemusicd_client::proto::{InsertAt, ItemId, PlayerStatus, RepeatMode, Topic};
use applemusicd_client::{Client, Error, Event, connect, default_socket_path};
use clap::{Parser, Subcommand};
use futures_lite::future;
use serde::Serialize;

#[derive(Parser)]
#[command(name = "amctl", version, about = "Control applemusicd")]
struct Cli {
    #[arg(long, global = true, env = "APPLEMUSICD_SOCKET")]
    socket: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    Status,
    Queue,
    Add {
        #[arg(required = true)]
        songs: Vec<String>,
        #[arg(long, conflicts_with = "next")]
        at: Option<u32>,
        #[arg(long)]
        next: bool,
    },
    Play {
        id: Option<ItemId>,
    },
    Pause,
    Toggle,
    Stop,
    Next,
    Prev,
    Seek {
        #[arg(allow_hyphen_values = true)]
        position: String,
    },
    Vol {
        #[arg(allow_hyphen_values = true)]
        volume: String,
    },
    Rm {
        #[arg(required = true)]
        ids: Vec<ItemId>,
    },
    Mv {
        id: ItemId,
        to: u32,
    },
    Clear,
    Watch,
    Search {
        #[arg(required = true)]
        term: Vec<String>,
    },
    Repeat {
        mode: RepeatArg,
    },
    Library {
        #[arg(long)]
        sync: bool,
    },
    Shuffle {
        state: OnOff,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum RepeatArg {
    Off,
    One,
    All,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum OnOff {
    On,
    Off,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn print_json<T: Serialize>(v: &T) {
    println!("{}", serde_json::to_string_pretty(v).expect("serializable"));
}

enum Failure {
    Usage(String),
    Client(Error),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Failure::Client(e)
    }
}

async fn show_status(c: &Client, json: bool) -> Result<(), Failure> {
    let s = c.status().await?;
    if json {
        print_json(&s);
        return Ok(());
    }
    print!("{}", format::status(&s, now_ms()));
    Ok(())
}

fn after_player_command(json: bool, s: PlayerStatus) -> Result<(), Failure> {
    if json {
        print_json(&s);
    } else {
        print!("{}", format::status(&s, now_ms()));
    }
    Ok(())
}

async fn run(c: Client, cmd: Command, json: bool) -> Result<(), Failure> {
    match cmd {
        Command::Status => show_status(&c, json).await,
        Command::Queue => {
            let q = c.queue().await?;
            if json {
                print_json(&q);
            } else {
                let s = c.status().await?;
                print!("{}", format::queue(&q, s.current_id));
            }
            Ok(())
        }
        Command::Add { songs, at, next } => {
            let uris = songs
                .iter()
                .map(|s| format::parse_uri(s))
                .collect::<Result<Vec<_>, _>>()
                .map_err(Failure::Usage)?;
            let at = if next {
                Some(InsertAt::NEXT)
            } else {
                at.map(InsertAt::Index)
            };
            let r = c.add(uris, at).await?;
            if json {
                print_json(&r);
            } else {
                let q = c.queue().await?;
                for id in &r.ids {
                    if let Some(item) = q.items.iter().find(|i| i.id == *id) {
                        println!("added {id}  {}", format::item_line(item));
                    }
                }
            }
            Ok(())
        }
        Command::Play { id } => {
            let s = c.play(id).await?;
            after_player_command(json, s)
        }
        Command::Pause => {
            let s = c.pause().await?;
            after_player_command(json, s)
        }
        Command::Toggle => {
            let s = c.toggle().await?;
            after_player_command(json, s)
        }
        Command::Stop => {
            let s = c.stop().await?;
            after_player_command(json, s)
        }
        Command::Next => {
            let s = c.next().await?;
            after_player_command(json, s)
        }
        Command::Prev => {
            let s = c.previous().await?;
            after_player_command(json, s)
        }
        Command::Seek { position } => {
            let params = format::parse_seek(&position).map_err(Failure::Usage)?;
            let s = c.seek(params).await?;
            after_player_command(json, s)
        }
        Command::Vol { volume } => {
            let target = parse_volume(&c, &volume).await?;
            let s = c.set_volume(target).await?;
            after_player_command(json, s)
        }
        Command::Rm { ids } => {
            let v = c.remove(ids).await?;
            if json {
                print_json(&v);
            }
            Ok(())
        }
        Command::Mv { id, to } => {
            let v = c.move_item(id, to).await?;
            if json {
                print_json(&v);
            }
            Ok(())
        }
        Command::Clear => {
            let v = c.clear().await?;
            if json {
                print_json(&v);
            }
            Ok(())
        }
        Command::Watch => watch(&c, json).await,
        Command::Library { sync } => {
            let s = if sync {
                c.library_sync().await?
            } else {
                c.library_status().await?
            };
            if json {
                print_json(&s);
            } else {
                print!("{}", format::library(&s));
            }
            Ok(())
        }
        Command::Repeat { mode } => {
            let mode = match mode {
                RepeatArg::Off => RepeatMode::Off,
                RepeatArg::One => RepeatMode::One,
                RepeatArg::All => RepeatMode::All,
            };
            let s = c.set_mode(Some(mode), None).await?;
            after_player_command(json, s)
        }
        Command::Shuffle { state } => {
            let s = c.set_mode(None, Some(matches!(state, OnOff::On))).await?;
            after_player_command(json, s)
        }
        Command::Search { term } => {
            let r = c.search(term.join(" "), None).await?;
            if json {
                print_json(&r);
            } else {
                print!("{}", format::search(&r));
            }
            Ok(())
        }
    }
}

async fn parse_volume(c: &Client, s: &str) -> Result<u8, Failure> {
    let bad = || Failure::Usage(format!("invalid volume {s:?}; use 0-100, +N or -N"));
    let (sign, digits) = match s.as_bytes().first() {
        Some(b'+') => (1i32, &s[1..]),
        Some(b'-') => (-1i32, &s[1..]),
        _ => (0, s),
    };
    let n: i32 = digits.parse().map_err(|_| bad())?;
    let target = if sign == 0 {
        n
    } else {
        c.status().await?.volume as i32 + sign * n
    };
    if sign == 0 && !(0..=100).contains(&target) {
        return Err(bad());
    }
    Ok(target.clamp(0, 100) as u8)
}

async fn watch(c: &Client, json: bool) -> Result<(), Failure> {
    c.subscribe(&[Topic::Player, Topic::Queue, Topic::Mixer, Topic::Library])
        .await?;
    let mut events = c.events();
    if !json {
        show_status(c, false).await?;
    }
    loop {
        let ev = match events.recv().await {
            Ok(ev) => ev,
            Err(applemusicd_client::RecvError::Overflowed(_)) => continue,
            Err(applemusicd_client::RecvError::Closed) => break,
        };
        if json {
            let (method, params) = match &ev {
                Event::Player(s) => ("player.changed", serde_json::to_value(s)),
                Event::Queue(v) => ("queue.changed", serde_json::to_value(v)),
                Event::Mixer(m) => ("mixer.changed", serde_json::to_value(m)),
                Event::Library(l) => ("library.changed", serde_json::to_value(l)),
                Event::Connected | Event::Disconnected | Event::Incompatible(_) => continue,
            };
            let params = params.expect("serializable");
            println!(
                "{}",
                serde_json::json!({ "method": method, "params": params })
            );
            continue;
        }
        match ev {
            Event::Player(_) => show_status(c, false).await?,
            Event::Queue(v) => println!("queue changed (version {})", v.version),
            Event::Mixer(m) => println!("volume {}%", m.volume),
            Event::Library(l) => print!("{}", format::library(&l.status)),
            Event::Connected | Event::Disconnected | Event::Incompatible(_) => {}
        }
    }
    Err(Failure::Client(Error::Disconnected))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let socket = cli.socket.unwrap_or_else(default_socket_path);
    let command = cli.command.unwrap_or(Command::Status);
    let json = cli.json;

    let result = future::block_on(async {
        let (client, conn) = connect(&socket).await.map_err(|e| {
            Failure::Usage(format!(
                "cannot connect to {}: {e} (is applemusicd running?)",
                socket.display()
            ))
        })?;
        let work = async {
            client
                .check_protocol()
                .await
                .map_err(|e| Failure::Usage(e.to_string()))?;
            run(client, command, json).await
        };
        let conn = async {
            conn.await?;
            Err(Failure::Client(Error::Disconnected))
        };
        future::or(work, conn).await
    });

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(m)) => {
            eprintln!("amctl: {m}");
            ExitCode::from(2)
        }
        Err(Failure::Client(e)) => {
            eprintln!("amctl: {e}");
            ExitCode::FAILURE
        }
    }
}
