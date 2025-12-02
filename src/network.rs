//! Network status via NetworkManager D-Bus
//!
//! Monitors WiFi/Ethernet connectivity and signal strength

use crate::state::DaemonState;
use anyhow::Result;
use std::collections::HashMap;
use tokio::time::{interval, Duration};
use tracing::{debug, info, warn};
use zbus::{proxy, Connection};

/// Network connection state
#[derive(Debug, Clone, serde::Serialize, Default)]
pub struct NetworkState {
    pub connected: bool,
    pub connection_type: String, // "wifi", "ethernet", "none"
    pub ssid: Option<String>,
    pub signal_strength: u8, // 0-100
    pub ip_address: Option<String>,
}

/// NetworkManager state enum
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(u32)]
enum NMState {
    Unknown = 0,
    Asleep = 10,
    Disconnected = 20,
    Disconnecting = 30,
    Connecting = 40,
    ConnectedLocal = 50,
    ConnectedSite = 60,
    ConnectedGlobal = 70,
}

impl From<u32> for NMState {
    fn from(v: u32) -> Self {
        match v {
            0 => NMState::Unknown,
            10 => NMState::Asleep,
            20 => NMState::Disconnected,
            30 => NMState::Disconnecting,
            40 => NMState::Connecting,
            50 => NMState::ConnectedLocal,
            60 => NMState::ConnectedSite,
            70 => NMState::ConnectedGlobal,
            _ => NMState::Unknown,
        }
    }
}

#[proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager"
)]
trait NetworkManager {
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn primary_connection(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;

    #[zbus(property)]
    fn connectivity(&self) -> zbus::Result<u32>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.Connection.Active",
    default_service = "org.freedesktop.NetworkManager"
)]
trait ActiveConnection {
    #[zbus(property)]
    fn id(&self) -> zbus::Result<String>;

    #[zbus(property, name = "Type")]
    fn connection_type(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn devices(&self) -> zbus::Result<Vec<zbus::zvariant::OwnedObjectPath>>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.Device.Wireless",
    default_service = "org.freedesktop.NetworkManager"
)]
trait WirelessDevice {
    #[zbus(property)]
    fn active_access_point(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.AccessPoint",
    default_service = "org.freedesktop.NetworkManager"
)]
trait AccessPoint {
    #[zbus(property)]
    fn ssid(&self) -> zbus::Result<Vec<u8>>;

    #[zbus(property)]
    fn strength(&self) -> zbus::Result<u8>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.IP4Config",
    default_service = "org.freedesktop.NetworkManager"
)]
trait IP4Config {
    #[zbus(property)]
    fn address_data(&self) -> zbus::Result<Vec<HashMap<String, zbus::zvariant::OwnedValue>>>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.Device",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Device {
    #[zbus(property)]
    fn ip4_config(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;

    #[zbus(property)]
    fn device_type(&self) -> zbus::Result<u32>;
}

pub async fn run(state: DaemonState) -> Result<()> {
    info!("Starting network monitor");

    let connection = Connection::system().await?;
    let mut poll_interval = interval(Duration::from_secs(5));

    loop {
        poll_interval.tick().await;

        match get_network_state(&connection).await {
            Ok(net_state) => {
                state.set_network(net_state).await;
            }
            Err(e) => {
                debug!("Failed to get network state: {}", e);
            }
        }
    }
}

async fn get_network_state(connection: &Connection) -> Result<NetworkState> {
    let nm = NetworkManagerProxy::new(connection).await?;

    let nm_state: NMState = nm.state().await?.into();
    let connected = matches!(
        nm_state,
        NMState::ConnectedLocal | NMState::ConnectedSite | NMState::ConnectedGlobal
    );

    if !connected {
        return Ok(NetworkState {
            connected: false,
            connection_type: "none".to_string(),
            ..Default::default()
        });
    }

    let primary_path = nm.primary_connection().await?;
    if primary_path.as_str() == "/" {
        return Ok(NetworkState {
            connected: false,
            connection_type: "none".to_string(),
            ..Default::default()
        });
    }

    let active_conn = ActiveConnectionProxy::builder(connection)
        .path(primary_path.clone())?
        .build()
        .await?;

    let conn_type = active_conn.connection_type().await.unwrap_or_default();
    let devices = active_conn.devices().await.unwrap_or_default();

    let mut net_state = NetworkState {
        connected: true,
        connection_type: conn_type.clone(),
        ssid: None,
        signal_strength: 100,
        ip_address: None,
    };

    // Get IP address and WiFi info from first device
    if let Some(device_path) = devices.first() {
        let device = DeviceProxy::builder(connection)
            .path(device_path.clone())?
            .build()
            .await?;

        // Get IP address
        if let Ok(ip4_path) = device.ip4_config().await {
            if ip4_path.as_str() != "/" {
                if let Ok(ip4) = IP4ConfigProxy::builder(connection)
                    .path(ip4_path)?
                    .build()
                    .await
                {
                    if let Ok(addrs) = ip4.address_data().await {
                        if let Some(addr_map) = addrs.first() {
                            if let Some(addr) = addr_map.get("address") {
                                if let Ok(ip) = <String>::try_from(addr.clone()) {
                                    net_state.ip_address = Some(ip);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Get WiFi SSID and signal strength
        if conn_type == "802-11-wireless" {
            if let Ok(wireless) = WirelessDeviceProxy::builder(connection)
                .path(device_path.clone())?
                .build()
                .await
            {
                if let Ok(ap_path) = wireless.active_access_point().await {
                    if ap_path.as_str() != "/" {
                        if let Ok(ap) = AccessPointProxy::builder(connection)
                            .path(ap_path)?
                            .build()
                            .await
                        {
                            if let Ok(ssid_bytes) = ap.ssid().await {
                                net_state.ssid = Some(String::from_utf8_lossy(&ssid_bytes).to_string());
                            }
                            if let Ok(strength) = ap.strength().await {
                                net_state.signal_strength = strength;
                            }
                        }
                    }
                }
            }
            net_state.connection_type = "wifi".to_string();
        } else if conn_type == "802-3-ethernet" {
            net_state.connection_type = "ethernet".to_string();
        }
    }

    Ok(net_state)
}
