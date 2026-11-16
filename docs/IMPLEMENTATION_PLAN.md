# Quire v1 Implementation Plan

## Goal Description

Build **Quire v1**, a local Rust desktop and CLI application that maintains a career vault in SQLite and produces tailored CVs (rendered deterministically to PDF via embedded Typst) and outreach email drafts for job applications. Content selection is performed by Claude Code (`claude -p`) via Quire's stdio MCP server, while deterministic Rust code validates, resolves, renders, and manages draft/final artifacts.

This document complements `docs/SPEC.md`, `docs/PLAN.md`, `docs/DECISIONS.md`, and `AGENTS.md` with exact crate versions, module layouts, and task-by-task implementation details across Milestones **M0–M7**.

---

## Resolved Project Decisions

1. **Repository Root Cleanup (`T0.1`)**: Move `quire/*` (`AGENTS.md`, `CLAUDE.md`, `docs/`) to the repository root (`.`) and delete `quire-docs.zip`.
2. **Latest Stable Crate Pins (`D-016`)**: Use `typst-as-lib =0.17.0` with `typst =0.15.1` (`typst-pdf =0.15.1`, `typst-render =0.15.1`), `dioxus =0.7.10`, `rmcp =3.10.0`, `sqlx =0.9.0`.
3. **CI Workflow (`T0.3`)**: Deferred for later (skip `.github/workflows/ci.yml` for now).
4. **Execution Cadence**: Execute continuously from `M0` through `M7` to the first usable version with one commit per task (`T0.1`, `T0.2`, etc.).

---

## Architecture & Invariants Overview

```mermaid
flowchart TD
    subgraph quire-app ["quire-app (Binary: CLI + Dioxus 0.7 GUI)"]
        CLI["CLI Router (clap)"]
        GUI["Dioxus Desktop GUI"]
    end

    subgraph quire-mcp ["quire-mcp (rmcp stdio Server)"]
        MCP["MCP Tools: get_profile, list_tags, get_vault, get_application, submit_draft"]
    end

    subgraph quire-agent ["quire-agent (Orchestration)"]
        Runner["AgentRunner Trait & ClaudeRunner (claude -p)"]
    end

    subgraph quire-core ["quire-core (Pure Core - INV-6)"]
        Paths["paths & settings"]
        DB["SQLite WAL + Migrations + Repo + VaultSnapshot"]
        VaultIO["TOML Import / Export"]
        Val["Selection Schema & validate()"]
        Res["resolve() -> ResolvedCv"]
        Render["Typst Render & Preview (Embedded Fonts/Templates)"]
        Pipeline["Draft Pipeline & Finalise"]
        Intake["URL Fetch & Readable Text Extraction"]
    end

    CLI --> quire-core
    CLI --> quire-mcp
    CLI --> quire-agent
    GUI --> quire-core
    GUI --> quire-agent
    quire-mcp --> quire-core
    quire-agent --> quire-core
```

### Pinned Dependency Matrix (D-016)

All workspace dependencies in `Cargo.toml` must use exact version pins (`=x.y.z`):

| Crate | Pinned Version | Purpose |
| :--- | :--- | :--- |
| `dioxus` | `=0.7.10` | Desktop GUI (`features = ["desktop"]`) in `quire-app` only (`INV-6`) |
| `rmcp` | `=3.10.0` | MCP stdio server (`features = ["server", "macros", "transport-io"]`) in `quire-mcp` |
| `typst-as-lib` | `=0.17.0` | Embedded Typst template engine (`RENDER-1`) |
| `typst` / `typst-pdf` / `typst-render` | `=0.15.1` | Core Typst compiler, deterministic PDF export, and 2x PNG preview (`RENDER-5..7`) |
| `sqlx` | `=0.9.0` | SQLite async pool, compile-time checked queries, migrations |
| `tokio` / `tokio-util` | `=1.54.1` / `=0.7.20` | Async runtime & `CancellationToken` (`process` feature only outside `quire-core`) |
| `serde` / `serde_json` | `=1.0.229` / `=1.0.154` | JSON serialization & schema validation |
| `toml` / `toml_edit` | `=1.2.1+spec-1.1.0` / `=0.25.19+spec-1.1.0` | Vault import/export & unknown-key-preserving `settings.toml` (`SET`) |
| `uuid` | `=1.29.2` | UUIDv7 generation (`features = ["v7", "serde"]`) (`DB-1`) |
| `thiserror` / `anyhow` | `=2.0.21` / `=1.0.104` | Typed library errors (`ERR-1`) & top-level CLI/GUI error handling |
| `tracing` / `tracing-subscriber` / `tracing-appender` | `=0.1.44` / `=0.3.23` / `=0.2.5` | Structured stderr + rotated file logging (`ERR-3`, `INV-4`) |
| `directories` | `=6.0.0` | Platform data/config directories (`ARCH-4..6`) |
| `clap` | `=4.6.7` | CLI argument parsing (`quire-app`) |
| `sha2` | `=0.11.1` | SHA-256 hashing for templates and PDFs |
| `jsonschema` | `=0.61.2` | Draft 2020-12 JSON Schema validation (`VAL-1`) |
| `reqwest` / `readability` | `=0.13.5` / `=0.3.0` | Local URL fetch & readable text extraction (`INTAKE-2..4`) |
| `pdf-extract` / `proptest` / `tempfile` | `=0.12.1` / `=1.12.0` / `=3.20.0` | Dev-dependencies for PDF reading-order tests (`T2.5`) and property tests (`T3.2`) |

