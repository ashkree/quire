# Quire

Quire is a local desktop app that stores your career history in a private vault on your computer and generates tailored CVs (PDF) and outreach email drafts for each job you apply to. You keep full control of your data, while your AI assistant picks the best highlights for every role and Quire formats the final document.

---

## Quick Install on Mac

No coding experience needed — you only need to run one command.

1. **Download Quire**
   Click the green **Code** button at the top of this GitHub page, choose **Download ZIP**, and double-click the downloaded `.zip` file to unzip it.

2. **Open the folder in Terminal**
   Press **`⌘ + Space`**, type **`Terminal`**, and press **Enter**.
   In the Terminal window, type `cd ` (with a space after `cd`), drag the unzipped `quire` folder from Finder into the Terminal window, and press **Enter**.

3. **Run the installer**
   Paste this command into Terminal and press **Enter**:
   ```bash
   ./install-mac.sh
   ```
   The installer checks for any missing tools, installs them for you, builds **Quire.app**, and copies it into your **Applications** folder. The first build takes about **5–8 minutes** (later updates are much faster).

   > **Note:** If macOS pops up a window asking to install *Apple Command Line Tools*, click **Install**, wait for it to finish, and run `./install-mac.sh` once more.

4. **Open Quire**
   Press **`⌘ + Space`**, type **`Quire`**, and press **Enter** — or double-click **Quire** in your **Applications** folder.

   > **Gatekeeper note:** If macOS says Quire cannot be opened because it is from an unidentified developer, open **System Settings → Privacy & Security**, scroll down, and click **Open Anyway**.

---

## Setting Up an AI Assistant (pick one — or both!)

Quire uses a local AI CLI to tailor your CV and draft outreach emails. Install whichever one you already use (or both):

### Option 1: Claude Code (`claude`)

1. In Terminal, install Claude Code:
   ```bash
   npm install -g @anthropic-ai/claude-code
   ```
2. Sign in by running:
   ```bash
   claude
   ```
   Follow the browser sign-in prompt, then you can close Terminal.

### Option 2: Antigravity (`agy`)

1. Install the Antigravity CLI (`agy`) following the Antigravity installation guide.
2. Sign in by running:
   ```bash
   agy
   ```
   Follow the sign-in prompt, then you can close Terminal.

Once you open Quire, the built-in **First-Time Setup Guide** and **Settings** screen will automatically verify that `claude` or `agy` is ready and let you switch between them in one click.

---

## Linux / Developer Setup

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
