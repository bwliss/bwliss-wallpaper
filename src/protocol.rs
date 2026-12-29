// SPDX-License-Identifier: MIT

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub fn socket_path() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".to_owned());
    let safe_display: String = display
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    runtime.join(format!("bwliss-wallpaper-{safe_display}.sock"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum IpcRequest {
    SetImage {
        path: PathBuf,
        #[serde(default)]
        outputs: Vec<String>,
        #[serde(default)]
        transitions: Vec<String>,
        #[serde(default)]
        duration_secs: Option<f32>,
        #[serde(default)]
        angle_deg: Option<f32>,
        #[serde(default)]
        origin: Option<[f32; 2]>,
        #[serde(default)]
        wave: Option<[f32; 2]>,
        #[serde(default)]
        fps: Option<u32>,
        #[serde(default)]
        from_black: bool,
    },
    Clear {
        #[serde(default)]
        outputs: Vec<String>,
        #[serde(default)]
        color: [u8; 3],
    },
    Query,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputStatus {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub scale: i32,
    pub image: Option<PathBuf>,
    pub transitioning: bool,
    pub last_transition: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum IpcResponse {
    Ok {
        #[serde(default)]
        message: Option<String>,
        #[serde(default)]
        transition: Option<String>,
    },
    Status {
        outputs: Vec<OutputStatus>,
    },
    Err {
        error: String,
    },
}

pub fn send_request(req: &IpcRequest) -> io::Result<IpcResponse> {
    let sock = socket_path();
    let mut stream = UnixStream::connect(&sock)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut line = serde_json::to_string(req).map_err(io::Error::other)?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    reader.read_line(&mut resp_line)?;
    if resp_line.trim().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "empty response from bwliss-wallpaper daemon",
        ));
    }
    serde_json::from_str(&resp_line).map_err(io::Error::other)
}
