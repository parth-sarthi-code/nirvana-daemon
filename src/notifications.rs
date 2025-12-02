//! Desktop notifications service
//!
//! Implements org.freedesktop.Notifications D-Bus interface

use crate::state::{DaemonState, Notification};
use anyhow::Result;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::info;
use zbus::{interface, Connection};

static NOTIFICATION_ID: AtomicU32 = AtomicU32::new(1);

struct NotificationServer {
    state: DaemonState,
}

#[interface(name = "org.freedesktop.Notifications")]
impl NotificationServer {
    /// Get server capabilities
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".to_string(),
            "body-markup".to_string(),
            "icon-static".to_string(),
            "persistence".to_string(),
            "actions".to_string(),
        ]
    }

    /// Show a notification
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, zbus::zvariant::Value<'_>>,
        _expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id != 0 {
            replaces_id
        } else {
            NOTIFICATION_ID.fetch_add(1, Ordering::SeqCst)
        };

        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let notification = Notification {
            id,
            app_name,
            summary,
            body,
            icon: if app_icon.is_empty() {
                None
            } else {
                Some(app_icon)
            },
            timestamp,
        };

        info!("Notification {}: {} - {}", id, notification.app_name, notification.summary);
        self.state.add_notification(notification).await;

        id
    }

    /// Close a notification
    async fn close_notification(&self, id: u32) {
        self.state.close_notification(id).await;
    }

    /// Get server information
    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "nirvana-daemon".to_string(),
            "nirvana".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
            "1.2".to_string(), // Notification spec version
        )
    }
}

pub async fn run(state: DaemonState) -> Result<()> {
    let server = NotificationServer { state };

    let connection = Connection::session().await?;
    
    // Request the notification service name
    connection
        .request_name("org.freedesktop.Notifications")
        .await?;

    connection
        .object_server()
        .at("/org/freedesktop/Notifications", server)
        .await?;

    info!("Notification server started on D-Bus");

    // Keep running
    std::future::pending::<()>().await;
    Ok(())
}
