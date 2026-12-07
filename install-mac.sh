#!/usr/bin/env bash
set -euo pipefail

# Beginner-friendly macOS installer for Quire.
# Checks and installs prerequisites, builds Quire.app, and copies it to Applications.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}"

# Subtle colors when running in an interactive terminal
if [ -t 1 ]; then
    BOLD='\033[1m'
    GREEN='\033[0;32m'
    YELLOW='\033[0;33m'
    RED='\033[0;31m'
    BLUE='\033[0;34m'
    RESET='\033[0m'
else
    BOLD=''
    GREEN=''
    YELLOW=''
    RED=''
    BLUE=''
    RESET=''
fi

step() {
    printf "\n${BLUE}${BOLD}==> %s${RESET}\n" "$1"
}

ok() {
    printf "${GREEN}✓ %s${RESET}\n" "$1"
}

warn() {
    printf "${YELLOW}! %s${RESET}\n" "$1"
}

fail() {
    printf "\n${RED}✗ %s${RESET}\n" "$1" >&2
    exit 1
}

printf "${BOLD}Welcome to the Quire installer for macOS${RESET}\n"
printf "This script will check a few required tools, build Quire, and install it\n"
printf "into your Applications folder. The first build usually takes 5 to 8 minutes.\n"

# 1. Verify macOS
step "Step 1/6: Checking your operating system"
if [ "$(uname -s)" != "Darwin" ]; then
    fail "This installer is for macOS only. On Linux, see the Linux / Developer section in README.md."
fi
ok "Running on macOS ($(uname -m))"

# 2. Check Xcode Command Line Tools
step "Step 2/6: Checking Apple Command Line Tools"
if ! xcode-select -p >/dev/null 2>&1; then
    warn "Apple Command Line Tools are not installed yet."
    printf "Opening Apple's installer popup now...\n"
    xcode-select --install >/dev/null 2>&1 || true
    printf "\nPlease click ${BOLD}Install${RESET} in the popup window, wait for it to finish,\n"
    printf "and then run ${BOLD}./install-mac.sh${RESET} again.\n"
    exit 0
fi
ok "Apple Command Line Tools are ready"

# 3. Check Rust / cargo
step "Step 3/6: Checking Rust"
if [ -f "${HOME}/.cargo/env" ]; then
    # shellcheck disable=SC1091
    source "${HOME}/.cargo/env"
fi

if ! command -v cargo >/dev/null 2>&1; then
    warn "Rust is not installed yet. Installing it automatically via rustup..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    if [ -f "${HOME}/.cargo/env" ]; then
        # shellcheck disable=SC1091
        source "${HOME}/.cargo/env"
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        fail "Rust finished installing, but 'cargo' was not found. Please close and reopen Terminal, then run ./install-mac.sh again."
    fi
fi
ok "Rust is ready ($(cargo --version))"

# 4. Check Node.js and pnpm
step "Step 4/6: Checking Node.js and pnpm"

# Make sure Homebrew is on PATH if it is already installed on Apple Silicon or Intel
if [ -x /opt/homebrew/bin/brew ]; then
    eval "$(/opt/homebrew/bin/brew shellenv)"
elif [ -x /usr/local/bin/brew ]; then
    eval "$(/usr/local/bin/brew shellenv)"
fi

if ! command -v node >/dev/null 2>&1; then
    if command -v brew >/dev/null 2>&1; then
        warn "Node.js is not installed yet. Installing Node.js and pnpm with Homebrew..."
        brew install node pnpm
    else
        printf "\n${YELLOW}Node.js is needed to build Quire's interface, and Homebrew is not installed yet.${RESET}\n"
        printf "To install Homebrew (the standard Mac tool manager), paste this single line into Terminal and press Enter:\n\n"
        printf "  ${BOLD}/bin/bash -c \"\$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)\"${RESET}\n\n"
        printf "When Homebrew finishes, run ${BOLD}./install-mac.sh${RESET} again and this script will handle the rest.\n"
        exit 1
    fi
fi
ok "Node.js is ready ($(node --version))"

if ! command -v pnpm >/dev/null 2>&1; then
    warn "pnpm is not installed yet. Installing pnpm..."
    if command -v brew >/dev/null 2>&1; then
        brew install pnpm
    elif command -v corepack >/dev/null 2>&1; then
        corepack enable && corepack prepare pnpm@latest --activate
    elif command -v npm >/dev/null 2>&1; then
        npm install -g pnpm
    else
        fail "Could not install pnpm automatically. Please install pnpm (https://pnpm.io/installation) and run ./install-mac.sh again."
    fi
fi
ok "pnpm is ready ($(pnpm --version))"

# 5. Build Quire.app
step "Step 5/6: Building Quire.app (grab a coffee — first build takes ~5–8 minutes)"
"${SCRIPT_DIR}/packaging/macos/bundle.sh" native

APP_SRC="${SCRIPT_DIR}/target/bundle/Quire.app"
if [ ! -d "${APP_SRC}" ]; then
    fail "Build finished, but Quire.app was not found at ${APP_SRC}."
fi
ok "Built Quire.app"

# 6. Install to /Applications (or ~/Applications if /Applications isn't writable)
step "Step 6/6: Installing Quire.app"
if [ -w "/Applications" ]; then
    INSTALL_DIR="/Applications"
else
    INSTALL_DIR="${HOME}/Applications"
    mkdir -p "${INSTALL_DIR}"
    warn "/Applications is not writable without administrator permissions; installing to ${INSTALL_DIR} instead."
fi

APP_DEST="${INSTALL_DIR}/Quire.app"
rm -rf "${APP_DEST}"
cp -R "${APP_SRC}" "${APP_DEST}"
ok "Installed Quire to ${APP_DEST}"

# Done! Print friendly next steps and check AI assistant CLI status
printf "\n${GREEN}${BOLD}All done! Quire is installed.${RESET}\n\n"
printf "To open Quire:\n"
printf "  • Press ${BOLD}⌘ + Space${RESET}, type ${BOLD}Quire${RESET}, and press Enter (or open it from ${INSTALL_DIR}).\n"
printf "  • If macOS shows a security warning the first time, open\n"
printf "    ${BOLD}System Settings → Privacy & Security${RESET} and click ${BOLD}Open Anyway${RESET}.\n\n"

printf "${BOLD}AI Assistant check:${RESET}\n"
HAS_CLAUDE=0
HAS_AGY=0

if command -v claude >/dev/null 2>&1; then
    ok "Claude Code (claude) is already installed and ready."
    HAS_CLAUDE=1
fi

if command -v agy >/dev/null 2>&1; then
    ok "Antigravity (agy) is already installed and ready."
    HAS_AGY=1
fi

if [ "${HAS_CLAUDE}" -eq 0 ] && [ "${HAS_AGY}" -eq 0 ]; then
    warn "No AI assistant CLI detected yet. Quire works with either Claude Code or Antigravity:"
    printf "  • ${BOLD}Claude Code:${RESET} npm install -g @anthropic-ai/claude-code   (then run 'claude' to sign in)\n"
    printf "  • ${BOLD}Antigravity:${RESET} see README.md for install & sign-in instructions\n"
fi

printf "\nQuire's built-in First-Time Setup Guide will also help verify your setup once you open the app.\n"
