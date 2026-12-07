import { invoke } from "@tauri-apps/api/core";
import { formatExportFilename, serializeVaultToToml } from "./cv-helpers";
import type {
  Application,
  ApplicationStatus,
  Artifact,
  CancelRunKey,
  ChatMessage,
  ChatResponse,
  DoctorReport,
  Entry,
  ExtractedApplication,
  FinaliseResult,
  Highlight,
  ImportSummary,
  InstallMcpResult,
  KitSelectionResult,
  NewApplication,
  NewEntry,
  NewHighlight,
  NewProfileLink,
  NewSkill,
  NewTag,
  PreviewResult,
  Profile,
  ProfileInput,
  ProfileLink,
  RunnerKind,
  RunnersStatus,
  RunnersUsage,
  Selection,
  Settings,
  Skill,
  Tag,
  Template,
  VaultBundle,
  Warning,
  WipKit,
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

const WIP_STORAGE_KEY = "quire_wip_kits_v1";

function readMockWipKits(): WipKit[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = window.localStorage.getItem(WIP_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return (parsed as WipKit[])
      .slice()
      .sort((a, b) => (b.updated_at || "").localeCompare(a.updated_at || ""));
  } catch {
    return [];
  }
}

function writeMockWipKits(kits: WipKit[]): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(WIP_STORAGE_KEY, JSON.stringify(kits));
  } catch {
    // Ignore storage quota or private-mode errors in browser preview
  }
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
  runnersStatus: RunnersStatus;
  runnersUsage: RunnersUsage;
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
  runnersStatus: {
    claude: {
      runner: "claude",
      available: true,
      resolved_path: "/usr/local/bin/claude",
      version: "2.1.4 (Claude Code)",
      mcp_installed: false,
      rate_limited: true,
      error: "Usage quota reached — resets shortly (browser mock)",
    },
    agy: {
      runner: "agy",
      available: true,
      resolved_path: "/usr/local/bin/agy",
      version: "agy 0.14.2",
      mcp_installed: true,
      rate_limited: false,
      error: null,
    },
  },
  runnersUsage: {
    claude: {
      runner: "claude",
      runs_today: 6,
      runs_7d: 21,
      runs_total: 67,
      cost_today_usd: 0.86,
      cost_7d_usd: 3.92,
      cost_total_usd: 12.4,
      max_budget_usd: 1.0,
      last_run_at: "2026-12-03T08:40:00Z",
      last_state: "failed",
      last_error: "429 rate_limit_error: usage limit reached",
      is_rate_limited: true,
    },
    agy: {
      runner: "agy",
      runs_today: 3,
      runs_7d: 14,
      runs_total: 42,
      cost_today_usd: 0.24,
      cost_7d_usd: 1.48,
      cost_total_usd: 5.12,
      max_budget_usd: 1.0,
      last_run_at: "2026-12-03T09:15:00Z",
      last_state: "succeeded",
      last_error: null,
      is_rate_limited: false,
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

  async archiveEntry(id: string): Promise<void> {
    return callBackend("archive_entry", { id }, () => {
      const entry = mockStore.entries.find((e) => e.id === id);
      if (entry) {
        const now = nowIso();
        entry.archived_at = now;
        entry.updated_at = now;
      }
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

  async archiveHighlight(id: string): Promise<void> {
    return callBackend("archive_highlight", { id }, () => {
      const hl = mockStore.highlights.find((h) => h.id === id);
      if (hl) {
        const now = nowIso();
        hl.archived_at = now;
        hl.updated_at = now;
      }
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

  async deleteSkill(id: string): Promise<void> {
    return callBackend("delete_skill", { id }, () => {
      mockStore.skills = mockStore.skills.filter((s) => s.id !== id);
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

  async deleteTag(id: string): Promise<void> {
    return callBackend("delete_tag", { id }, () => {
      mockStore.tags = mockStore.tags.filter((t) => t.id !== id);
    });
  },

  async importVaultToml(tomlStr: string): Promise<ImportSummary> {
    return callBackend("import_vault_toml", { tomlStr }, () => {
      const skillMatches = Array.from(
        tomlStr.matchAll(/\[\[skills\]\][\s\S]*?name\s*=\s*"([^"]+)"/g)
      );
      const tagMatches = Array.from(
        tomlStr.matchAll(
          /\[\[tags\]\][\s\S]*?slug\s*=\s*"([^"]+)"[\s\S]*?label\s*=\s*"([^"]+)"/g
        )
      );
      for (const m of skillMatches) {
        const name = m[1].trim();
        if (name && !mockStore.skills.some((s) => s.name === name)) {
          mockStore.skills.push({
            id: mockId("sk"),
            name,
            category: null,
            sort_order: mockStore.skills.length,
          });
        }
      }
      for (const m of tagMatches) {
        const slug = normalizeSlug(m[1] || m[2]);
        const label = m[2].trim();
        const existing = mockStore.tags.find((t) => t.slug === slug);
        if (existing) {
          existing.label = label;
        } else if (slug) {
          mockStore.tags.push({ id: mockId("tg"), slug, label });
        }
      }
      return {
        profile_updated: false,
        links_count: 0,
        tags_count: tagMatches.length,
        skills_count: skillMatches.length,
        entries_count: 0,
        highlights_count: 0,
      };
    });
  },

  async exportVaultToml(): Promise<string> {
    return callBackend("export_vault_toml", undefined, () =>
      serializeVaultToToml({
        profile: { ...mockStore.profile },
        links: mockStore.links.map((l) => ({ ...l })),
        entries: mockStore.entries.map((e) => ({ ...e })),
        highlights: mockStore.highlights.map((h) => ({ ...h })),
        skills: mockStore.skills.map((s) => ({ ...s })),
        tags: mockStore.tags.map((t) => ({ ...t })),
      })
    );
  },

  async autofillProfile(resumeText: string): Promise<ImportSummary> {
    return callBackend("autofill_profile", { resumeText }, () => {
      const now = nowIso();
      const lines = resumeText
        .split(/\r?\n/)
        .map((l) => l.trim())
        .filter(Boolean);
      const bulletLines = lines
        .filter((l) => /^[-*•]\s+/.test(l))
        .map((l) => l.replace(/^[-*•]\s+/, "").trim())
        .filter((l) => l.length >= 12);

      let entriesCount = 0;
      let targetEntry = mockStore.entries.find((e) => !e.archived_at);
      if (!targetEntry) {
        targetEntry = {
          id: mockId("ent"),
          kind: "experience",
          title: lines[0]?.slice(0, 64) || "Imported Experience",
          organisation: null,
          location: null,
          url: null,
          description: null,
          start_month: null,
          end_month: null,
          sort_order: mockStore.entries.length,
          archived_at: null,
          updated_at: now,
        };
        mockStore.entries.push(targetEntry);
        entriesCount = 1;
      }

      const toAdd =
        bulletLines.length > 0
          ? bulletLines.slice(0, 6)
          : lines.length > 0
            ? [lines[0]]
            : [];
      for (const body of toAdd) {
        mockStore.highlights.push({
          id: mockId("hl"),
          entry_id: targetEntry.id,
          body,
          sort_order: mockStore.highlights.filter(
            (h) => h.entry_id === targetEntry!.id
          ).length,
          archived_at: null,
          updated_at: now,
        });
      }

      return {
        profile_updated: false,
        links_count: 0,
        tags_count: 0,
        skills_count: 0,
        entries_count: entriesCount,
        highlights_count: toAdd.length,
      };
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

  async fetchJobUrl(url: string): Promise<string> {
    return callBackend("fetch_job_url", { url }, () => {
      const cleaned = url.trim();
      return `Fetched posting content from ${cleaned}\n\nRole overview: Design and build reliable Rust systems, deterministic local-first storage, and developer tooling.\nRequirements: Strong experience with Rust, SQLite internals, distributed systems, and automated testing.`;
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

  async saveTemplate(
    id: string,
    typstSource: string,
    pageTarget: number
  ): Promise<Template> {
    return callBackend("save_template", { id, typstSource, pageTarget }, () => {
      const tpl = mockStore.templates.find((t) => t.id === id);
      if (!tpl) {
        throw new Error(`Template '${id}' not found`);
      }
      tpl.typst_source = typstSource;
      tpl.page_target = pageTarget;
      tpl.updated_at = nowIso();
      return { ...tpl };
    });
  },

  async setDefaultTemplate(id: string): Promise<void> {
    return callBackend("set_default_template", { id }, () => {
      mockStore.templates = mockStore.templates.map((t) => ({
        ...t,
        is_default: t.id === id,
      }));
    });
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

  async extractPdfText(bytes: number[]): Promise<string> {
    return callBackend("extract_pdf_text", { bytes }, () => {
      const kb = Math.max(1, Math.round(bytes.length / 1024));
      return [
        `[Simulated PDF text extraction in browser preview (${kb} KB)]`,
        "",
        "Clara Vance — Staff Systems Engineer",
        "Edinburgh, UK · clara.vance@fastmail.com",
        "",
        "EXPERIENCE",
        "Staff Systems Engineer, Northbridge Telemetry (2022–Present)",
        "- Re-architected the WAL compaction pipeline in Rust, cutting p99 write latency from 48 ms to 6.2 ms under 120k events/sec load.",
        "- Designed a deterministic SQLite snapshot sync protocol across 14,000 desktop clients with zero data-loss incidents.",
        "",
        "SKILLS",
        "Rust, SQLite, Tokio, Linux Performance, PostgreSQL, TypeScript",
      ].join("\n");
    });
  },

  async previewSelection(
    selection: Selection,
    templateId?: string | null
  ): Promise<PreviewResult> {
    return callBackend(
      "preview_selection",
      { selection, templateId: templateId ?? null },
      () => {
        const tpl =
          (templateId
            ? mockStore.templates.find((t) => t.id === templateId)
            : mockStore.templates.find((t) => t.is_default)) ??
          mockStore.templates[0];
        const pageTarget = tpl?.page_target ?? 1;
        const selectedHighlights = selection.entries.reduce(
          (sum, e) => sum + e.highlight_ids.length,
          0
        );
        const warnings: Warning[] = [];
        if (selectedHighlights === 0) {
          warnings.push({
            code: "NO_HIGHLIGHTS",
            message: "No experience highlights are selected yet.",
          });
        } else if (pageTarget === 1 && selectedHighlights > 7) {
          warnings.push({
            code: "PAGE_DENSITY",
            message: `${selectedHighlights} highlights selected on a 1-page template; consider trimming to avoid page overflow.`,
          });
        }
        return {
          page_previews: [],
          page_count: pageTarget,
          warnings,
        };
      }
    );
  },

  async saveDraft(
    applicationId: string,
    selection: Selection,
    templateId?: string | null
  ): Promise<Artifact> {
    return callBackend(
      "save_draft",
      { applicationId, selection, templateId: templateId ?? null },
      () => {
        const now = nowIso();
        const existingVersions = mockStore.artifacts
          .filter((a) => a.application_id === applicationId)
          .map((a) => a.version);
        const nextVersion =
          existingVersions.length > 0 ? Math.max(...existingVersions) + 1 : 1;
        const tpl =
          (templateId
            ? mockStore.templates.find((t) => t.id === templateId)
            : mockStore.templates.find((t) => t.is_default)) ??
          mockStore.templates[0];
        const created: Artifact = {
          id: mockId("art"),
          application_id: applicationId,
          version: nextVersion,
          state: "draft",
          selection_json: JSON.stringify(selection),
          resolved_json: JSON.stringify({ profile: mockStore.profile.full_name }),
          template_id: tpl?.id ?? null,
          template_source: tpl?.typst_source ?? "",
          template_sha256: "mock-tpl-sha256",
          typst_version: "0.15.1",
          quire_version: "0.1.0",
          pdf_sha256: mockId("sha256"),
          page_count: tpl?.page_target ?? 1,
          warnings_json: "[]",
          email_subject: selection.email.subject,
          email_body: selection.email.body,
          created_by: mockStore.settings.agent.runner,
          run_id: null,
          created_at: now,
          finalised_at: null,
        };
        mockStore.artifacts.unshift(created);
        return { ...created };
      }
    );
  },

  async renderArtifactPreview(artifactId: string): Promise<string[]> {
    return callBackend("render_artifact_preview", { artifactId }, () => []);
  },

  async finaliseArtifact(artifactId: string): Promise<FinaliseResult> {
    return callBackend("finalise_artifact", { artifactId }, () => {
      const art = mockStore.artifacts.find((a) => a.id === artifactId);
      if (!art) {
        throw new Error(`Artifact '${artifactId}' not found`);
      }
      art.state = "final";
      art.finalised_at = nowIso();
      const app = mockStore.applications.find(
        (a) => a.id === art.application_id
      );
      const filename = formatExportFilename(
        mockStore.settings.export.filename,
        mockStore.profile,
        app?.company ?? "Company",
        app?.role ?? "Role"
      );
      const exportDir = mockStore.settings.export.dir || "~/Downloads";
      return {
        artifact: { ...art },
        exported_path: `${exportDir.replace(/\/$/, "")}/${filename}`,
        export_warning: null,
      };
    });
  },

  async exportArtifactPdf(artifactId: string, outPath: string): Promise<number> {
    return callBackend("export_artifact_pdf", { artifactId, outPath }, () => {
      const art = mockStore.artifacts.find((a) => a.id === artifactId);
      if (!art) {
        throw new Error(`Artifact '${artifactId}' not found`);
      }
      return 42180;
    });
  },

  async cancelRun(key: CancelRunKey): Promise<boolean> {
    return callBackend("cancel_run", { key }, () => true);
  },

  // Work-in-Progress (WIP) Application Kits
  async listWipKits(): Promise<WipKit[]> {
    return callBackend("list_wip_kits", undefined, () => readMockWipKits());
  },

  async saveWipKit(kit: WipKit): Promise<WipKit> {
    return callBackend("save_wip_kit", { kit }, () => {
      const saved: WipKit = {
        ...kit,
        id: kit.id.trim() || mockId("wip"),
        step: (kit.step === 1 || kit.step === 2 || kit.step === 3
          ? kit.step
          : 1) as 1 | 2 | 3,
        updated_at: nowIso(),
      };
      const existing = readMockWipKits().filter((item) => item.id !== saved.id);
      const next = [saved, ...existing].sort((a, b) =>
        (b.updated_at || "").localeCompare(a.updated_at || "")
      );
      writeMockWipKits(next);
      return { ...saved };
    });
  },

  async deleteWipKit(id: string): Promise<boolean> {
    return callBackend("delete_wip_kit", { id }, () => {
      const target = id.trim();
      if (!target) return false;
      const existing = readMockWipKits();
      const next = existing.filter((item) => item.id !== target);
      if (next.length === existing.length) return false;
      writeMockWipKits(next);
      return true;
    });
  },

  // Diagnostics & Runner Health / Usage
  async checkRunnersStatus(): Promise<RunnersStatus> {
    return callBackend("check_runners_status", undefined, () => ({
      claude: { ...mockStore.runnersStatus.claude },
      agy: { ...mockStore.runnersStatus.agy },
    }));
  },

  async getRunnerUsageStats(): Promise<RunnersUsage> {
    return callBackend("get_runner_usage_stats", undefined, () => ({
      claude: {
        ...mockStore.runnersUsage.claude,
        max_budget_usd: mockStore.settings.agent.max_budget_usd,
      },
      agy: {
        ...mockStore.runnersUsage.agy,
        max_budget_usd: mockStore.settings.agent.max_budget_usd,
      },
    }));
  },

  async installMcpForRunner(runner: RunnerKind): Promise<InstallMcpResult> {
    return callBackend("install_mcp_for_runner", { runner }, () => {
      mockStore.runnersStatus[runner].mcp_installed = true;
      const configPath =
        runner === "claude"
          ? "~/.claude.json"
          : "~/.gemini/antigravity/mcp_config.json";
      return {
        runner,
        summary: `Registered Quire MCP server for ${runner === "claude" ? "Claude Code" : "Antigravity (agy)"}`,
        config_path: configPath,
      };
    });
  },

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
