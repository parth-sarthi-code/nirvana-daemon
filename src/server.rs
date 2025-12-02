//! Unix socket server for QML clients
//!
//! Protocol: JSON-RPC style over Unix socket
//! Each message is a JSON object on a single line

use crate::network::NetworkState;
use crate::power::PowerState;
use crate::state::DaemonState;
use crate::{clipboard, SOCKET_PATH};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tracing::{debug, info, warn};

/// Request from QML client
#[derive(Debug, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum ClientRequest {
    /// Subscribe to events
    Subscribe,
    /// Get current state snapshot
    GetState,
    
    // === Audio Control ===
    /// Set volume (0-150, allows boost)
    SetVolume { volume: u8 },
    /// Increase volume by percent (default 5)
    VolumeUp { percent: Option<u8> },
    /// Decrease volume by percent (default 5)
    VolumeDown { percent: Option<u8> },
    /// Toggle mute
    ToggleMute,
    /// Set mute state explicitly
    SetMute { muted: bool },
    
    // === Niri Control ===
    /// Focus workspace by id
    FocusWorkspace { id: u64 },
    /// Focus workspace by index (1-based)
    FocusWorkspaceByIndex { idx: u8 },
    /// Close window by id (or focused if None)
    CloseWindow { id: Option<u64> },
    /// Focus window by id
    FocusWindow { id: u64 },
    
    // === Clipboard ===
    /// Get clipboard text
    GetClipboard,
    /// Set clipboard text
    SetClipboard { text: String },
    /// Clear clipboard
    ClearClipboard,
    
    // === Network Control ===
    /// Toggle WiFi on/off
    ToggleWifi,
    /// Enable/disable WiFi
    SetWifi { enabled: bool },
    
    // === Power Control ===
    /// Suspend the system
    Suspend,
    /// Hibernate the system
    Hibernate,
    /// Power off
    PowerOff,
    /// Reboot
    Reboot,
    /// Lock screen
    LockScreen,
    
    // === Notifications ===
    /// Close notification
    CloseNotification { id: u32 },
    /// Close all notifications
    CloseAllNotifications,
}

/// Response to client
#[derive(Debug, Serialize)]
#[serde(tag = "type", content = "data")]
pub enum ClientResponse {
    Ok,
    Error { message: String },
    State(StateSnapshot),
    Clipboard { text: String },
    Event(crate::state::DaemonEvent),
}

/// Full state snapshot
#[derive(Debug, Serialize)]
pub struct StateSnapshot {
    pub workspaces: Vec<crate::state::WorkspaceInfo>,
    pub windows: Vec<crate::state::WindowInfo>,
    pub volume: u8,
    pub muted: bool,
    pub network: NetworkState,
    pub power: PowerState,
    pub notifications: Vec<crate::state::Notification>,
}

pub async fn run(state: DaemonState) -> Result<()> {
    // Remove existing socket
    let _ = std::fs::remove_file(SOCKET_PATH);

    let listener = UnixListener::bind(SOCKET_PATH)?;
    info!("Server listening on {}", SOCKET_PATH);

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let state = state.clone();
                tokio::spawn(async move {
                    if let Err(e) = handle_client(stream, state).await {
                        warn!("Client error: {}", e);
                    }
                });
            }
            Err(e) => {
                warn!("Accept error: {}", e);
            }
        }
    }
}

