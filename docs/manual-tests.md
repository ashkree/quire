# Manual Verification Procedures

This document records the manual test procedures, verification runs, and tool versions for Quire.

---

## 1. MCP Server Interactive Verification with Claude Code (T4.4)

- **Claude Code Version**: `2.1.325 (Claude Code)`
- **Platform**: Linux (x86_64)

### Purpose
Verify that the `quire --mcp` stdio server can be registered with Claude Code, establish connection, expose all MCP tools, and produce a valid CV draft artifact from a job application.

### Prerequisites
1. Build the Quire binary:
   ```bash
   cargo build -p quire-app
   ```
   Binary location: `target/debug/quire` (or absolute path `/home/mave/Documents/projects/quire/target/debug/quire`).

2. Set up an isolated test data directory:
   ```bash
   export QUIRE_DATA_DIR="$(mktemp -d /tmp/quire-test-XXXXXX)"
   echo "Using data dir: $QUIRE_DATA_DIR"
   ```

3. Seed the career vault with the fixture:
   ```bash
   target/debug/quire import tests/fixtures/vault/full.toml
   ```

4. Create a test application in the database:
   ```bash
   # Add an application using sqlite3 CLI or a quick helper script
   sqlite3 "$QUIRE_DATA_DIR/quire.db" << 'EOF'
   INSERT INTO applications (id, company, role, source_url, jd_text, status, created_at, updated_at)
   VALUES (
     '019335a0-9000-7000-8000-000000000001',
     'Anthropic',
     'Systems Engineer',
     'https://example.com/jobs/systems-engineer',
     'Seeking a distributed systems engineer with deep Rust experience and Raft consensus knowledge.',
     'new',
     datetime('now'),
     datetime('now')
   );
   EOF
   ```

### Registering with Claude Code

Option A: Add MCP server via Claude CLI:
```bash
claude mcp add quire -- /home/mave/Documents/projects/quire/target/debug/quire --mcp
```

Option B: Run Claude Code with an inline MCP configuration:
```bash
claude --mcp-config '{"mcpServers":{"quire":{"command":"/home/mave/Documents/projects/quire/target/debug/quire","args":["--mcp"],"env":{"QUIRE_DATA_DIR":"'"$QUIRE_DATA_DIR"'"}}}}'
```

### Verification Procedure in Interactive Session

1. **Verify Tool Availability**:
   In the Claude Code session, confirm that the tools are discovered:
   - `get_profile`: returns Alex Mercer profile and skills
   - `list_tags`: returns `distributed-systems` and `rust`
   - `get_vault`: returns vault entries with scoring
   - `get_application`: returns job description
   - `submit_draft`: submits selection and returns draft artifact

2. **Inspect Application & Vault**:
   Prompt Claude:
   ```text
   Look up application 019335a0-9000-7000-8000-000000000001 and my vault profile and tags.
   ```
   Verify that Claude calls:
   - `mcp__quire__get_application({"application_id": "019335a0-9000-7000-8000-000000000001"})`
   - `mcp__quire__get_profile({})`
   - `mcp__quire__list_tags({})`
   - `mcp__quire__get_vault({"tags": ["distributed-systems", "rust"]})`

3. **Submit Draft**:
   Prompt Claude:
   ```text
   Select the most relevant highlights for this role and call submit_draft.
   ```
   Verify that Claude calls:
   - `mcp__quire__submit_draft({"application_id": "019335a0-9000-7000-8000-000000000001", "selection": { ... }})`
   - Response contains:
     ```json
     {
       "artifact_id": "<uuidv7>",
       "version": 1,
       "page_count": 1,
       "warnings": []
     }
     ```

4. **Verify Database Artifact**:
   Verify in SQLite that a draft artifact row was inserted:
   ```bash
   sqlite3 "$QUIRE_DATA_DIR/quire.db" "SELECT id, application_id, version, state, page_count FROM artifacts;"
   ```

5. **Verify PDF Export**:
   Export the generated PDF using the CLI:
   ```bash
   target/debug/quire artifact export <artifact_id> --out /tmp/draft-output.pdf
   ```
   Verify that `/tmp/draft-output.pdf` is a valid, readable PDF.

### Cleanup
```bash
claude mcp remove quire
rm -rf "$QUIRE_DATA_DIR"
```

---

## 2. Claude Runner CLI Orchestration Verification (T5.4)

- **Claude Code Version**: `2.1.325 (Claude Code)`
- **Platform**: Linux (x86_64)

