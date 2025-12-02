# Nirvana Daemon - Technical Report

**Version:** 0.1.0  
**Author:** Parth Sarthi  
**Date:** December 3, 2025  
**License:** MIT

---

## Overview

`nirvana-daemon` is a high-performance Rust daemon that provides unified system services for Nirvana Shell (Quickshell + Niri). It replaces multiple standalone daemons with a single, efficient binary.

## Build Statistics

| Metric | Value |
|--------|-------|
| **Binary Size** | 3.1 MB (stripped, LTO) |
| **Lines of Code** | 1,687 |
| **Source Files** | 9 |
| **Dependencies** | 8 direct, 82 total |
| **Build Time** | ~55s (clean build) |

## Architecture

```
nirvana-daemon
├── main.rs          (103 LOC) - Entry point, service orchestration
├── state.rs         (212 LOC) - Shared state, event broadcasting
├── server.rs        (493 LOC) - Unix socket API server
├── niri.rs          (185 LOC) - Niri IPC event streaming
├── network.rs       (246 LOC) - NetworkManager D-Bus integration
├── power.rs         (179 LOC) - UPower D-Bus integration
├── audio.rs         (117 LOC) - wpctl (WirePlumber) control
├── notifications.rs (110 LOC) - D-Bus notification server
└── clipboard.rs     ( 42 LOC) - wl-clipboard wrapper
```

## Services

### 1. Niri IPC (niri.rs)
- **Read:** Workspaces, windows, focus state
- **Write:** Focus workspace, close window, focus window
- **Events:** WorkspacesChanged, WindowsChanged, FocusChanged

### 2. Audio (audio.rs)
- **Read:** Volume (0-100%), mute state
- **Write:** SetVolume, VolumeUp, VolumeDown, ToggleMute, SetMute
- **Backend:** wpctl (WirePlumber/PipeWire)
- **Polling:** 1 second interval

### 3. Network (network.rs)
- **Read:** Connected, type (wifi/ethernet), SSID, signal strength, IP
- **Write:** ToggleWifi, SetWifi
- **Backend:** NetworkManager D-Bus
- **Polling:** 5 second interval

### 4. Power (power.rs)
- **Read:** On battery, percentage, state, time remaining
- **Write:** Suspend, Hibernate, PowerOff, Reboot, LockScreen
- **Backend:** UPower D-Bus, systemctl
- **Polling:** 10 second interval

### 5. Notifications (notifications.rs)
- **Interface:** org.freedesktop.Notifications (D-Bus)
- **Events:** NotificationAdded, NotificationClosed
- **Replaces:** mako, dunst, etc.

### 6. Clipboard (clipboard.rs)
- **Read:** GetClipboard
- **Write:** SetClipboard, ClearClipboard
- **Backend:** wl-copy, wl-paste

## Socket Protocol

**Socket Path:** `/tmp/nirvana-daemon.sock`  
**Format:** JSON-RPC style, newline-delimited

### Request Examples
```json
{"method": "GetState"}
{"method": "Subscribe"}
{"method": "SetVolume", "params": {"volume": 50}}
{"method": "VolumeUp", "params": {"percent": 5}}
{"method": "ToggleMute"}
{"method": "FocusWorkspace", "params": {"id": 3}}
{"method": "ToggleWifi"}
{"method": "Suspend"}
{"method": "SetClipboard", "params": {"text": "Hello"}}
```

### Response Format
```json
{"type": "Ok"}
{"type": "Error", "data": {"message": "..."}}
{"type": "State", "data": {...}}
{"type": "Clipboard", "data": {"text": "..."}}
{"type": "Event", "data": {...}}
```

### Event Types
```json
{"type": "WorkspacesChanged", "data": [...]}
{"type": "WindowsChanged", "data": [...]}
{"type": "FocusChanged", "data": {"window_id": 8}}
{"type": "VolumeChanged", "data": {"volume": 50, "muted": false}}
{"type": "NetworkChanged", "data": {"connected": true, "ssid": "WiFi", ...}}
{"type": "PowerChanged", "data": {"percentage": 85, "state": "discharging", ...}}
{"type": "NotificationAdded", "data": {"id": 1, "summary": "...", ...}}
{"type": "NotificationClosed", "data": {"id": 1}}
```

## Dependencies

| Crate | Version | Purpose |
|-------|---------|---------|
| tokio | 1.x | Async runtime |
| niri-ipc | 0.1 | Niri compositor IPC |
| zbus | 5.x | D-Bus (notifications, network, power) |
| serde/serde_json | 1.x | JSON serialization |
| tracing | 0.1 | Structured logging |
| anyhow | 1.x | Error handling |
| thiserror | 2.x | Custom error types |

## Runtime Requirements

- **Compositor:** Niri (with NIRI_SOCKET env)
- **Audio:** PipeWire + WirePlumber (wpctl)
- **Network:** NetworkManager
- **Power:** UPower, systemd
- **Clipboard:** wl-clipboard

## Installation

```bash
# Build
cd daemon && cargo build --release

# Install systemd service
./install.sh

# Enable
systemctl --user enable --now nirvana-daemon
```

## Performance

- **Memory:** ~8-10 MB RSS
- **CPU:** <1% idle (polling only)
- **Startup:** <100ms to socket ready

## API Summary

| Category | Read Methods | Control Methods |
|----------|--------------|-----------------|
| Audio | volume, muted | SetVolume, VolumeUp/Down, ToggleMute, SetMute |
| Niri | workspaces, windows | FocusWorkspace, FocusWindow, CloseWindow |
| Network | connected, ssid, signal, ip | ToggleWifi, SetWifi |
| Power | percentage, state, on_battery | Suspend, Hibernate, PowerOff, Reboot, Lock |
| Clipboard | GetClipboard | SetClipboard, ClearClipboard |
| Notifications | (via events) | CloseNotification, CloseAllNotifications |

---

## Changelog

### v0.1.0 (2025-12-03)
- Initial release
- Niri IPC integration
- Audio control via wpctl
- Network status via NetworkManager D-Bus
- Power status via UPower D-Bus
- Full notification daemon (replaces mako)
- Clipboard support via wl-clipboard
- Unix socket API for QML clients