---

## Proposed Changes by Milestone

### Milestone M0 — Scaffold (`T0.1`, `T0.2`, `T0.4`; `T0.3` skipped)

Establishes the Cargo workspace, toolchain pin, dependency rules, and data/config path resolution.

#### [DELETE] `quire-docs.zip`
#### [MODIFY] `AGENTS.md`, `CLAUDE.md`, `docs/SPEC.md`, `docs/PLAN.md`, `docs/DECISIONS.md`, `docs/IMPLEMENTATION_PLAN.md`
Move from `quire/` to repository root so paths match `AGENTS.md`. Update `DECISIONS.md` (`D-016`) and `PLAN.md` checkboxes as tasks complete.

#### [NEW] `rust-toolchain.toml`
Pin toolchain to `1.96.0` (matching the host stable toolchain) with `rustfmt` and `clippy` components.

#### [NEW] `Cargo.toml`
Workspace root manifest defining `members = ["crates/quire-core", "crates/quire-mcp", "crates/quire-agent", "crates/quire-app"]` and `[workspace.dependencies]` with exact `=x.y.z` pins.

#### [NEW] `crates/quire-core/Cargo.toml` & `crates/quire-core/src/lib.rs`
Pure core library (`INV-6`: no `dioxus`, `rmcp`, or `tokio::process`).

#### [NEW] `crates/quire-core/src/paths.rs`
Implements `ARCH-4`, `ARCH-5`, `ARCH-6`, `ARCH-7`:
```rust
pub struct QuirePaths {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub db_path: PathBuf,
    pub exports_dir: PathBuf,
    pub settings_path: PathBuf,
    pub log_path: PathBuf,
}
```
Reads `QUIRE_DATA_DIR` when set (using it for both data and config directories) or falls back to `directories::ProjectDirs::from("", "", "quire")`. Never reads or writes relative to CWD (`ARCH-7`).

---

### Milestone M1 — Vault (`T1.1` – `T1.5`)

Implements SQLite schema, connection setup, CRUD models/repositories, default template seeding, TOML import/export, and `VaultSnapshot`.

#### [NEW] `migrations/0001_init.sql`
Exact SQL schema from `SPEC 5.2` and `SPEC 5.3`, including `profile`, `profile_links`, `entries`, `highlights`, `tags`, `entry_tags`, `highlight_tags`, `skills`, `templates` (with `templates_one_default`), `applications`, `agent_runs`, `artifacts` (with `artifacts_one_final`), and immutability triggers `artifacts_final_no_update` and `artifacts_final_no_delete` (`DB-3..5`).

#### [NEW] `crates/quire-core/src/db.rs`
- Configures `SqliteConnectOptions` with `journal_mode(SqliteJournalMode::Wal)`, `foreign_keys(true)`, and `busy_timeout(Duration::from_millis(5000))` (`ARCH-1`).
- Checks applied migrations in `_sqlx_migrations` before running migrator; if any applied version is greater than known embedded migrations, returns `CoreError::NewerSchemaVersion { found, max_supported }` (`DB-10`).
- Runs `sqlx::migrate!("../../migrations")` and seeds `assets/templates/default.typ` if `templates` has no default (`DB-11`, `T1.3`).
- Provides `data_version(&SqlitePool) -> Result<i64, CoreError>` via `PRAGMA data_version` (`ARCH-2`).

