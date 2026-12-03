import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Check,
  CheckCircle2,
  Copy,
  FileText,
  Globe,
  Layers,
  Loader2,
  Mail,
  Plus,
  Sparkles,
  Square,
  Wand2,
} from "lucide-react";
import { toast } from "sonner";

import { MiniCvPaper } from "@/components/MiniCvPaper";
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
import { Checkbox } from "@/components/ui/checkbox";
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
import { Textarea } from "@/components/ui/textarea";
import { api } from "@/lib/api";
import {
  buildDefaultSelection,
  detectMatchingSkills,
  detectMatchingTags,
  formatExportFilename,
  formatMonthRange,
  parseSelectionJson,
} from "@/lib/cv-helpers";
import type {
  Application,
  Artifact,
  CancelRunKey,
  RunnerKind,
  Selection,
  Settings,
  Template,
  VaultBundle,
  Warning,
} from "@/lib/types";
import { cn } from "@/lib/utils";

export type CreateStep = 1 | 2 | 3;

export interface CreateResumeTarget {
  applicationId: string;
  step: CreateStep;
  nonce: number;
}

interface CreateScreenProps {
  vault: VaultBundle | null;
  applications: Application[];
  templates: Template[];
  settings: Settings | null;
  runner: RunnerKind;
  resumeTarget: CreateResumeTarget | null;
  onResumeConsumed?: () => void;
  onVaultRefresh: () => Promise<void>;
  onApplicationsRefresh: () => Promise<void>;
  onTemplatesRefresh?: () => Promise<void>;
  onRecordActivity: (
    label: string,
    detail: string,
    target: "create" | "profile" | "applications" | "settings"
  ) => void;
}

const AI_STEP1_EXAMPLES = [
  "Staff Rust Systems Engineer at Oxide — control-plane & storage",
  "Principal Storage Engineer at Turso — libSQL WAL & recovery",
  "Senior Local-First Engineer — CRDT sync & desktop tooling",
];

const STEP_LABELS: ReadonlyArray<{ step: CreateStep; label: string }> = [
  { step: 1, label: "Details" },
  { step: 2, label: "Content" },
  { step: 3, label: "Review & Export" },
];

