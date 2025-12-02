//! Nirvana Daemon - System service for Nirvana Shell
//!
//! Handles:
//! - Niri IPC event streaming (workspaces, windows, focus)
//! - Audio control (PipeWire/PulseAudio)
//! - Desktop notifications (org.freedesktop.Notifications)
//! - Network status (NetworkManager D-Bus)
//! - Power/Battery status (UPower D-Bus)
//! - Clipboard management
//!
//! Exposes a Unix socket for QML to connect to.

mod audio;
mod clipboard;
mod network;
mod niri;
mod notifications;
mod power;
mod server;
mod state;

use anyhow::Result;
use tokio::signal;
use tracing::{info, warn, Level};
use tracing_subscriber::FmtSubscriber;

/// Socket path for QML clients
pub const SOCKET_PATH: &str = "/tmp/nirvana-daemon.sock";

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logging
    FmtSubscriber::builder()
        .with_max_level(Level::INFO)
        .with_target(false)
        .compact()
        .init();

    info!("Starting Nirvana Daemon v{}", env!("CARGO_PKG_VERSION"));

    // Initialize subsystems
    let state = state::DaemonState::new();

    // Spawn all services as independent tasks
    let state_niri = state.clone();
    tokio::spawn(async move {
        if let Err(e) = niri::run(state_niri).await {
            warn!("Niri IPC error (non-fatal): {}", e);
        }
    });

    let state_audio = state.clone();
    tokio::spawn(async move {
        if let Err(e) = audio::run(state_audio).await {
            warn!("Audio service error (non-fatal): {}", e);
        }
    });

    let state_notif = state.clone();
    tokio::spawn(async move {
        match notifications::run(state_notif).await {
            Ok(_) => {}
            Err(e) => {
                // Notification service is optional - another daemon might own the name
                warn!("Notification service unavailable: {} (another notification daemon may be running)", e);
            }
        }
    });

    let state_network = state.clone();
    tokio::spawn(async move {
        if let Err(e) = network::run(state_network).await {
            warn!("Network monitor error (non-fatal): {}", e);
        }
    });

    let state_power = state.clone();
    tokio::spawn(async move {
        if let Err(e) = power::run(state_power).await {
            warn!("Power monitor error (non-fatal): {}", e);
        }
    });

    // Server must be spawned but we also want to wait for ctrl+c
    let state_server = state.clone();
    let server_handle = tokio::spawn(async move {
        if let Err(e) = server::run(state_server).await {
            tracing::error!("Server error: {}", e);
        }
    });

    // Wait for shutdown signal
    signal::ctrl_c().await?;
    info!("Shutting down...");

    // Abort the server
    server_handle.abort();

    // Cleanup socket
    let _ = std::fs::remove_file(SOCKET_PATH);
    info!("Nirvana Daemon stopped");
    Ok(())
}