### Purpose
Verify that `ClaudeRunner` executes a headless agent run against a real Claude Code installation, successfully reads vault data via inline `quire --mcp`, selects relevant highlights verbatim, and orchestrates draft artifact creation.

### Procedure
1. Create a clean test data directory:
   ```bash
   export QUIRE_DATA_DIR="$(mktemp -d /tmp/quire-orch-XXXXXX)"
   target/debug/quire import tests/fixtures/vault/full.toml
   ```
2. Add a new job application:
   ```bash
   APP_ID=$(target/debug/quire app add --company "Acme Distributed" --role "Rust Engineer" --jd-file tests/fixtures/text/sample_jd.txt)
   echo "Application ID: $APP_ID"
   ```
3. Run the agent orchestration pipeline:
   ```bash
   target/debug/quire generate "$APP_ID"
   ```
4. Verify:
   - Output contains created artifact ID and warning list.
   - `agent_runs` table has row with `state = 'succeeded'` and `cost_usd`.
   - `artifacts` table has a new version 1 draft artifact with `created_by = 'claude'`.

---

## 3. End-to-End GUI Manual Verification Walkthrough (T6.7)

- **App Version**: `quire 0.1.0`
- **Framework**: Dioxus desktop 0.7 (`dioxus = "=0.7.10"`)
- **Platform**: Linux (x86_64)

### Purpose
Verify the complete user journey through the desktop GUI application without touching the terminal:
Vault editing -> Application creation -> Agent run -> Draft review -> Finalisation -> History & Templates & Settings.

### Setup & Launch
1. Ensure the desktop application binary is built:
   ```bash
   cargo build -p quire-app
   ```
2. Launch the desktop GUI (invoked without subcommands per SPEC 11):
   ```bash
   cargo run -p quire-app
   ```
3. Verify that the application window opens with title **"Quire — Career Vault & CV Generator"** (1200x800) and displays the sidebar with seven navigation tabs: `Vault`, `Applications`, `Run`, `Draft Review`, `History`, `Templates`, and `Settings`.
4. Verify the bottom-left sync indicator shows **"Sync active (1s)"** with a green status indicator (`ARCH-2`, 1-second `PRAGMA data_version` polling loop).

---

### Step-by-Step GUI Walkthrough

#### 1. Vault Editor (`GUI-1`)
1. Click the **Vault** tab in the sidebar.
2. Under the **Profile** sub-tab:
   - Enter your full name, email, phone, location, and professional headline.
   - Click **Save Profile** and verify the green success alert banner appears.
   - Add a profile link (e.g. `GitHub` -> `https://github.com/...`) and verify it appears in the link list.
3. Under the **Entries & Highlights** sub-tab:
   - Click **+ Add Entry**. Select `Experience`, enter Title (`Senior Rust Engineer`), Organisation (`Acme Systems`), and Start Month (`2022-01`). Leave End Month empty (present).
   - Click **Save Entry** and confirm it appears in the entries list.
   - Expand the entry and click **+ Add Highlight**.
   - Enter highlight text: `Built high-throughput consensus pipeline processing 500k ops/sec.`
   - Click **Save Highlight** and verify it appears as a bullet.
   - Add a second highlight, then test the **Up** and **Down** reorder buttons to verify bullet ordering updates live.
   - Test soft deletion: click **Archive** on an entry or highlight; confirm it is marked as archived and excluded from active views (`DB-6`).
4. Under the **Tags** sub-tab:
   - Create a tag with label `Distributed Systems`.
   - Verify that the slug auto-normalises in real-time to `distributed-systems` (`DB-9`).
   - Assign the tag to your highlight with a weight of `9`.
5. Under the **Skills** sub-tab:
   - Add a skill: `Rust` with category `Languages`.
   - Verify it appears grouped under the Languages category.

#### 2. Applications Screen (`GUI-2`, `INTAKE-1`, `INTAKE-3`, `INTAKE-5`, `INTAKE-6`)
1. Click the **Applications** tab in the sidebar.
2. In the intake form, enter Company (`CloudCore`) and Role (`Staff Systems Engineer`).
3. Paste a job description into the text area.
4. Click **Proceed to Confirmation Step** (`INTAKE-3`):
   - Verify the intake confirmation view displays the entered company, role, source URL, and exact extracted JD text.
   - Verify that character length warnings appear if the JD exceeds 50,000 characters (`INTAKE-5`), or duplicate URL warnings appear if matching an existing application (`INTAKE-6`).
