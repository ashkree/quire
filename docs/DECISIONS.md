# Decisions

Each entry records one decision and why. Agents add entries here when a task says "record" or when they choose something the spec leaves open. Use the next free number. Never edit an accepted entry; supersede it with a new one.

Format: **D-NNN Title** (date, status). Status is `accepted`, `proposed` (waiting for the owner) or `superseded by D-NNN`.

---

**D-001 The agent returns a selection; Quire saves it** (2026-11-16, accepted)
Spawned runs return the selection as structured output (`--json-schema`), and the GUI process validates, renders and saves it. Interactive Claude Code sessions use the `submit_draft` tool. Both paths share one pipeline (PLAN T3.3). Reason: the spawned agent has no write path, so a hostile job description cannot make it save anything.

**D-002 Select-only bullets in v1** (2026-11-16, accepted)
The agent chooses and orders highlights but cannot change their text. Every bullet prints exactly as stored. Rewording with a review step is Phase 2. Reason: removes the main hallucination risk and the review burden for v1.

**D-003 One profile** (2026-11-16, accepted)
A single profile row. The summary is written per application by the agent.

**D-004 Page target per template** (2026-11-16, accepted)
`templates.page_target`, default 1. Exceeding it is a warning, not an error.

**D-005 PDF bytes stored in the database** (2026-11-16, accepted)
`artifacts.pdf_bytes` is the source of truth. A copy is exported to a user-chosen folder on finalise. Reason: the record of what was sent survives a moved or deleted folder. One-page PDFs are tens of kilobytes.

**D-006 Intake: paste first, Jina off by default** (2026-11-16, accepted)
Paste is primary; local fetch second; Jina Reader is an opt-in backend. Reason: keeps the app local unless the user chooses otherwise.

**D-007 Email is draft-only** (2026-11-16, accepted)
Quire shows the subject and body with a copy button and a `mailto:` link. It never sends. Reason: sending needs mail credentials and OAuth, out of proportion for v1.

**D-008 Claude is the only runner in v1** (2026-11-16, superseded by D-028)
`agy` is deferred. The `AgentRunner` trait keeps room for it. Open follow-up: check what `agy` supports for non-interactive runs and MCP configuration.

**D-009 Name is Quire** (2026-11-16, accepted)
"Loom" is dropped; it is an existing product name.

**D-010 One `entries` table** (2026-11-16, accepted)
Experience, project, education and certification share one table with a `kind` column. Reason: removes the polymorphic `entity_id` of the original design, so tags get real foreign keys.

**D-011 Highlights are rows** (2026-11-16, accepted)
Each bullet is a row with its own id and tags, instead of a JSON array in a text column. Reason: bullets must be referenced, ranked and validated individually.

**D-012 Build order: core, CLI, MCP, agent, then GUI** (2026-11-16, accepted)
Reason: every risky piece is testable without a GUI, and real use of the CLI informs the GUI.

**D-013 Data reaches Typst as JSON input** (2026-11-16, accepted)
The template reads `sys.inputs.cv_json`. No text is ever interpolated into Typst source. Reason: Typst markup characters in user text would break compiles or run as code.

**D-014 Highlights render in the agent's order; entries in date order** (2026-11-16, accepted)
Reason: highlight order is the agent's relevance ranking; entry order follows CV convention.

**D-015 `--bare` is off by default** (2026-11-16, accepted)
`--bare` requires an API key and ignores subscription login. Runs instead use an empty temporary directory and `--strict-mcp-config`. Users with an API key can turn `agent.use_bare` on.

**D-016 Pinned dependency versions** (2026-11-16, accepted)
All external workspace dependencies are pinned to exact versions (`=x.y.z`) in root `Cargo.toml`:
- `dioxus = "=0.7.10"` (GUI desktop, `quire-app` only)
- `rmcp = "=3.10.0"` (MCP server, `quire-mcp` only)
- `typst-as-lib = "=0.17.0"` (embedded Typst engine)
- `typst = "=0.15.1"`, `typst-layout = "=0.15.1"`, `typst-pdf = "=0.15.1"`, `typst-render = "=0.15.1"`
- `sqlx = "=0.9.0"` (SQLite async pool, migrations)
- `tokio = "=1.54.1"`, `tokio-util = "=0.7.20"`
- `serde = "=1.0.229"`, `serde_json = "=1.0.154"`
- `toml = "=1.2.1"`, `toml_edit = "=0.25.19"`
- `uuid = "=1.29.2"`
- `thiserror = "=2.0.21"`, `anyhow = "=1.0.104"`
- `tracing = "=0.1.44"`, `tracing-subscriber = "=0.3.23"`, `tracing-appender = "=0.2.5"`
- `directories = "=6.0.0"`
- `clap = "=4.6.7"`
- `sha2 = "=0.11.1"`
- `jsonschema = "=0.61.2"`
- `reqwest = "=0.13.5"`, `readability = "=0.3.0"`
- Dev-dependencies: `pdf-extract = "=0.12.1"`, `proptest = "=1.12.0"`, `tempfile = "=3.20.0"`.
Reason: Guarantees deterministic compilation and reproducible behavior across environments, with `Cargo.lock` tracked.

