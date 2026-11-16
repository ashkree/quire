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