#### [NEW] `crates/quire-core/src/models.rs` & `crates/quire-core/src/repo.rs`
- UUIDv7 generator (`Uuid::now_v7().to_string()`) and RFC 3339 UTC timestamp helper (`DB-1`, `DB-2`).
- Tag slug normalisation (`DB-9`): lowercase, spaces/underscores to `-`, strip non-`[a-z0-9-]`, collapse consecutive `-`, trim leading/trailing `-`.
- Entry validation rules in code (`DB-7`, `DB-8`):
  - `experience` requires non-empty `organisation` and `start_month`.
  - `education` requires non-empty `organisation`.
  - `end_month >= start_month` lexicographically (`YYYY-MM`).
- Soft delete (`archived_at`) and hard-delete protection checking `artifacts.selection_json` (`DB-6`).

#### [NEW] `crates/quire-core/src/vault_toml.rs`
Implements `VAULT-1` to `VAULT-4`:
- `export_vault(pool) -> Result<String, CoreError>` serialising `[profile]`, `[[links]]`, `[[tags]]`, `[[skills]]`, `[[entries]]` and nested `[[entries.highlights]]`.
- `import_vault(pool, toml_str) -> Result<(), CoreError>` running inside a single SQLite transaction:
  - Uses `toml` / `serde_spanned` to collect and report all validation/format errors with line/column/path locations (`VAULT-2`).
  - Checks if any entry or highlight referenced by a `final` artifact's `selection_json` would be removed or archived, failing with `CoreError::ReferencedByFinalArtifact` naming the item (`VAULT-4`).
  - Preserves IDs when present and generates UUIDv7 when absent (`VAULT-3`).

#### [NEW] `crates/quire-core/src/snapshot.rs`
Implements `T1.5`:
- `VaultSnapshot` struct holding `Profile`, `Vec<ProfileLink>`, `Vec<Skill>`, `Vec<Tag>`, `Vec<EntryWithHighlights>` (non-archived only), loaded in a single `BEGIN DEFERRED` / `READ ONLY` transaction so concurrent writes do not mutate an in-flight snapshot.

---

### Milestone M2 — Renderer (`T2.1` – `T2.6`)

Embeds open fonts, resolves `Selection` into `ResolvedCv`, provides the single-column default Typst template, and renders deterministic PDFs and 2x PNG page previews.

#### [NEW] `assets/fonts/` & `tests/fixtures/text/glyphs.txt`
- Vendors `NotoSans-Regular.ttf`, `NotoSans-Bold.ttf`, `NotoSans-Italic.ttf`, `NotoSans-BoldItalic.ttf` and `OFL.txt` from `/usr/share/fonts/noto` and `/usr/share/licenses/noto-fonts` (`T2.1`, `INV-7`, `RENDER-4`, recorded in `D-017`).
- `tests/fixtures/text/glyphs.txt` containing Latin, Latin Extended, Greek, and Cyrillic pangrams/characters.

#### [NEW] `crates/quire-core/src/resolve.rs`
Implements `RESOLVE-1` through `RESOLVE-6`:
- Pure function `pub fn resolve(selection: &Selection, snapshot: &VaultSnapshot) -> ResolvedCv`.
- Orders sections strictly: `experience`, `project`, `education`, `certification`; omits empty sections (`RESOLVE-1`).
- Orders entries within each section: current (`end_month.is_none() && start_month.is_some()`) first, then `end_month` descending, `start_month` descending, `sort_order` ascending (`RESOLVE-2`).
- Preserves highlight order from `selection` (`RESOLVE-3`).
- Formats `dates` as `Mon YYYY – Mon YYYY`, `Mon YYYY – Present`, or `Mon YYYY` (`RESOLVE-4`).
- Groups skills by `category` in first-seen selection order, with `category: null` placed last (`RESOLVE-5`).
- Ensures absent optional fields serialize as `null`, never `""` (`RESOLVE-6`).

#### [NEW] `assets/templates/default.typ`
Implements `RENDER-2`, `RENDER-3`, `RENDER-8`, `RESOLVE-6`:
- Reads `#let cv = json(bytes(sys.inputs.cv_json))` (`INV-3`, `D-018`).
- Single-column layout using embedded `Noto Sans`, rendering real text headings (`Summary`, `Experience`, `Projects`, `Education`, `Certifications`, `Skills`) and handling every nullable field cleanly without stray separators.

