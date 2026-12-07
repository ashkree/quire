import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Bookmark,
  Check,
  CheckCircle2,
  Copy,
  FileText,
  Globe,
  Layers,
  Loader2,
  Mail,
  Plus,
  RefreshCw,
  RotateCcw,
  Sparkles,
  Square,
  Trash2,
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
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import { Textarea } from "@/components/ui/textarea";
import { api, isTauri } from "@/lib/api";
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
  WipKit,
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

function formatWipLabel(wip: WipKit): string {
  const parts = [wip.company.trim(), wip.role.trim()].filter(Boolean);
  const title = parts.length > 0 ? parts.join(" · ") : "Untitled kit";
  return `WIP · Step ${wip.step} — ${title}`;
}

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

  // Work-in-Progress (WIP) kits state
  const [wipKits, setWipKits] = useState<WipKit[]>([]);
  const [activeWipId, setActiveWipId] = useState<string | null>(null);
  const [isSavingWip, setIsSavingWip] = useState(false);
  const [isDeletingWip, setIsDeletingWip] = useState(false);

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
  const [previewPageCount, setPreviewPageCount] = useState<number | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [isRenderingPreview, setIsRenderingPreview] = useState(false);
  const [approxStep2Pages, setApproxStep2Pages] = useState<number>(1);
  const [step2ExactPageCount, setStep2ExactPageCount] = useState<number | null>(
    null
  );
  const [step2PageCheckStale, setStep2PageCheckStale] = useState(false);
  const [isCheckingStep2Pages, setIsCheckingStep2Pages] = useState(false);
  const [activeArtifactId, setActiveArtifactId] = useState<string | null>(null);
  const [draftDirty, setDraftDirty] = useState(true);
  const [isFinalising, setIsFinalising] = useState(false);
  const [finalisedFilename, setFinalisedFilename] = useState<string | null>(
    null
  );

  // Cancellation & race sequence guards for in-flight AI / preview runs
  const extractSeqRef = useRef(0);
  const selectSeqRef = useRef(0);
  const tweakSeqRef = useRef(0);
  const previewSeqRef = useRef(0);
  const step2CheckSeqRef = useRef(0);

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

  // Load saved WIP kits on mount
  useEffect(() => {
    let cancelled = false;
    void api
      .listWipKits()
      .then((list) => {
        if (!cancelled) {
          setWipKits(list);
        }
      })
      .catch(() => {
        // Non-fatal if WIP storage is unavailable
      });
    return () => {
      cancelled = true;
    };
  }, []);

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
    setActiveWipId(null);
    setActiveAppId(app.id);
    setCompany(app.company);
    setRole(app.role);
    setSourceUrl(app.source_url ?? "");
    setJdText(app.jd_text);
    setFinalisedFilename(null);
    setPreviewPngs([]);
    setPreviewPageCount(null);
    setPreviewError(null);
    setStep2ExactPageCount(null);
    setStep2PageCheckStale(false);

    try {
      const artifacts = await api.listArtifacts(app.id);
      const latest: Artifact | undefined = artifacts
        .slice()
        .sort((a, b) => b.version - a.version)[0];

      if (latest) {
        const parsed = parseSelectionJson(latest.selection_json);
        const resolvedSelection =
          parsed ?? buildDefaultSelection(vault, app.company, app.role);
        setSelection(resolvedSelection);
        try {
          const parsedWarnings = JSON.parse(latest.warnings_json) as Warning[];
          setWarnings(Array.isArray(parsedWarnings) ? parsedWarnings : []);
        } catch {
          setWarnings([]);
        }
        const resolvedTemplateId = latest.template_id || selectedTemplateId || null;
        if (latest.template_id) {
          setSelectedTemplateId(latest.template_id);
        }
        setActiveArtifactId(latest.id);
        setDraftDirty(false);
        const resolvedStep = targetStep ?? 3;
        setStep(resolvedStep);
        if (resolvedStep === 3) {
          const seq = ++previewSeqRef.current;
          setIsRenderingPreview(true);
          setPreviewError(null);
          try {
            const pages = await api.renderArtifactPreview(latest.id);
            if (previewSeqRef.current !== seq) return;
            if (pages.length > 0) {
              setPreviewPngs(pages);
              setPreviewPageCount(pages.length);
              setStep2ExactPageCount(pages.length);
              setStep2PageCheckStale(false);
            } else {
              // Fallback to live Typst selection render so Step 3 always gets
              // paginated PNGs (in Tauri) and accurate page_count + warnings.
              await renderPreviewForTemplate(
                resolvedTemplateId,
                resolvedSelection
              );
            }
          } catch {
            if (previewSeqRef.current !== seq) return;
            await renderPreviewForTemplate(
              resolvedTemplateId,
              resolvedSelection
            );
          } finally {
            if (previewSeqRef.current === seq) {
              setIsRenderingPreview(false);
            }
          }
        }
      } else {
        const fallbackSelection = buildDefaultSelection(
          vault,
          app.company,
          app.role
        );
        setSelection(fallbackSelection);
        setWarnings([]);
        setActiveArtifactId(null);
        setDraftDirty(true);
        const resolvedStep = targetStep ?? 2;
        setStep(resolvedStep);
        if (resolvedStep === 3) {
          await renderPreviewForTemplate(
            selectedTemplateId || null,
            fallbackSelection
          );
        }
      }
      toast.success(`Loaded ${app.company} — ${app.role}`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to resume application"
      );
    }
  }

  function loadWipKit(wipId: string) {
    const wip = wipKits.find((item) => item.id === wipId);
    if (!wip) return;

    setSubview("kit");
    setActiveWipId(wip.id);
    setActiveAppId(wip.application_id ?? null);
    setCompany(wip.company);
    setRole(wip.role);
    setSourceUrl(wip.source_url);
    setJdText(wip.jd_text);
    setAiNote("");
    if (wip.template_id) {
      setSelectedTemplateId(wip.template_id);
    }
    setSelection(
      wip.selection ?? buildDefaultSelection(vault, wip.company, wip.role)
    );
    setWarnings([]);
    setActiveArtifactId(null);
    setDraftDirty(true);
    setFinalisedFilename(null);
    setPreviewPngs([]);
    setPreviewPageCount(null);
    setPreviewError(null);
    setStep2ExactPageCount(null);
    setStep2PageCheckStale(false);
    setStep(wip.step);
    toast.success(`Resumed ${formatWipLabel(wip)}`);
  }

  async function handleSaveWip() {
    if (
      step === 1 &&
      !company.trim() &&
      !role.trim() &&
      !sourceUrl.trim() &&
      !jdText.trim()
    ) {
      toast.error(
        "Add a company, role, URL, or job description before saving WIP."
      );
      return;
    }

    setIsSavingWip(true);
    try {
      const existingWip = activeWipId
        ? wipKits.find((w) => w.id === activeWipId)
        : undefined;
      const payload: WipKit = {
        id: activeWipId ?? "",
        application_id: activeAppId,
        step,
        company: company.trim(),
        role: role.trim(),
        source_url: sourceUrl.trim(),
        jd_text: jdText,
        template_id: selectedTemplateId || null,
        selection: step >= 2 ? selection : (existingWip?.selection ?? null),
        updated_at: "",
      };
      const saved = await api.saveWipKit(payload);
      setActiveWipId(saved.id);
      setWipKits((prev) => [saved, ...prev.filter((w) => w.id !== saved.id)]);
      onRecordActivity("Saved WIP kit", formatWipLabel(saved), "create");
      toast.success("Saved Work in Progress");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to save Work in Progress"
      );
    } finally {
      setIsSavingWip(false);
    }
  }

  async function handleDiscardActiveWip() {
    if (!activeWipId) return;
    const targetId = activeWipId;
    setIsDeletingWip(true);
    try {
      await api.deleteWipKit(targetId);
      setWipKits((prev) => prev.filter((w) => w.id !== targetId));
      setActiveWipId(null);
      toast.success("Discarded saved WIP");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to discard saved WIP"
      );
    } finally {
      setIsDeletingWip(false);
    }
  }

  function resetToFreshKit() {
    setActiveWipId(null);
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
    setPreviewPageCount(null);
    setPreviewError(null);
    setStep2ExactPageCount(null);
    setStep2PageCheckStale(false);
    setApproxStep2Pages(1);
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
      setPreviewPngs([]);
      setPreviewPageCount(null);
      setPreviewError(null);
      setStep2ExactPageCount(null);
      setStep2PageCheckStale(false);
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
    setPreviewPngs([]);
    setPreviewPageCount(null);
    setPreviewError(null);
    setStep2PageCheckStale(true);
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

  function cleanSelectionForApi(sel: Selection): Selection {
    const hlBodyById = new Map(
      (vault?.highlights ?? []).map((h) => [h.id, h.body.trim()])
    );
    return {
      ...sel,
      entries: sel.entries.map((entry) => {
        const rawOverrides = entry.highlight_overrides;
        if (!rawOverrides) {
          return {
            entry_id: entry.entry_id,
            highlight_ids: entry.highlight_ids,
          };
        }
        const selectedSet = new Set(entry.highlight_ids);
        const cleaned: Record<string, string> = {};
        for (const [id, text] of Object.entries(rawOverrides)) {
          if (!selectedSet.has(id)) continue;
          const trimmed = text.trim();
          if (!trimmed) continue;
          if (hlBodyById.get(id) === trimmed) continue;
          cleaned[id] = trimmed;
        }
        if (Object.keys(cleaned).length === 0) {
          return {
            entry_id: entry.entry_id,
            highlight_ids: entry.highlight_ids,
          };
        }
        return {
          entry_id: entry.entry_id,
          highlight_ids: entry.highlight_ids,
          highlight_overrides: cleaned,
        };
      }),
    };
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
          if (!checked && e.highlight_overrides && highlightId in e.highlight_overrides) {
            const { [highlightId]: _removed, ...restOverrides } =
              e.highlight_overrides;
            if (Object.keys(restOverrides).length === 0) {
              const { highlight_overrides: _empty, ...restEntry } = e;
              return { ...restEntry, highlight_ids: nextIds };
            }
            return {
              ...e,
              highlight_ids: nextIds,
              highlight_overrides: restOverrides,
            };
          }
          return { ...e, highlight_ids: nextIds };
        }),
      };
    });
  }

  function updateHighlightOverride(
    entryId: string,
    highlightId: string,
    nextText: string,
    vaultBody: string
  ) {
    updateSelection((prev) => ({
      ...prev,
      entries: prev.entries.map((e) => {
        if (e.entry_id !== entryId) return e;
        if (nextText.trim() === vaultBody.trim()) {
          if (!e.highlight_overrides || !(highlightId in e.highlight_overrides)) {
            return e;
          }
          const { [highlightId]: _removed, ...restOverrides } =
            e.highlight_overrides;
          if (Object.keys(restOverrides).length === 0) {
            const { highlight_overrides: _empty, ...restEntry } = e;
            return restEntry;
          }
          return { ...e, highlight_overrides: restOverrides };
        }
        return {
          ...e,
          highlight_overrides: {
            ...(e.highlight_overrides ?? {}),
            [highlightId]: nextText,
          },
        };
      }),
    }));
  }

  function resetHighlightOverride(entryId: string, highlightId: string) {
    updateSelection((prev) => ({
      ...prev,
      entries: prev.entries.map((e) => {
        if (e.entry_id !== entryId) return e;
        if (!e.highlight_overrides || !(highlightId in e.highlight_overrides)) {
          return e;
        }
        const { [highlightId]: _removed, ...restOverrides } =
          e.highlight_overrides;
        if (Object.keys(restOverrides).length === 0) {
          const { highlight_overrides: _empty, ...restEntry } = e;
          return restEntry;
        }
        return { ...e, highlight_overrides: restOverrides };
      }),
    }));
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
      const result = await api.tweakKitSelection(
        appId,
        cleanSelectionForApi(selection),
        instruction
      );
      if (tweakSeqRef.current !== seq) return;
      setSelection(result.selection);
      setDraftDirty(true);
      setPreviewPngs([]);
      setPreviewPageCount(null);
      setPreviewError(null);
      setStep2PageCheckStale(true);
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

  async function renderPreviewForTemplate(
    templateId: string | null,
    selectionOverride?: Selection
  ) {
    const seq = ++previewSeqRef.current;
    setIsRenderingPreview(true);
    setPreviewError(null);
    try {
      const result = await api.previewSelection(
        cleanSelectionForApi(selectionOverride ?? selection),
        templateId
      );
      if (previewSeqRef.current !== seq) return false;
      const resolvedCount =
        result.page_previews.length > 0
          ? result.page_previews.length
          : result.page_count;
      setPreviewPngs(result.page_previews);
      setPreviewPageCount(resolvedCount);
      setStep2ExactPageCount(resolvedCount);
      setStep2PageCheckStale(false);
      setWarnings(result.warnings ?? []);
      return true;
    } catch (err) {
      if (previewSeqRef.current !== seq) return false;
      const message =
        err instanceof Error ? err.message : "Failed to render CV preview";
      setPreviewPngs([]);
      setPreviewError(message);
      toast.error(message);
      return false;
    } finally {
      if (previewSeqRef.current === seq) {
        setIsRenderingPreview(false);
      }
    }
  }

  async function handleCheckStep2ExactPages(silent = false) {
    const seq = ++step2CheckSeqRef.current;
    setIsCheckingStep2Pages(true);
    try {
      const result = await api.previewSelection(
        cleanSelectionForApi(selection),
        selectedTemplateId || null
      );
      if (step2CheckSeqRef.current !== seq) return;
      const exactCount =
        result.page_previews.length > 0
          ? result.page_previews.length
          : result.page_count;
      setStep2ExactPageCount(exactCount);
      setStep2PageCheckStale(false);
      setWarnings(result.warnings ?? []);
      if (!silent) {
        const target = activeTemplate?.page_target ?? 1;
        if (exactCount > target) {
          toast.warning(
            `Typst PDF is ${exactCount} pages (target: ${target}p — overflows by ${exactCount - target} page${exactCount - target === 1 ? "" : "s"})`
          );
        } else {
          toast.success(
            `Typst PDF fits on ${exactCount} page${exactCount === 1 ? "" : "s"} (target: ${target}p)`
          );
        }
      }
    } catch (err) {
      if (step2CheckSeqRef.current !== seq) return;
      if (!silent) {
        toast.error(
          err instanceof Error
            ? err.message
            : "Could not check exact PDF page count"
        );
      }
    } finally {
      if (step2CheckSeqRef.current === seq) {
        setIsCheckingStep2Pages(false);
      }
    }
  }

  // Debounced exact Typst page-count check in Step 2 (Tauri desktop mode)
  useEffect(() => {
    if (subview !== "kit" || step !== 2 || !isTauri()) return;
    const timer = window.setTimeout(() => {
      void handleCheckStep2ExactPages(true);
    }, 650);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [subview, step, selection, selectedTemplateId]);

  // Ensure Step 3 always triggers a real Typst preview render on entry / template change
  useEffect(() => {
    if (subview !== "kit" || step !== 3) return;
    if (isRenderingPreview || previewError) return;
    const needsRender =
      previewPageCount === null || (isTauri() && previewPngs.length === 0);
    if (needsRender) {
      void renderPreviewForTemplate(selectedTemplateId || null);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [subview, step, selectedTemplateId, previewPageCount, previewPngs.length]);

  async function handleApproveAndPreview() {
    setPreviewPngs([]);
    setPreviewPageCount(null);
    setPreviewError(null);
    setStep(3);
    await renderPreviewForTemplate(selectedTemplateId || null);
  }

  async function handleSwitchStep3Template(nextTemplateId: string) {
    setSelectedTemplateId(nextTemplateId);
    setDraftDirty(true);
    setFinalisedFilename(null);
    setPreviewPngs([]);
    setPreviewPageCount(null);
    setPreviewError(null);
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
          cleanSelectionForApi(selection),
          selectedTemplateId || null
        );
        artifactId = draft.id;
        setActiveArtifactId(draft.id);
        setDraftDirty(false);
      }

      const finalRes = await api.finaliseArtifact(artifactId);
      await api.updateApplicationStatus(appId, "sent");
      await onApplicationsRefresh();

      // Auto-clear any matching WIP kit once finalised
      const wipIdsToClear = new Set<string>();
      if (activeWipId) wipIdsToClear.add(activeWipId);
      for (const w of wipKits) {
        if (w.application_id && w.application_id === appId) {
          wipIdsToClear.add(w.id);
        }
      }
      if (wipIdsToClear.size > 0) {
        for (const wipId of wipIdsToClear) {
          try {
            await api.deleteWipKit(wipId);
          } catch {
            // Non-fatal: finalisation already succeeded
          }
        }
        setWipKits((prev) => prev.filter((w) => !wipIdsToClear.has(w.id)));
        setActiveWipId(null);
      }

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
      setPreviewPngs([]);
      setPreviewPageCount(null);
      setStep2PageCheckStale(true);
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

  const pageTarget = activeTemplate?.page_target ?? 1;
  const step3PageCount =
    previewPngs.length > 0
      ? previewPngs.length
      : (previewPageCount ?? approxStep2Pages);
  const step3OverflowPages = Math.max(0, step3PageCount - pageTarget);
  const step2DisplayPageCount = step2ExactPageCount ?? approxStep2Pages;
  const step2OverflowPages = Math.max(0, step2DisplayPageCount - pageTarget);

  const effectiveWarnings = useMemo(() => {
    const hasOverflowWarning = warnings.some(
      (w) => w.code === "OVER_PAGE_TARGET"
    );
    if (step3OverflowPages > 0 && !hasOverflowWarning) {
      return [
        ...warnings,
        {
          code: "OVER_PAGE_TARGET",
          message: `Rendered CV has ${step3PageCount} pages, exceeding the ${pageTarget}-page template target by ${step3OverflowPages} page${step3OverflowPages === 1 ? "" : "s"}. Trim highlights in Step 2 or switch to a 2-page template.`,
        },
      ];
    }
    return warnings;
  }, [warnings, step3OverflowPages, step3PageCount, pageTarget]);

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
            value={
              activeWipId
                ? `wip:${activeWipId}`
                : activeAppId
                  ? `app:${activeAppId}`
                  : ""
            }
            onValueChange={(val) => {
              if (val === "__new__") {
                resetToFreshKit();
              } else if (val.startsWith("wip:")) {
                loadWipKit(val.slice(4));
              } else if (val.startsWith("app:")) {
                void loadExistingApplication(val.slice(4));
              }
            }}
          >
            <SelectTrigger className="h-9 w-[250px] rounded-full bg-card text-xs">
              <SelectValue placeholder="Resume existing…" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__new__">+ Start fresh kit</SelectItem>
              {wipKits.length > 0 && (
                <>
                  <SelectSeparator />
                  <SelectGroup>
                    <SelectLabel>Work in Progress</SelectLabel>
                    {wipKits.map((wip) => (
                      <SelectItem key={wip.id} value={`wip:${wip.id}`}>
                        {formatWipLabel(wip)}
                      </SelectItem>
                    ))}
                  </SelectGroup>
                </>
              )}
              {applications.length > 0 && (
                <>
                  <SelectSeparator />
                  <SelectGroup>
                    <SelectLabel>Applications</SelectLabel>
                    {applications.map((app) => (
                      <SelectItem key={app.id} value={`app:${app.id}`}>
                        {app.company} — {app.role}
                      </SelectItem>
                    ))}
                  </SelectGroup>
                </>
              )}
            </SelectContent>
          </Select>

          {activeWipId && (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="rounded-full text-xs text-muted-foreground hover:text-destructive"
              disabled={isDeletingWip}
              onClick={() => void handleDiscardActiveWip()}
              title="Remove this saved Work in Progress entry"
            >
              {isDeletingWip ? (
                <Loader2 className="size-3.5 animate-spin" />
              ) : (
                <Trash2 className="size-3.5" />
              )}
              Discard WIP
            </Button>
          )}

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
                Next: curate &amp; tailor highlights and outreach email.
              </span>
              <div className="flex flex-wrap items-center gap-2">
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
                  type="button"
                  variant="secondary"
                  className="rounded-full"
                  disabled={isSavingWip}
                  onClick={() => void handleSaveWip()}
                >
                  {isSavingWip ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <Bookmark className="size-3.5" />
                  )}
                  Save WIP
                </Button>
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
                      label: `${vault?.highlights.length ?? 0} vault highlights ready`,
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
                Tailor the summary, pick skills, and refine your outreach email.
                Highlights stay anchored to your Profile — edit freely or reset
                anytime (D-037).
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

              {/* Selected Experience & Highlights */}
              <div className="flex flex-col gap-3">
                <div className="flex items-center justify-between">
                  <Label>Selected Experience &amp; Highlights</Label>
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
                              const currentText =
                                selEntry?.highlight_overrides?.[hl.id] ??
                                hl.body;
                              const isTailored =
                                hlChecked &&
                                currentText.trim() !== hl.body.trim();
                              return (
                                <div
                                  key={hl.id}
                                  className="flex items-start justify-between gap-2 rounded-sm border border-border/60 bg-card px-2.5 py-2"
                                >
                                  <div className="flex min-w-0 flex-1 items-start gap-2">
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
                                      className="mt-1"
                                    />
                                    {hlChecked ? (
                                      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                                        <Textarea
                                          id={`hl-edit-${hl.id}`}
                                          aria-label="Edit highlight text"
                                          rows={2}
                                          maxLength={600}
                                          value={currentText}
                                          onChange={(e) =>
                                            updateHighlightOverride(
                                              entry.id,
                                              hl.id,
                                              e.target.value,
                                              hl.body
                                            )
                                          }
                                          className="min-h-[52px] resize-y bg-[var(--paper-soft)] px-2.5 py-1.5 text-xs leading-relaxed text-foreground/95"
                                        />
                                        {isTailored && (
                                          <div className="flex flex-wrap items-center justify-between gap-2">
                                            <Badge
                                              variant="accent"
                                              className="h-5 px-2 text-[10px]"
                                            >
                                              Tailored
                                            </Badge>
                                            <Button
                                              type="button"
                                              variant="ghost"
                                              size="sm"
                                              className="h-6 px-2 text-[11px] text-muted-foreground hover:text-foreground"
                                              onClick={() =>
                                                resetHighlightOverride(
                                                  entry.id,
                                                  hl.id
                                                )
                                              }
                                            >
                                              <RotateCcw className="size-3" />
                                              Reset to original
                                            </Button>
                                          </div>
                                        )}
                                      </div>
                                    ) : (
                                      <label
                                        htmlFor={`hl-${hl.id}`}
                                        className="text-xs leading-relaxed text-foreground/90 cursor-pointer"
                                      >
                                        {hl.body}
                                      </label>
                                    )}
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

                            {/* Inline + Add highlight to Profile (D-037) */}
                            {addingHighlightFor === entry.id ? (
                              <div className="mt-1 flex flex-col gap-2 rounded-sm border border-[var(--accent-border)] bg-[var(--accent-soft)]/40 p-2.5">
                                <Textarea
                                  rows={2}
                                  placeholder="Write a highlight to save to your Profile vault…"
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
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  type="button"
                  variant="secondary"
                  className="rounded-full"
                  disabled={isSavingWip}
                  onClick={() => void handleSaveWip()}
                >
                  {isSavingWip ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <Bookmark className="size-3.5" />
                  )}
                  Save WIP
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
              </div>
            </CardFooter>
          </Card>

          {/* Right Sticky Supporting Pane: Live Mini CV Preview */}
          <Card className="lg:sticky lg:top-4">
            <CardHeader className="pb-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <CardTitle>Live Mini CV Preview</CardTitle>
                <div className="flex flex-wrap items-center gap-1.5">
                  {isCheckingStep2Pages ? (
                    <span className="inline-flex items-center gap-1.5 rounded-full border border-border bg-secondary px-2.5 py-0.5 font-mono text-[10.5px] font-medium text-muted-foreground">
                      <Loader2 className="size-3 animate-spin" />
                      Checking PDF…
                    </span>
                  ) : step2ExactPageCount !== null ? (
                    <span
                      className={cn(
                        "inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 font-mono text-[10.5px] font-semibold",
                        step2ExactPageCount > pageTarget
                          ? "border-[var(--warning-border)] bg-[var(--warning-bg)] text-[var(--warning-text)]"
                          : "border-[var(--success-border)] bg-[var(--success-bg)] text-[var(--success-text)]"
                      )}
                    >
                      {step2ExactPageCount > pageTarget ? (
                        <AlertTriangle className="size-3 shrink-0" />
                      ) : (
                        <CheckCircle2 className="size-3 shrink-0" />
                      )}
                      {step2ExactPageCount} page
                      {step2ExactPageCount === 1 ? "" : "s"} · Typst
                      {step2PageCheckStale ? " (edited)" : ""}
                    </span>
                  ) : (
                    <span
                      className={cn(
                        "inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-mono text-[10.5px] font-medium",
                        approxStep2Pages > pageTarget
                          ? "border-[var(--warning-border)] bg-[var(--warning-bg)] text-[var(--warning-text)]"
                          : "border-border bg-secondary text-muted-foreground"
                      )}
                    >
                      ~{approxStep2Pages} page
                      {approxStep2Pages === 1 ? "" : "s"} (approx.)
                    </span>
                  )}
                </div>
              </div>
              <div className="mt-1 flex flex-wrap items-center justify-between gap-2">
                <CardDescription>
                  Instant layout approximation; verify exact Typst PDF breaks anytime.
                </CardDescription>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-7 px-2.5 text-[11px]"
                  disabled={isCheckingStep2Pages}
                  onClick={() => void handleCheckStep2ExactPages(false)}
                >
                  {isCheckingStep2Pages ? (
                    <Loader2 className="size-3 animate-spin" />
                  ) : (
                    <RefreshCw className="size-3" />
                  )}
                  Check exact PDF pages
                </Button>
              </div>
            </CardHeader>
            <CardContent className="flex flex-col gap-3">
              {step2OverflowPages > 0 && (
                <div className="flex items-start gap-2 rounded-md border border-[var(--warning-border)] bg-[var(--warning-bg)] px-3 py-2 text-xs text-[var(--warning-text)]">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
                  <span>
                    {step2ExactPageCount !== null
                      ? `Exact Typst PDF is ${step2ExactPageCount} pages`
                      : `Preview is ~${approxStep2Pages} pages`}{" "}
                    (target: {pageTarget}p — overflows by {step2OverflowPages}{" "}
                    page{step2OverflowPages === 1 ? "" : "s"}). Trim bullets or
                    switch templates in Step 3.
                  </span>
                </div>
              )}
              <MiniCvPaper
                vault={vault}
                selection={selection}
                template={activeTemplate}
                compact
                showPageBreaks
                onApproxPageCountChange={setApproxStep2Pages}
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
            <CardHeader className="flex flex-col gap-3">
              <div className="flex flex-row flex-wrap items-start justify-between gap-3">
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
              </div>

              {/* Prominent Page Count Pill Toolbar */}
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border/80 bg-secondary/55 px-3 py-2">
                {isRenderingPreview ? (
                  <span className="inline-flex items-center gap-1.5 font-mono text-[11px] font-medium text-muted-foreground">
                    <Loader2 className="size-3.5 animate-spin" />
                    Compiling Typst PDF pages…
                  </span>
                ) : step3OverflowPages > 0 ? (
                  <span className="inline-flex items-center gap-1.5 rounded-full border border-[var(--warning-border)] bg-[var(--warning-bg)] px-2.5 py-0.5 font-mono text-[11px] font-semibold text-[var(--warning-text)]">
                    <AlertTriangle className="size-3.5 shrink-0" />
                    {step3PageCount} pages (target: {pageTarget} — overflows by{" "}
                    {step3OverflowPages} page
                    {step3OverflowPages === 1 ? "" : "s"})
                  </span>
                ) : (
                  <span className="inline-flex items-center gap-1.5 rounded-full border border-[var(--success-border)] bg-[var(--success-bg)] px-2.5 py-0.5 font-mono text-[11px] font-semibold text-[var(--success-text)]">
                    <CheckCircle2 className="size-3.5 shrink-0" />
                    {step3PageCount} page{step3PageCount === 1 ? "" : "s"}{" "}
                    (target: {pageTarget})
                  </span>
                )}

                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="h-7 px-2 text-xs text-muted-foreground hover:text-foreground"
                  disabled={isRenderingPreview}
                  onClick={() =>
                    void renderPreviewForTemplate(selectedTemplateId || null)
                  }
                >
                  <RefreshCw
                    className={cn(
                      "size-3",
                      isRenderingPreview && "animate-spin"
                    )}
                  />
                  Re-render
                </Button>
              </div>
            </CardHeader>
            <CardContent>
              {isRenderingPreview ? (
                <div className="rounded-lg border border-border/80 bg-[var(--paper-elevated)]/65 p-4 sm:p-5">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="inline-flex items-center gap-1.5 rounded-full border border-border bg-card px-2.5 py-0.5 font-mono text-[10.5px] font-medium text-muted-foreground">
                      <Loader2 className="size-3 animate-spin" />
                      Rendering Typst sheets…
                    </span>
                  </div>
                  <div className="flex aspect-[210/297] max-h-[540px] w-full flex-col gap-4 rounded-sm border border-[var(--border-strong)] bg-[var(--paper-soft)] p-7 shadow-[0_10px_28px_rgba(48,47,44,0.10),0_2px_6px_rgba(48,47,44,0.05)]">
                    <div className="h-5 w-2/5 animate-pulse rounded bg-muted" />
                    <div className="h-3 w-3/5 animate-pulse rounded bg-muted/80" />
                    <Separator />
                    <div className="space-y-2.5">
                      <div className="h-3 w-full animate-pulse rounded bg-muted/75" />
                      <div className="h-3 w-11/12 animate-pulse rounded bg-muted/75" />
                      <div className="h-3 w-4/5 animate-pulse rounded bg-muted/75" />
                    </div>
                    <div className="mt-2 space-y-2.5">
                      <div className="h-3.5 w-1/3 animate-pulse rounded bg-muted" />
                      <div className="h-3 w-full animate-pulse rounded bg-muted/70" />
                      <div className="h-3 w-10/12 animate-pulse rounded bg-muted/70" />
                      <div className="h-3 w-11/12 animate-pulse rounded bg-muted/70" />
                    </div>
                  </div>
                </div>
              ) : previewPngs.length > 0 ? (
                <div className="flex flex-col gap-6 rounded-lg border border-border/80 bg-[var(--paper-elevated)]/65 p-4 sm:p-5">
                  {previewPngs.map((src, idx) => {
                    const pageNum = idx + 1;
                    const isOverflowSheet = pageNum > pageTarget;
                    return (
                      <figure key={idx} className="flex flex-col gap-2">
                        <figcaption className="flex items-center justify-between gap-2 px-0.5">
                          <span className="inline-flex items-center gap-1.5 rounded-full border border-border bg-card px-2.5 py-0.5 font-mono text-[11px] font-semibold text-foreground shadow-xs">
                            Page {pageNum} of {previewPngs.length}
                          </span>
                          {isOverflowSheet ? (
                            <span className="inline-flex items-center gap-1 rounded-full border border-[var(--warning-border)] bg-[var(--warning-bg)] px-2.5 py-0.5 font-mono text-[10.5px] font-semibold text-[var(--warning-text)]">
                              <AlertTriangle className="size-3 shrink-0" />
                              Exceeds {pageTarget}-page target
                            </span>
                          ) : (
                            <span className="font-mono text-[10.5px] text-muted-foreground">
                              Typst PDF sheet
                            </span>
                          )}
                        </figcaption>
                        <div
                          className={cn(
                            "overflow-hidden rounded-sm border bg-[var(--paper-soft)] shadow-[0_10px_28px_rgba(48,47,44,0.12),0_2px_6px_rgba(48,47,44,0.06)]",
                            isOverflowSheet
                              ? "border-[var(--warning-border)]"
                              : "border-[var(--border-strong)]"
                          )}
                        >
                          <img
                            src={src}
                            alt={`Rendered CV — Page ${pageNum} of ${previewPngs.length}`}
                            className="block h-auto w-full"
                          />
                        </div>
                      </figure>
                    );
                  })}
                </div>
              ) : (
                <div className="flex flex-col gap-3">
                  {previewError ? (
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-[var(--danger-border)] bg-[var(--danger-bg)] px-3.5 py-2.5 text-xs text-[var(--danger-text)]">
                      <div className="flex items-start gap-2">
                        <AlertTriangle className="mt-0.5 size-4 shrink-0" />
                        <span>Typst render failed: {previewError}</span>
                      </div>
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-7 px-2.5 text-xs"
                        onClick={() =>
                          void renderPreviewForTemplate(
                            selectedTemplateId || null
                          )
                        }
                      >
                        <RefreshCw className="size-3" />
                        Retry
                      </Button>
                    </div>
                  ) : (
                    <div className="flex items-center justify-between gap-2 rounded-md border border-border bg-secondary/60 px-3 py-2 text-xs text-muted-foreground">
                      <span>
                        Showing approximate HTML sheet (exact Typst PNG sheets
                        render in desktop mode).
                      </span>
                      <span className="shrink-0 font-mono text-[10.5px] font-semibold">
                        ~{approxStep2Pages}p
                      </span>
                    </div>
                  )}
                  <MiniCvPaper
                    vault={vault}
                    selection={selection}
                    template={activeTemplate}
                    showPageBreaks
                    onApproxPageCountChange={setApproxStep2Pages}
                  />
                </div>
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
                    variant={
                      effectiveWarnings.length === 0 ? "accent" : "secondary"
                    }
                  >
                    {effectiveWarnings.length === 0
                      ? "All clear"
                      : `${effectiveWarnings.length} notice${effectiveWarnings.length === 1 ? "" : "s"}`}
                  </Badge>
                </div>
              </CardHeader>
              <CardContent>
                {effectiveWarnings.length === 0 ? (
                  <div className="flex items-center gap-2.5 rounded-md border border-[var(--success-border)] bg-[var(--success-bg)] px-3.5 py-2.5 text-xs text-[var(--success-text)]">
                    <CheckCircle2 className="size-4 shrink-0" />
                    <span>
                      Verbatim bullets verified and layout fits target page count.
                    </span>
                  </div>
                ) : (
                  <div className="flex flex-col gap-2">
                    {effectiveWarnings.map((w, idx) => (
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
