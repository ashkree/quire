import { invoke } from "@tauri-apps/api/core";
import type {
  Application,
  ApplicationStatus,
  Artifact,
  ChatMessage,
  ChatResponse,
  DoctorReport,
  Entry,
  ExtractedApplication,
  Highlight,
  KitSelectionResult,
  NewApplication,
  NewEntry,
  NewHighlight,
  NewProfileLink,
  NewSkill,
  NewTag,
  Profile,
  ProfileInput,
  ProfileLink,
  RunnerKind,
  Selection,
  Settings,
  Skill,
  Tag,
  Template,
  VaultBundle,
} from "./types";

/**
 * Returns true when running inside the Tauri v2 desktop webview,
 * and false when running in a standard browser via `pnpm --dir ui dev`.
 */
export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function callBackend<T>(
  command: string,
  args: Record<string, unknown> | undefined,
  fallback: () => T | Promise<T>
): Promise<T> {
  if (isTauri()) {
    return invoke<T>(command, args);
  }
  return fallback();
}

function nowIso(): string {
  return new Date().toISOString().replace(/\.\d{3}Z$/, "Z");
}

function mockId(prefix: string): string {
  const rand = Math.random().toString(36).slice(2, 10);
  return `${prefix}-${Date.now().toString(36)}-${rand}`;
}

function normalizeSlug(input: string): string {
  return input
    .trim()
    .toLowerCase()
    .replace(/[\s_]+/g, "-")
    .replace(/[^a-z0-9-]/g, "")
    .replace(/-+/g, "-")
    .replace(/^-|-$/g, "");
}

// ---------------------------------------------------------------------------
// Realistic Clara Vance In-Memory Mock Store (for browser `pnpm dev`)
// ---------------------------------------------------------------------------

interface MockStore {
  profile: Profile;
  links: ProfileLink[];
  entries: Entry[];
  highlights: Highlight[];
  skills: Skill[];
  tags: Tag[];
  templates: Template[];
  applications: Application[];
  artifacts: Artifact[];
  settings: Settings;
}

const INITIAL_SELECTION_OXIDE: Selection = {
  summary:
    "Staff systems engineer specialising in Rust, embedded storage engines, and deterministic local-first infrastructure. Track record of cutting tail latency by 87% and shipping zero-data-loss SQLite sync protocols across 14,000 desktop clients.",
  entries: [
    { entry_id: "ent-1", highlight_ids: ["hl-1", "hl-2", "hl-3"] },
    { entry_id: "ent-2", highlight_ids: ["hl-4", "hl-5"] },
  ],
  skill_ids: ["sk-1", "sk-2", "sk-4", "sk-6"],
  email: {
    subject: "Application: Staff Systems Software Engineer — Clara Vance",
    body: `Hello Oxide team,

I've followed Oxide's work on co-designed hardware and Rust control-plane tooling for years, and I'm excited to apply for the Staff Systems Software Engineer role.

Most recently at Northbridge Telemetry, I led the Rust WAL compaction rewrite (bringing p99 write latency from 48 ms down to 6.2 ms) and built our deterministic SQLite snapshot sync layer. I've attached a tailored 1-page CV with further details.

Warm regards,
Clara Vance`,
  },
};