#### [NEW] `crates/quire-core/src/render.rs`
Implements `RENDER-1` through `RENDER-7`:
- Rejects forbidden template constructs (`eval`, `read`, `include`, external `import`) and validates templates against `tests/fixtures/resolved/full.json` on save (`RENDER-3`).
- Configures `TypstEngine` with embedded `assets/fonts/` only (`INV-7`) and passes `cv_json` via `sys.inputs`.
- Sets fixed PDF creation timestamp (`Datetime::from_ymd_hms(2026, 1, 1, 0, 0, 0)`) and deterministic document ID (`ident`) in `PdfOptions` (`RENDER-5`).
- Collects Typst compiler warnings (including missing-glyph warnings, `RENDER-4`) and maps compiler errors with line/column diagnostics (`RENDER-6`).
- `render_preview` renders each page via `typst_render::render(&page, 2.0)` and encodes PNG bytes (`RENDER-7`).

#### [NEW] `tests/fixtures/` & `tests/golden/`
- `tests/fixtures/vault/full.toml`
- `tests/fixtures/selection/full.json`, `minimal.json`, `special-chars.json`
- `tests/fixtures/resolved/full.json`, `minimal.json`, `special-chars.json`
- `tests/golden/` hashes and reading-order verification (`T2.4`, `T2.5`, `RENDER-9` using `pdf-extract`).

---

### Milestone M3 — Validation and Drafts (`T3.1` – `T3.4`)

Implements the `Selection` schema, agent-actionable validation rules, transactional draft creation pipeline, and artifact finalisation/export.

#### [NEW] `crates/quire-core/schemas/selection.schema.json` & `crates/quire-core/src/selection.rs`
Exact JSON Schema from `SPEC 7.1` embedded via `include_str!` and strongly typed `Selection` struct (`T3.1`).

#### [NEW] `crates/quire-core/src/validate.rs`
Implements `VAL-1` through `VAL-7`:
- `validate_schema(raw_json: &serde_json::Value) -> Result<Selection, Vec<ValidationError>>` (`VAL-1`, code `SCHEMA`).
- `validate(selection: &Selection, snapshot: &VaultSnapshot) -> Result<Vec<Warning>, Vec<ValidationError>>`:
  - `VAL-2` (`UNKNOWN_ID`): checks every `entry_id`, `highlight_id`, `skill_id` exists in non-archived snapshot; message tells the agent which ID is invalid and suggests calling `get_vault` / `get_profile`.
  - `VAL-3` (`WRONG_ENTRY`): checks highlight belongs to parent `entry_id`; message names the actual parent `entry_id`.
  - `VAL-4` (`DUPLICATE_ID`): checks no `entry_id`, `highlight_id`, or `skill_id` is repeated.
  - `VAL-5` (`UNSOURCED_NUMBER`): extracts numbers matching `\d+([.,]\d+)?(%|k|m|bn|x)?` (case-insensitive suffixes, normalizing thousands separators `1,200` -> `1200`) from `summary`, `email.subject`, `email.body` and warns if absent from vault text.
  - `VAL-7` (`EMPTY_ENTRY`): warns when an entry has 0 highlights and `description` is `None`.

#### [NEW] `crates/quire-core/src/pipeline.rs`
Implements `T3.3` & `T3.4`:
- `submit_selection_draft(pool, app_id, raw_selection, created_by, run_id)`:
  - Checks `MCP-10`: if latest draft for `app_id` has identical canonical `selection_json`, returns it without inserting a new version.
  - Runs `VAL-1..VAL-5, VAL-7`, resolves `ResolvedCv`, renders PDF with default (or selected) template, checks `VAL-6` (`OVER_PAGE_TARGET`), and inserts the `draft` artifact with `version = max_version + 1` in one transaction (`MCP-9`).
- `finalise_artifact(pool, paths, settings, artifact_id)` (`T3.4`, `INV-1`, `INV-5`, `SET-1`, `SET-2`):
  - Marks draft artifact `state = 'final'` and sets `finalised_at`. Updates application status from `'new'` to `'drafted'`.
  - Sanitizes `{full_name} - {company} - {role}.pdf` (replacing `/ \ : * ? " < > |` and control chars with `-`, truncating to 150 chars, `SET-2`) and copies `pdf_bytes` to `export.dir`. If file copy fails, returns the warning while keeping the database state `final` (`SET-1`).

