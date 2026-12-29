// SPDX-License-Identifier: MIT

pub mod config;
pub mod daemon;
pub mod image_io;
pub mod protocol;
pub mod transitions;

pub use config::{
    cache_dir, current_wallpaper_path, load_config, resolve_prefs_transition_selection,
    save_config, WallpaperConfig,
};
pub use protocol::{IpcRequest, IpcResponse, OutputStatus, socket_path};
pub use transitions::{
    TransitionGroup, TransitionKind, TransitionParams, TransitionSelection, TransitionUniforms,
    TRANSITION_WGSL,
};
