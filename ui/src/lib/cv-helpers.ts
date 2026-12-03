import type {
  ApplicationStatus,
  Entry,
  Highlight,
  Profile,
  Selection,
  Skill,
  Tag,
  VaultBundle,
} from "./types";

export function isSafeHref(url: string | null | undefined): boolean {
  if (!url) return false;
  const trimmed = url.trim().toLowerCase();
  return (
    trimmed.startsWith("https://") ||
    trimmed.startsWith("http://") ||
    trimmed.startsWith("mailto:")
  );
}

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
] as const;

export function formatMonth(month: string | null | undefined): string {
  if (!month) return "Present";
  const match = /^(\d{4})-(\d{2})$/.exec(month.trim());
  if (!match) return month;
  const year = match[1];
  const idx = Number(match[2]) - 1;
  if (idx < 0 || idx > 11) return month;
  return `${MONTHS[idx]} ${year}`;
}

export function formatMonthRange(
  start: string | null | undefined,
  end: string | null | undefined
): string {
  if (!start && !end) return "";
  return `${start ? formatMonth(start) : "—"} – ${formatMonth(end)}`;
}

export function formatShortDate(iso: string | null | undefined): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  });
}

export function statusPillClasses(status: ApplicationStatus): string {
  switch (status) {
    case "offer":
      return "border-[var(--success-border)] bg-[var(--success-bg)] text-[var(--success-text)]";
    case "interview":
      return "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]";
    case "sent":
      return "border-[var(--info-border)] bg-[var(--info-bg)] text-[var(--info-text)]";
    case "drafted":
      return "border-[var(--warning-border)] bg-[var(--warning-bg)] text-[var(--warning-text)]";
    case "rejected":
    case "withdrawn":
      return "border-[var(--danger-border)] bg-[var(--danger-bg)] text-[var(--danger-text)]";
    case "new":
    default:
      return "border-border bg-secondary text-secondary-foreground";
  }
}

