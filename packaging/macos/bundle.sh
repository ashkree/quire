#!/usr/bin/env bash
set -euo pipefail

# Packaging script for Quire.app macOS bundle (NFR-3, aarch64-apple-darwin / Apple Silicon)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"

TARGET="${1:-aarch64-apple-darwin}"
OUT_DIR="${2:-${REPO_ROOT}/target/bundle}"

cd "${REPO_ROOT}"
export SQLX_OFFLINE=true

echo "Building frontend assets (ui/dist)..."
pnpm --dir ui install --frozen-lockfile
pnpm --dir ui build

echo "Building release binary for ${TARGET}..."
if [ "${TARGET}" = "native" ] || [ "${TARGET}" = "$(uname -m)" ]; then
    cargo build --release -p quire-app
    BIN_SRC="${REPO_ROOT}/target/release/quire"
else
    # Attempt build for specific target if rust target toolchain is installed,
    # otherwise fallback to target/release/quire if already built.
    if cargo build --release --target "${TARGET}" -p quire-app 2>/dev/null; then
        BIN_SRC="${REPO_ROOT}/target/${TARGET}/release/quire"
    elif [ -f "${REPO_ROOT}/target/release/quire" ]; then
        echo "Using existing binary from target/release/quire..."
        BIN_SRC="${REPO_ROOT}/target/release/quire"
    else
        echo "Compiling native release binary..."
        cargo build --release -p quire-app
        BIN_SRC="${REPO_ROOT}/target/release/quire"
    fi
fi

if [ ! -f "${BIN_SRC}" ]; then
    echo "Error: Binary not found at ${BIN_SRC}" >&2
    exit 1
fi

APP_DIR="${OUT_DIR}/Quire.app"
CONTENTS_DIR="${APP_DIR}/Contents"
MACOS_DIR="${APP_DIR}/Contents/MacOS"
RESOURCES_DIR="${APP_DIR}/Contents/Resources"

echo "Creating macOS application bundle at ${APP_DIR}..."
rm -rf "${APP_DIR}"
mkdir -p "${MACOS_DIR}" "${RESOURCES_DIR}"

echo "Installing binary..."
cp "${BIN_SRC}" "${MACOS_DIR}/quire"
chmod 755 "${MACOS_DIR}/quire"

echo "Installing Info.plist..."
cp "${SCRIPT_DIR}/Info.plist" "${APP_DIR}/Contents/Info.plist"

echo "Quire.app bundle created successfully at ${APP_DIR}."
