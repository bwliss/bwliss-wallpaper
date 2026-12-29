// SPDX-License-Identifier: MIT

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use bwliss_wallpaper::daemon::run_daemon;
use bwliss_wallpaper::protocol::{send_request, IpcRequest, IpcResponse};
use bwliss_wallpaper::transitions::TransitionKind;

const HELP: &str = "\
bwliss-wallpaper — native Wayland wallpaper daemon with GPU transitions

usage:
  bwliss-wallpaper daemon [--restore <path>]
  bwliss-wallpaper img <path> [options]
  bwliss-wallpaper query [--json]
  bwliss-wallpaper transitions
  bwliss-wallpaper clear [--color <#rrggbb>] [--outputs <a,b>]
  bwliss-wallpaper stop

options for `img`:
  --transition, --transition-type <id|csv|random>
  --duration, --transition-duration <seconds>
  --angle, --transition-angle <degrees>
  --origin, --transition-pos <x,y|center>
  --wave, --transition-wave <freq,amp>
  --fps, --transition-fps <15..240>
  --outputs, -o <csv>
  --from-black
";

fn main() {
    if let Err(err) = run() {
        eprintln!("bwliss-wallpaper: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        print!("{HELP}");
        return Ok(());
    };
    match cmd {
        "--help" | "-h" | "help" => {
            print!("{HELP}");
            Ok(())
        }
        "--version" | "-V" | "version" => {
            println!("bwliss-wallpaper {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "daemon" => {
            let mut restore = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--restore" => {
                        i += 1;
                        restore = args.get(i).map(PathBuf::from);
                    }
                    other => return Err(format!("unknown daemon option `{other}`")),
                }
                i += 1;
            }
            run_daemon(restore)
        }
        "transitions" => {
            for kind in TransitionKind::ALL {
                println!(
                    "{:<16} {:<12} {}",
                    kind.id(),
                    kind.group().label(),
                    kind.label()
                );
            }
            Ok(())
        }
        "query" => {
            let json = args.iter().any(|a| a == "--json");
            let resp = send_request(&IpcRequest::Query)
                .map_err(|e| format!("daemon not running ({e})"))?;
            match resp {
                IpcResponse::Status { outputs } => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&outputs).map_err(|e| e.to_string())?
                        );
                    } else {
                        for o in outputs {
                            let img = o
                                .image
                                .as_ref()
                                .map(|p| format!("image: {}", p.display()))
                                .unwrap_or_else(|| "none".to_owned());
                            println!("{}: {}x{}, scale: {}, {img}", o.name, o.width, o.height, o.scale);
                        }
                    }
                    Ok(())
                }
                IpcResponse::Err { error } => Err(error),
                _ => Ok(()),
            }
        }
        "stop" => {
            let _ = send_request(&IpcRequest::Stop)
                .map_err(|e| format!("daemon not running ({e})"))?;
            Ok(())
        }
        "clear" => {
            let mut outputs = Vec::new();
            let mut color = [0u8, 0u8, 0u8];
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--color" => {
                        i += 1;
                        if let Some(hex) = args.get(i) {
                            color = parse_hex_rgb(hex)?;
                        }
                    }
                    "--outputs" | "-o" => {
                        i += 1;
                        if let Some(csv) = args.get(i) {
                            outputs = split_csv(csv);
                        }
                    }
                    other => return Err(format!("unknown clear option `{other}`")),
                }
                i += 1;
            }
            match send_request(&IpcRequest::Clear { outputs, color })
                .map_err(|e| format!("daemon not running ({e})"))?
            {
                IpcResponse::Err { error } => Err(error),
                _ => Ok(()),
            }
        }
        "img" => {
            let Some(raw_path) = args.get(1) else {
                return Err("`img` requires a wallpaper path".to_owned());
            };
            let path = std::fs::canonicalize(raw_path)
                .map_err(|e| format!("resolve `{raw_path}`: {e}"))?;
            let mut outputs = Vec::new();
            let mut transitions = Vec::new();
            let mut duration_secs = None;
            let mut angle_deg = None;
            let mut origin = None;
            let mut wave = None;
            let mut fps = None;
            let mut from_black = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--transition" | "--transition-type" | "-t" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            transitions = split_csv(v);
                        }
                    }
                    "--duration" | "--transition-duration" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            duration_secs = Some(v.parse::<f32>().map_err(|e| format!("invalid duration: {e}"))?);
                        }
                    }
                    "--angle" | "--transition-angle" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            angle_deg = Some(v.parse::<f32>().map_err(|e| format!("invalid angle: {e}"))?);
                        }
                    }
                    "--origin" | "--transition-pos" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            origin = Some(parse_pair(v)?);
                        }
                    }
                    "--wave" | "--transition-wave" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            wave = Some(parse_pair(v)?);
                        }
                    }
                    "--fps" | "--transition-fps" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            fps = Some(v.parse::<u32>().map_err(|e| format!("invalid fps: {e}"))?);
                        }
                    }
                    "--outputs" | "-o" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            outputs = split_csv(v);
                        }
                    }
                    "--from-black" => from_black = true,
                    other => return Err(format!("unknown img option `{other}`")),
                }
                i += 1;
            }
            let req = IpcRequest::SetImage {
                path,
                outputs,
                transitions,
                duration_secs,
                angle_deg,
                origin,
                wave,
                fps,
                from_black,
            };
            let resp = match send_request(&req) {
                Ok(r) => r,
                Err(_) => {
                    ensure_daemon_started()?;
                    send_request(&req).map_err(|e| format!("send to daemon failed: {e}"))?
                }
            };
            match resp {
                IpcResponse::Err { error } => Err(error),
                IpcResponse::Ok { transition, .. } => {
                    if let Some(t) = transition {
                        println!("{t}");
                    }
                    Ok(())
                }
                _ => Ok(()),
            }
        }
        other => Err(format!("unknown subcommand `{other}` (try --help)")),
    }
}

fn ensure_daemon_started() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn().map_err(|e| format!("spawn daemon: {e}"))?;
    for _ in 0..25 {
        if send_request(&IpcRequest::Query).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    Err("bwliss-wallpaper daemon did not start in time".to_owned())
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_pair(raw: &str) -> Result<[f32; 2], String> {
    if raw.eq_ignore_ascii_case("center") {
        return Ok([0.5, 0.5]);
    }
    let mut parts = raw.split(',');
    let a = parts
        .next()
        .ok_or_else(|| format!("invalid pair `{raw}`"))?
        .trim()
        .parse::<f32>()
        .map_err(|e| format!("invalid pair `{raw}`: {e}"))?;
    let b = parts
        .next()
        .ok_or_else(|| format!("invalid pair `{raw}`"))?
        .trim()
        .parse::<f32>()
        .map_err(|e| format!("invalid pair `{raw}`: {e}"))?;
    Ok([a, b])
}

fn parse_hex_rgb(raw: &str) -> Result<[u8; 3], String> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() != 6 {
        return Err(format!("invalid color `{raw}` (expected #rrggbb)"));
    }
    let r = u8::from_str_radix(&s[0..2], 16).map_err(|_| format!("invalid color `{raw}`"))?;
    let g = u8::from_str_radix(&s[2..4], 16).map_err(|_| format!("invalid color `{raw}`"))?;
    let b = u8::from_str_radix(&s[4..6], 16).map_err(|_| format!("invalid color `{raw}`"))?;
    Ok([r, g, b])
}
