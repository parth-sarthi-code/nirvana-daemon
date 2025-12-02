//! Clipboard service
//!
//! Monitors and manages clipboard using wl-clipboard

use anyhow::Result;
use tracing::debug;

/// Get current clipboard text
pub fn get_text() -> Result<String> {
    use std::process::Command;
    
    let output = Command::new("wl-paste")
        .arg("--no-newline")
        .output()?;
    
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Set clipboard text
pub fn set_text(text: &str) -> Result<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    
    let mut child = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .spawn()?;
    
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    
    child.wait()?;
    debug!("Clipboard set: {} chars", text.len());
    Ok(())
}

/// Clear clipboard
pub fn clear() -> Result<()> {
    use std::process::Command;
    Command::new("wl-copy").arg("--clear").status()?;
    Ok(())
}
