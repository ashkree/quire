import { useEffect, useState } from "react";
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  Check,
  CheckCircle2,
  Loader2,
  Sparkles,
  UserCheck,
} from "lucide-react";
import { toast } from "sonner";

import {
  RunnerSetupCards,
  getRunnerStateKind,
} from "@/components/RunnerSetupCards";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { api } from "@/lib/api";
import type {
  RunnerKind,
  RunnersStatus,
  VaultBundle,
} from "@/lib/types";
import { cn } from "@/lib/utils";

export const ONBOARDING_DISMISSED_KEY = "quire_onboarding_dismissed";

type WizardStep = 1 | 2 | 3;

const WIZARD_STEPS: ReadonlyArray<{ step: WizardStep; label: string }> = [
  { step: 1, label: "Connect Claude / agy" },
  { step: 2, label: "Seed Profile" },
  { step: 3, label: "Create First Application" },
];

interface OnboardingWizardProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  vault: VaultBundle | null;
  runner: RunnerKind;
  runnersStatus: RunnersStatus | null;
  isCheckingRunners: boolean;
  installingMcpRunner: RunnerKind | null;
  onSelectRunner: (runner: RunnerKind) => Promise<void>;
  onRecheckRunners: () => Promise<void>;
  onInstallMcp: (runner: RunnerKind) => Promise<void>;
  onVaultRefresh: () => Promise<void>;
  onStartFirstApplication: () => void;
  onRecordActivity: (
    label: string,
    detail: string,
    target: "create" | "profile" | "applications" | "settings"
  ) => void;
}