---

### Milestone M4 — MCP Server (`T4.1` – `T4.4`)

Exposes Quire's read tools and `submit_draft` over stdio via `rmcp`.

#### [NEW] `crates/quire-mcp/Cargo.toml` & `crates/quire-mcp/src/lib.rs`
- Configures `tracing_subscriber` writing exclusively to `std::io::stderr` before starting `rmcp` (`MCP-1`, `MCP-2`, `INV-4`).
- Server instructions (`MCP-4`): states that the vault is the sole source of facts, bullets are verbatim, and summaries/emails must not invent numbers absent from the vault.
- Structured tool error helper returning `CallToolResult::error` with `{ "code", "message", "details" }` (`MCP-3`).
- Tools (`MCP-5a..d`, `MCP-6..11`):
  - `get_profile`: profile, links, non-archived skills.
  - `list_tags`: `[{ slug, label, entry_count }]` sorted by `entry_count` desc.
  - `get_vault`: optional `tags`, `kinds`, `limit`; computes `score` (max weight among requested tags, or `0`), sorts by `score` desc then `RESOLVE-2` date order, and returns `unknown_tags` (`MCP-7`, `MCP-8`).
  - `get_application`: returns `{ id, company, role, source_url, jd_text, status }`.
  - `submit_draft`: invokes `quire_core::pipeline::submit_selection_draft` with `created_by = "mcp"`.

#### [NEW] `crates/quire-mcp/tests/protocol.rs`
Spawns `quire --mcp` over stdio pipes, runs JSON-RPC `initialize`, `tools/list`, and `tools/call` for all 5 tools and error cases, asserting every stdout line is valid JSON-RPC (`T4.1–T4.3`).

---

### Milestone M5 — Orchestration (`T5.1` – `T5.5`)

Implements `settings.toml`, application CLI, `AgentRunner` trait, `ClaudeRunner`, fake agent binary for testing, `quire generate`, and `quire doctor`.

#### [NEW] `crates/quire-core/src/settings.rs`
Implements Section 14 (`T5.2`):
- Loads `<config_dir>/settings.toml` using `toml_edit::DocumentMut` so unknown keys are preserved on save and logged once.
- Provides typed accessors and defaults for `agent.*`, `intake.*`, and `export.*`.

#### [NEW] `assets/prompts/system.md`
System prompt instructing Claude to call `get_application`, `get_profile`, `list_tags`, and `get_vault`, select the most relevant entries/highlights/skills without inventing facts or numbers, and return JSON conforming to the selection schema.

#### [NEW] `crates/quire-agent/src/lib.rs` & `crates/quire-agent/src/claude.rs`
Implements `SPEC 10.1` & `10.2` (`AGENT-1` to `AGENT-11`):
- `AgentRunner` trait with `name()`, `check()`, and `run(req, events, cancel)`.
- `ClaudeRunner`:
  - Resolves `claude` via `settings.agent.claude_path` or `$SHELL -lc 'command -v claude'` (`AGENT-1`).
  - Executes inside a fresh `tempfile::TempDir` (`AGENT-2`) in its own process group (`process_group(0)` on Unix) so timeout/cancel kills the entire process group via `killpg` (`AGENT-9`).
  - Passes inline `--mcp-config`, `--strict-mcp-config`, `--allowedTools "mcp__quire__get_profile,mcp__quire__list_tags,mcp__quire__get_vault,mcp__quire__get_application"` (omitting `submit_draft`, `AGENT-5`), `--permission-mode dontAsk`, `--append-system-prompt`, `--output-format json`, `--json-schema`, `--max-budget-usd`, plus optional `--model` and `--bare` (`AGENT-3..7`).
  - Task prompt contains only the `application_id` and instruction to call `get_application` (`AGENT-6`).
  - Records `agent_runs` row at start and updates state (`succeeded`, `failed`, `cancelled`, `timed_out`), `cost_usd`, `error`, and last 4 KB of stderr (`AGENT-8..10`).
  - Feeds `structured_output` into `submit_selection_draft` with `created_by = "claude"` and `run_id` (`AGENT-11`).

