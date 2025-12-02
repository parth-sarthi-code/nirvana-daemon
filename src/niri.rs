//! Niri IPC integration
//!
//! Connects to niri socket and streams workspace/window events

use crate::state::{DaemonState, WindowInfo, WorkspaceInfo};
use anyhow::{Context, Result};
use niri_ipc::{Event, Request, Response, Workspace, Window};
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

/// Get niri socket path from environment
fn socket_path() -> Result<String> {
    env::var("NIRI_SOCKET").context("NIRI_SOCKET not set - are you running under niri?")
}

/// Convert niri Workspace to our WorkspaceInfo
fn to_workspace_info(ws: &Workspace) -> WorkspaceInfo {
    WorkspaceInfo {
        id: ws.id,
        idx: ws.idx,
        name: ws.name.clone(),
        output: ws.output.clone(),
        is_active: ws.is_active,
        is_focused: ws.is_focused,
        is_urgent: false, // Not in older niri-ipc versions
    }
}

/// Convert niri Window to our WindowInfo
fn to_window_info(win: &Window) -> WindowInfo {
    WindowInfo {
        id: win.id,
        app_id: win.app_id.clone(),
        title: win.title.clone(),
        workspace_id: win.workspace_id,
        is_focused: win.is_focused,
        is_floating: false, // Not in older niri-ipc versions
    }
}

/// Niri events that we send to the main task
#[derive(Debug)]
enum NiriUpdate {
    Workspaces(Vec<WorkspaceInfo>),
    Windows(Vec<WindowInfo>),
    WorkspaceActivated { id: u64, focused: bool },
    WindowFocused(Option<u64>),
}

/// Run the niri IPC event stream
pub async fn run(state: DaemonState) -> Result<()> {
    let socket_path = socket_path()?;
    info!("Connecting to niri at {}", socket_path);

    // Channel for updates from blocking thread
    let (tx, mut rx) = mpsc::channel::<NiriUpdate>(100);

    // Spawn blocking task for niri IPC
    let tx_clone = tx.clone();
    tokio::task::spawn_blocking(move || {
        if let Err(e) = run_blocking(socket_path, tx_clone) {
            warn!("Niri IPC error: {}", e);
        }
    });

    // Process updates from the blocking task
    while let Some(update) = rx.recv().await {
        match update {
            NiriUpdate::Workspaces(ws) => {
                state.set_workspaces(ws).await;
            }
            NiriUpdate::Windows(wins) => {
                state.set_windows(wins).await;
            }
            NiriUpdate::WorkspaceActivated { id, focused } => {
                state.set_active_workspace(id, focused).await;
            }
            NiriUpdate::WindowFocused(id) => {
                state.set_focused_window(id).await;
            }
        }
    }

    Ok(())
}

fn run_blocking(socket_path: String, tx: mpsc::Sender<NiriUpdate>) -> Result<()> {
    let mut stream = UnixStream::connect(&socket_path)
        .context("Failed to connect to niri socket")?;

    // Request initial state
    let request = serde_json::to_string(&Request::Workspaces)?;
    writeln!(stream, "{}", request)?;
    stream.flush()?;

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    
    // Read workspaces response
    line.clear();
    reader.read_line(&mut line)?;
    if let Ok(reply) = serde_json::from_str::<Result<Response, String>>(&line) {
        if let Ok(Response::Workspaces(workspaces)) = reply {
            let ws_info: Vec<_> = workspaces.iter().map(to_workspace_info).collect();
            info!("Loaded {} workspaces", ws_info.len());
            let _ = tx.blocking_send(NiriUpdate::Workspaces(ws_info));
        }
    }

    // Request windows
    let request = serde_json::to_string(&Request::Windows)?;
    writeln!(stream, "{}", request)?;
    stream.flush()?;

    line.clear();
    reader.read_line(&mut line)?;
    if let Ok(reply) = serde_json::from_str::<Result<Response, String>>(&line) {
        if let Ok(Response::Windows(windows)) = reply {
            let win_info: Vec<_> = windows.iter().map(to_window_info).collect();
            info!("Loaded {} windows", win_info.len());
            let _ = tx.blocking_send(NiriUpdate::Windows(win_info));
        }
    }

    // Now request event stream
    let request = serde_json::to_string(&Request::EventStream)?;
    writeln!(stream, "{}", request)?;
    stream.flush()?;

    // Read initial response
    line.clear();
    reader.read_line(&mut line)?;
    debug!("Event stream started");

    // Process events
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            warn!("Niri socket closed");
            break;
        }

        let event: Event = match serde_json::from_str(&line) {
            Ok(e) => e,
            Err(e) => {
                debug!("Failed to parse event: {}", e);
                continue;
            }
        };

        // Send events through the channel
        match event {
            Event::WorkspacesChanged { workspaces } => {
                let ws_info: Vec<_> = workspaces.iter().map(to_workspace_info).collect();
                let _ = tx.blocking_send(NiriUpdate::Workspaces(ws_info));
            }
            Event::WorkspaceActivated { id, focused } => {
                let _ = tx.blocking_send(NiriUpdate::WorkspaceActivated { id, focused });
            }
            Event::WindowsChanged { windows } => {
                let win_info: Vec<_> = windows.iter().map(to_window_info).collect();
                let _ = tx.blocking_send(NiriUpdate::Windows(win_info));
            }
            Event::WindowOpenedOrChanged { window } => {
                // For single window updates, we need to handle it differently
                // Send as a full windows update after merging
                debug!("Window opened/changed: {:?}", window.id);
            }
            Event::WindowClosed { id } => {
                debug!("Window closed: {}", id);
            }
            Event::WindowFocusChanged { id } => {
                let _ = tx.blocking_send(NiriUpdate::WindowFocused(id));
            }
            _ => {
                debug!("Unhandled event: {:?}", event);
            }
        }
    }

    Ok(())
}
