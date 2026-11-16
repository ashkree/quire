# Post-M5 CLI Feedback and Observations

Observations and feedback from using the Quire CLI end-to-end (intake, settings, runner orchestration, finalise, export) prior to implementing the Dioxus desktop GUI (Milestone M6).

## 1. Flow & Usability Observations

- **Application Creation & Listing**:
  - `quire app add` with `--jd-file` and `--url` is fast and reliable. Truncation warning at 50,000 characters prevents prompt token exhaustion.
  - `quire app list` with columnar output gives an immediate overview of application status (`new`, `drafted`) and latest artifact state (`none`, `draft`, `final`).

- **Settings Management**:
  - `settings.toml` preserves custom unknown keys and formatting across loads and saves.
  - Custom export directory and filename formatting (`{full_name} - {company} - {role}.pdf`) work seamlessly on finalisation.

- **Agent Orchestration**:
  - Spawning `claude` with inline `--mcp-config` and `--strict-mcp-config` ensures complete isolation without modifying user's Claude config files.
  - Process group killing (`process_group(0)`) terminates hung or cancelled agent processes cleanly, capturing the last 4 KB of stderr.

## 2. Gaps and Improvements to Address in GUI (Milestone M6)

1. **Job Description Extraction Preview**:
   - In CLI, JD text is read directly from file. In the GUI, users will want a paste preview with character count before submitting (INTAKE-3).

2. **Real-Time Progress Feedback**:
   - The CLI emits `RunEvent` progress updates to stderr. In the GUI (GUI-3), a dedicated progress screen showing elapsed timer, live events, and a responsive Cancel button is essential.

3. **Side-by-Side Review & Draft Preview**:
   - In CLI, artifacts must be exported to view the PDF. In the GUI (GUI-4), rendered page preview images (RENDER-7) and one-click copy buttons for email subject/body make draft review substantially faster.

4. **Tag Weight Exploration**:
   - Viewing entry and highlight relevance scores against job description keywords will help users tune their vault weights interactively.