export function formatExportFilename(
  pattern: string,
  profile: Profile | null,
  company: string,
  role: string
): string {
  const sanitize = (value: string) =>
    value
      .trim()
      .replace(/[/\\:*?"<>|]+/g, "")
      .replace(/\s+/g, " ");

  const fullName = sanitize(profile?.full_name || "Candidate");
  const safeCompany = sanitize(company || "Company");
  const safeRole = sanitize(role || "Role");

  return (pattern || "{full_name} - {company} - {role}.pdf")
    .replace(/\{full_name\}/g, fullName)
    .replace(/\{company\}/g, safeCompany)
    .replace(/\{role\}/g, safeRole);
}

export function detectMatchingTags(jdText: string, tags: Tag[]): Tag[] {
  const hay = jdText.toLowerCase();
  if (!hay.trim()) return [];
  return tags.filter((tag) => {
    const slugTokens = tag.slug.toLowerCase().split("-").filter(Boolean);
    const labelLower = tag.label.toLowerCase();
    return (
      hay.includes(labelLower) ||
      hay.includes(tag.slug.toLowerCase()) ||
      slugTokens.some((tok) => tok.length >= 4 && hay.includes(tok))
    );
  });
}

export function detectMatchingSkills(jdText: string, skills: Skill[]): Skill[] {
  const hay = jdText.toLowerCase();
  if (!hay.trim()) return [];
  return skills.filter((skill) => {
    const tokens = skill.name
      .toLowerCase()
      .split(/[\s/,&-]+/)
      .filter((t) => t.length >= 2);
    return tokens.some((tok) => hay.includes(tok));
  });
}

export function parseSelectionJson(raw: string | null | undefined): Selection | null {
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as Selection;
    if (
      parsed &&
      typeof parsed.summary === "string" &&
      Array.isArray(parsed.entries) &&
      Array.isArray(parsed.skill_ids) &&
      parsed.email &&
      typeof parsed.email.subject === "string" &&
      typeof parsed.email.body === "string"
    ) {
      return parsed;
    }
    return null;
  } catch {
    return null;
  }
}

export function buildDefaultSelection(vault: VaultBundle | null, company: string, role: string): Selection {
  const activeEntries = (vault?.entries ?? []).filter((e) => !e.archived_at);
  const activeHighlights = (vault?.highlights ?? []).filter((h) => !h.archived_at);

  const entries = activeEntries
    .filter((e) => e.kind === "experience" || e.kind === "project")
    .slice(0, 3)
    .map((entry) => ({
      entry_id: entry.id,
      highlight_ids: activeHighlights
        .filter((h) => h.entry_id === entry.id)
        .sort((a, b) => a.sort_order - b.sort_order)
        .slice(0, 3)
        .map((h) => h.id),
    }));

  const skillIds = (vault?.skills ?? []).slice(0, 6).map((s) => s.id);
  const candidateName = vault?.profile?.full_name || "Candidate";

  return {
    summary:
      vault?.profile?.headline ||
      `Tailored profile for ${role || "the role"} at ${company || "your team"}.`,
    entries,
    skill_ids: skillIds,
    email: {
      subject: `Application: ${role || "Role"} — ${candidateName}`,
      body: `Hello ${company || "hiring"} team,\n\nI am writing to apply for the ${role || "open"} position. I have attached a tailored CV highlighting my most relevant experience.\n\nWarm regards,\n${candidateName}`,
    },
  };
}

export function serializeVaultToToml(vault: VaultBundle): string {
  const esc = (s: string) =>
    s.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/\n/g, "\\n");
  const lines: string[] = ["# Quire Career Vault Export", ""];

  if (vault.profile) {
    lines.push("[profile]");
    lines.push(`full_name = "${esc(vault.profile.full_name)}"`);
    lines.push(`email = "${esc(vault.profile.email)}"`);
    if (vault.profile.phone) lines.push(`phone = "${esc(vault.profile.phone)}"`);
    if (vault.profile.location) lines.push(`location = "${esc(vault.profile.location)}"`);
    if (vault.profile.headline) lines.push(`headline = "${esc(vault.profile.headline)}"`);
    lines.push("");
  }

  for (const link of vault.links) {
    lines.push("[[links]]");
    lines.push(`label = "${esc(link.label)}"`);
    lines.push(`url = "${esc(link.url)}"`);
    lines.push("");
  }

  for (const entry of vault.entries.filter((e) => !e.archived_at)) {
    lines.push("[[entries]]");
    lines.push(`id = "${esc(entry.id)}"`);
    lines.push(`kind = "${esc(entry.kind)}"`);
    lines.push(`title = "${esc(entry.title)}"`);
    if (entry.organisation) lines.push(`organisation = "${esc(entry.organisation)}"`);
    if (entry.location) lines.push(`location = "${esc(entry.location)}"`);
    if (entry.start_month) lines.push(`start_month = "${esc(entry.start_month)}"`);
    if (entry.end_month) lines.push(`end_month = "${esc(entry.end_month)}"`);
    if (entry.description) lines.push(`description = "${esc(entry.description)}"`);
    const entryHighlights = vault.highlights
      .filter((h) => h.entry_id === entry.id && !h.archived_at)
      .sort((a, b) => a.sort_order - b.sort_order);
    if (entryHighlights.length > 0) {
      lines.push("highlights = [");
      for (const h of entryHighlights) {
        lines.push(`  "${esc(h.body)}",`);
      }
      lines.push("]");
    }
    lines.push("");
  }

  for (const skill of vault.skills) {
    lines.push("[[skills]]");
    lines.push(`name = "${esc(skill.name)}"`);
    if (skill.category) lines.push(`category = "${esc(skill.category)}"`);
    lines.push("");
  }

  for (const tag of vault.tags) {
    lines.push("[[tags]]");
    lines.push(`slug = "${esc(tag.slug)}"`);
    lines.push(`label = "${esc(tag.label)}"`);
    lines.push("");
  }

  return lines.join("\n");
}

export interface ActivityEvent {
  id: string;
  label: string;
  detail: string;
  target: "create" | "profile" | "applications" | "settings";
  timestamp: string;
}

export function groupEntriesWithHighlights(
  vault: VaultBundle | null,
  selection: Selection
): Array<{ entry: Entry; highlights: Highlight[] }> {
  if (!vault) return [];
  const entryMap = new Map(vault.entries.map((e) => [e.id, e]));
  const hlMap = new Map(vault.highlights.map((h) => [h.id, h]));

  const resolved: Array<{ entry: Entry; highlights: Highlight[] }> = [];
  for (const sel of selection.entries) {
    const entry = entryMap.get(sel.entry_id);
    if (!entry) continue;
    const highlights = sel.highlight_ids
      .map((id) => hlMap.get(id))
      .filter((h): h is Highlight => Boolean(h));
    resolved.push({ entry, highlights });
  }
  return resolved;
}
