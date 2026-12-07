// Strongly typed frontend models mirroring quire-core & quire-agent (SPEC 5, 7, 14).

export type RunnerKind = "claude" | "agy";

export interface Profile {
  id: number;
  full_name: string;
  email: string;
  phone: string | null;
  location: string | null;
  headline: string | null;
  updated_at: string;
}

export interface ProfileInput {
  full_name: string;
  email: string;
  phone: string | null;
  location: string | null;
  headline: string | null;
}

export interface ProfileLink {
  id: string;
  label: string;
  url: string;
  sort_order: number;
}

export interface NewProfileLink {
  id?: string | null;
  label: string;
  url: string;
  sort_order?: number | null;
}

export type EntryKind =
  | "experience"
  | "project"
  | "education"
  | "certification";

export interface Entry {
  id: string;
  kind: EntryKind;
  title: string;
  organisation: string | null;
  location: string | null;
  url: string | null;
  description: string | null;
  start_month: string | null;
  end_month: string | null;
  sort_order: number;
  archived_at: string | null;
  updated_at: string;
}

export interface NewEntry {
  id?: string | null;
  kind: EntryKind;
  title: string;
  organisation?: string | null;
  location?: string | null;
  url?: string | null;
  description?: string | null;
  start_month?: string | null;
  end_month?: string | null;
  sort_order?: number | null;
  archived_at?: string | null;
}

export interface Highlight {
  id: string;
  entry_id: string;
  body: string;
  sort_order: number;
  archived_at: string | null;
  updated_at: string;
}

export interface NewHighlight {
  id?: string | null;
  entry_id: string;
  body: string;
  sort_order?: number | null;
  archived_at?: string | null;
}

export interface Skill {
  id: string;
  name: string;
  category: string | null;
  sort_order: number;
}

export interface NewSkill {
  id?: string | null;
  name: string;
  category?: string | null;
  sort_order?: number | null;
}

export interface Tag {
  id: string;
  slug: string;
  label: string;
}

export interface NewTag {
  id?: string | null;
  slug: string;
  label: string;
}

export interface EntryTag {
  entry_id: string;
  tag_id: string;
  weight: number;
  rationale: string | null;
}

export interface HighlightTag {
  highlight_id: string;
  tag_id: string;
  weight: number;
}

export type ApplicationStatus =
  | "new"
  | "drafted"
  | "sent"
  | "interview"
  | "offer"
  | "rejected"
  | "withdrawn";

export const VALID_APPLICATION_STATUSES: readonly ApplicationStatus[] = [
  "new",
  "drafted",
  "sent",
  "interview",
  "offer",
  "rejected",
  "withdrawn",
] as const;

export interface Application {
  id: string;
  company: string;
  role: string;
  source_url: string | null;
  jd_text: string;
  jd_fetched_at: string | null;
  status: ApplicationStatus;
  created_at: string;
  updated_at: string;
}

export interface NewApplication {
  company: string;
  role: string;
  source_url?: string | null;
  jd_text: string;
  status?: ApplicationStatus;
}

export type ArtifactState = "draft" | "final";

export interface Warning {
  code: string;
  message: string;
}

export interface Artifact {
  id: string;
  application_id: string;
  version: number;
  state: ArtifactState;
  selection_json: string;
  resolved_json: string;
  template_id: string | null;
  template_source: string;
  template_sha256: string;
  typst_version: string;
  quire_version: string;
  pdf_sha256: string;
  page_count: number;
  warnings_json: string;
  email_subject: string | null;
  email_body: string | null;
  created_by: string;
  run_id: string | null;
  created_at: string;
  finalised_at: string | null;
}

export interface Template {
  id: string;
  name: string;
  typst_source: string;
  page_target: number;
  is_default: boolean;
  updated_at: string;
}

export interface AgentSettings {
  runner: RunnerKind;
  claude_path: string | null;
  agy_path: string | null;
  model: string | null;
  timeout_secs: number;
  max_budget_usd: number;
  use_bare: boolean;
}

export interface IntakeSettings {
  use_jina: boolean;
}

export interface ExportSettings {
  dir: string | null;
  filename: string;
}

export interface Settings {
  agent: AgentSettings;
  intake: IntakeSettings;
  export: ExportSettings;
}

export type ChatRole = "user" | "assistant";

export interface ChatMessage {
  role: ChatRole;
  content: string;
  timestamp: string;
}

export interface ChatResponse {
  reply: string;
  runner_name: RunnerKind;
}

export interface ExtractedApplication {
  company: string;
  role: string;
  source_url: string | null;
  jd_text: string;
}

export interface SelectionEntry {
  entry_id: string;
  highlight_ids: string[];
  highlight_overrides?: Record<string, string>;
}

export interface SelectionEmail {
  subject: string;
  body: string;
}

export interface Selection {
  summary: string;
  entries: SelectionEntry[];
  skill_ids: string[];
  email: SelectionEmail;
}

export interface KitSelectionResult {
  selection: Selection;
  warnings: Warning[];
  runner_name: RunnerKind;
}

export interface DoctorCheck {
  name: string;
  ok: boolean;
  detail: string;
}

export interface DoctorReport {
  ok: boolean;
  data_dir: string;
  config_dir: string;
  checks: DoctorCheck[];
}

export interface VaultBundle {
  profile: Profile | null;
  links: ProfileLink[];
  entries: Entry[];
  highlights: Highlight[];
  skills: Skill[];
  tags: Tag[];
}

export interface ImportSummary {
  profile_updated: boolean;
  links_count: number;
  tags_count: number;
  skills_count: number;
  entries_count: number;
  highlights_count: number;
}

export interface PreviewResult {
  page_previews: string[];
  page_count: number;
  warnings: Warning[];
}

export interface FinaliseResult {
  artifact: Artifact;
  exported_path: string | null;
  export_warning: string | null;
}

export type CancelRunKey =
  | "autofill"
  | "extract_application"
  | "select_kit_content"
  | "tweak_kit_selection"
  | "chat";

export interface RunnerHealth {
  runner: RunnerKind;
  available: boolean;
  resolved_path: string | null;
  version: string | null;
  mcp_installed: boolean;
  rate_limited: boolean;
  error: string | null;
}

export interface RunnersStatus {
  claude: RunnerHealth;
  agy: RunnerHealth;
}

export interface RunnerUsage {
  runner: RunnerKind;
  runs_today: number;
  runs_7d: number;
  runs_total: number;
  cost_today_usd: number;
  cost_7d_usd: number;
  cost_total_usd: number;
  max_budget_usd: number;
  last_run_at: string | null;
  last_state: string | null;
  last_error: string | null;
  is_rate_limited: boolean;
}

export interface RunnersUsage {
  claude: RunnerUsage;
  agy: RunnerUsage;
}

export interface InstallMcpResult {
  runner: string;
  summary: string;
  config_path: string | null;
}

export interface WipKit {
  id: string;
  application_id: string | null;
  step: 1 | 2 | 3;
  company: string;
  role: string;
  source_url: string;
  jd_text: string;
  template_id: string | null;
  selection: Selection | null;
  updated_at: string;
}
