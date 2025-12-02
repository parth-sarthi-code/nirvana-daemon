//! Power/Battery status via UPower D-Bus
//!
//! Monitors battery percentage, charging state, time remaining

use crate::state::DaemonState;
use anyhow::Result;
use tokio::time::{interval, Duration};
use tracing::{debug, info};
use zbus::{proxy, Connection};

/// Battery/Power state
#[derive(Debug, Clone, serde::Serialize, Default)]
pub struct PowerState {
    pub on_battery: bool,
    pub percentage: f64,
    pub state: String, // "charging", "discharging", "full", "empty", "pending-charge"
    pub time_to_empty: i64, // seconds, 0 if charging
    pub time_to_full: i64,  // seconds, 0 if discharging
    pub icon_name: String,
}

/// UPower battery state enum
#[derive(Debug, Clone, Copy)]
#[repr(u32)]
enum BatteryState {
    Unknown = 0,
    Charging = 1,
    Discharging = 2,
    Empty = 3,
    FullyCharged = 4,
    PendingCharge = 5,
    PendingDischarge = 6,
}

impl From<u32> for BatteryState {
    fn from(v: u32) -> Self {
        match v {
            1 => BatteryState::Charging,
            2 => BatteryState::Discharging,
            3 => BatteryState::Empty,
            4 => BatteryState::FullyCharged,
            5 => BatteryState::PendingCharge,
            6 => BatteryState::PendingDischarge,
            _ => BatteryState::Unknown,
        }
    }
}

impl BatteryState {
    fn as_str(&self) -> &'static str {
        match self {
            BatteryState::Unknown => "unknown",
            BatteryState::Charging => "charging",
            BatteryState::Discharging => "discharging",
            BatteryState::Empty => "empty",
            BatteryState::FullyCharged => "full",
            BatteryState::PendingCharge => "pending-charge",
            BatteryState::PendingDischarge => "pending-discharge",
        }
    }
}

#[proxy(
    interface = "org.freedesktop.UPower",
    default_service = "org.freedesktop.UPower",
    default_path = "/org/freedesktop/UPower"
)]
trait UPower {
    #[zbus(property)]
    fn on_battery(&self) -> zbus::Result<bool>;

    fn enumerate_devices(&self) -> zbus::Result<Vec<zbus::zvariant::OwnedObjectPath>>;

    fn get_display_device(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}

#[proxy(
    interface = "org.freedesktop.UPower.Device",
    default_service = "org.freedesktop.UPower"
)]
trait UPowerDevice {
    #[zbus(property)]
    fn percentage(&self) -> zbus::Result<f64>;

    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn time_to_empty(&self) -> zbus::Result<i64>;

    #[zbus(property)]
    fn time_to_full(&self) -> zbus::Result<i64>;

    #[zbus(property)]
    fn icon_name(&self) -> zbus::Result<String>;

    #[zbus(property, name = "Type")]
    fn device_type(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn is_present(&self) -> zbus::Result<bool>;
}

pub async fn run(state: DaemonState) -> Result<()> {
    info!("Starting power monitor");

    let connection = Connection::system().await?;
    let mut poll_interval = interval(Duration::from_secs(10));

    loop {
        poll_interval.tick().await;

        match get_power_state(&connection).await {
            Ok(power_state) => {
                state.set_power(power_state).await;
            }
            Err(e) => {
                debug!("Failed to get power state: {}", e);
            }
        }
    }
}

async fn get_power_state(connection: &Connection) -> Result<PowerState> {
    let upower = UPowerProxy::new(connection).await?;
    let on_battery = upower.on_battery().await.unwrap_or(false);

    // Try to get the display device (composite battery)
    let display_device_path = upower.get_display_device().await?;

    let device = UPowerDeviceProxy::builder(connection)
        .path(display_device_path)?
        .build()
        .await?;

    let percentage = device.percentage().await.unwrap_or(0.0);
    let state_val: BatteryState = device.state().await.unwrap_or(0).into();
    let time_to_empty = device.time_to_empty().await.unwrap_or(0);
    let time_to_full = device.time_to_full().await.unwrap_or(0);
    let icon_name = device.icon_name().await.unwrap_or_default();

    Ok(PowerState {
        on_battery,
        percentage,
        state: state_val.as_str().to_string(),
        time_to_empty,
        time_to_full,
        icon_name,
    })
}

/// Get icon name based on battery percentage and state
pub fn get_battery_icon(percentage: f64, charging: bool) -> &'static str {
    let level = match percentage as u32 {
        0..=10 => "empty",
        11..=35 => "low",
        36..=75 => "medium",
        76..=95 => "good",
        _ => "full",
    };

    if charging {
        match level {
            "empty" => "battery-empty-charging-symbolic",
            "low" => "battery-low-charging-symbolic",
            "medium" => "battery-medium-charging-symbolic",
            "good" => "battery-good-charging-symbolic",
            _ => "battery-full-charging-symbolic",
        }
    } else {
        match level {
            "empty" => "battery-empty-symbolic",
            "low" => "battery-low-symbolic",
            "medium" => "battery-medium-symbolic",
            "good" => "battery-good-symbolic",
            _ => "battery-full-symbolic",
        }
    }
}
