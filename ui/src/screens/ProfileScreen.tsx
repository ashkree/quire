import { useEffect, useMemo, useState } from "react";
import {
  Archive,
  ArrowDown,
  ArrowUp,
  Check,
  Copy,
  Download,
  ExternalLink,
  Loader2,
  Plus,
  Sparkles,
  Square,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { toast } from "sonner";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { api } from "@/lib/api";
import {
  formatMonth,
  formatMonthRange,
  isSafeHref,
} from "@/lib/cv-helpers";
import type { Entry, EntryKind, Highlight, VaultBundle } from "@/lib/types";
import { cn } from "@/lib/utils";

type ProfileSubTab = "basic" | "entries" | "skills" | "tags" | "autofill";

interface ProfileScreenProps {
  vault: VaultBundle | null;
  onVaultRefresh: () => Promise<void>;
  onRecordActivity: (
    label: string,
    detail: string,
    target: "create" | "profile" | "applications" | "settings"
  ) => void;
}

const ENTRY_KINDS: readonly EntryKind[] = [
  "experience",
  "project",
  "education",
  "certification",
];

interface EntryFieldSpec {
  visible: boolean;
  required: boolean;
  label: string;
  placeholder: string;
}

interface EntryKindFieldConfig {
  label: string;
  title: EntryFieldSpec;
  organisation: EntryFieldSpec;
  location: EntryFieldSpec;
  url: EntryFieldSpec;
  start_month: EntryFieldSpec;
  end_month: EntryFieldSpec;
  description: EntryFieldSpec;
}

const ENTRY_KIND_FIELD_CONFIG: Record<EntryKind, EntryKindFieldConfig> = {
  experience: {
    label: "Experience",
    title: {
      visible: true,
      required: true,
      label: "Title / Role",
      placeholder: "e.g. Staff Systems Engineer",
    },
    organisation: {
      visible: true,
      required: true, // DB-7
      label: "Organisation",
      placeholder: "e.g. Northbridge Telemetry",
    },
    location: {
      visible: true,
      required: false,
      label: "Location",
      placeholder: "e.g. Edinburgh / Remote",
    },
    url: {
      visible: false,
      required: false,
      label: "URL",
      placeholder: "",
    },
    start_month: {
      visible: true,
      required: true, // DB-7
      label: "Start Month (YYYY-MM)",
      placeholder: "2022-04",
    },
    end_month: {
      visible: true,
      required: false,
      label: "End Month (blank = Present)",
      placeholder: "Present",
    },
    description: {
      visible: true,
      required: false,
      label: "Summary",
      placeholder: "Optional concise role overview…",
    },
  },
  education: {
    label: "Education",
    title: {
      visible: true,
      required: true,
      label: "Degree / Title",
      placeholder: "e.g. MEng Computer Science",
    },
    organisation: {
      visible: true,
      required: true, // DB-7
      label: "Institution",
      placeholder: "e.g. University of Edinburgh",
    },
    location: {
      visible: true,
      required: false,
      label: "Location",
      placeholder: "e.g. Edinburgh, UK",
    },
    url: {
      visible: false,
      required: false,
      label: "URL",
      placeholder: "",
    },
    start_month: {
      visible: true,
      required: false,
      label: "Start Month (YYYY-MM)",
      placeholder: "2014-09",
    },
    end_month: {
      visible: true,
      required: false,
      label: "End Month (YYYY-MM)",
      placeholder: "2018-06",
    },
    description: {
      visible: true,
      required: false,
      label: "Summary",
      placeholder: "Optional honours, thesis, or focus…",
    },
  },
  project: {
    label: "Project",
    title: {
      visible: true,
      required: true,
      label: "Project Name",
      placeholder: "e.g. Local-First CV Engine",
    },
    organisation: {
      visible: false,
      required: false,
      label: "Organisation",
      placeholder: "",
    },
    location: {
      visible: false,
      required: false,
      label: "Location",
      placeholder: "",
    },
    url: {
      visible: true,
      required: false,
      label: "URL / Repo",
      placeholder: "https://github.com/...",
    },
    start_month: {
      visible: true,
      required: false,
      label: "Start Month (optional)",
      placeholder: "2024-01",
    },
    end_month: {
      visible: true,
      required: false,
      label: "End Month (optional)",
      placeholder: "Present",
    },
    description: {
      visible: true,
      required: false,
      label: "Summary",
      placeholder: "Optional concise project summary or stack…",
    },
  },
  certification: {
    label: "Certification",
    title: {
      visible: true,
      required: true,
      label: "Certification Name",
      placeholder: "e.g. AWS Solutions Architect",
    },
    organisation: {
      visible: true,
      required: false,
      label: "Issuer",
      placeholder: "e.g. Amazon Web Services",
    },
    location: {
      visible: false,
      required: false,
      label: "Location",
      placeholder: "",
    },
    url: {
      visible: true,
      required: false,
      label: "Credential URL",
      placeholder: "https://...",
    },
    start_month: {
      visible: true,
      required: false,
      label: "Award Date (YYYY-MM)",
      placeholder: "2024-06",
    },
    end_month: {
      visible: false,
      required: false,
      label: "End Month",
      placeholder: "",
    },
    description: {
      visible: true,
      required: false,
      label: "Summary",
      placeholder: "Optional credential notes or scope…",
    },
  },
};

function isValidYearMonth(value: string): boolean {
  return /^\d{4}-(0[1-9]|1[0-2])$/.test(value);
}

function validateEntryFields(
  kind: EntryKind,
  values: {
    title: string;
    organisation: string;
    start_month: string;
    end_month: string;
  }
): string | null {
  const cfg = ENTRY_KIND_FIELD_CONFIG[kind];
  if (!values.title) {
    return `${cfg.title.label} is required.`;
  }
  // DB-7: experience requires organisation and start_month; education requires organisation
  if (cfg.organisation.visible && cfg.organisation.required && !values.organisation) {
    return `${cfg.organisation.label} is required for ${cfg.label.toLowerCase()} entries.`;
  }
  if (cfg.start_month.visible && cfg.start_month.required && !values.start_month) {
    return `${cfg.start_month.label} is required for ${cfg.label.toLowerCase()} entries.`;
  }
  // DB-8: month format (YYYY-MM) and end_month >= start_month
  if (cfg.start_month.visible && values.start_month && !isValidYearMonth(values.start_month)) {
    return `${cfg.start_month.label} must use YYYY-MM format (e.g. 2024-06).`;
  }
  if (cfg.end_month.visible && values.end_month && !isValidYearMonth(values.end_month)) {
    return `${cfg.end_month.label} must use YYYY-MM format (e.g. 2025-03).`;
  }
  if (
    cfg.start_month.visible &&
    cfg.end_month.visible &&
    values.start_month &&
    values.end_month &&
    values.end_month < values.start_month
  ) {
    return "End month cannot be before start month.";
  }
  return null;
}

function formatEntryDate(entry: Entry): string {
  if (entry.kind === "certification") {
    return entry.start_month ? formatMonth(entry.start_month) : "";
  }
  if (entry.start_month && entry.end_month && entry.start_month === entry.end_month) {
    return formatMonth(entry.start_month);
  }
  return formatMonthRange(entry.start_month, entry.end_month);
}

function formatCompactUrl(url: string): string {
  return url.trim().replace(/^https?:\/\//i, "").replace(/\/+$/, "");
}

export function ProfileScreen({
  vault,
  onVaultRefresh,
  onRecordActivity,
}: ProfileScreenProps) {
  const [subTab, setSubTab] = useState<ProfileSubTab>("basic");

  // Basic Info form
  const [fullName, setFullName] = useState(vault?.profile?.full_name ?? "");
  const [email, setEmail] = useState(vault?.profile?.email ?? "");
  const [phone, setPhone] = useState(vault?.profile?.phone ?? "");
  const [location, setLocation] = useState(vault?.profile?.location ?? "");
  const [headline, setHeadline] = useState(vault?.profile?.headline ?? "");
  const [isSavingProfile, setIsSavingProfile] = useState(false);

  // Links form
  const [newLinkLabel, setNewLinkLabel] = useState("");
  const [newLinkUrl, setNewLinkUrl] = useState("");
  const [isSavingLink, setIsSavingLink] = useState(false);

  // Entries & Highlights form
  const [editingEntryId, setEditingEntryId] = useState<string | null>(null);
  const [entryKind, setEntryKind] = useState<EntryKind>("experience");
  const [entryTitle, setEntryTitle] = useState("");
  const [entryOrg, setEntryOrg] = useState("");
  const [entryLocation, setEntryLocation] = useState("");
  const [entryUrl, setEntryUrl] = useState("");
  const [entryStart, setEntryStart] = useState("");
  const [entryEnd, setEntryEnd] = useState("");
  const [entryDesc, setEntryDesc] = useState("");
  const [isSavingEntry, setIsSavingEntry] = useState(false);
  const [highlightDrafts, setHighlightDrafts] = useState<
    Record<string, string>
  >({});
  const entryFieldConfig = ENTRY_KIND_FIELD_CONFIG[entryKind];

  // Skills form
  const [skillName, setSkillName] = useState("");
  const [skillCategory, setSkillCategory] = useState("");
  const [isSavingSkill, setIsSavingSkill] = useState(false);

  // Tags form
  const [tagLabel, setTagLabel] = useState("");
  const [tagSlug, setTagSlug] = useState("");
  const [isSavingTag, setIsSavingTag] = useState(false);

  // Auto-Fill & TOML Import/Export
  const [resumePaste, setResumePaste] = useState("");
  const [isAutofilling, setIsAutofilling] = useState(false);
  const [tomlImportText, setTomlImportText] = useState("");
  const [isImportingToml, setIsImportingToml] = useState(false);

  useEffect(() => {
    if (!vault?.profile) return;
    setFullName(vault.profile.full_name);
    setEmail(vault.profile.email);
    setPhone(vault.profile.phone ?? "");
    setLocation(vault.profile.location ?? "");
    setHeadline(vault.profile.headline ?? "");
  }, [vault?.profile]);

  const activeEntries = useMemo(
    () =>
      (vault?.entries ?? [])
        .filter((e) => !e.archived_at)
        .sort((a, b) => a.sort_order - b.sort_order),
    [vault?.entries]
  );

  const activeHighlights = useMemo(
    () =>
      (vault?.highlights ?? [])
        .filter((h) => !h.archived_at)
        .sort((a, b) => a.sort_order - b.sort_order),
    [vault?.highlights]
  );

  async function handleSaveBasicInfo() {
    if (!fullName.trim() || !email.trim()) {
      toast.error("Full name and email are required.");
      return;
    }
    setIsSavingProfile(true);
    try {
      await api.saveProfile({
        full_name: fullName.trim(),
        email: email.trim(),
        phone: phone.trim() || null,
        location: location.trim() || null,
        headline: headline.trim() || null,
      });
      await onVaultRefresh();
      onRecordActivity("Updated profile", fullName.trim(), "profile");
      toast.success("Profile saved");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to save profile"
      );
    } finally {
      setIsSavingProfile(false);
    }
  }

  async function handleAddLink() {
    if (!newLinkLabel.trim() || !newLinkUrl.trim()) {
      toast.error("Link label and URL are required.");
      return;
    }
    setIsSavingLink(true);
    try {
      await api.upsertLink({
        label: newLinkLabel.trim(),
        url: newLinkUrl.trim(),
      });
      setNewLinkLabel("");
      setNewLinkUrl("");
      await onVaultRefresh();
      onRecordActivity("Added profile link", newLinkLabel.trim(), "profile");
      toast.success("Link added");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to add link");
    } finally {
      setIsSavingLink(false);
    }
  }

  async function handleDeleteLink(id: string) {
    try {
      await api.deleteLink(id);
      await onVaultRefresh();
      toast.success("Link removed");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to remove link");
    }
  }

  function startEditEntry(entry: Entry) {
    setEditingEntryId(entry.id);
    setEntryKind(entry.kind);
    setEntryTitle(entry.title);
    setEntryOrg(entry.organisation ?? "");
    setEntryLocation(entry.location ?? "");
    setEntryUrl(entry.url ?? "");
    setEntryStart(entry.start_month ?? "");
    setEntryEnd(entry.end_month ?? "");
    setEntryDesc(entry.description ?? "");
  }

  function clearEntryForm() {
    setEditingEntryId(null);
    setEntryKind("experience");
    setEntryTitle("");
    setEntryOrg("");
    setEntryLocation("");
    setEntryUrl("");
    setEntryStart("");
    setEntryEnd("");
    setEntryDesc("");
  }

  async function handleSaveEntry() {
    const cfg = ENTRY_KIND_FIELD_CONFIG[entryKind];
    const trimmedTitle = entryTitle.trim();
    const trimmedOrg = cfg.organisation.visible ? entryOrg.trim() : "";
    const trimmedLocation = cfg.location.visible ? entryLocation.trim() : "";
    const trimmedUrl = cfg.url.visible ? entryUrl.trim() : "";
    const trimmedStart = cfg.start_month.visible ? entryStart.trim() : "";
    const trimmedEnd = cfg.end_month.visible ? entryEnd.trim() : "";
    const trimmedDesc = cfg.description.visible ? entryDesc.trim() : "";

    const validationError = validateEntryFields(entryKind, {
      title: trimmedTitle,
      organisation: trimmedOrg,
      start_month: trimmedStart,
      end_month: trimmedEnd,
    });
    if (validationError) {
      toast.error(validationError);
      return;
    }

    setIsSavingEntry(true);
    try {
      await api.upsertEntry({
        id: editingEntryId,
        kind: entryKind,
        title: trimmedTitle,
        organisation: trimmedOrg || null,
        location: trimmedLocation || null,
        url: trimmedUrl || null,
        start_month: trimmedStart || null,
        end_month: trimmedEnd || null,
        description: trimmedDesc || null,
      });
      await onVaultRefresh();
      onRecordActivity(
        editingEntryId ? "Updated entry" : "Added entry",
        trimmedTitle,
        "profile"
      );
      toast.success(editingEntryId ? "Entry updated" : "Entry added");
      clearEntryForm();
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to save entry");
    } finally {
      setIsSavingEntry(false);
    }
  }

  async function handleArchiveEntry(entry: Entry) {
    try {
      await api.archiveEntry(entry.id);
      await onVaultRefresh();
      onRecordActivity("Archived entry", entry.title, "profile");
      toast.success(`Archived "${entry.title}"`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to archive entry"
      );
    }
  }

  async function handleAddHighlight(entryId: string) {
    const body = (highlightDrafts[entryId] ?? "").trim();
    if (!body) {
      toast.error("Enter highlight text first.");
      return;
    }
    try {
      await api.upsertHighlight({ entry_id: entryId, body });
      setHighlightDrafts((prev) => ({ ...prev, [entryId]: "" }));
      await onVaultRefresh();
      onRecordActivity("Added highlight", body.slice(0, 60), "profile");
      toast.success("Highlight added");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to add highlight"
      );
    }
  }

  async function handleReorderHighlight(
    entryHighlights: Highlight[],
    index: number,
    direction: -1 | 1
  ) {
    const targetIndex = index + direction;
    if (targetIndex < 0 || targetIndex >= entryHighlights.length) return;
    const current = entryHighlights[index];
    const swap = entryHighlights[targetIndex];
    try {
      await Promise.all([
        api.upsertHighlight({
          id: current.id,
          entry_id: current.entry_id,
          body: current.body,
          sort_order: targetIndex,
        }),
        api.upsertHighlight({
          id: swap.id,
          entry_id: swap.entry_id,
          body: swap.body,
          sort_order: index,
        }),
      ]);
      await onVaultRefresh();
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to reorder highlights"
      );
    }
  }

  async function handleArchiveHighlight(hl: Highlight) {
    try {
      await api.archiveHighlight(hl.id);
      await onVaultRefresh();
      toast.success("Highlight archived");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to archive highlight"
      );
    }
  }

  async function handleAddSkill() {
    if (!skillName.trim()) {
      toast.error("Skill name is required.");
      return;
    }
    setIsSavingSkill(true);
    try {
      await api.upsertSkill({
        name: skillName.trim(),
        category: skillCategory.trim() || null,
      });
      setSkillName("");
      setSkillCategory("");
      await onVaultRefresh();
      onRecordActivity("Added skill", skillName.trim(), "profile");
      toast.success("Skill added");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to add skill");
    } finally {
      setIsSavingSkill(false);
    }
  }

  async function handleDeleteSkill(id: string, name: string) {
    try {
      await api.deleteSkill(id);
      await onVaultRefresh();
      toast.success(`Removed skill "${name}"`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to remove skill"
      );
    }
  }

  async function handleAddTag() {
    if (!tagLabel.trim()) {
      toast.error("Tag label is required.");
      return;
    }
    setIsSavingTag(true);
    try {
      await api.upsertTag({
        label: tagLabel.trim(),
        slug: tagSlug.trim() || tagLabel.trim(),
      });
      setTagLabel("");
      setTagSlug("");
      await onVaultRefresh();
      onRecordActivity("Added tag", tagLabel.trim(), "profile");
      toast.success("Tag saved");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to add tag");
    } finally {
      setIsSavingTag(false);
    }
  }

  async function handleDeleteTag(id: string, slug: string) {
    try {
      await api.deleteTag(id);
      await onVaultRefresh();
      toast.success(`Removed tag #${slug}`);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to remove tag");
    }
  }

  async function handleAutofillFromPaste() {
    const raw = resumePaste.trim();
    if (!raw) {
      toast.error("Paste resume text or career notes first.");
      return;
    }
    setIsAutofilling(true);
    try {
      const summary = await api.autofillProfile(raw);
      setResumePaste("");
      await onVaultRefresh();
      const parts = [
        summary.entries_count > 0 ? `${summary.entries_count} entries` : null,
        summary.highlights_count > 0
          ? `${summary.highlights_count} highlights`
          : null,
        summary.skills_count > 0 ? `${summary.skills_count} skills` : null,
        summary.tags_count > 0 ? `${summary.tags_count} tags` : null,
      ].filter(Boolean);
      const detail =
        parts.length > 0 ? parts.join(", ") : "vault updated from resume text";
      onRecordActivity("Auto-filled profile", detail, "profile");
      toast.success(`Auto-fill complete (${detail})`);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Auto-fill failed");
    } finally {
      setIsAutofilling(false);
    }
  }

  async function handleCancelAutofill() {
    try {
      await api.cancelRun("autofill");
    } catch {
      // Ignore cancel errors if run already finished
    }
    setIsAutofilling(false);
    toast.info("Cancelled auto-fill run");
  }

  async function handleCopyToml() {
    try {
      const toml = await api.exportVaultToml();
      await navigator.clipboard.writeText(toml);
      toast.success("Copied vault TOML to clipboard");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Could not export or copy TOML"
      );
    }
  }

  async function handleDownloadToml() {
    try {
      const toml = await api.exportVaultToml();
      const blob = new Blob([toml], { type: "text/plain;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "quire-vault.toml";
      a.click();
      URL.revokeObjectURL(url);
      toast.success("Downloaded quire-vault.toml");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to export vault TOML"
      );
    }
  }

  async function handleImportToml() {
    const raw = tomlImportText.trim();
    if (!raw) {
      toast.error("Paste TOML content to import.");
      return;
    }
    setIsImportingToml(true);
    try {
      const summary = await api.importVaultToml(raw);
      await onVaultRefresh();
      setTomlImportText("");
      const parts = [
        summary.profile_updated ? "profile" : null,
        summary.entries_count > 0 ? `${summary.entries_count} entries` : null,
        summary.highlights_count > 0
          ? `${summary.highlights_count} highlights`
          : null,
        summary.skills_count > 0 ? `${summary.skills_count} skills` : null,
        summary.tags_count > 0 ? `${summary.tags_count} tags` : null,
      ].filter(Boolean);
      toast.success(
        `Imported TOML${parts.length > 0 ? ` (${parts.join(", ")})` : ""}`
      );
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "TOML import failed");
    } finally {
      setIsImportingToml(false);
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-col gap-0.5">
        <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
          Profile
        </h1>
        <p className="text-[13px] text-muted-foreground">
          Maintain your canonical career vault — entries, verbatim highlights,
          skills, and tags.
        </p>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,62%)_minmax(0,38%)] items-start">
        {/* Left Pane: Tabbed Vault Editor */}
        <Tabs
          value={subTab}
          onValueChange={(v) => setSubTab(v as ProfileSubTab)}
        >
          <TabsList className="h-auto flex-wrap justify-start gap-1">
            <TabsTrigger value="basic">Basic Info &amp; Links</TabsTrigger>
            <TabsTrigger value="entries">Entries &amp; Highlights</TabsTrigger>
            <TabsTrigger value="skills">Skills</TabsTrigger>
            <TabsTrigger value="tags">Tags</TabsTrigger>
            <TabsTrigger value="autofill">
              Auto-Fill &amp; Import/Export
            </TabsTrigger>
          </TabsList>

          {/* TAB 1: BASIC INFO & LINKS */}
          <TabsContent value="basic" className="flex flex-col gap-5">
            <Card>
              <CardHeader>
                <CardTitle>Basic Information</CardTitle>
                <CardDescription>
                  Appears at the top of every rendered CV.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-4">
                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="prof-name">Full Name</Label>
                    <Input
                      id="prof-name"
                      value={fullName}
                      onChange={(e) => setFullName(e.target.value)}
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="prof-email">Email</Label>
                    <Input
                      id="prof-email"
                      type="email"
                      value={email}
                      onChange={(e) => setEmail(e.target.value)}
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="prof-phone">Phone</Label>
                    <Input
                      id="prof-phone"
                      value={phone}
                      onChange={(e) => setPhone(e.target.value)}
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="prof-loc">Location</Label>
                    <Input
                      id="prof-loc"
                      value={location}
                      onChange={(e) => setLocation(e.target.value)}
                    />
                  </div>
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="prof-headline">Headline</Label>
                  <Input
                    id="prof-headline"
                    value={headline}
                    onChange={(e) => setHeadline(e.target.value)}
                  />
                </div>
              </CardContent>
              <CardFooter className="justify-end border-t border-border/70 pt-4">
                <Button
                  disabled={isSavingProfile}
                  onClick={() => void handleSaveBasicInfo()}
                >
                  {isSavingProfile ? (
                    <Loader2 className="size-4 animate-spin" />
                  ) : (
                    <Check className="size-4" />
                  )}
                  Save Profile
                </Button>
              </CardFooter>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>Links</CardTitle>
                <CardDescription>
                  Clickable portfolio, GitHub, LinkedIn, or mailto links.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-3">
                {(vault?.links ?? []).length === 0 ? (
                  <p className="text-xs text-muted-foreground">
                    No links added yet.
                  </p>
                ) : (
                  <div className="flex flex-col gap-2">
                    {(vault?.links ?? []).map((link) => (
                      <div
                        key={link.id}
                        className="flex items-center justify-between gap-3 rounded-md border border-border bg-secondary/60 px-3.5 py-2.5"
                      >
                        <div className="min-w-0">
                          <p className="text-xs font-semibold text-foreground">
                            {link.label}
                          </p>
                          {isSafeHref(link.url) ? (
                            <a
                              href={link.url}
                              target="_blank"
                              rel="noopener noreferrer"
                              className="inline-flex items-center gap-1 truncate font-mono text-[11px] text-[var(--accent-text)] hover:underline"
                            >
                              <span className="truncate">{link.url}</span>
                              <ExternalLink className="size-3 shrink-0" />
                            </a>
                          ) : (
                            <span className="truncate font-mono text-[11px] text-muted-foreground">
                              {link.url}
                            </span>
                          )}
                        </div>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon"
                          className="size-8 text-muted-foreground hover:text-destructive"
                          aria-label={`Remove ${link.label}`}
                          onClick={() => void handleDeleteLink(link.id)}
                        >
                          <Trash2 className="size-3.5" />
                        </Button>
                      </div>
                    ))}
                  </div>
                )}

                <Separator />

                <div className="grid grid-cols-1 gap-2 sm:grid-cols-[1fr_1.5fr_auto]">
                  <Input
                    placeholder="Label (e.g. GitHub)"
                    value={newLinkLabel}
                    onChange={(e) => setNewLinkLabel(e.target.value)}
                  />
                  <Input
                    placeholder="https://github.com/..."
                    value={newLinkUrl}
                    onChange={(e) => setNewLinkUrl(e.target.value)}
                  />
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={isSavingLink}
                    onClick={() => void handleAddLink()}
                  >
                    <Plus className="size-3.5" />
                    Add
                  </Button>
                </div>
              </CardContent>
            </Card>
          </TabsContent>

          {/* TAB 2: ENTRIES & HIGHLIGHTS */}
          <TabsContent value="entries" className="flex flex-col gap-5">
            <Card>
              <CardHeader>
                <CardTitle>
                  {editingEntryId ? "Edit Entry" : "Add Vault Entry"}
                </CardTitle>
                <CardDescription>
                  Experience, projects, education, and certifications.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-3.5">
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="entry-kind">Kind</Label>
                    <Select
                      value={entryKind}
                      onValueChange={(v) => {
                        const nextKind = v as EntryKind;
                        setEntryKind(nextKind);
                        if (!editingEntryId) {
                          const nextCfg = ENTRY_KIND_FIELD_CONFIG[nextKind];
                          if (!nextCfg.organisation.visible) setEntryOrg("");
                          if (!nextCfg.location.visible) setEntryLocation("");
                          if (!nextCfg.url.visible) setEntryUrl("");
                          if (!nextCfg.start_month.visible) setEntryStart("");
                          if (!nextCfg.end_month.visible) setEntryEnd("");
                        }
                      }}
                    >
                      <SelectTrigger id="entry-kind">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {ENTRY_KINDS.map((k) => (
                          <SelectItem key={k} value={k}>
                            {ENTRY_KIND_FIELD_CONFIG[k].label}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                  <div className="flex flex-col gap-1.5 sm:col-span-2">
                    <Label htmlFor="entry-title">
                      {entryFieldConfig.title.label}
                      {entryFieldConfig.title.required && (
                        <span className="ml-0.5 text-destructive" aria-hidden="true">
                          *
                        </span>
                      )}
                    </Label>
                    <Input
                      id="entry-title"
                      required={entryFieldConfig.title.required}
                      placeholder={entryFieldConfig.title.placeholder}
                      value={entryTitle}
                      onChange={(e) => setEntryTitle(e.target.value)}
                    />
                  </div>
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  {entryFieldConfig.organisation.visible && (
                    <div className="flex flex-col gap-1.5">
                      <Label htmlFor="entry-org">
                        {entryFieldConfig.organisation.label}
                        {entryFieldConfig.organisation.required && (
                          <span className="ml-0.5 text-destructive" aria-hidden="true">
                            *
                          </span>
                        )}
                      </Label>
                      <Input
                        id="entry-org"
                        required={entryFieldConfig.organisation.required}
                        placeholder={entryFieldConfig.organisation.placeholder}
                        value={entryOrg}
                        onChange={(e) => setEntryOrg(e.target.value)}
                      />
                    </div>
                  )}
                  {entryFieldConfig.location.visible && (
                    <div className="flex flex-col gap-1.5">
                      <Label htmlFor="entry-location">
                        {entryFieldConfig.location.label}
                      </Label>
                      <Input
                        id="entry-location"
                        placeholder={entryFieldConfig.location.placeholder}
                        value={entryLocation}
                        onChange={(e) => setEntryLocation(e.target.value)}
                      />
                    </div>
                  )}
                  {entryFieldConfig.url.visible && (
                    <div
                      className={cn(
                        "flex flex-col gap-1.5",
                        !entryFieldConfig.organisation.visible &&
                          !entryFieldConfig.location.visible &&
                          "sm:col-span-2"
                      )}
                    >
                      <Label htmlFor="entry-url">
                        {entryFieldConfig.url.label}
                      </Label>
                      <Input
                        id="entry-url"
                        type="url"
                        placeholder={entryFieldConfig.url.placeholder}
                        value={entryUrl}
                        onChange={(e) => setEntryUrl(e.target.value)}
                      />
                    </div>
                  )}
                  {entryFieldConfig.start_month.visible && (
                    <div className="flex flex-col gap-1.5">
                      <Label htmlFor="entry-start">
                        {entryFieldConfig.start_month.label}
                        {entryFieldConfig.start_month.required && (
                          <span className="ml-0.5 text-destructive" aria-hidden="true">
                            *
                          </span>
                        )}
                      </Label>
                      <Input
                        id="entry-start"
                        required={entryFieldConfig.start_month.required}
                        placeholder={entryFieldConfig.start_month.placeholder}
                        value={entryStart}
                        onChange={(e) => setEntryStart(e.target.value)}
                      />
                    </div>
                  )}
                  {entryFieldConfig.end_month.visible && (
                    <div className="flex flex-col gap-1.5">
                      <Label htmlFor="entry-end">
                        {entryFieldConfig.end_month.label}
                      </Label>
                      <Input
                        id="entry-end"
                        placeholder={entryFieldConfig.end_month.placeholder}
                        value={entryEnd}
                        onChange={(e) => setEntryEnd(e.target.value)}
                      />
                    </div>
                  )}
                </div>
                {entryFieldConfig.description.visible && (
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="entry-desc">
                      {entryFieldConfig.description.label}
                    </Label>
                    <Textarea
                      id="entry-desc"
                      rows={2}
                      placeholder={entryFieldConfig.description.placeholder}
                      value={entryDesc}
                      onChange={(e) => setEntryDesc(e.target.value)}
                    />
                  </div>
                )}
              </CardContent>
              <CardFooter className="justify-end gap-2 border-t border-border/70 pt-4">
                {editingEntryId && (
                  <Button variant="ghost" size="sm" onClick={clearEntryForm}>
                    Cancel
                  </Button>
                )}
                <Button
                  disabled={isSavingEntry}
                  onClick={() => void handleSaveEntry()}
                >
                  {isSavingEntry ? (
                    <Loader2 className="size-4 animate-spin" />
                  ) : (
                    <Plus className="size-4" />
                  )}
                  {editingEntryId ? "Update Entry" : "Add Entry"}
                </Button>
              </CardFooter>
            </Card>

            {/* Existing Entries + Verbatim Highlights */}
            {activeEntries.map((entry) => {
              const entryHighlights = activeHighlights.filter(
                (h) => h.entry_id === entry.id
              );
              const kindCfg = ENTRY_KIND_FIELD_CONFIG[entry.kind];
              const dateLabel = formatEntryDate(entry);
              const metaParts = [
                kindCfg.organisation.visible && entry.organisation
                  ? entry.organisation
                  : null,
                kindCfg.location.visible && entry.location
                  ? entry.location
                  : null,
                dateLabel || null,
              ].filter((part): part is string => Boolean(part));
              return (
                <Card key={entry.id}>
                  <CardHeader className="flex flex-row items-start justify-between gap-3">
                    <div className="min-w-0 flex flex-col gap-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <CardTitle>{entry.title}</CardTitle>
                        <Badge variant="secondary">{kindCfg.label}</Badge>
                      </div>
                      {(metaParts.length > 0 || entry.url) && (
                        <div className="flex flex-wrap items-center gap-2">
                          {metaParts.length > 0 && (
                            <CardDescription>
                              {metaParts.join(" · ")}
                            </CardDescription>
                          )}
                          {entry.url &&
                            (isSafeHref(entry.url) ? (
                              <a
                                href={entry.url}
                                target="_blank"
                                rel="noopener noreferrer"
                                className="inline-flex max-w-full items-center gap-1 rounded-full border border-border bg-secondary/70 px-2.5 py-0.5 font-mono text-[11px] text-[var(--accent-text)] transition-colors hover:bg-muted hover:underline"
                              >
                                <span className="truncate">
                                  {formatCompactUrl(entry.url)}
                                </span>
                                <ExternalLink className="size-3 shrink-0" />
                              </a>
                            ) : (
                              <span className="inline-flex max-w-full items-center rounded-full border border-border bg-secondary/70 px-2.5 py-0.5 font-mono text-[11px] text-muted-foreground">
                                <span className="truncate">{entry.url}</span>
                              </span>
                            ))}
                        </div>
                      )}
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => startEditEntry(entry)}
                      >
                        Edit
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon"
                        className="size-8 text-muted-foreground hover:text-destructive"
                        aria-label={`Archive ${entry.title}`}
                        onClick={() => void handleArchiveEntry(entry)}
                      >
                        <Archive className="size-3.5" />
                      </Button>
                    </div>
                  </CardHeader>
                  <CardContent className="flex flex-col gap-3">
                    {entry.description && (
                      <p className="text-xs text-muted-foreground">
                        {entry.description}
                      </p>
                    )}
                    <div className="flex flex-col gap-2">
                      {entryHighlights.map((hl, idx) => (
                        <div
                          key={hl.id}
                          className="flex items-start justify-between gap-2 rounded-md border border-border bg-secondary/55 px-3 py-2"
                        >
                          <p className="text-xs leading-relaxed text-foreground/90">
                            {hl.body}
                          </p>
                          <div className="flex shrink-0 items-center gap-0.5">
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon"
                              className="size-7"
                              disabled={idx === 0}
                              aria-label="Move highlight up"
                              onClick={() =>
                                void handleReorderHighlight(
                                  entryHighlights,
                                  idx,
                                  -1
                                )
                              }
                            >
                              <ArrowUp className="size-3.5" />
                            </Button>
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon"
                              className="size-7"
                              disabled={idx === entryHighlights.length - 1}
                              aria-label="Move highlight down"
                              onClick={() =>
                                void handleReorderHighlight(
                                  entryHighlights,
                                  idx,
                                  1
                                )
                              }
                            >
                              <ArrowDown className="size-3.5" />
                            </Button>
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon"
                              className="size-7 text-muted-foreground hover:text-destructive"
                              aria-label="Archive highlight"
                              onClick={() => void handleArchiveHighlight(hl)}
                            >
                              <Archive className="size-3.5" />
                            </Button>
                          </div>
                        </div>
                      ))}
                    </div>

                    <div className="flex items-center gap-2 pt-1">
                      <Input
                        placeholder="Add a verbatim highlight bullet…"
                        value={highlightDrafts[entry.id] ?? ""}
                        onChange={(e) =>
                          setHighlightDrafts((prev) => ({
                            ...prev,
                            [entry.id]: e.target.value,
                          }))
                        }
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void handleAddHighlight(entry.id);
                          }
                        }}
                      />
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        onClick={() => void handleAddHighlight(entry.id)}
                      >
                        <Plus className="size-3.5" />
                        Add
                      </Button>
                    </div>
                  </CardContent>
                </Card>
              );
            })}
          </TabsContent>

          {/* TAB 3: SKILLS */}
          <TabsContent value="skills">
            <Card>
              <CardHeader>
                <CardTitle>Skills</CardTitle>
                <CardDescription>
                  Grouped technical and domain skills available for selection.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-4">
                <div className="flex flex-wrap gap-2">
                  {(vault?.skills ?? []).map((skill) => (
                    <Badge
                      key={skill.id}
                      variant="secondary"
                      className="gap-1.5 px-3 py-1 text-xs normal-case"
                    >
                      <span>
                        {skill.name}
                        {skill.category ? (
                          <span className="ml-1 font-normal text-muted-foreground">
                            · {skill.category}
                          </span>
                        ) : null}
                      </span>
                      <button
                        type="button"
                        aria-label={`Remove skill ${skill.name}`}
                        onClick={() =>
                          void handleDeleteSkill(skill.id, skill.name)
                        }
                        className="rounded-full p-0.5 text-muted-foreground transition-colors hover:text-destructive cursor-pointer"
                      >
                        <X className="size-3" />
                      </button>
                    </Badge>
                  ))}
                </div>
                <Separator />
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-[1.5fr_1fr_auto]">
                  <Input
                    placeholder="Skill name (e.g. Rust)"
                    value={skillName}
                    onChange={(e) => setSkillName(e.target.value)}
                  />
                  <Input
                    placeholder="Category (e.g. Languages)"
                    value={skillCategory}
                    onChange={(e) => setSkillCategory(e.target.value)}
                  />
                  <Button
                    type="button"
                    disabled={isSavingSkill}
                    onClick={() => void handleAddSkill()}
                  >
                    <Plus className="size-3.5" />
                    Add Skill
                  </Button>
                </div>
              </CardContent>
            </Card>
          </TabsContent>

          {/* TAB 4: TAGS */}
          <TabsContent value="tags">
            <Card>
              <CardHeader>
                <CardTitle>Tags</CardTitle>
                <CardDescription>
                  Theme slugs used to match job descriptions with your career
                  vault.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-4">
                <div className="flex flex-wrap gap-2">
                  {(vault?.tags ?? []).map((tag) => (
                    <Badge key={tag.id} variant="accent" className="gap-1.5">
                      <span>
                        #{tag.slug} · {tag.label}
                      </span>
                      <button
                        type="button"
                        aria-label={`Remove tag ${tag.slug}`}
                        onClick={() => void handleDeleteTag(tag.id, tag.slug)}
                        className="rounded-full p-0.5 text-[var(--accent-text)]/70 transition-colors hover:text-destructive cursor-pointer"
                      >
                        <X className="size-3" />
                      </button>
                    </Badge>
                  ))}
                </div>
                <Separator />
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-[1.5fr_1fr_auto]">
                  <Input
                    placeholder="Tag label (e.g. Distributed Systems)"
                    value={tagLabel}
                    onChange={(e) => setTagLabel(e.target.value)}
                  />
                  <Input
                    placeholder="Slug (optional)"
                    value={tagSlug}
                    onChange={(e) => setTagSlug(e.target.value)}
                  />
                  <Button
                    type="button"
                    disabled={isSavingTag}
                    onClick={() => void handleAddTag()}
                  >
                    <Plus className="size-3.5" />
                    Add Tag
                  </Button>
                </div>
              </CardContent>
            </Card>
          </TabsContent>

          {/* TAB 5: AUTO-FILL & TOML IMPORT/EXPORT */}
          <TabsContent value="autofill" className="flex flex-col gap-5">
            <Card>
              <CardHeader>
                <CardTitle>Auto-Fill from Resume Text</CardTitle>
                <CardDescription>
                  Paste bullet points or notes from an existing CV to quickly
                  populate your vault.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-3">
                <Textarea
                  rows={6}
                  placeholder="- Reduced build times by 45% across 20 Rust crates&#10;- Led migration to deterministic SQLite backups…"
                  value={resumePaste}
                  onChange={(e) => setResumePaste(e.target.value)}
                />
              </CardContent>
              <CardFooter className="justify-end gap-2 border-t border-border/70 pt-4">
                {isAutofilling && (
                  <Button
                    type="button"
                    variant="destructive"
                    size="sm"
                    onClick={() => void handleCancelAutofill()}
                  >
                    <Square className="size-3.5" />
                    Cancel
                  </Button>
                )}
                <Button
                  disabled={isAutofilling || !resumePaste.trim()}
                  onClick={() => void handleAutofillFromPaste()}
                >
                  {isAutofilling ? (
                    <Loader2 className="size-4 animate-spin" />
                  ) : (
                    <Sparkles className="size-4" />
                  )}
                  Auto-Fill Vault
                </Button>
              </CardFooter>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>TOML Export &amp; Import</CardTitle>
                <CardDescription>
                  Portable plain-text backup of your career vault.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-4">
                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => void handleCopyToml()}
                  >
                    <Copy className="size-3.5" />
                    Copy Vault TOML
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => void handleDownloadToml()}
                  >
                    <Download className="size-3.5" />
                    Download .toml
                  </Button>
                </div>

                <Separator />

                <div className="flex flex-col gap-2">
                  <Label htmlFor="toml-import">Import TOML Snippet</Label>
                  <Textarea
                    id="toml-import"
                    rows={5}
                    className="font-mono text-xs"
                    placeholder='[[skills]]&#10;name = "WebAssembly"&#10;category = "Systems"'
                    value={tomlImportText}
                    onChange={(e) => setTomlImportText(e.target.value)}
                  />
                  <div className="flex justify-end">
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={isImportingToml || !tomlImportText.trim()}
                      onClick={() => void handleImportToml()}
                    >
                      {isImportingToml ? (
                        <Loader2 className="size-3.5 animate-spin" />
                      ) : (
                        <Upload className="size-3.5" />
                      )}
                      Import TOML
                    </Button>
                  </div>
                </div>
              </CardContent>
            </Card>
          </TabsContent>
        </Tabs>

        {/* Right Sticky Supporting Pane: Live Profile Snapshot & Vault Health */}
        <Card className="lg:sticky lg:top-4">
          <CardHeader>
            <CardTitle>Live Profile Snapshot</CardTitle>
            <CardDescription>
              Header preview and vault health at a glance.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-4">
            {/* Mini CV Header Preview */}
            <div className="rounded-md border border-border bg-[var(--paper-soft)] p-4">
              <p className="font-serif text-lg font-semibold text-foreground">
                {fullName || "Your Name"}
              </p>
              {headline && (
                <p className="mt-0.5 text-xs text-[var(--ink-secondary)]">
                  {headline}
                </p>
              )}
              <p className="mt-2 font-mono text-[10.5px] text-muted-foreground">
                {[location, email, phone].filter(Boolean).join(" · ") ||
                  "Add contact details on the left"}
              </p>
              {(vault?.links ?? []).length > 0 && (
                <div className="mt-2 flex flex-wrap gap-2">
                  {(vault?.links ?? []).map((link) =>
                    isSafeHref(link.url) ? (
                      <a
                        key={link.id}
                        href={link.url}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="inline-flex items-center gap-1 font-mono text-[10.5px] text-[var(--accent-text)] hover:underline"
                      >
                        {link.label}
                        <ExternalLink className="size-2.5" />
                      </a>
                    ) : (
                      <span
                        key={link.id}
                        className="font-mono text-[10.5px] text-muted-foreground"
                      >
                        {link.label}
                      </span>
                    )
                  )}
                </div>
              )}
            </div>

            {/* 4 Stat Pills */}
            <div className="grid grid-cols-2 gap-2.5">
              {[
                { label: "Entries", count: activeEntries.length, tab: "entries" as ProfileSubTab },
                { label: "Highlights", count: activeHighlights.length, tab: "entries" as ProfileSubTab },
                { label: "Skills", count: vault?.skills.length ?? 0, tab: "skills" as ProfileSubTab },
                { label: "Tags", count: vault?.tags.length ?? 0, tab: "tags" as ProfileSubTab },
              ].map((stat) => (
                <button
                  key={stat.label}
                  type="button"
                  onClick={() => setSubTab(stat.tab)}
                  className={cn(
                    "flex items-center justify-between rounded-md border border-border bg-secondary/70 px-3 py-2.5 text-left transition-colors hover:bg-muted cursor-pointer"
                  )}
                >
                  <span className="text-xs text-muted-foreground">
                    {stat.label}
                  </span>
                  <span className="font-mono text-sm font-semibold text-foreground">
                    {stat.count}
                  </span>
                </button>
              ))}
            </div>

            <Separator />

            {/* Quick Section Jump Buttons */}
            <div className="flex flex-col gap-1.5">
              <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                Quick Jump
              </p>
              <div className="flex flex-wrap gap-1.5">
                {(
                  [
                    { id: "basic", label: "Basic Info" },
                    { id: "entries", label: "Entries" },
                    { id: "skills", label: "Skills" },
                    { id: "tags", label: "Tags" },
                    { id: "autofill", label: "Auto-Fill & TOML" },
                  ] as const
                ).map((item) => (
                  <Button
                    key={item.id}
                    type="button"
                    size="sm"
                    variant={subTab === item.id ? "default" : "outline"}
                    onClick={() => setSubTab(item.id)}
                  >
                    {item.label}
                  </Button>
                ))}
              </div>
            </div>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
