//! Shared daemon state

use crate::network::NetworkState;
use crate::power::PowerState;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

/// Shared state across all daemon services
#[derive(Clone)]
pub struct DaemonState {
    inner: Arc<Inner>,
}

struct Inner {
    // Niri state
    pub workspaces: RwLock<Vec<WorkspaceInfo>>,
    pub windows: RwLock<Vec<WindowInfo>>,
    pub focused_window_id: RwLock<Option<u64>>,
    pub active_workspace_id: RwLock<Option<u64>>,
    #[allow(dead_code)]
    pub overview_open: RwLock<bool>,

    // Audio state
    pub volume: RwLock<u8>,
    pub muted: RwLock<bool>,

    // Network state
    pub network: RwLock<NetworkState>,

    // Power state
    pub power: RwLock<PowerState>,

    // Notifications
    pub notifications: RwLock<Vec<Notification>>,

    // Event broadcaster for clients
    pub event_tx: broadcast::Sender<DaemonEvent>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct WorkspaceInfo {
    pub id: u64,
    pub idx: u8,
    pub name: Option<String>,
    pub output: Option<String>,
    pub is_active: bool,
    pub is_focused: bool,
    pub is_urgent: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct WindowInfo {
    pub id: u64,
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub workspace_id: Option<u64>,
    pub is_focused: bool,
    pub is_floating: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub icon: Option<String>,
    pub timestamp: u64,
}

/// Events sent to QML clients
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", content = "data")]
#[allow(dead_code)]
pub enum DaemonEvent {
    // Niri events
    WorkspacesChanged(Vec<WorkspaceInfo>),
    WindowsChanged(Vec<WindowInfo>),
    FocusChanged { window_id: Option<u64> },
    WorkspaceActivated { id: u64, focused: bool },
    OverviewChanged { is_open: bool },

    // Audio events
    VolumeChanged { volume: u8, muted: bool },

    // Network events
    NetworkChanged(NetworkState),

    // Power events
    PowerChanged(PowerState),

    // Notification events
    NotificationAdded(Notification),
    NotificationClosed { id: u32 },
}

impl DaemonState {
    pub fn new() -> Self {
        let (event_tx, _) = broadcast::channel(64);

        Self {
            inner: Arc::new(Inner {
                workspaces: RwLock::new(Vec::new()),
                windows: RwLock::new(Vec::new()),
                focused_window_id: RwLock::new(None),
                active_workspace_id: RwLock::new(None),
                overview_open: RwLock::new(false),
                volume: RwLock::new(50),
                muted: RwLock::new(false),
                network: RwLock::new(NetworkState::default()),
                power: RwLock::new(PowerState::default()),
                notifications: RwLock::new(Vec::new()),
                event_tx,
            }),
        }
    }

    /// Subscribe to events
    pub fn subscribe(&self) -> broadcast::Receiver<DaemonEvent> {
        self.inner.event_tx.subscribe()
    }

    /// Broadcast event to all subscribers
    pub fn emit(&self, event: DaemonEvent) {
        match self.inner.event_tx.send(event) {
            Ok(n) => tracing::debug!("Event sent to {} subscribers", n),
            Err(_) => tracing::debug!("No subscribers for event"),
        }
    }

    // Getters
    pub async fn workspaces(&self) -> Vec<WorkspaceInfo> {
        self.inner.workspaces.read().await.clone()
    }

    pub async fn windows(&self) -> Vec<WindowInfo> {
        self.inner.windows.read().await.clone()
    }

    pub async fn volume(&self) -> (u8, bool) {
        let vol = *self.inner.volume.read().await;
        let muted = *self.inner.muted.read().await;
        (vol, muted)
    }

    // Setters
    pub async fn set_workspaces(&self, workspaces: Vec<WorkspaceInfo>) {
        *self.inner.workspaces.write().await = workspaces.clone();
        self.emit(DaemonEvent::WorkspacesChanged(workspaces));
    }

    pub async fn set_windows(&self, windows: Vec<WindowInfo>) {
        *self.inner.windows.write().await = windows.clone();
        self.emit(DaemonEvent::WindowsChanged(windows));
    }

    pub async fn set_focused_window(&self, id: Option<u64>) {
        *self.inner.focused_window_id.write().await = id;
        self.emit(DaemonEvent::FocusChanged { window_id: id });
    }

    pub async fn set_active_workspace(&self, id: u64, focused: bool) {
        *self.inner.active_workspace_id.write().await = Some(id);
        self.emit(DaemonEvent::WorkspaceActivated { id, focused });
    }

    #[allow(dead_code)]
    pub async fn set_overview(&self, is_open: bool) {
        *self.inner.overview_open.write().await = is_open;
        self.emit(DaemonEvent::OverviewChanged { is_open });
    }

    pub async fn set_volume(&self, volume: u8, muted: bool) {
        *self.inner.volume.write().await = volume;
        *self.inner.muted.write().await = muted;
        self.emit(DaemonEvent::VolumeChanged { volume, muted });
    }

    pub async fn network(&self) -> NetworkState {
        self.inner.network.read().await.clone()
    }

    pub async fn set_network(&self, network: NetworkState) {
        *self.inner.network.write().await = network.clone();
        self.emit(DaemonEvent::NetworkChanged(network));
    }

    pub async fn power(&self) -> PowerState {
        self.inner.power.read().await.clone()
    }

    pub async fn set_power(&self, power: PowerState) {
        *self.inner.power.write().await = power.clone();
        self.emit(DaemonEvent::PowerChanged(power));
    }

    pub async fn add_notification(&self, notif: Notification) {
        self.inner.notifications.write().await.push(notif.clone());
        self.emit(DaemonEvent::NotificationAdded(notif));
    }

    pub async fn close_notification(&self, id: u32) {
        self.inner.notifications.write().await.retain(|n| n.id != id);
        self.emit(DaemonEvent::NotificationClosed { id });
    }
}

impl Default for DaemonState {
    fn default() -> Self {
        Self::new()
    }
}
