//! Audio control using wpctl (WirePlumber)
//!
//! Provides volume monitoring and control for PipeWire

use crate::state::DaemonState;
use anyhow::{Context, Result};
use std::process::Command;
use tokio::time::{interval, Duration};
use tracing::{debug, info, warn};

/// Get current volume (0-100) and mute state
pub fn get_volume() -> Result<(u8, bool)> {
    let output = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .context("Failed to run wpctl")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    // Output format: "Volume: 0.50" or "Volume: 0.50 [MUTED]"
    
    let muted = stdout.contains("[MUTED]");
    
    let volume = stdout
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<f32>().ok())
        .map(|v| (v * 100.0).round() as u8)
        .unwrap_or(0);

    Ok((volume, muted))
}

/// Set volume (0-100)
pub fn set_volume(volume: u8) -> Result<()> {
    let vol = (volume.min(150) as f32) / 100.0; // Allow up to 150%
    Command::new("wpctl")
        .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", vol)])
        .output()
        .context("Failed to set volume")?;
    Ok(())
}

/// Set mute state
pub fn set_mute(muted: bool) -> Result<()> {
    let arg = if muted { "1" } else { "0" };
    Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SINK@", arg])
        .output()
        .context("Failed to set mute")?;
    Ok(())
}

/// Toggle mute
pub fn toggle_mute() -> Result<()> {
    Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
        .output()
        .context("Failed to toggle mute")?;
    Ok(())
}

/// Increase volume by percentage
pub fn volume_up(percent: u8) -> Result<()> {
    Command::new("wpctl")
        .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{}%+", percent)])
        .output()
        .context("Failed to increase volume")?;
    Ok(())
}

/// Decrease volume by percentage
pub fn volume_down(percent: u8) -> Result<()> {
    Command::new("wpctl")
        .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{}%-", percent)])
        .output()
        .context("Failed to decrease volume")?;
    Ok(())
}

/// Run audio monitoring service
pub async fn run(state: DaemonState) -> Result<()> {
    info!("Starting audio monitor (wpctl)");

    // Get initial volume
    match get_volume() {
        Ok((vol, muted)) => {
            info!("Initial volume: {}%, muted: {}", vol, muted);
            state.set_volume(vol, muted).await;
        }
        Err(e) => {
            warn!("Failed to get initial volume: {}", e);
        }
    }

    // Poll for volume changes
    let mut poll_interval = interval(Duration::from_secs(1));
    let mut last_vol = 0u8;
    let mut last_muted = false;

    loop {
        poll_interval.tick().await;

        match get_volume() {
            Ok((vol, muted)) => {
                if vol != last_vol || muted != last_muted {
                    debug!("Volume changed: {}% -> {}%, muted: {}", last_vol, vol, muted);
                    state.set_volume(vol, muted).await;
                    last_vol = vol;
                    last_muted = muted;
                }
            }
            Err(e) => {
                debug!("Failed to get volume: {}", e);
            }
        }
    }
}