export function OnboardingWizard({
  open,
  onOpenChange,
  vault,
  runner,
  runnersStatus,
  isCheckingRunners,
  installingMcpRunner,
  onSelectRunner,
  onRecheckRunners,
  onInstallMcp,
  onVaultRefresh,
  onStartFirstApplication,
  onRecordActivity,
}: OnboardingWizardProps) {
  const [step, setStep] = useState<WizardStep>(1);
  const [seedMode, setSeedMode] = useState<"autofill" | "quick">("autofill");

  // Step 2: Auto-Fill
  const [resumeText, setResumeText] = useState("");
  const [isAutofilling, setIsAutofilling] = useState(false);

  // Step 2: Quick Profile
  const [fullName, setFullName] = useState(vault?.profile?.full_name ?? "");
  const [email, setEmail] = useState(vault?.profile?.email ?? "");
  const [headline, setHeadline] = useState(vault?.profile?.headline ?? "");
  const [isSavingProfile, setIsSavingProfile] = useState(false);

  useEffect(() => {
    if (open) {
      setStep(1);
    }
  }, [open]);

  useEffect(() => {
    if (!vault?.profile) return;
    setFullName((prev) => prev || vault.profile?.full_name || "");
    setEmail((prev) => prev || vault.profile?.email || "");
    setHeadline((prev) => prev || vault.profile?.headline || "");
  }, [vault]);

  function markDismissedAndClose() {
    try {
      localStorage.setItem(ONBOARDING_DISMISSED_KEY, "1");
    } catch {
      // Ignore storage errors in restricted environments
    }
    onOpenChange(false);
  }

  function handleDialogOpenChange(nextOpen: boolean) {
    if (!nextOpen) {
      markDismissedAndClose();
    } else {
      onOpenChange(true);
    }
  }

  async function handleAutofill() {
    const trimmed = resumeText.trim();
    if (!trimmed) {
      toast.warning("Paste your resume or bio text first");
      return;
    }
    setIsAutofilling(true);
    try {
      const summary = await api.autofillProfile(trimmed);
      await onVaultRefresh();
      onRecordActivity(
        "Auto-filled profile",
        `${summary.entries_count} entries, ${summary.highlights_count} highlights`,
        "profile"
      );
      toast.success(
        `Profile seeded: ${summary.entries_count} entries, ${summary.highlights_count} highlights`
      );
      setStep(3);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Auto-fill failed"
      );
    } finally {
      setIsAutofilling(false);
    }
  }

  async function handleSaveQuickProfile() {
    if (!fullName.trim() || !email.trim()) {
      toast.warning("Enter both your full name and email");
      return;
    }
    setIsSavingProfile(true);
    try {
      await api.saveProfile({
        full_name: fullName.trim(),
        email: email.trim(),
        phone: vault?.profile?.phone ?? null,
        location: vault?.profile?.location ?? null,
        headline: headline.trim() || null,
      });
      await onVaultRefresh();
      onRecordActivity("Updated profile", fullName.trim(), "profile");
      toast.success("Profile saved");
      setStep(3);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to save profile"
      );
    } finally {
      setIsSavingProfile(false);
    }
  }

  function handleFinishAndCreate() {
    markDismissedAndClose();
    onStartFirstApplication();
  }

  const activeHealth = runnersStatus?.[runner];
  const activeRunnerState = getRunnerStateKind(activeHealth);
  const runnerReady =
    activeRunnerState === "ready" || activeRunnerState === "rate_limited";
  const hasProfile = Boolean(vault?.profile?.full_name.trim());
  const activeEntriesCount =
    vault?.entries.filter((e) => !e.archived_at).length ?? 0;

  return (
    <Dialog open={open} onOpenChange={handleDialogOpenChange}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-[760px]">
        <DialogHeader>
          <DialogTitle className="text-[21px] tracking-[-0.015em]">
            Welcome to Quire
          </DialogTitle>
          <DialogDescription>
            Three quick steps to connect a local AI runner, seed your career
            vault, and tailor your first CV kit.
          </DialogDescription>
        </DialogHeader>

        {/* Minimalist Segmented-Underline Stepper (matching CreateScreen) */}
        <div className="flex flex-col gap-2 pt-1">
          <div className="flex items-center justify-between">
            <span className="font-mono text-[10.5px] font-semibold uppercase tracking-[0.12em] text-muted-foreground">
              STEP {step} OF 3
            </span>
          </div>
          <div className="grid grid-cols-3 gap-4">
            {WIZARD_STEPS.map((item) => {
              const isActive = step === item.step;
              const isCompleted = step > item.step;
              return (
                <button
                  key={item.step}
                  type="button"
                  onClick={() => setStep(item.step)}
                  className="group flex cursor-pointer flex-col gap-2 text-left outline-none"
                >
                  <span
                    className={cn(
                      "text-[12.5px] font-semibold transition-colors",
                      isActive
                        ? "text-foreground"
                        : isCompleted
                          ? "text-foreground/75 group-hover:text-foreground"
                          : "text-muted-foreground group-hover:text-foreground/80"
                    )}
                  >
                    {item.label}
                  </span>
                  <span
                    className={cn(
                      "h-[2.5px] w-full rounded-full transition-colors",
                      isActive
                        ? "bg-primary"
                        : isCompleted
                          ? "bg-[var(--accent)]"
                          : "bg-border"
                    )}
                  />
                </button>
              );
            })}
          </div>
        </div>

        {/* Step 1: Connect an AI Runner */}
        {step === 1 && (
          <div className="flex flex-col gap-4 py-1">
            <p className="text-[13px] text-muted-foreground">
              Quire uses your locally installed{" "}
              <strong className="text-foreground">Claude Code</strong> or{" "}
              <strong className="text-foreground">Antigravity (agy)</strong>{" "}
              CLI to pick verbatim highlights from your vault. Choose your
              active driver below, or skip if you plan to install one later.
            </p>
            <RunnerSetupCards
              runnersStatus={runnersStatus}
              activeRunner={runner}
              isChecking={isCheckingRunners}
              installingRunner={installingMcpRunner}
              onRecheck={onRecheckRunners}
              onInstallMcp={onInstallMcp}
              onSelectRunner={onSelectRunner}
              compact
            />
          </div>
        )}

        {/* Step 2: Seed Your Profile */}
        {step === 2 && (
          <div className="flex flex-col gap-4 py-1">
            <p className="text-[13px] text-muted-foreground">
              Seed your local SQLite career vault so Quire can tailor CVs and
              outreach emails from your real experience.
            </p>

            <Tabs
              value={seedMode}
              onValueChange={(v) => setSeedMode(v as "autofill" | "quick")}
            >
              <TabsList>
                <TabsTrigger value="autofill">
                  <Sparkles className="size-3.5" />
                  Auto-Fill from Resume
                </TabsTrigger>
                <TabsTrigger value="quick">
                  <UserCheck className="size-3.5" />
                  Quick Profile
                </TabsTrigger>
              </TabsList>

              <TabsContent value="autofill" className="mt-3 flex flex-col gap-3">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="onboard-resume">
                    Paste your existing CV, resume, or LinkedIn summary
                  </Label>
                  <Textarea
                    id="onboard-resume"
                    rows={7}
                    placeholder="Paste plain text or Markdown resume here — your active runner will extract roles, bullets, skills, and contact info into your vault..."
                    value={resumeText}
                    onChange={(e) => setResumeText(e.target.value)}
                  />
                </div>
                <div className="flex items-center justify-between gap-3">
                  <span className="text-[11.5px] text-muted-foreground">
                    Uses{" "}
                    <code className="font-mono text-foreground">
                      {runner === "claude" ? "Claude Code" : "agy"}
                    </code>{" "}
                    locally. You can edit every entry in Profile afterward.
                  </span>
                  <Button
                    type="button"
                    disabled={isAutofilling || !resumeText.trim()}
                    onClick={() => void handleAutofill()}
                  >
                    {isAutofilling ? (
                      <Loader2 className="size-4 animate-spin" />
                    ) : (
                      <Sparkles className="size-4" />
                    )}
                    Auto-Fill Vault
                  </Button>
                </div>
              </TabsContent>

              <TabsContent value="quick" className="mt-3 flex flex-col gap-3.5">
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="onboard-name">Full Name</Label>
                    <Input
                      id="onboard-name"
                      placeholder="Clara Vance"
                      value={fullName}
                      onChange={(e) => setFullName(e.target.value)}
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="onboard-email">Email</Label>
                    <Input
                      id="onboard-email"
                      type="email"
                      placeholder="clara@example.com"
                      value={email}
                      onChange={(e) => setEmail(e.target.value)}
                    />
                  </div>
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="onboard-headline">Headline (optional)</Label>
                  <Input
                    id="onboard-headline"
                    placeholder="Staff Systems Engineer — Rust & Distributed Storage"
                    value={headline}
                    onChange={(e) => setHeadline(e.target.value)}
                  />
                </div>
                <div className="flex justify-end">
                  <Button
                    type="button"
                    disabled={
                      isSavingProfile || !fullName.trim() || !email.trim()
                    }
                    onClick={() => void handleSaveQuickProfile()}
                  >
                    {isSavingProfile ? (
                      <Loader2 className="size-4 animate-spin" />
                    ) : (
                      <Check className="size-4" />
                    )}
                    Save Profile
                  </Button>
                </div>
              </TabsContent>
            </Tabs>
          </div>
        )}

        {/* Step 3: Create Your First Application Kit */}
        {step === 3 && (
          <div className="flex flex-col gap-4 py-1">
            <p className="text-[13px] text-muted-foreground">
              You&apos;re ready to create your first tailored CV and outreach
              email. Here&apos;s what Quire sees in your workspace:
            </p>

            <div className="flex flex-col gap-2.5">
              {/* Runner checklist item */}
              <div
                className={cn(
                  "flex items-start gap-3 rounded-lg border px-4 py-3 text-xs",
                  runnerReady
                    ? "border-[var(--success-border)] bg-[var(--success-bg)] text-[var(--success-text)]"
                    : "border-[var(--warning-border)] bg-[var(--warning-bg)] text-[var(--warning-text)]"
                )}
              >
                {runnerReady ? (
                  <CheckCircle2 className="mt-0.5 size-4 shrink-0" />
                ) : (
                  <AlertTriangle className="mt-0.5 size-4 shrink-0" />
                )}
                <div className="flex flex-col gap-0.5">
                  <span className="font-semibold">
                    AI Runner:{" "}
                    {runner === "claude" ? "Claude Code" : "Antigravity (agy)"}
                  </span>
                  <span className="opacity-90">
                    {activeRunnerState === "ready"
                      ? `Detected ${activeHealth?.version ?? "CLI"} — ready to draft.`
                      : activeRunnerState === "rate_limited"
                        ? "Detected, currently rate-limited. You can still build kits manually or switch runners on the left rail."
                        : "Not detected yet — you can still build kits manually and configure a runner anytime in Settings."}
                  </span>
                </div>
              </div>

              {/* Profile checklist item */}
              <div
                className={cn(
                  "flex items-start gap-3 rounded-lg border px-4 py-3 text-xs",
                  hasProfile
                    ? "border-[var(--success-border)] bg-[var(--success-bg)] text-[var(--success-text)]"
                    : "border-[var(--warning-border)] bg-[var(--warning-bg)] text-[var(--warning-text)]"
                )}
              >
                {hasProfile ? (
                  <CheckCircle2 className="mt-0.5 size-4 shrink-0" />
                ) : (
                  <AlertTriangle className="mt-0.5 size-4 shrink-0" />
                )}
                <div className="flex flex-col gap-0.5">
                  <span className="font-semibold">
                    Career Vault:{" "}
                    {hasProfile
                      ? vault?.profile?.full_name
                      : "Not seeded yet"}
                  </span>
                  <span className="opacity-90">
                    {hasProfile
                      ? `${activeEntriesCount} active ${activeEntriesCount === 1 ? "entry" : "entries"} in your local vault.`
                      : "You can add your profile and highlights anytime from the Profile tab."}
                  </span>
                </div>
              </div>
            </div>
          </div>
        )}

        <DialogFooter className="flex flex-row items-center justify-between gap-2 border-t border-border/70 pt-4 sm:justify-between">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={markDismissedAndClose}
          >
            Skip for now
          </Button>

          <div className="flex items-center gap-2">
            {step > 1 && (
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setStep((s) => (s - 1) as WizardStep)}
              >
                <ArrowLeft className="size-3.5" />
                Back
              </Button>
            )}

            {step < 3 ? (
              <Button
                type="button"
                size="sm"
                onClick={() => setStep((s) => (s + 1) as WizardStep)}
              >
                Next
                <ArrowRight className="size-3.5" />
              </Button>
            ) : (
              <Button type="button" size="sm" onClick={handleFinishAndCreate}>
                Start First Application
                <ArrowRight className="size-3.5" />
              </Button>
            )}
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
