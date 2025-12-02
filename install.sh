#!/bin/bash
# Install nirvana-daemon

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SERVICE_DIR="$HOME/.config/systemd/user"

echo "Building nirvana-daemon..."
cd "$SCRIPT_DIR"
cargo build --release

echo "Installing systemd service..."
mkdir -p "$SERVICE_DIR"
cp "$SCRIPT_DIR/nirvana-daemon.service" "$SERVICE_DIR/"

# Reload systemd
systemctl --user daemon-reload

echo ""
echo "✓ Nirvana daemon installed!"
echo ""
echo "To start the daemon:"
echo "  systemctl --user start nirvana-daemon"
echo ""
echo "To enable on login:"
echo "  systemctl --user enable nirvana-daemon"
echo ""
echo "To check status:"
echo "  systemctl --user status nirvana-daemon"
