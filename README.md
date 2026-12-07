# Quire

Quire is a local desktop app that stores your career history in a private vault on your computer and generates tailored CVs (PDF) and outreach email drafts for each job you apply to. You keep full control of your data, while your AI assistant picks the best highlights for every role and Quire formats the final document.

---

## Download Quire (Easiest — Mac & Windows)

Prebuilt installers are published on the GitHub **Releases** page (click **Releases** in the right-hand sidebar of this repository).

- **macOS (Apple Silicon):** download `Quire_..._aarch64.dmg`, double-click to open it, and drag **Quire** into your **Applications** folder.
- **Windows 10/11 (64-bit):** download `Quire_..._x64-setup.exe` and double-click to run the installer.

> **First-launch security notes (unsigned installers):**
> - **macOS:** If macOS says Quire cannot be opened because it is from an unidentified developer, open **System Settings → Privacy & Security**, scroll down, and click **Open Anyway**.
> - **Windows:** If Windows Defender SmartScreen shows *"Windows protected your PC"*, click **More info** and then **Run anyway**.

---

## Setting Up an AI Assistant (pick one — or both!)

Quire uses a local AI CLI to tailor your CV and draft outreach emails. Install whichever one you already use (or both):

### Option 1: Claude Code (`claude`)

1. Open **Terminal** (Mac) or **PowerShell** (Windows) and install Claude Code (requires [Node.js](https://nodejs.org)):
   ```bash
   npm install -g @anthropic-ai/claude-code
   ```
2. Sign in by running:
   ```bash
   claude
   ```
   Follow the browser sign-in prompt, then you can close the terminal window.

### Option 2: Antigravity (`agy`)

1. Install the Antigravity CLI (`agy`) following the Antigravity installation guide.
2. Open **Terminal** (Mac) or **PowerShell** (Windows) and sign in by running:
   ```bash
   agy
   ```
   Follow the sign-in prompt, then you can close the terminal window.

Once you open Quire, the built-in **First-Time Setup Guide** and **Settings** screen will automatically verify that `claude` or `agy` is ready and let you switch between them in one click.

---

## Build from Source

### macOS (one-command source build)

If you prefer building from source on Mac instead of using the `.dmg` installer:

1. Download or clone this repository and open the folder in **Terminal**.
2. Run:
   ```bash
   ./install-mac.sh
   ```
   The script installs any missing build tools, compiles **Quire.app**, and copies it to `/Applications`.

### Linux & Developer Setup

Requirements: Rust toolchain (`rust-toolchain.toml`), Node.js, and `pnpm`.

```bash
# 1. Build the React frontend (embedded into the Tauri binary)
pnpm --dir ui install --frozen-lockfile
pnpm --dir ui build

# 2. Build or run Quire (SQLX_OFFLINE=true uses the committed .sqlx cache)
SQLX_OFFLINE=true cargo build --release -p quire-app
SQLX_OFFLINE=true cargo run -p quire-app
```

- **Tests & lints:** `cargo test --workspace`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`
- **Arch Linux:** a `PKGBUILD` is provided in [`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD).
- **macOS bundle script:** `./packaging/macos/bundle.sh native` builds `ui/dist`, compiles the release binary, and outputs `target/bundle/Quire.app`.

---

## Cutting a New Release

Push a version tag (`git tag v0.1.0 && git push --tags`) or trigger the workflow manually from **GitHub Actions → Release → Run workflow**. The release workflow never runs on normal commits or pull requests.