const mockStore: MockStore = {
  profile: {
    id: 1,
    full_name: "Clara Vance",
    email: "clara.vance@fastmail.com",
    phone: "+44 7700 900412",
    location: "Edinburgh, UK (Remote / Hybrid)",
    headline:
      "Staff Systems Engineer — Rust, Distributed Storage & Developer Tooling",
    updated_at: "2026-11-29T17:00:00Z",
  },
  links: [
    {
      id: "lnk-1",
      label: "GitHub",
      url: "https://github.com/claravance",
      sort_order: 0,
    },
    {
      id: "lnk-2",
      label: "Writing & Notes",
      url: "https://claravance.dev/notes",
      sort_order: 1,
    },
    {
      id: "lnk-3",
      label: "LinkedIn",
      url: "https://linkedin.com/in/clara-vance",
      sort_order: 2,
    },
  ],
  entries: [
    {
      id: "ent-1",
      kind: "experience",
      title: "Staff Systems Engineer",
      organisation: "Northbridge Telemetry",
      location: "Edinburgh / Remote",
      url: null,
      description:
        "Technical lead for the embedded ingestion engine and local-first query layer serving 420+ enterprise deployments.",
      start_month: "2022-04",
      end_month: null,
      sort_order: 0,
      archived_at: null,
      updated_at: "2026-11-29T17:00:00Z",
    },
    {
      id: "ent-2",
      kind: "experience",
      title: "Senior Infrastructure Engineer",
      organisation: "Kelpie Cloud",
      location: "Glasgow, UK",
      url: null,
      description:
        "Core storage and sandbox isolation engineer building NVMe block replication and fast developer build runners.",
      start_month: "2019-01",
      end_month: "2022-03",
      sort_order: 1,
      archived_at: null,
      updated_at: "2026-11-29T17:00:00Z",
    },
    {
      id: "ent-3",
      kind: "education",
      title: "MEng Computer Science",
      organisation: "University of Edinburgh",
      location: "Edinburgh, UK",
      url: null,
      description: "First-class honours, focus on operating systems and databases.",
      start_month: "2014-09",
      end_month: "2018-06",
      sort_order: 2,
      archived_at: null,
      updated_at: "2026-11-29T17:00:00Z",
    },
  ],
  highlights: [
    {
      id: "hl-1",
      entry_id: "ent-1",
      body: "Re-architected the WAL compaction pipeline in Rust, cutting p99 write latency from 48 ms to 6.2 ms under 120k events/sec load.",
      sort_order: 0,
      archived_at: null,
      updated_at: "2026-11-29T17:00:00Z",
    },
    {
      id: "hl-2",
      entry_id: "ent-1",
      body: "Designed a deterministic SQLite snapshot sync protocol used across 14,000 desktop clients with zero data-loss incidents over 24 months.",
      sort_order: 1,
      archived_at: null,
      updated_at: "2026-11-29T17:00:00Z",
    },
    {
      id: "hl-3",
      entry_id: "ent-1",
      body: "Mentored 5 engineers across storage and CLI teams; instituted property-based testing that caught 19 edge-case crash bugs prior to GA.",
      sort_order: 2,
      archived_at: null,
      updated_at: "2026-11-29T17:00:00Z",
    },
    {
      id: "hl-4",
      entry_id: "ent-2",
      body: "Built zero-downtime NVMe volume migration tooling in Rust and Linux io_uring, moving 180 TB of live customer state without packet loss.",
      sort_order: 0,
      archived_at: null,
      updated_at: "2026-11-29T17:00:00Z",
    },
    {
      id: "hl-5",
      entry_id: "ent-2",
      body: "Reduced cold-start times for internal build sandboxes by 64% via overlayfs image layering and static musl binaries.",
      sort_order: 1,
      archived_at: null,
      updated_at: "2026-11-29T17:00:00Z",
    },
  ],
  skills: [
    { id: "sk-1", name: "Rust", category: "Languages", sort_order: 0 },
    {
      id: "sk-2",
      name: "SQLite & WAL Internals",
      category: "Storage",
      sort_order: 1,
    },
    { id: "sk-3", name: "Typst", category: "Tooling", sort_order: 2 },
    { id: "sk-4", name: "Tokio / Async I/O", category: "Systems", sort_order: 3 },
    { id: "sk-5", name: "PostgreSQL", category: "Storage", sort_order: 4 },
    { id: "sk-6", name: "Linux Performance", category: "Systems", sort_order: 5 },
    { id: "sk-7", name: "TypeScript", category: "Languages", sort_order: 6 },
    {
      id: "sk-8",
      name: "CI / Release Engineering",
      category: "Infra",
      sort_order: 7,
    },
  ],
  tags: [
    { id: "tg-1", slug: "systems", label: "Systems Programming" },
    { id: "tg-2", slug: "local-first", label: "Local-First" },
    { id: "tg-3", slug: "leadership", label: "Leadership" },
    { id: "tg-4", slug: "devtools", label: "Developer Tools" },
    { id: "tg-5", slug: "observability", label: "Observability" },
  ],
  templates: [
    {
      id: "tpl-classic",
      name: "classic-editorial",
      page_target: 1,
      is_default: true,
      updated_at: "2026-11-20T12:00:00Z",
      typst_source: `#let cv = json(bytes(sys.inputs.cv_json))
#set page(paper: "a4", margin: (x: 16mm, y: 15mm))
#set text(font: "Noto Sans", size: 9.5pt, fill: rgb("#302f2c"))

= #cv.profile.full_name
#text(size: 8.5pt, fill: rgb("#5c5952"))[#cv.profile.location · #cv.profile.email]`,
    },
    {
      id: "tpl-two-page",
      name: "compact-two-page",
      page_target: 2,
      is_default: false,
      updated_at: "2026-11-24T09:15:00Z",
      typst_source: `#let cv = json(bytes(sys.inputs.cv_json))
#set page(paper: "a4", margin: (x: 14mm, y: 14mm))
#set text(font: "Noto Sans", size: 9pt, fill: rgb("#302f2c"))

= #cv.profile.full_name`,
    },
  ],
  applications: [
    {
      id: "app-oxide",
      company: "Oxide Computer",
      role: "Staff Systems Software Engineer",
      source_url: "https://oxide.computer/careers/staff-systems",
      jd_text:
        "Design and implement Rust control-plane services, reliable storage paths, and hardware-software diagnostics for Oxide racks.",
      jd_fetched_at: "2026-11-29T16:10:00Z",
      status: "drafted",
      created_at: "2026-11-29T16:10:00Z",
      updated_at: "2026-11-29T17:42:32Z",
    },
    {
      id: "app-zed",
      company: "Zed Industries",
      role: "Senior Rust Engineer — Collaboration",
      source_url: "https://zed.dev/jobs/rust-collaboration",
      jd_text:
        "Build low-latency CRDT collaboration protocols, local-first state sync, and high-frame-rate Rust editor infrastructure.",
      jd_fetched_at: "2026-11-21T10:30:00Z",
      status: "interview",
      created_at: "2026-11-21T10:30:00Z",
      updated_at: "2026-11-25T14:00:00Z",
    },
    {
      id: "app-turso",
      company: "Turso",
      role: "Principal Storage Engineer",
      source_url: "https://turso.tech/careers/principal-storage",
      jd_text:
        "Architect libSQL storage internals, WAL replication, and deterministic crash recovery for distributed SQLite.",
      jd_fetched_at: null,
      status: "sent",
      created_at: "2026-11-18T09:00:00Z",
      updated_at: "2026-11-19T11:20:00Z",
    },
  ],
  artifacts: [
    {
      id: "art-oxide-2",
      application_id: "app-oxide",
      version: 2,
      state: "draft",
      selection_json: JSON.stringify(INITIAL_SELECTION_OXIDE),
      resolved_json: JSON.stringify({ profile: "Clara Vance" }),
      template_id: "tpl-classic",
      template_source: "",
      template_sha256: "mock-tpl-sha256",
      typst_version: "0.15.1",
      quire_version: "0.1.0",
      pdf_sha256: "mock-pdf-sha256-oxide-v2",
      page_count: 1,
      warnings_json: JSON.stringify([
        {
          code: "PAGE_DENSITY",
          message:
            "Page 1 is at 94% vertical fill; adding another highlight may overflow to page 2.",
        },
      ]),
      email_subject: INITIAL_SELECTION_OXIDE.email.subject,
      email_body: INITIAL_SELECTION_OXIDE.email.body,
      created_by: "claude",
      run_id: "run-oxide-2",
      created_at: "2026-11-29T17:42:32Z",
      finalised_at: null,
    },
  ],
  settings: {
    agent: {
      runner: "claude",
      claude_path: null,
      agy_path: null,
      model: null,
      timeout_secs: 300,
      max_budget_usd: 1.0,
      use_bare: false,
    },
    intake: {
      use_jina: false,
    },
    export: {
      dir: null,
      filename: "{full_name} - {company} - {role}.pdf",
    },
  },
};