#### [NEW] `crates/quire-agent/tests/fake_claude.rs`
Test binary simulating `claude` behaviors driven by env vars (`FAKE_CLAUDE_MODE=success|hang|crash|malformed_json|missing_structured_output|invalid_selection`) to test all `AGENT-8..11` paths deterministically (`T5.3`, `T5.4`).

---

### Milestone M6 — GUI (`T6.1` – `T6.7`)

Builds the Dioxus 0.7 desktop interface in `crates/quire-app/src/gui/`.

#### [NEW] `crates/quire-app/src/gui/mod.rs` & Screen Modules
- **`mod.rs` (`T6.1`, `ARCH-2`, `GUI-8`, `NFR-2`)**:
  - Top-level shell with sidebar navigation (`Vault`, `Applications`, `Run`, `Draft Review`, `History`, `Templates`, `Settings`).
  - Background task helper spawning all DB, render, and agent work on Tokio tasks so the UI thread never blocks (`GUI-8`).
  - 1-second ticker polling `PRAGMA data_version` and refreshing signals automatically when external MCP processes commit (`ARCH-2`).
- **`review.rs` (`T6.2`, `GUI-4`)**:
  - Displays 2x PNG page previews (`render_preview`, `RENDER-7`), validation/render warnings with explanations, email subject & body with Copy buttons and `mailto:` link (`D-007`), and Finalise button with irreversible-action confirmation dialog.
- **`run.rs` (`T6.3`, `GUI-3`)**:
  - Starts `ClaudeRunner::run` for the selected application, streams `RunEvent` updates, shows live elapsed timer, Cancel button (`CancellationToken`), and error display with Retry.
- **`applications.rs` (`T6.4`, `GUI-2`)**:
  - Lists applications with status filter/update, creates applications via paste or URL fetch, shows truncation (`>50,000` chars, `INTAKE-5`) and duplicate-URL warnings (`INTAKE-6`), and requires user confirmation/editing of fetched JD text before saving (`INTAKE-3`).
- **`vault.rs` (`T6.5`, `GUI-1`)**:
  - Editors for Profile & Links, Entries (`experience`, `project`, `education`, `certification`) with soft-archive, Highlights with up/down reordering, Tags & Weights (1–10 + rationale), and Skills.
- **`history.rs`, `templates.rs`, `settings.rs` (`T6.6`, `GUI-5..7`)**:
  - Artifact version history per application with click-to-review/export.
  - Template list, default toggle, `page_target` (1–4), and Typst source editor with compile validation on save (`RENDER-3`).
  - Settings editor for all Section 14 keys, including the third-party privacy notice on `intake.use_jina` (`INTAKE-4`).

---

### Milestone M7 — Intake and Packaging (`T7.1` – `T7.3`)

Completes URL job-description fetching, `quire install-mcp`, and Linux/macOS packaging files.

#### [NEW] `crates/quire-core/src/intake.rs`
Implements `INTAKE-1` to `INTAKE-6` and `INV-9`:
- Local HTTP GET via `reqwest` + readable text extraction via `readability` (`INTAKE-2`).
- Optional Jina Reader backend (`https://r.jina.ai/<url>`) when `settings.intake.use_jina` is enabled (`INTAKE-4`).
- Truncates JD text exceeding 50,000 characters and returns a truncation warning (`INTAKE-5`).
- Checks existing applications for matching `source_url` and returns a duplicate-URL warning (`INTAKE-6`).

#### [MODIFY] `crates/quire-app/src/cli.rs`
Implements `T7.2` (`quire install-mcp`):
- Registers `<current_exe> --mcp` with Claude Code (`claude mcp add` or idempotent config update), printing exact changes made.

#### [NEW] `packaging/arch/PKGBUILD` & `packaging/macos/Info.plist` + `packaging/macos/bundle.sh`
Implements `T7.3` (`NFR-3`):
- Arch Linux `PKGBUILD` building the single release binary `quire` with `webkit2gtk-4.1` and `gtk3` runtime dependencies.
- macOS `.app` bundle layout and script packaging `target/release/quire` into `Quire.app`.

#### [NEW] `docs/manual-tests.md` & `docs/feedback.md`
Records manual test verification steps and checkpoint notes required by `PLAN.md`.

---

## Verification Commands

```bash
# Format and lint checks
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings

# Offline SQLx query verification and full test suite
SQLX_OFFLINE=true cargo test --workspace

# Dependency boundary check (INV-6)
cargo tree -p quire-core
```
