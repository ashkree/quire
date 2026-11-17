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

**D-008 Claude is the only runner in v1** (2026-11-16, accepted)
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