5. Click **Confirm and Save Application**.
6. Verify the application appears in the application list with status badge `new`.
7. Verify status selector allows updating status to `drafted`, `sent`, `interview`, `offer`, `rejected`, or `withdrawn`.

#### 3. Run Screen (`GUI-3`)
1. Click the **Run** tab in the sidebar.
2. Verify the application `CloudCore — Staff Systems Engineer` is selected in the dropdown.
3. Click **Start Agent Run**:
   - Verify the live status changes to `Running...` with a pulsing amber indicator.
   - Verify the elapsed timer starts counting upward (`00:01`, `00:02`, ...).
   - Verify live `RunEvent` entries appear in the console log (`Started`, `ToolCalled { get_vault }`, `ToolCalled { submit_draft }`, `Finished`).
   - (Optional) Click **Cancel Run** to test cancellation; verify `CancellationToken` terminates the runner and displays `Cancelled`.
4. Upon successful run completion:
   - Verify a green success banner appears: `Run succeeded! Draft CV version 1 created.`
   - Click **Open Draft in Review** to navigate directly to Draft Review.

#### 4. Draft Review Screen (`GUI-4`, `RENDER-7`, `D-007`)
1. Verify the **Draft Review** screen displays:
   - Version badge `v1` and state `draft`.
   - 2x scale PNG page previews rendered cleanly without visual clipping.
   - Artifact warnings section (e.g. `UNSOURCED_NUMBER`, `OVER_PAGE_TARGET`) with plain-English explanatory text explaining what each warning means.
   - Outreach email section displaying `Subject` and `Body`.
2. Test email integration:
   - Click the **Copy Subject** and **Copy Body** buttons; verify feedback confirmation.
   - Verify the `mailto:?subject=...&body=...` link is properly URL-encoded and opens the default email client (`D-007`).
3. Test Finalisation (`GUI-4`, `INV-1`, `INV-5`):
   - Click **Finalise Artifact**.
   - Verify the irreversible confirmation modal appears: *"Finalising this CV draft is permanent and cannot be undone (INV-5)."*
   - Confirm finalisation.
   - Verify the state badge transitions to green `final`, an "Immutable" tag is displayed, and the exported PDF file path is shown.

#### 5. History Screen (`GUI-5`)
1. Click the **History** tab in the sidebar.
2. Select `CloudCore — Staff Systems Engineer` from the dropdown.
3. Verify that artifact `v1` appears in the artifact list:
   - Version `1`, state `final`.
   - Template name (e.g. `default`).
   - Agent run ID.
   - Timestamps for `Created` and `Finalised`.
4. Click **Export PDF**:
   - Verify the PDF is exported to `<data_dir>/exports/` and a green success banner confirms the export path.

#### 6. Templates Screen (`GUI-6`, `RENDER-3`, `DB-5`)
1. Click the **Templates** tab in the sidebar.
2. Verify `default` template is listed and marked with the `Default` badge (`DB-5`).
3. Click on the template to open the editor pane:
   - Test changing the **Target Page Count** (toggle between 1, 2, 3, 4 pages).
   - In the Typst source editor, insert a syntax error (e.g. unclosed bracket) and click **Test Compile**.
   - Verify the red compile error banner displays Typst line and column diagnostics.
   - Test inserting a forbidden construct (e.g. `#eval("1 + 1")` or `#include "secret.typ"`); click **Validate & Save**.
   - Verify that `RENDER-3` compile check rejects the forbidden constructs and displays descriptive error diagnostics without modifying the database.
   - Restore valid Typst code and click **Validate & Save**; verify green success message confirms compilation and save against `tests/fixtures/resolved/full.json`.

#### 7. Settings Screen (`GUI-7`, `INTAKE-4`, `SPEC 14`)
1. Click the **Settings** tab in the sidebar.
2. Verify all keys from SPEC 14 are displayed and editable:
   - `agent.claude_path`: auto-detect placeholder or custom binary path.
   - `agent.model`: optional model override.
   - `agent.timeout_secs`: defaults to 300.
   - `agent.max_budget_usd`: defaults to 1.00.
   - `agent.use_bare`: bare mode toggle.
   - `intake.use_jina`: Jina Reader toggle.
   - `export.dir`: defaults to `<data_dir>/exports`.
   - `export.filename`: defaults to `{full_name} - {company} - {role}.pdf`.
3. Test Jina privacy notice (`INTAKE-4`):
   - Check the **Enable Jina Reader** checkbox.
   - Verify that the prominent warning banner appears immediately:
     *"Privacy Notice (INTAKE-4): When Jina Reader is enabled, job posting URLs are transmitted to the third-party Jina service (r.jina.ai)..."*
   - Uncheck the box and verify the warning disappears.