**D-017 Embedded fonts** (2026-11-16, accepted)
`Noto Sans` (Regular, Bold, Italic, BoldItalic) under the SIL Open Font License 1.1, vendored into `assets/fonts/` with `LICENSE` and embedded directly into the binary via `include_bytes!`. No system font lookup is performed (`INV-7`).
Reason: Noto Sans provides clean, professional typography and complete coverage of Latin, Latin Extended, Greek, and Cyrillic scripts required by `RENDER-4`. Embedded font bytes ensure deterministic compilation and identical PDF output across Linux and macOS (`RENDER-5`). Verified by compiling `tests/fixtures/text/glyphs.txt` with zero missing-glyph warnings.

**D-018 Typst JSON input call verified** (2026-11-16, accepted)
Typst 0.15.1 and `typst-as-lib 0.17.0` verified to parse JSON inputs via `#let cv = json(bytes(sys.inputs.cv_json))`.
Passing data via `sys.inputs.cv_json` provides structured nested dictionaries and arrays, correctly interprets JSON `null` values as Typst `none`, and preserves special characters (including `#`, `$`, `%`, `&`, `*`, `_`, `\`, `<tag>`) without escaping or string interpolation (`INV-3`, `RENDER-2`). Tested across `full.json`, `minimal.json`, and `special-chars.json` fixtures.

**D-019 Claude Code version and flags verified** (2026-11-16, accepted)
`ClaudeRunner` invocation flags verified against `claude --version` `2.1.325 (Claude Code)`:
- `-p <prompt>` (print response and exit)
- `--mcp-config <inline_json>` (configure MCP stdio servers inline without modifying user config)
- `--strict-mcp-config` (only use specified MCP config)
- `--allowedTools <comma_separated_tools>` (restrict tool invocation to vault/application read tools)
- `--permission-mode dontAsk` (auto-approve tools without terminal interactive prompt)
- `--append-system-prompt <prompt>` (system instructions from assets/prompts/system.md)
- `--output-format json` (output envelope JSON with structured_output, is_error, total_cost_usd, model)
- `--json-schema <selection_schema>` (strict selection schema enforcement)
- `--max-budget-usd <budget>` (cost limit per run)
- `--model <model>` (optional model override)
- `--bare` (optional bare execution mode bypassing user plugins and hooks)
Reason: guarantees headless non-interactive agent execution producing schema-conformant structured selections while enforcing read-only MCP access.

**D-020 PDF text extraction dev-dependency** (2026-11-16, accepted)
`pdf-extract = "=0.12.1"` is chosen as the PDF text extraction library for verifying reading order in tests (`RENDER-9`, PLAN T2.5).
Reason: `pdf-extract` extracts text directly from in-memory PDF byte buffers via `extract_text_from_mem`, requires no external C libraries or system binaries, and preserves document flow order accurately across headings, grids, and list items.

**D-021 Native async fn in traits for AgentRunner** (2026-11-16, accepted)
`AgentRunner` uses native `async fn` in traits, supported natively in Rust 1.96 (`rust-toolchain.toml`, Rust 1.75+).
Reason: avoids adding external `async-trait` dependency and heap allocation overhead from `Box<dyn Future>`.

**D-022 URL fetch and readable text extraction** (2026-11-17, accepted)
URL fetching (INTAKE-2, INTAKE-4) is implemented in `quire-core::intake` using `reqwest` (HTTP client) and a readable HTML text extractor (`extract_html_readable_text` and `extract_readable_text`) integrating with `readability = "=0.3.0"`.
For default local fetch (`use_jina == false`), `extract_html_readable_text` parses and strips scripts, styles, noscript, head, nav, header, footer, svg, and comments, replaces block tags with newlines, removes remaining tags, decodes named and numeric HTML entities, and normalises whitespace.
For Jina Reader (`use_jina == true`), HTTP GET to `https://r.jina.ai/<url>` (with `QUIRE_JINA_BASE_URL` / `FetchOptions.jina_base_url` override for testing) extracts reader markdown/plain text.
All tests use a local loopback `TcpListener` server, keeping tests fully offline and hermetic (`INV-9`).

**D-023 Open-ended dates in RESOLVE-4** (2026-11-17, accepted)
RESOLVE-4 lists both `Mon YYYY – Present` and `Mon YYYY` alone "for an item without an end". A certification with a start and no end renders `Mon YYYY` (an award date); every other kind with a start and no end renders `Mon YYYY – Present` (DB-8: a null end means current). A start equal to the end also renders `Mon YYYY` alone.
Reason: a certification has no duration, while a current job or project does. Chosen by the owner after the 2026-11-17 review.

**D-024 VAL-5 counts digits touching letters; letter suffixes only at word end** (2026-11-17, accepted)
Every maximal digit run is checked, including runs touching letters (`Q3`, `50ms`, `10TB`, `p99`). A `k`, `m`, `bn` or `x` suffix is part of the number only when it ends the word, so `50ms` yields `50` and `5k` yields `5k`; `%` always attaches.
Reason: the spec defines a number as a maximal run of `\d+([.,]\d+)?`, and skipping runs next to letters let unsourced numbers through. Taking a suffix only at word end keeps `50ms` comparable with a vault `50 ms`. Chosen by the owner after the 2026-11-17 review.

**D-025 Vault import archives referenced rows instead of deleting them** (2026-11-17, accepted)
VAULT-2 says import replaces the vault; DB-6 allows hard delete only for unreferenced entries. Import therefore treats an entry or highlight absent from the file as follows: already archived, keep it untouched (export omits archived rows, so a round trip must not destroy them); referenced by any artifact, archive it; otherwise delete it. VAULT-4 still refuses when the row is active and a final artifact references it. Rows present in the file are upserted by id and un-archived, and tags are upserted by slug so their ids are stable.
Reason: reconciles VAULT-2 with DB-6 and makes export then import lossless (VAULT-3).

**D-026 CLI-1 exit codes for agent runs** (2026-11-17, accepted)
`quire generate` exits 1 when the user can fix the cause: `claude` missing or not logged in, an unknown application or template, or a run they cancelled (Ctrl-C). Agent failures (timeout, crash, unparseable or invalid output) and database or I/O failures exit 2. `quire artifact export` exits 1 for an unknown artifact or an unwritable `--out` path, 2 otherwise.
Reason: CLI-1 splits user errors from internal ones; agent misbehaviour is not caused by the user's input.

**D-027 Confirming fetched text on the command line** (2026-11-17, accepted)
`quire app add --url` prints the fetched text to stderr and asks `[y]es / [e]dit / [N]o`. Edit opens `$VISUAL`, `$EDITOR` or `vi` on a temporary file and shows the result again. Anything but yes, including closed stdin, saves nothing and exits 1. The prompt reads stdin even when it is not a terminal, so scripts can answer it.
Reason: INTAKE-3 requires fetched text to be shown for confirmation and editing before it is saved. Stdout stays the application id (CLI-1).

**D-028 Antigravity (`agy`) runner alongside Claude** (2026-11-21, accepted)
Supersedes D-008. `AgyRunner` implements `AgentRunner` in `quire-agent` (`name() == "agy"`), verified against `agy --version` `1.5.14`.
For each run in an isolated `TempDir` (`AGENT-2`), `AgyRunner` stages workspace customizations (`AGENTS.md` with `SYSTEM_PROMPT` and `.agents/plugins/quire/{plugin.json,mcp_config.json}` plus `.agents/mcp_config.json`) so `agy` discovers Quire's MCP server without modifying the user's global `~/.gemini/config/mcp_config.json` (`AGENT-3`), and invokes:
`agy -p <prompt> --dangerously-skip-permissions --disable-slash-commands --output-format json --json-schema <schema> [--model <model>]`.
`settings.toml` gains `agent.runner` (`"claude"` default, or `"agy"`) and `agent.agy_path`. The GUI (Settings, Run, and Auto-Fill), `quire generate --runner`, `quire doctor`, and `quire install-mcp --runner` support both `"claude"` and `"agy"`.

**D-029 Agent-powered Profile Auto-Fill from unstructured resume/CV text** (2026-11-21, accepted)
Users can paste unstructured resume/CV text (or load a text/markdown file) in the GUI's Profile -> Auto-Fill & Import / Export tab (or via `quire autofill <file>`) and invoke the configured agent runner (`claude` or `agy`) with `VAULT_AUTOFILL_SCHEMA_JSON` to extract a structured `TomlVault`. Deterministic post-processing (`sanitize_extracted_vault`) normalizes tag slugs (`DB-9`), ensures all referenced entry/highlight tags exist in top-level tags, coerces dates to `YYYY-MM` (`DB-8`), and fills required organisation/start fields (`DB-7`) before atomic import via `import_vault_from_toml`. The tab also provides direct GUI TOML import and export.

**D-030 Rename Vault to Profile in user-facing GUI and CLI labels** (2026-11-21, accepted)
The primary sidebar tab (`GUI-1`) is labeled `Profile` (with sub-tabs `Basic Info & Links`, `Entries & Highlights`, `Skills`, `Tags`, and `Auto-Fill & Import / Export`), while keeping internal database table names, MCP tool names (`get_vault`), and CLI output strings stable for compatibility.

**D-031 Opt-in MCP write and application-tracker tools (`--allow-vault-writes`)** (2026-12-02, accepted)
`quire --mcp` remains read-only on the vault plus `submit_draft` by default (5 tools: `get_profile`, `list_tags`, `get_vault`, `get_application`, `submit_draft`), keeping headless CV generation runs safe against prompt injection (`D-001`, `INV-1`). Passing `--allow-vault-writes` alongside `--mcp` enables 16 additional tools for interactive assistant sessions: profile/vault management (`upsert_profile`, `upsert_link`, `delete_link`, `upsert_skill`, `archive_skill`, `upsert_entry`, `archive_entry`, `upsert_highlight`, `archive_highlight`, `upsert_tag`, `set_entry_tags`, `set_highlight_tags`) and application-tracker/template helpers (`list_applications`, `add_application`, `update_application_status`, `list_templates`). `finalise` is never exposed via MCP (`INV-1`). Application status validation and updates (`VALID_STATUSES`, `is_valid_status`, `update_application_status`) are consolidated in `quire-core` and shared by both GUI and MCP. Reason: lets interactive chat agents maintain the user's career profile and job tracker without widening the attack surface of headless CV generation.

**D-032 Built-in GUI Chat tab backed by `quire-agent::chat`** (2026-12-02, accepted)
Quire provides a built-in `Chat` tab in the Dioxus GUI backed by `quire-agent::chat::run_chat_turn`. Each chat turn invokes the user's configured installed CLI runner (`claude` or `agy`, `INV-9`) inside an isolated temporary workspace (`AGENT-2`) with `quire --mcp --allow-vault-writes` attached (`D-031`) and `QUIRE_DATA_DIR` pointed at the active data directory. Writes take effect directly in SQLite (protected by `DB-6` and `INV-1`, which never exposes `finalise`) and surface automatically across Profile, Applications, and Draft Review via `ARCH-2` (`PRAGMA data_version` polling). Conversation history is session-scoped in memory with a `New Chat` reset button and per-turn cancellation (no new SQLite migration). Multi-turn context is passed in the prompt so behaviour is uniform across both `claude` and `agy`. `quire-core` remains pure (`INV-6`). Shared process-group, timeout/cancel, binary-resolution, and AGY workspace staging helpers are consolidated in `quire-agent::process`. Reason: gives users a natural conversational workflow for building their career profile, logging applications, and drafting CVs without leaving Quire or introducing direct API/network dependencies.

**D-033 Floating top icon-only rail and 5-tab Create workspace** (2026-12-02, accepted)
The GUI shell replaces the left sidebar and visible `SQLite live sync (1s)` badge with a centered Excalidraw-style floating top icon-only capsule rail (`#F4F2EA` paper capsule on `#E8E4D8` parchment canvas, `#302F2C` Asphalt active icon pill with `#EFEDE3` ink, CSS hover tooltips, zero `#FFFFFF`/`#000000`). Background 1-second `PRAGMA data_version` polling remains active silently per `ARCH-2`. Top-level navigation is streamlined to 5 tabs in exact order: `Create` (default), `Profile`, `Chat`, `Applications`, and `Settings`. `Create` (`crates/quire-app/src/gui/create.rs`) unifies `Generate` (`run::RunScreen`) and `Draft Review` (`review::DraftReviewScreen`) behind a segmented toggle (auto-switching to `Draft Review` upon run completion and directly reachable from `Applications`'s `Generate CV` / `Review Draft` actions) and provides a header `Templates` pill button opening `templates::TemplatesScreen` with a `← Back to Create` action. Standalone `History` and `Templates` top-level tabs are removed; `assets/styles/app.css` and `design/preview.html` stay synchronized (`NFR-3`). Reason: reduces navigation clutter, gives full horizontal canvas width to CV creation and review, and keeps the primary workflow in one default workspace.

**D-034 Drop GitHub Actions CI (T0.3 / NFR-4)** (2026-12-02, accepted)
GitHub Actions CI (`PLAN T0.3`, `SPEC NFR-4`) is dropped. Local checks (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) are run directly during development instead. Reason: user decided GitHub Actions CI is not needed for this project.

**D-035 Switch GUI shell from Dioxus to Tauri v2 + React + shadcn/ui** (2026-12-02, accepted)
The desktop GUI shell moves from Dioxus to Tauri v2 with a Vite + React + TypeScript + Tailwind CSS + shadcn/ui frontend under `ui/`, while keeping `quire-core`, `quire-agent`, `quire-mcp`, and the `quire` CLI completely intact (`INV-6`). All invariants (`INV-1`–`INV-9`) and `NFR-3` remain enforced: the UI uses Quire's zero-`#FFFFFF`/zero-`#000000` Paper & Notes theme (`#E8E4D8`/`#F4F2EA`, `#302F2C`, `#92A9E1`), local system font stacks, and offline inline SVG `feTurbulence` paper grain with zero external CDNs or remote fonts (`INV-9`). `ui/src/lib/api.ts` provides a typed dual-mode adapter calling Tauri `invoke` in the desktop app and falling back to an in-memory Clara Vance mock store in browser dev mode. Reason: gives Quire accessible, composable shadcn/ui primitives and faster UI iteration without disturbing the pure Rust core, Typst renderer, MCP server, or agent orchestration crates.

**D-036 Pinned Tauri v2 dependency versions** (2026-12-03, accepted)
Supersedes the `dioxus` entry in D-016 per D-035. `crates/quire-app` replaces `dioxus = "=0.7.10"` with pinned exact Tauri v2 dependencies in the workspace `Cargo.toml`:
- `tauri = "=2.13.0"` (desktop shell, `quire-app` only)
- `tauri-build = "=2.8.0"` (build-time context/asset embedding, `quire-app` build-dependency only)
Reason: preserves exact version pinning (`AGENTS.md`, D-016) while embedding `ui/dist` into the single `quire` binary (`NFR-3`) and keeping `quire-core`, `quire-agent`, and `quire-mcp` untouched (`INV-6`).

**D-037 Allow anchored tailoring of selected vault highlights (supersedes D-002 / INV-2)** (2026-12-07, accepted)
Supersedes D-002 and `INV-2`. `SelectionEntry` keeps `highlight_ids: Vec<String>` intact and adds an optional, backward-compatible `highlight_overrides: BTreeMap<String, String>` map (`#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]`) in `Selection` and `selection.schema.json` (each value 1..=600 chars). Every override key must reference a `highlight_id` selected in that entry's `highlight_ids` list and be non-empty after trimming, keeping every rendered bullet anchored to its source vault highlight. `resolve` renders the trimmed override when present and falls back to the stored vault `highlight.body` verbatim otherwise, with all text still reaching Typst strictly via `sys.inputs.cv_json` (`INV-3`). `VAL-5` unsourced-number checking scans all `highlight_overrides` values alongside `summary`, `email.subject`, and `email.body` so invented metrics still emit `UNSOURCED_NUMBER` warnings. In Step 2 (`Content`) of the UI, users can directly edit any selected bullet with a subtle modified indicator and a 1-click "Reset to vault original" button.
Reason: lets agents and users tailor bullet phrasing to match target-role terminology while preserving provenance to vault highlights, factual guardrails (`VAL-5`), and lossless 1-click reset to the original vault wording.
