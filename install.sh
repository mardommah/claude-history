#!/bin/bash
set -e

APP_NAME="claude-history"
INSTALL_DIR="/usr/local/bin"

echo "Building $APP_NAME..."

if ! command -v cargo &> /dev/null; then
    echo "Error: Rust toolchain not found."
    echo "Install Rust first: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    exit 1
fi

cargo build --release

echo "Installing to $INSTALL_DIR..."
sudo cp "target/release/$APP_NAME" "$INSTALL_DIR/$APP_NAME"
sudo chmod +x "$INSTALL_DIR/$APP_NAME"

echo "Done. Run '$APP_NAME' from anywhere to launch."