async fn handle_client(stream: UnixStream, state: DaemonState) -> Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let mut line = String::new();

    debug!("Client connected");

    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            debug!("Client disconnected");
            break;
        }

        let request: ClientRequest = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let resp = ClientResponse::Error {
                    message: format!("Invalid request: {}", e),
                };
                let json = serde_json::to_string(&resp)?;
                writer.write_all(json.as_bytes()).await?;
                writer.write_all(b"\n").await?;
                continue;
            }
        };

        let response = handle_request(request, &state).await;
        let json = serde_json::to_string(&response)?;
        writer.write_all(json.as_bytes()).await?;
        writer.write_all(b"\n").await?;

        // If subscribed, start streaming events
        if matches!(response, ClientResponse::Ok) {
            // Start event stream
            let mut rx = state.subscribe();
            loop {
                match rx.recv().await {
                    Ok(event) => {
                        let resp = ClientResponse::Event(event);
                        let json = serde_json::to_string(&resp)?;
                        if writer.write_all(json.as_bytes()).await.is_err() {
                            break;
                        }
                        if writer.write_all(b"\n").await.is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            break;
        }
    }

    Ok(())
}

async fn handle_request(request: ClientRequest, state: &DaemonState) -> ClientResponse {
    match request {
        ClientRequest::Subscribe => ClientResponse::Ok,
        
        ClientRequest::GetState => {
            let (volume, muted) = state.volume().await;
            ClientResponse::State(StateSnapshot {
                workspaces: state.workspaces().await,
                windows: state.windows().await,
                volume,
                muted,
                network: state.network().await,
                power: state.power().await,
                notifications: Vec::new(),
            })
        }
        
        // === Audio Control ===
        ClientRequest::SetVolume { volume } => {
            if let Err(e) = crate::audio::set_volume(volume) {
                return ClientResponse::Error { message: e.to_string() };
            }
            // State will be updated by audio monitor
            ClientResponse::Ok
        }
        
        ClientRequest::VolumeUp { percent } => {
            if let Err(e) = crate::audio::volume_up(percent.unwrap_or(5)) {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::VolumeDown { percent } => {
            if let Err(e) = crate::audio::volume_down(percent.unwrap_or(5)) {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::ToggleMute => {
            if let Err(e) = crate::audio::toggle_mute() {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::SetMute { muted } => {
            if let Err(e) = crate::audio::set_mute(muted) {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        // === Niri Control ===
        ClientRequest::FocusWorkspace { id } => {
            if let Err(e) = focus_workspace_niri(id).await {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::FocusWorkspaceByIndex { idx } => {
            if let Err(e) = focus_workspace_by_index_niri(idx).await {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::CloseWindow { id } => {
            if let Err(e) = close_window_niri(id).await {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::FocusWindow { id } => {
            if let Err(e) = focus_window_niri(id).await {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        // === Clipboard ===
        ClientRequest::GetClipboard => {
            match clipboard::get_text() {
                Ok(text) => ClientResponse::Clipboard { text },
                Err(e) => ClientResponse::Error { message: e.to_string() },
            }
        }
        
        ClientRequest::SetClipboard { text } => {
            match clipboard::set_text(&text) {
                Ok(_) => ClientResponse::Ok,
                Err(e) => ClientResponse::Error { message: e.to_string() },
            }
        }
        
        ClientRequest::ClearClipboard => {
            match clipboard::clear() {
                Ok(_) => ClientResponse::Ok,
                Err(e) => ClientResponse::Error { message: e.to_string() },
            }
        }
        
        // === Network Control ===
        ClientRequest::ToggleWifi => {
            if let Err(e) = toggle_wifi().await {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::SetWifi { enabled } => {
            if let Err(e) = set_wifi(enabled).await {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        // === Power Control ===
        ClientRequest::Suspend => {
            if let Err(e) = run_power_command("suspend") {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::Hibernate => {
            if let Err(e) = run_power_command("hibernate") {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::PowerOff => {
            if let Err(e) = run_power_command("poweroff") {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::Reboot => {
            if let Err(e) = run_power_command("reboot") {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        ClientRequest::LockScreen => {
            // Use niri's lock or loginctl
            if let Err(e) = lock_screen().await {
                return ClientResponse::Error { message: e.to_string() };
            }
            ClientResponse::Ok
        }
        
        // === Notifications ===
        ClientRequest::CloseNotification { id } => {
            state.close_notification(id).await;
            ClientResponse::Ok
        }
        
        ClientRequest::CloseAllNotifications => {
            // TODO: Implement close all
            ClientResponse::Ok
        }
    }
}

/// Focus workspace via niri IPC
async fn focus_workspace_niri(id: u64) -> Result<()> {
    use niri_ipc::{Action, Request, WorkspaceReferenceArg};
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    let socket_path = std::env::var("NIRI_SOCKET")?;
    let mut stream = UnixStream::connect(socket_path)?;
    
    let action = Action::FocusWorkspace {
        reference: WorkspaceReferenceArg::Id(id),
    };
    let request = Request::Action(action);
    let json = serde_json::to_string(&request)?;
    
    writeln!(stream, "{}", json)?;
    stream.flush()?;
    
    Ok(())
}

/// Focus workspace by index via niri IPC
async fn focus_workspace_by_index_niri(idx: u8) -> Result<()> {
    use niri_ipc::{Action, Request, WorkspaceReferenceArg};
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    let socket_path = std::env::var("NIRI_SOCKET")?;
    let mut stream = UnixStream::connect(socket_path)?;
    
    let action = Action::FocusWorkspace {
        reference: WorkspaceReferenceArg::Index(idx),
    };
    let request = Request::Action(action);
    let json = serde_json::to_string(&request)?;
    
    writeln!(stream, "{}", json)?;
    stream.flush()?;
    
    Ok(())
}

/// Close window via niri IPC
async fn close_window_niri(id: Option<u64>) -> Result<()> {
    use niri_ipc::{Action, Request};
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    let socket_path = std::env::var("NIRI_SOCKET")?;
    let mut stream = UnixStream::connect(socket_path)?;
    
    let action = Action::CloseWindow { id };
    let request = Request::Action(action);
    let json = serde_json::to_string(&request)?;
    
    writeln!(stream, "{}", json)?;
    stream.flush()?;
    
    Ok(())
}

/// Focus window via niri IPC
async fn focus_window_niri(id: u64) -> Result<()> {
    use niri_ipc::{Action, Request};
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    let socket_path = std::env::var("NIRI_SOCKET")?;
    let mut stream = UnixStream::connect(socket_path)?;
    
    let action = Action::FocusWindow { id };
    let request = Request::Action(action);
    let json = serde_json::to_string(&request)?;
    
    writeln!(stream, "{}", json)?;
    stream.flush()?;
    
    Ok(())
}

/// Toggle WiFi via nmcli
async fn toggle_wifi() -> Result<()> {
    use std::process::Command;
    
    // Get current state
    let output = Command::new("nmcli")
        .args(["radio", "wifi"])
        .output()?;
    
    let current = String::from_utf8_lossy(&output.stdout);
    let new_state = if current.trim() == "enabled" { "off" } else { "on" };
    
    Command::new("nmcli")
        .args(["radio", "wifi", new_state])
        .output()?;
    
    Ok(())
}

/// Set WiFi state via nmcli
async fn set_wifi(enabled: bool) -> Result<()> {
    use std::process::Command;
    
    let state = if enabled { "on" } else { "off" };
    Command::new("nmcli")
        .args(["radio", "wifi", state])
        .output()?;
    
    Ok(())
}

/// Run power command via systemctl
fn run_power_command(cmd: &str) -> Result<()> {
    use std::process::Command;
    
    Command::new("systemctl")
        .arg(cmd)
        .output()?;
    
    Ok(())
}

/// Lock screen via loginctl or niri
async fn lock_screen() -> Result<()> {
    use std::process::Command;
    
    // Try niri msg action do-screen-transition first, then loginctl
    let niri_result = Command::new("niri")
        .args(["msg", "action", "do-screen-transition", "--delay-ms", "0"])
        .output();
    
    if niri_result.is_err() {
        Command::new("loginctl")
            .arg("lock-session")
            .output()?;
    }
    
    Ok(())
}