export function CreateScreen({
  vault,
  applications,
  templates: initialTemplates,
  settings,
  runner,
  resumeTarget,
  onResumeConsumed,
  onVaultRefresh,
  onApplicationsRefresh,
  onTemplatesRefresh,
  onRecordActivity,
}: CreateScreenProps) {
  const [subview, setSubview] = useState<"kit" | "templates">("kit");
  const [step, setStep] = useState<CreateStep>(1);

  // Step 1 form state (starts fresh/blank by default)
  const [activeAppId, setActiveAppId] = useState<string | null>(null);
  const [company, setCompany] = useState("");
  const [role, setRole] = useState("");
  const [sourceUrl, setSourceUrl] = useState("");
  const [jdText, setJdText] = useState("");
  const [aiNote, setAiNote] = useState("");
  const [isFetchingUrl, setIsFetchingUrl] = useState(false);
  const [isExtracting, setIsExtracting] = useState(false);
  const [isSelecting, setIsSelecting] = useState(false);

  // Step 2 selection state
  const [selection, setSelection] = useState<Selection>(() =>
    buildDefaultSelection(vault, "", "")
  );
  const [warnings, setWarnings] = useState<Warning[]>([]);
  const [tweakPrompt, setTweakPrompt] = useState("");
  const [isTweaking, setIsTweaking] = useState(false);
  const [addingHighlightFor, setAddingHighlightFor] = useState<string | null>(
    null
  );
  const [newHighlightBody, setNewHighlightBody] = useState("");
  const [isSavingHighlight, setIsSavingHighlight] = useState(false);

  // Step 3 review & export state
  const [localTemplates, setLocalTemplates] =
    useState<Template[]>(initialTemplates);
  const [selectedTemplateId, setSelectedTemplateId] = useState<string>(
    () =>
      initialTemplates.find((t) => t.is_default)?.id ??
      initialTemplates[0]?.id ??
      ""
  );
  const [previewPngs, setPreviewPngs] = useState<string[]>([]);
  const [isRenderingPreview, setIsRenderingPreview] = useState(false);
  const [activeArtifactId, setActiveArtifactId] = useState<string | null>(null);
  const [draftDirty, setDraftDirty] = useState(true);
  const [isFinalising, setIsFinalising] = useState(false);
  const [finalisedFilename, setFinalisedFilename] = useState<string | null>(
    null
  );

  // Cancellation sequence guards for in-flight AI runs
  const extractSeqRef = useRef(0);
  const selectSeqRef = useRef(0);
  const tweakSeqRef = useRef(0);

  // Templates editor subview state
  const [editingTemplateId, setEditingTemplateId] = useState<string>(
    () => initialTemplates[0]?.id ?? ""
  );
  const [templateDraftSource, setTemplateDraftSource] = useState<string>(
    () => initialTemplates[0]?.typst_source ?? ""
  );
  const [templateDraftPageTarget, setTemplateDraftPageTarget] =
    useState<number>(() => initialTemplates[0]?.page_target ?? 1);
  const [isSavingTemplate, setIsSavingTemplate] = useState(false);
  const [isSettingDefaultTemplate, setIsSettingDefaultTemplate] =
    useState(false);

  useEffect(() => {
    setLocalTemplates(initialTemplates);
    if (!selectedTemplateId && initialTemplates.length > 0) {
      const def =
        initialTemplates.find((t) => t.is_default) ?? initialTemplates[0];
      setSelectedTemplateId(def.id);
    }
    if (!editingTemplateId && initialTemplates.length > 0) {
      setEditingTemplateId(initialTemplates[0].id);
      setTemplateDraftSource(initialTemplates[0].typst_source);
      setTemplateDraftPageTarget(initialTemplates[0].page_target);
    }
  }, [initialTemplates, selectedTemplateId, editingTemplateId]);

  // Handle external resume jump (e.g., Applications -> Open in Create / Review Draft)
  useEffect(() => {
    if (!resumeTarget) return;
    void loadExistingApplication(resumeTarget.applicationId, resumeTarget.step);
    onResumeConsumed?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [resumeTarget?.nonce]);

  const activeTemplate = useMemo(
    () =>
      localTemplates.find((t) => t.id === selectedTemplateId) ??
      localTemplates.find((t) => t.is_default) ??
      localTemplates[0] ??
      null,
    [localTemplates, selectedTemplateId]
  );

  const matchingTags = useMemo(
    () => detectMatchingTags(jdText, vault?.tags ?? []),
    [jdText, vault?.tags]
  );

  const matchingSkills = useMemo(
    () => detectMatchingSkills(jdText, vault?.skills ?? []),
    [jdText, vault?.skills]
  );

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

  const runnerLabel = runner === "claude" ? "Claude" : "agy";

  async function loadExistingApplication(
    appId: string,
    targetStep?: CreateStep
  ) {
    const app = applications.find((a) => a.id === appId);
    if (!app) return;

    setSubview("kit");
    setActiveAppId(app.id);
    setCompany(app.company);
    setRole(app.role);
    setSourceUrl(app.source_url ?? "");
    setJdText(app.jd_text);
    setFinalisedFilename(null);
    setPreviewPngs([]);

    try {
      const artifacts = await api.listArtifacts(app.id);
      const latest: Artifact | undefined = artifacts
        .slice()
        .sort((a, b) => b.version - a.version)[0];

      if (latest) {
        const parsed = parseSelectionJson(latest.selection_json);
        if (parsed) {
          setSelection(parsed);
        } else {
          setSelection(buildDefaultSelection(vault, app.company, app.role));
        }
        try {
          const parsedWarnings = JSON.parse(latest.warnings_json) as Warning[];
          setWarnings(Array.isArray(parsedWarnings) ? parsedWarnings : []);
        } catch {
          setWarnings([]);
        }
        if (latest.template_id) {
          setSelectedTemplateId(latest.template_id);
        }
        setActiveArtifactId(latest.id);
        setDraftDirty(false);
        const resolvedStep = targetStep ?? 3;
        setStep(resolvedStep);
        if (resolvedStep === 3) {
          setIsRenderingPreview(true);
          try {
            const pages = await api.renderArtifactPreview(latest.id);
            setPreviewPngs(pages);
          } catch {
            setPreviewPngs([]);
          } finally {
            setIsRenderingPreview(false);
          }
        }
      } else {
        setSelection(buildDefaultSelection(vault, app.company, app.role));
        setWarnings([]);
        setActiveArtifactId(null);
        setDraftDirty(true);
        setStep(targetStep ?? 2);
      }
      toast.success(`Loaded ${app.company} — ${app.role}`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to resume application"
      );
    }
  }

  function resetToFreshKit() {
    setActiveAppId(null);
    setActiveArtifactId(null);
    setDraftDirty(true);
    setCompany("");
    setRole("");
    setSourceUrl("");
    setJdText("");
    setAiNote("");
    setWarnings([]);
    setFinalisedFilename(null);
    setPreviewPngs([]);
    setSelection(buildDefaultSelection(vault, "", ""));
    setStep(1);
  }

  async function handleCancelAiRun(key: CancelRunKey) {
    if (key === "extract_application") {
      extractSeqRef.current += 1;
      setIsExtracting(false);
    } else if (key === "select_kit_content") {
      selectSeqRef.current += 1;
      setIsSelecting(false);
    } else if (key === "tweak_kit_selection") {
      tweakSeqRef.current += 1;
      setIsTweaking(false);
    }
    try {
      await api.cancelRun(key);
    } catch {
      // Ignore if backend run already completed
    }
    toast.info("Cancelled AI run");
  }

  async function handleFetchUrl() {
    const trimmed = sourceUrl.trim();
    if (!trimmed) {
      toast.error("Enter a posting URL first.");
      return;
    }
    setIsFetchingUrl(true);
    try {
      const text = await api.fetchJobUrl(trimmed);
      if (text.trim()) {
        setJdText(text.trim());
        toast.success("Fetched job description from URL");
      } else {
        toast.warning("URL fetched but returned no readable text");
      }
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Could not fetch job posting URL"
      );
    } finally {
      setIsFetchingUrl(false);
    }
  }

  async function handleAiFillDetails() {
    const raw = aiNote.trim();
    if (!raw) {
      toast.error("Paste a rough note or role description first.");
      return;
    }
    const seq = ++extractSeqRef.current;
    setIsExtracting(true);
    try {
      const extracted = await api.extractApplication(raw);
      if (extractSeqRef.current !== seq) return;
      setCompany(extracted.company);
      setRole(extracted.role);
      if (extracted.source_url) setSourceUrl(extracted.source_url);
      setJdText(extracted.jd_text);
      setAiNote("");
      toast.success(`Filled details using ${runnerLabel}`);
    } catch (err) {
      if (extractSeqRef.current !== seq) return;
      toast.error(
        err instanceof Error ? err.message : "AI extraction failed"
      );
    } finally {
      if (extractSeqRef.current === seq) {
        setIsExtracting(false);
      }
    }
  }

  async function handleContinueToContent() {
    if (!company.trim() || !role.trim()) {
      toast.error("Company and Role are required to continue.");
      return;
    }
    const seq = ++selectSeqRef.current;
    setIsSelecting(true);
    try {
      let appId = activeAppId;
      if (!appId) {
        const created = await api.createApplication({
          company: company.trim(),
          role: role.trim(),
          source_url: sourceUrl.trim() || null,
          jd_text: jdText.trim() || `${role.trim()} at ${company.trim()}`,
          status: "drafted",
        });
        if (selectSeqRef.current !== seq) return;
        appId = created.id;
        setActiveAppId(created.id);
        await onApplicationsRefresh();
        onRecordActivity(
          "Created application",
          `${created.company} — ${created.role}`,
          "applications"
        );
      }

      const result = await api.selectKitContent(appId);
      if (selectSeqRef.current !== seq) return;
      setSelection(result.selection);
      setWarnings(result.warnings ?? []);
      setActiveArtifactId(null);
      setDraftDirty(true);
      setFinalisedFilename(null);
      setStep(2);
      toast.success(`Prepared content draft with ${result.runner_name}`);
    } catch (err) {
      if (selectSeqRef.current !== seq) return;
      toast.error(
        err instanceof Error ? err.message : "Failed to select kit content"
      );
    } finally {
      if (selectSeqRef.current === seq) {
        setIsSelecting(false);
      }
    }
  }

  function updateSelection(updater: (prev: Selection) => Selection) {
    setDraftDirty(true);
    setFinalisedFilename(null);
    setSelection(updater);
  }

  // Step 2 selection manipulation helpers
  function isEntrySelected(entryId: string): boolean {
    return selection.entries.some((e) => e.entry_id === entryId);
  }

  function toggleEntry(entryId: string, checked: boolean) {
    updateSelection((prev) => {
      if (checked) {
        if (prev.entries.some((e) => e.entry_id === entryId)) return prev;
        const defaultHighlights = activeHighlights
          .filter((h) => h.entry_id === entryId)
          .map((h) => h.id);
        return {
          ...prev,
          entries: [
            ...prev.entries,
            { entry_id: entryId, highlight_ids: defaultHighlights },
          ],
        };
      }
      return {
        ...prev,
        entries: prev.entries.filter((e) => e.entry_id !== entryId),
      };
    });
  }

  function moveSelectedEntry(entryId: string, direction: -1 | 1) {
    updateSelection((prev) => {
      const idx = prev.entries.findIndex((e) => e.entry_id === entryId);
      if (idx === -1) return prev;
      const nextIdx = idx + direction;
      if (nextIdx < 0 || nextIdx >= prev.entries.length) return prev;
      const copy = prev.entries.slice();
      const [item] = copy.splice(idx, 1);
      copy.splice(nextIdx, 0, item);
      return { ...prev, entries: copy };
    });
  }

  function toggleHighlight(
    entryId: string,
    highlightId: string,
    checked: boolean
  ) {
    updateSelection((prev) => {
      const existing = prev.entries.find((e) => e.entry_id === entryId);
      if (!existing && checked) {
        return {
          ...prev,
          entries: [
            ...prev.entries,
            { entry_id: entryId, highlight_ids: [highlightId] },
          ],
        };
      }
      return {
        ...prev,
        entries: prev.entries.map((e) => {
          if (e.entry_id !== entryId) return e;
          const nextIds = checked
            ? Array.from(new Set([...e.highlight_ids, highlightId]))
            : e.highlight_ids.filter((id) => id !== highlightId);
          return { ...e, highlight_ids: nextIds };
        }),
      };
    });
  }

  function moveHighlight(
    entryId: string,
    highlightId: string,
    direction: -1 | 1
  ) {
    updateSelection((prev) => ({
      ...prev,
      entries: prev.entries.map((e) => {
        if (e.entry_id !== entryId) return e;
        const idx = e.highlight_ids.indexOf(highlightId);
        if (idx === -1) return e;
        const nextIdx = idx + direction;
        if (nextIdx < 0 || nextIdx >= e.highlight_ids.length) return e;
        const copy = e.highlight_ids.slice();
        const [item] = copy.splice(idx, 1);
        copy.splice(nextIdx, 0, item);
        return { ...e, highlight_ids: copy };
      }),
    }));
  }

  function toggleSkill(skillId: string) {
    updateSelection((prev) => {
      const has = prev.skill_ids.includes(skillId);
      return {
        ...prev,
        skill_ids: has
          ? prev.skill_ids.filter((id) => id !== skillId)
          : [...prev.skill_ids, skillId],
      };
    });
  }

  // INV-2: Adding a new bullet saves it verbatim to the Profile vault first, then selects its ID
  async function handleAddHighlightToProfile(entryId: string) {
    const body = newHighlightBody.trim();
    if (!body) {
      toast.error("Enter highlight text before saving.");
      return;
    }
    setIsSavingHighlight(true);
    try {
      const created = await api.upsertHighlight({
        entry_id: entryId,
        body,
      });
      await onVaultRefresh();
      toggleHighlight(entryId, created.id, true);
      setNewHighlightBody("");
      setAddingHighlightFor(null);
      onRecordActivity(
        "Added vault highlight",
        body.slice(0, 64),
        "profile"
      );
      toast.success("Highlight saved to Profile and added to this CV");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to save highlight"
      );
    } finally {
      setIsSavingHighlight(false);
    }
  }

  async function handleTweakSelection() {
    const instruction = tweakPrompt.trim();
    if (!instruction) {
      toast.error("Describe how you'd like AI to adjust this selection.");
      return;
    }
    const seq = ++tweakSeqRef.current;
    setIsTweaking(true);
    try {
      const appId = activeAppId ?? "draft-kit";
      const result = await api.tweakKitSelection(appId, selection, instruction);
      if (tweakSeqRef.current !== seq) return;
      setSelection(result.selection);
      setDraftDirty(true);
      setWarnings(result.warnings ?? []);
      setTweakPrompt("");
      toast.success(`Adjusted selection via ${result.runner_name}`);
    } catch (err) {
      if (tweakSeqRef.current !== seq) return;
      toast.error(
        err instanceof Error ? err.message : "Failed to tweak selection"
      );
    } finally {
      if (tweakSeqRef.current === seq) {
        setIsTweaking(false);
      }
    }
  }

  async function renderPreviewForTemplate(templateId: string | null) {
    setIsRenderingPreview(true);
    try {
      const result = await api.previewSelection(selection, templateId);
      setPreviewPngs(result.page_previews);
      setWarnings(result.warnings ?? []);
      return true;
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to render CV preview"
      );
      return false;
    } finally {
      setIsRenderingPreview(false);
    }
  }

  async function handleApproveAndPreview() {
    setStep(3);
    await renderPreviewForTemplate(selectedTemplateId || null);
  }

  async function handleSwitchStep3Template(nextTemplateId: string) {
    setSelectedTemplateId(nextTemplateId);
    setDraftDirty(true);
    setFinalisedFilename(null);
    const ok = await renderPreviewForTemplate(nextTemplateId);
    if (ok) {
      toast.success("Re-rendered preview with selected template");
    }
  }

  async function handleCopyText(label: string, text: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(`Copied ${label} to clipboard`);
    } catch {
      toast.error(`Could not copy ${label}`);
    }
  }

  async function handleFinaliseExport() {
    setIsFinalising(true);
    try {
      let appId = activeAppId;
      if (!appId) {
        const created = await api.createApplication({
          company: company.trim() || "Untitled Company",
          role: role.trim() || "Untitled Role",
          source_url: sourceUrl.trim() || null,
          jd_text:
            jdText.trim() ||
            `${role.trim() || "Role"} at ${company.trim() || "Company"}`,
          status: "drafted",
        });
        appId = created.id;
        setActiveAppId(created.id);
      }

      let artifactId = activeArtifactId;
      if (!artifactId || draftDirty) {
        const draft = await api.saveDraft(
          appId,
          selection,
          selectedTemplateId || null
        );
        artifactId = draft.id;
        setActiveArtifactId(draft.id);
        setDraftDirty(false);
      }

      const finalRes = await api.finaliseArtifact(artifactId);
      await api.updateApplicationStatus(appId, "sent");
      await onApplicationsRefresh();

      const fallbackFilename = formatExportFilename(
        settings?.export.filename ?? "{full_name} - {company} - {role}.pdf",
        vault?.profile ?? null,
        company,
        role
      );
      const displayPath = finalRes.exported_path || fallbackFilename;
      setFinalisedFilename(displayPath);

      if (finalRes.export_warning) {
        toast.warning(finalRes.export_warning);
      }
      onRecordActivity(
        "Finalised & exported CV",
        displayPath,
        "applications"
      );
      toast.success(`Finalised & exported: ${displayPath}`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to finalise artifact"
      );
    } finally {
      setIsFinalising(false);
    }
  }

  // Templates subview handlers
  function handleSelectTemplateToEdit(tpl: Template) {
    setEditingTemplateId(tpl.id);
    setTemplateDraftSource(tpl.typst_source);
    setTemplateDraftPageTarget(tpl.page_target);
  }

  async function handleSaveTemplate() {
    if (!editingTemplateId) return;
    setIsSavingTemplate(true);
    try {
      const updated = await api.saveTemplate(
        editingTemplateId,
        templateDraftSource,
        templateDraftPageTarget
      );
      setLocalTemplates((prev) =>
        prev.map((t) => (t.id === updated.id ? updated : t))
      );
      await onTemplatesRefresh?.();
      toast.success(`Saved template "${updated.name}"`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to save template"
      );
    } finally {
      setIsSavingTemplate(false);
    }
  }

  async function handleSetDefaultTemplate(id: string) {
    setIsSettingDefaultTemplate(true);
    try {
      await api.setDefaultTemplate(id);
      setLocalTemplates((prev) =>
        prev.map((t) => ({ ...t, is_default: t.id === id }))
      );
      setSelectedTemplateId(id);
      await onTemplatesRefresh?.();
      toast.success("Default template updated");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to set default template"
      );
    } finally {
      setIsSettingDefaultTemplate(false);
    }
  }

  // Order entries in Step 2: selected entries first in selection order, then unselected entries
  const orderedStep2Entries = useMemo(() => {
    const selectedOrder = new Map(
      selection.entries.map((e, i) => [e.entry_id, i])
    );
    return activeEntries.slice().sort((a, b) => {
      const aSel = selectedOrder.has(a.id);
      const bSel = selectedOrder.has(b.id);
      if (aSel && bSel) {
        return (selectedOrder.get(a.id) ?? 0) - (selectedOrder.get(b.id) ?? 0);
      }
      if (aSel) return -1;
      if (bSel) return 1;
      return a.sort_order - b.sort_order;
    });
  }, [activeEntries, selection.entries]);

  const mailtoHref = useMemo(() => {
    const subject = encodeURIComponent(selection.email.subject);
    const body = encodeURIComponent(selection.email.body);
    return `mailto:?subject=${subject}&body=${body}`;
  }, [selection.email.subject, selection.email.body]);

  // -------------------------------------------------------------------------
  // Templates Inline Subview
  // -------------------------------------------------------------------------
  if (subview === "templates") {
    const editingTemplate =
      localTemplates.find((t) => t.id === editingTemplateId) ??
      localTemplates[0] ??
      null;

    return (
      <div className="flex flex-col gap-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <Button
              variant="outline"
              size="sm"
              onClick={() => setSubview("kit")}
            >
              <ArrowLeft className="size-3.5" />
              Back to Create
            </Button>
            <div>
              <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
                Templates
              </h1>
              <p className="text-[13px] text-muted-foreground">
                Inspect and adjust embedded Typst CV templates (INV-3: data flows
                only via <code className="font-mono text-xs">sys.inputs.cv_json</code>).
              </p>
            </div>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,36%)_minmax(0,64%)] items-start">
          <Card>
            <CardHeader>
              <CardTitle>Available Templates</CardTitle>
              <CardDescription>
                Choose a template to edit its page target or Typst source.
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-2.5">
              {localTemplates.map((tpl) => {
                const isSelected = tpl.id === editingTemplate?.id;
                return (
                  <button
                    key={tpl.id}
                    type="button"
                    onClick={() => handleSelectTemplateToEdit(tpl)}
                    className={cn(
                      "flex w-full items-center justify-between gap-3 rounded-md border px-3.5 py-3 text-left transition-colors cursor-pointer",
                      isSelected
                        ? "border-primary bg-secondary"
                        : "border-border bg-card hover:bg-secondary/60"
                    )}
                  >
                    <div className="min-w-0">
                      <p className="truncate font-mono text-xs font-semibold text-foreground">
                        {tpl.name}
                      </p>
                      <p className="mt-0.5 text-xs text-muted-foreground">
                        Target: {tpl.page_target} page
                        {tpl.page_target === 1 ? "" : "s"}
                      </p>
                    </div>
                    {tpl.is_default && <Badge variant="accent">Default</Badge>}
                  </button>
                );
              })}
            </CardContent>
          </Card>

          <Card>
            <CardHeader className="flex flex-row items-start justify-between gap-4">
              <div>
                <CardTitle>
                  {editingTemplate?.name ?? "Template Editor"}
                </CardTitle>
                <CardDescription>
                  Typst source compiled offline with embedded fonts.
                </CardDescription>
              </div>
              {editingTemplate && !editingTemplate.is_default && (
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={isSettingDefaultTemplate}
                  onClick={() => void handleSetDefaultTemplate(editingTemplate.id)}
                >
                  {isSettingDefaultTemplate && (
                    <Loader2 className="size-3.5 animate-spin" />
                  )}
                  Set as Default
                </Button>
              )}
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              <div className="flex flex-wrap items-center gap-4">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="tpl-page-target">Page Target</Label>
                  <Select
                    value={String(templateDraftPageTarget)}
                    onValueChange={(v) => setTemplateDraftPageTarget(Number(v))}
                  >
                    <SelectTrigger id="tpl-page-target" className="w-36">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="1">1 page</SelectItem>
                      <SelectItem value="2">2 pages</SelectItem>
                    </SelectContent>
                  </Select>
                </div>
              </div>

              <div className="flex flex-col gap-1.5">
                <Label htmlFor="tpl-source">Typst Source</Label>
                <Textarea
                  id="tpl-source"
                  value={templateDraftSource}
                  onChange={(e) => setTemplateDraftSource(e.target.value)}
                  rows={14}
                  className="font-mono text-xs leading-relaxed"
                />
              </div>
            </CardContent>
            <CardFooter className="justify-end gap-2 border-t border-border/70 pt-4">
              <Button
                disabled={isSavingTemplate || !editingTemplateId}
                onClick={() => void handleSaveTemplate()}
              >
                {isSavingTemplate && (
                  <Loader2 className="size-4 animate-spin" />
                )}
                Save Template
              </Button>
            </CardFooter>
          </Card>
        </div>
      </div>
    );
  }

  // -------------------------------------------------------------------------
  // Main 3-Step Application Kit View
  // -------------------------------------------------------------------------
  return (
    <div className="flex flex-col gap-5">
      {/* Screen Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-col gap-0.5">
          <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
            Create
          </h1>
          <p className="text-[13px] text-muted-foreground">
            Draft a tailored CV and outreach email in three focused steps.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          <Select
            value={activeAppId ?? ""}
            onValueChange={(val) => {
              if (val === "__new__") {
                resetToFreshKit();
              } else {
                void loadExistingApplication(val);
              }
            }}
          >
            <SelectTrigger className="h-9 w-[230px] rounded-full bg-card text-xs">
              <SelectValue placeholder="Resume existing…" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__new__">+ Start fresh kit</SelectItem>
              {applications.map((app) => (
                <SelectItem key={app.id} value={app.id}>
                  {app.company} — {app.role}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          <Button
            variant="outline"
            size="sm"
            onClick={() => setSubview("templates")}
          >
            <Layers className="size-3.5" />
            Templates
          </Button>
        </div>
      </div>

      {/* Minimalist Segmented-Underline Step Viewer (NO numbered circles) */}
      <div className="flex flex-col gap-2">
        <div className="flex items-center justify-between">
          <span className="font-mono text-[10.5px] font-semibold uppercase tracking-[0.12em] text-muted-foreground">
            STEP {step} OF 3
          </span>
          {company.trim() || role.trim() ? (
            <span className="font-mono text-[11px] text-muted-foreground">
              {company || "Untitled company"}
              {role ? ` · ${role}` : ""}
            </span>
          ) : null}
        </div>
        <div className="grid grid-cols-3 gap-4">
          {STEP_LABELS.map((item) => {
            const isActive = step === item.step;
            const isCompleted = step > item.step;
            const isClickable = isCompleted;
            return (
              <button
                key={item.step}
                type="button"
                disabled={!isClickable}
                onClick={() => {
                  if (isClickable) setStep(item.step);
                }}
                className={cn(
                  "group flex flex-col gap-2 text-left outline-none",
                  isClickable ? "cursor-pointer" : "cursor-default"
                )}
              >
                <span
                  className={cn(
                    "text-[12.5px] font-semibold transition-colors",
                    isActive
                      ? "text-foreground"
                      : isCompleted
                        ? "text-[var(--accent-text)] group-hover:text-foreground"
                        : "text-muted-foreground"
                  )}
                >
                  {item.label}
                </span>
                <span
                  className={cn(
                    "h-[3px] w-full rounded-full transition-colors",
                    isActive
                      ? "bg-primary"
                      : isCompleted
                        ? "bg-accent"
                        : "bg-border"
                  )}
                />
              </button>
            );
          })}
        </div>
      </div>

      {/* STEP 1: DETAILS */}
      {step === 1 && (
        <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,62%)_minmax(0,38%)] items-start">
          {/* Left Floating Card: Application Kit Details Form */}
          <Card>
            <CardHeader>
              <CardTitle>Application Details</CardTitle>
              <CardDescription>
                Enter the target role and job description, or let AI extract them
                from a rough note below.
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="kit-company">Company</Label>
                  <Input
                    id="kit-company"
                    placeholder="e.g. Oxide Computer"
                    value={company}
                    onChange={(e) => setCompany(e.target.value)}
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="kit-role">Role</Label>
                  <Input
                    id="kit-role"
                    placeholder="e.g. Staff Systems Software Engineer"
                    value={role}
                    onChange={(e) => setRole(e.target.value)}
                  />
                </div>
              </div>

              <div className="flex flex-col gap-1.5">
                <Label htmlFor="kit-url">Posting URL</Label>
                <div className="flex items-center gap-2">
                  <Input
                    id="kit-url"
                    type="url"
                    placeholder="https://company.com/careers/role"
                    value={sourceUrl}
                    onChange={(e) => setSourceUrl(e.target.value)}
                  />
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={isFetchingUrl || !sourceUrl.trim()}
                    onClick={() => void handleFetchUrl()}
                  >
                    {isFetchingUrl ? (
                      <Loader2 className="size-3.5 animate-spin" />
                    ) : (
                      <Globe className="size-3.5" />
                    )}
                    Fetch
                  </Button>
                </div>
              </div>

              <div className="flex flex-col gap-1.5">
                <Label htmlFor="kit-jd">Job Description</Label>
                <Textarea
                  id="kit-jd"
                  rows={8}
                  placeholder="Paste the job description, key responsibilities, and technical requirements…"
                  value={jdText}
                  onChange={(e) => setJdText(e.target.value)}
                />
              </div>

              {/* Compact Bottom AI Helper Bar */}
              <div className="rounded-md border border-[var(--accent-border)] bg-[var(--accent-soft)]/55 p-3.5">
                <div className="flex flex-wrap items-center gap-2">
                  <Badge variant="accent">
                    <Sparkles className="size-3" />
                    AI · {runnerLabel}
                  </Badge>
                  <Input
                    value={aiNote}
                    onChange={(e) => setAiNote(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !e.shiftKey) {
                        e.preventDefault();
                        void handleAiFillDetails();
                      }
                    }}
                    placeholder="Or describe the role / paste a rough note…"
                    className="h-8 flex-1 bg-card text-xs"
                  />
                  {isExtracting ? (
                    <Button
                      type="button"
                      variant="destructive"
                      size="sm"
                      onClick={() =>
                        void handleCancelAiRun("extract_application")
                      }
                    >
                      <Square className="size-3.5" />
                      Cancel
                    </Button>
                  ) : (
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={!aiNote.trim()}
                      onClick={() => void handleAiFillDetails()}
                    >
                      <Wand2 className="size-3.5" />
                      Fill Details
                    </Button>
                  )}
                </div>
                <div className="mt-2.5 flex flex-wrap gap-1.5">
                  {AI_STEP1_EXAMPLES.map((chip) => (
                    <button
                      key={chip}
                      type="button"
                      onClick={() => setAiNote(chip)}
                      className="rounded-full border border-border bg-card px-2.5 py-0.5 text-[11px] text-muted-foreground transition-colors hover:border-[var(--accent-border)] hover:text-foreground cursor-pointer"
                    >
                      {chip}
                    </button>
                  ))}
                </div>
              </div>
            </CardContent>

            <CardFooter className="justify-between border-t border-border/70 pt-4">
              <span className="text-xs text-muted-foreground">
                Next: curate verbatim highlights &amp; outreach email.
              </span>
              <div className="flex items-center gap-2">
                {isSelecting && (
                  <Button
                    type="button"
                    variant="destructive"
                    size="sm"
                    onClick={() =>
                      void handleCancelAiRun("select_kit_content")
                    }
                  >
                    <Square className="size-3.5" />
                    Cancel
                  </Button>
                )}
                <Button
                  disabled={isSelecting || !company.trim() || !role.trim()}
                  onClick={() => void handleContinueToContent()}
                >
                  {isSelecting ? (
                    <Loader2 className="size-4 animate-spin" />
                  ) : null}
                  Continue to Content
                  <ArrowRight className="size-4" />
                </Button>
              </div>
            </CardFooter>
          </Card>

          {/* Right Sticky Supporting Pane: Kit Brief & Vault Match */}
          <Card className="lg:sticky lg:top-4">
            <CardHeader>
              <CardTitle>Kit Brief &amp; Vault Match</CardTitle>
              <CardDescription>
                Live alignment between this role and your local career vault.
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              <div className="rounded-md border border-border bg-secondary/70 p-3.5">
                <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                  Target Role
                </p>
                <p className="mt-1 font-serif text-base font-semibold text-foreground">
                  {role.trim() || "Untitled Role"}
                </p>
                <p className="text-xs text-muted-foreground">
                  {company.trim() || "Add a company name to begin"}
                </p>
              </div>

              <div>
                <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                  Matching Profile Tags ({matchingTags.length})
                </p>
                <div className="mt-2 flex flex-wrap gap-1.5">
                  {matchingTags.length > 0 ? (
                    matchingTags.map((tag) => (
                      <Badge key={tag.id} variant="accent">
                        #{tag.slug}
                      </Badge>
                    ))
                  ) : (
                    <span className="text-xs text-muted-foreground">
                      Paste a job description to surface matching vault tags.
                    </span>
                  )}
                </div>
              </div>

              {matchingSkills.length > 0 && (
                <div>
                  <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                    Detected Skills ({matchingSkills.length})
                  </p>
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    {matchingSkills.map((sk) => (
                      <Badge key={sk.id} variant="secondary">
                        {sk.name}
                      </Badge>
                    ))}
                  </div>
                </div>
              )}

              <Separator />

              <div>
                <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                  Readiness Checklist
                </p>
                <ul className="mt-2 flex flex-col gap-2 text-xs">
                  {[
                    {
                      ok: Boolean(company.trim() && role.trim()),
                      label: "Company and role title specified",
                    },
                    {
                      ok: jdText.trim().length >= 30,
                      label: "Job description context added",
                    },
                    {
                      ok: (vault?.highlights.length ?? 0) > 0,
                      label: `${vault?.highlights.length ?? 0} verbatim vault highlights ready`,
                    },
                  ].map((item) => (
                    <li
                      key={item.label}
                      className="flex items-center gap-2 text-foreground/85"
                    >
                      <CheckCircle2
                        className={cn(
                          "size-4 shrink-0",
                          item.ok
                            ? "text-[var(--success)]"
                            : "text-muted-foreground/45"
                        )}
                      />
                      <span>{item.label}</span>
                    </li>
                  ))}
                </ul>
              </div>
            </CardContent>
          </Card>
        </div>
      )}

      {/* STEP 2: CONTENT CURATION */}
      {step === 2 && (
        <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,62%)_minmax(0,38%)] items-start">
          {/* Left Floating Card: Pre-render curation */}
          <Card>
            <CardHeader>
              <CardTitle>Curate Content</CardTitle>
              <CardDescription>
                Tailor the summary, toggle or reorder verbatim highlights from
                your Profile (INV-2), pick skills, and refine your outreach
                email.
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-6">
              {/* Tailored Summary */}
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="kit-summary">Tailored Summary</Label>
                <Textarea
                  id="kit-summary"
                  rows={3}
                  value={selection.summary}
                  onChange={(e) =>
                    updateSelection((prev) => ({
                      ...prev,
                      summary: e.target.value,
                    }))
                  }
                />
              </div>

              <Separator />

              {/* Selected Experience & Verbatim Highlights */}
              <div className="flex flex-col gap-3">
                <div className="flex items-center justify-between">
                  <Label>Selected Experience &amp; Verbatim Highlights</Label>
                  <Badge variant="secondary">
                    {selection.entries.reduce(
                      (acc, e) => acc + e.highlight_ids.length,
                      0
                    )}{" "}
                    bullets selected
                  </Badge>
                </div>

                <div className="flex flex-col gap-3">
                  {orderedStep2Entries.map((entry) => {
                    const entrySelected = isEntrySelected(entry.id);
                    const selEntry = selection.entries.find(
                      (e) => e.entry_id === entry.id
                    );
                    const selIdx = selection.entries.findIndex(
                      (e) => e.entry_id === entry.id
                    );
                    const entryHighlights = activeHighlights.filter(
                      (h) => h.entry_id === entry.id
                    );

                    // Order highlights: selected ones in selection order, then unselected
                    const orderedHighlights = entryHighlights
                      .slice()
                      .sort((a, b) => {
                        const aIdx = selEntry?.highlight_ids.indexOf(a.id) ?? -1;
                        const bIdx = selEntry?.highlight_ids.indexOf(b.id) ?? -1;
                        if (aIdx !== -1 && bIdx !== -1) return aIdx - bIdx;
                        if (aIdx !== -1) return -1;
                        if (bIdx !== -1) return 1;
                        return a.sort_order - b.sort_order;
                      });

                    return (
                      <div
                        key={entry.id}
                        className={cn(
                          "rounded-md border p-3.5 transition-colors",
                          entrySelected
                            ? "border-border bg-secondary/55"
                            : "border-border/60 bg-card opacity-75"
                        )}
                      >
                        <div className="flex items-start justify-between gap-3">
                          <div className="flex items-start gap-2.5">
                            <Checkbox
                              id={`entry-${entry.id}`}
                              checked={entrySelected}
                              onCheckedChange={(v) =>
                                toggleEntry(entry.id, v === true)
                              }
                              className="mt-0.5"
                            />
                            <div>
                              <label
                                htmlFor={`entry-${entry.id}`}
                                className="font-serif text-sm font-semibold text-foreground cursor-pointer"
                              >
                                {entry.title}
                                {entry.organisation
                                  ? ` — ${entry.organisation}`
                                  : ""}
                              </label>
                              <p className="font-mono text-[11px] text-muted-foreground">
                                {entry.kind} ·{" "}
                                {formatMonthRange(
                                  entry.start_month,
                                  entry.end_month
                                )}
                              </p>
                            </div>
                          </div>

                          {entrySelected && (
                            <div className="flex items-center gap-1">
                              <Button
                                type="button"
                                variant="ghost"
                                size="icon"
                                className="size-7"
                                disabled={selIdx <= 0}
                                aria-label="Move entry up"
                                onClick={() => moveSelectedEntry(entry.id, -1)}
                              >
                                <ArrowUp className="size-3.5" />
                              </Button>
                              <Button
                                type="button"
                                variant="ghost"
                                size="icon"
                                className="size-7"
                                disabled={
                                  selIdx === -1 ||
                                  selIdx >= selection.entries.length - 1
                                }
                                aria-label="Move entry down"
                                onClick={() => moveSelectedEntry(entry.id, 1)}
                              >
                                <ArrowDown className="size-3.5" />
                              </Button>
                            </div>
                          )}
                        </div>

                        {entrySelected && (
                          <div className="mt-3 flex flex-col gap-2 pl-6">
                            {orderedHighlights.map((hl) => {
                              const hlChecked =
                                selEntry?.highlight_ids.includes(hl.id) ?? false;
                              const hlIdx =
                                selEntry?.highlight_ids.indexOf(hl.id) ?? -1;
                              return (
                                <div
                                  key={hl.id}
                                  className="flex items-start justify-between gap-2 rounded-sm border border-border/60 bg-card px-2.5 py-2"
                                >
                                  <div className="flex items-start gap-2">
                                    <Checkbox
                                      id={`hl-${hl.id}`}
                                      checked={hlChecked}
                                      onCheckedChange={(v) =>
                                        toggleHighlight(
                                          entry.id,
                                          hl.id,
                                          v === true
                                        )
                                      }
                                      className="mt-0.5"
                                    />
                                    <label
                                      htmlFor={`hl-${hl.id}`}
                                      className="text-xs leading-relaxed text-foreground/90 cursor-pointer"
                                    >
                                      {hl.body}
                                    </label>
                                  </div>
                                  {hlChecked && (
                                    <div className="flex shrink-0 items-center gap-0.5">
                                      <Button
                                        type="button"
                                        variant="ghost"
                                        size="icon"
                                        className="size-6"
                                        disabled={hlIdx <= 0}
                                        aria-label="Move highlight up"
                                        onClick={() =>
                                          moveHighlight(entry.id, hl.id, -1)
                                        }
                                      >
                                        <ArrowUp className="size-3" />
                                      </Button>
                                      <Button
                                        type="button"
                                        variant="ghost"
                                        size="icon"
                                        className="size-6"
                                        disabled={
                                          hlIdx === -1 ||
                                          hlIdx >=
                                            (selEntry?.highlight_ids.length ??
                                              0) -
                                              1
                                        }
                                        aria-label="Move highlight down"
                                        onClick={() =>
                                          moveHighlight(entry.id, hl.id, 1)
                                        }
                                      >
                                        <ArrowDown className="size-3" />
                                      </Button>
                                    </div>
                                  )}
                                </div>
                              );
                            })}

                            {/* Inline + Add highlight to Profile (INV-2) */}
                            {addingHighlightFor === entry.id ? (
                              <div className="mt-1 flex flex-col gap-2 rounded-sm border border-[var(--accent-border)] bg-[var(--accent-soft)]/40 p-2.5">
                                <Textarea
                                  rows={2}
                                  placeholder="Write a verbatim highlight to save to your Profile vault…"
                                  value={newHighlightBody}
                                  onChange={(e) =>
                                    setNewHighlightBody(e.target.value)
                                  }
                                  className="bg-card text-xs"
                                />
                                <div className="flex items-center justify-end gap-2">
                                  <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    onClick={() => {
                                      setAddingHighlightFor(null);
                                      setNewHighlightBody("");
                                    }}
                                  >
                                    Cancel
                                  </Button>
                                  <Button
                                    type="button"
                                    size="sm"
                                    disabled={isSavingHighlight}
                                    onClick={() =>
                                      void handleAddHighlightToProfile(entry.id)
                                    }
                                  >
                                    {isSavingHighlight ? (
                                      <Loader2 className="size-3 animate-spin" />
                                    ) : (
                                      <Check className="size-3" />
                                    )}
                                    Save to Profile
                                  </Button>
                                </div>
                              </div>
                            ) : (
                              <button
                                type="button"
                                onClick={() => {
                                  setAddingHighlightFor(entry.id);
                                  setNewHighlightBody("");
                                }}
                                className="inline-flex w-fit items-center gap-1 text-xs font-medium text-[var(--accent-text)] hover:underline cursor-pointer"
                              >
                                <Plus className="size-3.5" />
                                Add highlight to Profile
                              </button>
                            )}
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              </div>

              <Separator />

              {/* Clickable Skill Pill Toggles */}
              <div className="flex flex-col gap-2">
                <Label>Skills ({selection.skill_ids.length} selected)</Label>
                <div className="flex flex-wrap gap-1.5">
                  {(vault?.skills ?? []).map((skill) => {
                    const active = selection.skill_ids.includes(skill.id);
                    return (
                      <button
                        key={skill.id}
                        type="button"
                        onClick={() => toggleSkill(skill.id)}
                        className={cn(
                          "inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-medium transition-colors cursor-pointer",
                          active
                            ? "border-primary bg-primary text-primary-foreground"
                            : "border-border bg-secondary text-foreground/75 hover:bg-muted"
                        )}
                      >
                        {active && <Check className="size-3" />}
                        {skill.name}
                      </button>
                    );
                  })}
                </div>
              </div>

              <Separator />

              {/* Editable Outreach Email */}
              <div className="flex flex-col gap-3">
                <Label>Outreach Email</Label>
                <div className="flex flex-col gap-1.5">
                  <Label
                    htmlFor="kit-email-subject"
                    className="text-xs text-muted-foreground"
                  >
                    Subject
                  </Label>
                  <Input
                    id="kit-email-subject"
                    value={selection.email.subject}
                    onChange={(e) =>
                      updateSelection((prev) => ({
                        ...prev,
                        email: { ...prev.email, subject: e.target.value },
                      }))
                    }
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label
                    htmlFor="kit-email-body"
                    className="text-xs text-muted-foreground"
                  >
                    Body
                  </Label>
                  <Textarea
                    id="kit-email-body"
                    rows={6}
                    value={selection.email.body}
                    onChange={(e) =>
                      updateSelection((prev) => ({
                        ...prev,
                        email: { ...prev.email, body: e.target.value },
                      }))
                    }
                  />
                </div>
              </div>

              {/* Compact Bottom AI Tweak Bar */}
              <div className="rounded-md border border-[var(--accent-border)] bg-[var(--accent-soft)]/55 p-3.5">
                <div className="flex flex-wrap items-center gap-2">
                  <Badge variant="accent">
                    <Sparkles className="size-3" />
                    AI · {runnerLabel}
                  </Badge>
                  <Input
                    value={tweakPrompt}
                    onChange={(e) => setTweakPrompt(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !e.shiftKey) {
                        e.preventDefault();
                        void handleTweakSelection();
                      }
                    }}
                    placeholder="Ask AI to adjust this selection… (e.g. emphasize Rust storage & tighten email)"
                    className="h-8 flex-1 bg-card text-xs"
                  />
                  {isTweaking ? (
                    <Button
                      type="button"
                      variant="destructive"
                      size="sm"
                      onClick={() =>
                        void handleCancelAiRun("tweak_kit_selection")
                      }
                    >
                      <Square className="size-3.5" />
                      Cancel
                    </Button>
                  ) : (
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={!tweakPrompt.trim()}
                      onClick={() => void handleTweakSelection()}
                    >
                      <Wand2 className="size-3.5" />
                      Adjust
                    </Button>
                  )}
                </div>
              </div>
            </CardContent>

            <CardFooter className="justify-between border-t border-border/70 pt-4">
              <Button variant="outline" onClick={() => setStep(1)}>
                <ArrowLeft className="size-4" />
                Back to Details
              </Button>
              <Button
                disabled={isRenderingPreview}
                onClick={() => void handleApproveAndPreview()}
              >
                {isRenderingPreview && (
                  <Loader2 className="size-4 animate-spin" />
                )}
                Approve &amp; Preview
                <ArrowRight className="size-4" />
              </Button>
            </CardFooter>
          </Card>

          {/* Right Sticky Supporting Pane: Live Mini CV Preview */}
          <Card className="lg:sticky lg:top-4">
            <CardHeader className="pb-2">
              <div className="flex items-center justify-between gap-2">
                <CardTitle>Live Mini CV Preview</CardTitle>
                <Badge variant="secondary">Live</Badge>
              </div>
              <CardDescription>
                Updates immediately as you edit summary, bullets, and skills.
              </CardDescription>
            </CardHeader>
            <CardContent>
              <MiniCvPaper
                vault={vault}
                selection={selection}
                template={activeTemplate}
                compact
              />
            </CardContent>
          </Card>
        </div>
      )}

      {/* STEP 3: REVIEW & EXPORT */}
      {step === 3 && (
        <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,55%)_minmax(0,45%)] items-start">
          {/* Left Pane: Template selector + Rendered CV Paper Preview */}
          <Card>
            <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-3">
              <div>
                <CardTitle>Rendered CV Preview</CardTitle>
                <CardDescription>
                  Switch templates to re-render immediately before finalising.
                </CardDescription>
              </div>
              <div className="flex items-center gap-2">
                <Label
                  htmlFor="step3-template"
                  className="text-xs text-muted-foreground"
                >
                  Template
                </Label>
                <Select
                  value={selectedTemplateId}
                  disabled={isRenderingPreview}
                  onValueChange={(id) => void handleSwitchStep3Template(id)}
                >
                  <SelectTrigger
                    id="step3-template"
                    className="h-8 w-[190px] text-xs"
                  >
                    <SelectValue placeholder="Choose template" />
                  </SelectTrigger>
                  <SelectContent>
                    {localTemplates.map((tpl) => (
                      <SelectItem key={tpl.id} value={tpl.id}>
                        {tpl.name} ({tpl.page_target}p)
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            </CardHeader>
            <CardContent>
              {isRenderingPreview ? (
                <div className="flex min-h-[360px] flex-col items-center justify-center gap-2 rounded-md border border-border bg-secondary/40 text-xs text-muted-foreground">
                  <Loader2 className="size-5 animate-spin" />
                  <span>Rendering Typst preview…</span>
                </div>
              ) : previewPngs.length > 0 ? (
                <div className="flex flex-col gap-4">
                  {previewPngs.map((src, idx) => (
                    <img
                      key={idx}
                      src={src}
                      alt={`Rendered CV page ${idx + 1}`}
                      className="w-full rounded-md border border-border shadow-sm"
                    />
                  ))}
                </div>
              ) : (
                <MiniCvPaper
                  vault={vault}
                  selection={selection}
                  template={activeTemplate}
                />
              )}
            </CardContent>
          </Card>

          {/* Right Pane: Warnings, Outreach Email Copy/Mailto, Finalise & Export */}
          <div className="flex flex-col gap-5 lg:sticky lg:top-4">
            <Card>
              <CardHeader>
                <div className="flex items-center justify-between">
                  <CardTitle>Checks &amp; Warnings</CardTitle>
                  <Badge
                    variant={warnings.length === 0 ? "accent" : "secondary"}
                  >
                    {warnings.length === 0
                      ? "All clear"
                      : `${warnings.length} notice${warnings.length === 1 ? "" : "s"}`}
                  </Badge>
                </div>
              </CardHeader>
              <CardContent>
                {warnings.length === 0 ? (
                  <div className="flex items-center gap-2.5 rounded-md border border-[var(--success-border)] bg-[var(--success-bg)] px-3.5 py-2.5 text-xs text-[var(--success-text)]">
                    <CheckCircle2 className="size-4 shrink-0" />
                    <span>
                      Verbatim bullets verified and layout fits target page count.
                    </span>
                  </div>
                ) : (
                  <div className="flex flex-col gap-2">
                    {warnings.map((w, idx) => (
                      <div
                        key={`${w.code}-${idx}`}
                        className="flex items-start gap-2.5 rounded-md border border-[var(--warning-border)] bg-[var(--warning-bg)] px-3.5 py-2.5 text-xs text-[var(--warning-text)]"
                      >
                        <AlertTriangle className="mt-0.5 size-4 shrink-0" />
                        <div>
                          <p className="font-mono text-[10.5px] font-semibold uppercase">
                            {w.code}
                          </p>
                          <p className="mt-0.5">{w.message}</p>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>Outreach Email</CardTitle>
                <CardDescription>
                  Copy subject &amp; body or open directly in your mail client.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-3">
                <div className="rounded-md border border-border bg-secondary/60 p-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                      Subject
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      className="h-7 px-2 text-xs"
                      onClick={() =>
                        void handleCopyText(
                          "email subject",
                          selection.email.subject
                        )
                      }
                    >
                      <Copy className="size-3" />
                      Copy
                    </Button>
                  </div>
                  <p className="mt-1 text-xs font-medium text-foreground">
                    {selection.email.subject}
                  </p>
                </div>

                <div className="rounded-md border border-border bg-secondary/60 p-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                      Body
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      className="h-7 px-2 text-xs"
                      onClick={() =>
                        void handleCopyText("email body", selection.email.body)
                      }
                    >
                      <Copy className="size-3" />
                      Copy
                    </Button>
                  </div>
                  <pre className="mt-1.5 whitespace-pre-wrap font-sans text-xs leading-relaxed text-foreground/90">
                    {selection.email.body}
                  </pre>
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <Button variant="outline" size="sm" asChild>
                    <a href={mailtoHref}>
                      <Mail className="size-3.5" />
                      Open in Mail Client
                    </a>
                  </Button>
                </div>

                {finalisedFilename && (
                  <div className="flex items-center gap-2 rounded-md border border-[var(--success-border)] bg-[var(--success-bg)] px-3 py-2 text-xs text-[var(--success-text)]">
                    <FileText className="size-4 shrink-0" />
                    <span className="truncate font-mono">
                      Exported: {finalisedFilename}
                    </span>
                  </div>
                )}
              </CardContent>
              <CardFooter className="justify-between border-t border-border/70 pt-4">
                <Button variant="outline" onClick={() => setStep(2)}>
                  <ArrowLeft className="size-4" />
                  Back to Content
                </Button>
                <Button
                  disabled={isFinalising}
                  onClick={() => void handleFinaliseExport()}
                >
                  {isFinalising ? (
                    <Loader2 className="size-4 animate-spin" />
                  ) : (
                    <Check className="size-4" />
                  )}
                  Finalise &amp; Export
                </Button>
              </CardFooter>
            </Card>
          </div>
        </div>
      )}
    </div>
  );
}