// ---------------------------------------------------------------------------
// Public Typed Dual-Mode API
// ---------------------------------------------------------------------------

export const api = {
  // Vault & Profile
  async getVault(): Promise<VaultBundle> {
    return callBackend("get_vault", undefined, () => ({
      profile: { ...mockStore.profile },
      links: mockStore.links.map((l) => ({ ...l })),
      entries: mockStore.entries.map((e) => ({ ...e })),
      highlights: mockStore.highlights.map((h) => ({ ...h })),
      skills: mockStore.skills.map((s) => ({ ...s })),
      tags: mockStore.tags.map((t) => ({ ...t })),
    }));
  },

  async saveProfile(input: ProfileInput): Promise<Profile> {
    return callBackend("save_profile", { input }, () => {
      mockStore.profile = {
        ...mockStore.profile,
        ...input,
        updated_at: nowIso(),
      };
      return { ...mockStore.profile };
    });
  },

  async upsertLink(input: NewProfileLink): Promise<ProfileLink> {
    return callBackend("upsert_link", { input }, () => {
      const existing = input.id
        ? mockStore.links.find((l) => l.id === input.id)
        : undefined;
      if (existing) {
        existing.label = input.label;
        existing.url = input.url;
        if (input.sort_order != null) existing.sort_order = input.sort_order;
        return { ...existing };
      }
      const created: ProfileLink = {
        id: input.id ?? mockId("lnk"),
        label: input.label,
        url: input.url,
        sort_order: input.sort_order ?? mockStore.links.length,
      };
      mockStore.links.push(created);
      return { ...created };
    });
  },

  async deleteLink(id: string): Promise<void> {
    return callBackend("delete_link", { id }, () => {
      mockStore.links = mockStore.links.filter((l) => l.id !== id);
    });
  },

  async upsertEntry(input: NewEntry): Promise<Entry> {
    return callBackend("upsert_entry", { input }, () => {
      const now = nowIso();
      const existing = input.id
        ? mockStore.entries.find((e) => e.id === input.id)
        : undefined;
      if (existing) {
        Object.assign(existing, {
          kind: input.kind,
          title: input.title,
          organisation: input.organisation ?? null,
          location: input.location ?? null,
          url: input.url ?? null,
          description: input.description ?? null,
          start_month: input.start_month ?? null,
          end_month: input.end_month ?? null,
          sort_order: input.sort_order ?? existing.sort_order,
          archived_at: input.archived_at ?? existing.archived_at,
          updated_at: now,
        });
        return { ...existing };
      }
      const created: Entry = {
        id: input.id ?? mockId("ent"),
        kind: input.kind,
        title: input.title,
        organisation: input.organisation ?? null,
        location: input.location ?? null,
        url: input.url ?? null,
        description: input.description ?? null,
        start_month: input.start_month ?? null,
        end_month: input.end_month ?? null,
        sort_order: input.sort_order ?? mockStore.entries.length,
        archived_at: input.archived_at ?? null,
        updated_at: now,
      };
      mockStore.entries.push(created);
      return { ...created };
    });
  },

  async upsertHighlight(input: NewHighlight): Promise<Highlight> {
    return callBackend("upsert_highlight", { input }, () => {
      const now = nowIso();
      const existing = input.id
        ? mockStore.highlights.find((h) => h.id === input.id)
        : undefined;
      if (existing) {
        existing.body = input.body;
        if (input.sort_order != null) existing.sort_order = input.sort_order;
        existing.archived_at = input.archived_at ?? existing.archived_at;
        existing.updated_at = now;
        return { ...existing };
      }
      const created: Highlight = {
        id: input.id ?? mockId("hl"),
        entry_id: input.entry_id,
        body: input.body,
        sort_order:
          input.sort_order ??
          mockStore.highlights.filter((h) => h.entry_id === input.entry_id)
            .length,
        archived_at: input.archived_at ?? null,
        updated_at: now,
      };
      mockStore.highlights.push(created);
      return { ...created };
    });
  },

  async upsertSkill(input: NewSkill): Promise<Skill> {
    return callBackend("upsert_skill", { input }, () => {
      const existing = input.id
        ? mockStore.skills.find((s) => s.id === input.id)
        : undefined;
      if (existing) {
        existing.name = input.name;
        existing.category = input.category ?? null;
        if (input.sort_order != null) existing.sort_order = input.sort_order;
        return { ...existing };
      }
      const created: Skill = {
        id: input.id ?? mockId("sk"),
        name: input.name,
        category: input.category ?? null,
        sort_order: input.sort_order ?? mockStore.skills.length,
      };
      mockStore.skills.push(created);
      return { ...created };
    });
  },

  async upsertTag(input: NewTag): Promise<Tag> {
    return callBackend("upsert_tag", { input }, () => {
      const slug = normalizeSlug(input.slug || input.label);
      const existing = mockStore.tags.find(
        (t) => t.id === input.id || t.slug === slug
      );
      if (existing) {
        existing.label = input.label;
        existing.slug = slug;
        return { ...existing };
      }
      const created: Tag = {
        id: input.id ?? mockId("tg"),
        slug,
        label: input.label,
      };
      mockStore.tags.push(created);
      return { ...created };
    });
  },

  // Applications & Artifacts
  async listApplications(): Promise<Application[]> {
    return callBackend("list_applications", undefined, () =>
      mockStore.applications.map((a) => ({ ...a }))
    );
  },

  async createApplication(input: NewApplication): Promise<Application> {
    return callBackend("create_application", { input }, () => {
      const now = nowIso();
      const created: Application = {
        id: mockId("app"),
        company: input.company,
        role: input.role,
        source_url: input.source_url ?? null,
        jd_text: input.jd_text,
        jd_fetched_at: null,
        status: input.status ?? "new",
        created_at: now,
        updated_at: now,
      };
      mockStore.applications.unshift(created);
      return { ...created };
    });
  },

  async updateApplicationStatus(
    id: string,
    status: ApplicationStatus
  ): Promise<Application> {
    return callBackend("update_application_status", { id, status }, () => {
      const app = mockStore.applications.find((a) => a.id === id);
      if (!app) {
        throw new Error(`Application '${id}' not found`);
      }
      app.status = status;
      app.updated_at = nowIso();
      return { ...app };
    });
  },

  async listArtifacts(applicationId?: string): Promise<Artifact[]> {
    return callBackend("list_artifacts", { applicationId }, () =>
      mockStore.artifacts
        .filter((a) => !applicationId || a.application_id === applicationId)
        .map((a) => ({ ...a }))
    );
  },

  // Templates
  async listTemplates(): Promise<Template[]> {
    return callBackend("list_templates", undefined, () =>
      mockStore.templates.map((t) => ({ ...t }))
    );
  },

  // Settings & Driver Switcher
  async getSettings(): Promise<Settings> {
    return callBackend("get_settings", undefined, () => ({
      agent: { ...mockStore.settings.agent },
      intake: { ...mockStore.settings.intake },
      export: { ...mockStore.settings.export },
    }));
  },

  async saveSettings(settings: Settings): Promise<Settings> {
    return callBackend("save_settings", { settings }, () => {
      mockStore.settings = {
        agent: { ...settings.agent },
        intake: { ...settings.intake },
        export: { ...settings.export },
      };
      return {
        agent: { ...mockStore.settings.agent },
        intake: { ...mockStore.settings.intake },
        export: { ...mockStore.settings.export },
      };
    });
  },

  async setActiveRunner(runner: RunnerKind): Promise<Settings> {
    return callBackend("set_active_runner", { runner }, () => {
      mockStore.settings.agent.runner = runner;
      return {
        agent: { ...mockStore.settings.agent },
        intake: { ...mockStore.settings.intake },
        export: { ...mockStore.settings.export },
      };
    });
  },

  // 3-Step Kit Flow & Chat (Agent-backed)
  async extractApplication(rawNote: string): Promise<ExtractedApplication> {
    return callBackend("extract_application", { rawNote }, () => ({
      company: "Oxide Computer",
      role: "Staff Systems Software Engineer",
      source_url: null,
      jd_text: rawNote.trim(),
    }));
  },

  async selectKitContent(applicationId: string): Promise<KitSelectionResult> {
    return callBackend("select_kit_content", { applicationId }, () => ({
      selection: structuredClone(INITIAL_SELECTION_OXIDE),
      warnings: [],
      runner_name: mockStore.settings.agent.runner,
    }));
  },

  async tweakKitSelection(
    applicationId: string,
    current: Selection,
    instruction: string
  ): Promise<KitSelectionResult> {
    return callBackend(
      "tweak_kit_selection",
      { applicationId, current, instruction },
      () => ({
        selection: {
          ...current,
          summary: `${current.summary} (Refined: ${instruction.trim()})`,
        },
        warnings: [],
        runner_name: mockStore.settings.agent.runner,
      })
    );
  },

  async runChatTurn(
    history: ChatMessage[],
    message: string
  ): Promise<ChatResponse> {
    return callBackend("run_chat_turn", { history, message }, () => ({
      reply: `Mock ${mockStore.settings.agent.runner} reply (${history.length + 1} messages in session): received "${message.trim()}". Connect via Tauri desktop to execute live MCP vault tools.`,
      runner_name: mockStore.settings.agent.runner,
    }));
  },

  // Diagnostics
  async runDoctor(): Promise<DoctorReport> {
    return callBackend("run_doctor", undefined, () => ({
      ok: true,
      data_dir: "~/.local/share/quire (browser mock)",
      config_dir: "~/.config/quire (browser mock)",
      checks: [
        {
          name: "SQLite Vault",
          ok: true,
          detail: "Browser mock store active (Clara Vance fixture)",
        },
        {
          name: "Embedded Typst",
          ok: true,
          detail: "Typst 0.15.1 + Noto Sans embedded",
        },
        {
          name: "Agent Runner",
          ok: true,
          detail: `Configured runner: ${mockStore.settings.agent.runner}`,
        },
      ],
    }));
  },
};
