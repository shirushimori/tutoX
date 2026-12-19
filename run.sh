#!/usr/bin/env bash
# Rebuild the frontend and Rust backend, then launch tutoX.
set -euo pipefail

cd "$(dirname "$0")"

if [ ! -d node_modules ]; then
  echo "==> Installing frontend dependencies"
  npm install
fi

echo "==> Building frontend"
npm run build

echo "==> Building backend and launching"
exec npm run tauri dev