4. Modify settings (e.g. change timeout to 360) and click **Save Settings**.
5. Verify green success banner confirms save to `<config_dir>/settings.toml`.
6. Click **Reload** and verify the saved values persist. Unknown keys and comments in `settings.toml` are preserved.

---

## 3. Clean-Machine Install to First PDF on Arch Linux (`x86_64`) (`T7.3`, `NFR-3`, `NFR-4`)

- **Platform**: Arch Linux (`x86_64`), clean install
- **Runtime Dependencies**: `webkit2gtk-4.1`, `gtk3` (`NFR-3`, system webview only)
- **Build Tooling**: `base-devel`, `git`, `rust`, `cargo`

### Step 1: Install Dependencies & Build Package
```bash
# On a clean Arch Linux machine:
sudo pacman -Syu --needed base-devel git webkit2gtk-4.1 gtk3 rust

# Navigate to package directory and build package using makepkg
cd packaging/arch
makepkg -si
```
This builds the release binary with `SQLX_OFFLINE=true` and installs the single executable to `/usr/bin/quire`.

### Step 2: System Health Check
```bash
quire --version
quire doctor
```
Verify that all checks (`Data directory`, `Database`, `Embedded fonts`, `Default template`, `Claude CLI`) pass with `[PASS]`.

### Step 3: Vault Seed & Application Creation
```bash
# Seed initial career vault from fixture
quire import tests/fixtures/vault/full.toml

# Add job application
APP_ID=$(quire app add --company "Acme Corp" --role "Senior Systems Engineer" --jd-file tests/fixtures/job_descriptions/full.txt)
echo "Created application ID: $APP_ID"
```

### Step 4: Render First PDF & Validate
```bash
# Render selection to PDF
quire render tests/fixtures/selection/full.json --application "$APP_ID" --out ~/first_cv.pdf

# Open rendered PDF
xdg-open ~/first_cv.pdf
```
Verify:
- Single-page PDF rendered cleanly in < 1 second (`NFR-1`).
- Embedded Noto Sans fonts used with zero system font lookup (`INV-7`).
- Text and bullet ordering matches resolved CV.

### Step 5: Launch GUI
```bash
quire
```
Verify window opens to desktop UI in < 2 seconds (`NFR-2`) using WebKitGTK webview.

---

## 4. Clean-Machine Install to First PDF on macOS Apple Silicon (`aarch64-apple-darwin`) (`T7.3`, `NFR-3`, `NFR-4`)

- **Platform**: macOS 11+ (`aarch64-apple-darwin`, Apple Silicon, clean machine)
- **Prerequisites**: Xcode command-line tools (`xcode-select --install`), Rust (`rustup`)

### Step 1: Build Application Bundle
```bash
# Build Quire.app bundle
./packaging/macos/bundle.sh aarch64-apple-darwin target/bundle

# Install to /Applications
cp -r target/bundle/Quire.app /Applications/
```

### Step 2: Verify Installation & Register MCP
```bash
# Check version and environment
/Applications/Quire.app/Contents/MacOS/quire --version
/Applications/Quire.app/Contents/MacOS/quire doctor

# Register Quire MCP server with Claude Code for interactive sessions
/Applications/Quire.app/Contents/MacOS/quire install-mcp
```
Verify that `install-mcp` registers `<current_exe> --mcp` into `~/.claude.json` and reports success.

### Step 3: Seed Vault & Create Application
```bash
# Import vault
/Applications/Quire.app/Contents/MacOS/quire import tests/fixtures/vault/full.toml

# Add application
APP_ID=$(/Applications/Quire.app/Contents/MacOS/quire app add --company "Stripe" --role "Staff Infrastructure Engineer" --jd-file tests/fixtures/job_descriptions/full.txt)
```

### Step 4: Render First PDF
```bash
/Applications/Quire.app/Contents/MacOS/quire render tests/fixtures/selection/full.json --application "$APP_ID" --out ~/Desktop/first_cv.pdf

# Open with Preview
open ~/Desktop/first_cv.pdf
```
Verify:
- PDF matches golden hash output identically to Linux.
- Typography is clean and rendered with embedded Noto Sans font bytes.

### Step 5: Launch Desktop App
```bash
open /Applications/Quire.app
```
Verify window launches swiftly from Finder, allows reviewing drafts, and exports finalised PDFs.



