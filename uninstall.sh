#!/bin/bash
set -e

APP_NAME="claude-history"
INSTALL_DIR="/usr/local/bin"

echo "Removing $APP_NAME from $INSTALL_DIR..."
sudo rm -f "$INSTALL_DIR/$APP_NAME"
echo "Done."
