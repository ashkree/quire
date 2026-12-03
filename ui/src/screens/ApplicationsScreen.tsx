import { useEffect, useMemo, useState } from "react";
import {
  ExternalLink,
  FileText,
  Globe,
  Loader2,
  PenLine,
  Plus,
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
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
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
  formatShortDate,
  isSafeHref,
  statusPillClasses,
} from "@/lib/cv-helpers";
import {
  VALID_APPLICATION_STATUSES,
  type Application,
  type ApplicationStatus,
  type Artifact,
} from "@/lib/types";
import { cn } from "@/lib/utils";
import type { CreateStep } from "@/screens/CreateScreen";

interface ApplicationsScreenProps {
  applications: Application[];
  onApplicationsRefresh: () => Promise<void>;
  onOpenInCreate: (applicationId: string, step: CreateStep) => void;
  onRecordActivity: (
    label: string,
    detail: string,
    target: "create" | "profile" | "applications" | "settings"
  ) => void;
}

export function ApplicationsScreen({
  applications,
  onApplicationsRefresh,
  onOpenInCreate,
  onRecordActivity,
}: ApplicationsScreenProps) {
  const [statusFilter, setStatusFilter] = useState<"all" | ApplicationStatus>(
    "all"
  );
  const [selectedId, setSelectedId] = useState<string>(
    () => applications[0]?.id ?? ""
  );
  const [artifacts, setArtifacts] = useState<Artifact[]>([]);
  const [isLoadingArtifacts, setIsLoadingArtifacts] = useState(false);

  // Add Application Dialog state
  const [dialogOpen, setDialogOpen] = useState(false);
  const [newCompany, setNewCompany] = useState("");
  const [newRole, setNewRole] = useState("");
  const [newUrl, setNewUrl] = useState("");
  const [newJd, setNewJd] = useState("");
  const [isFetchingUrl, setIsFetchingUrl] = useState(false);
  const [isCreating, setIsCreating] = useState(false);

  const filteredApps = useMemo(
    () =>
      statusFilter === "all"
        ? applications
        : applications.filter((a) => a.status === statusFilter),
    [applications, statusFilter]
  );

  const selectedApp = useMemo(
    () =>
      filteredApps.find((a) => a.id === selectedId) ??
      applications.find((a) => a.id === selectedId) ??
      filteredApps[0] ??
      null,
    [filteredApps, applications, selectedId]
  );

  useEffect(() => {
    if (!selectedApp && filteredApps.length > 0) {
      setSelectedId(filteredApps[0].id);
    }
  }, [selectedApp, filteredApps]);

  useEffect(() => {
    if (!selectedApp) {
      setArtifacts([]);
      return;
    }
    let cancelled = false;
    setIsLoadingArtifacts(true);
    api
      .listArtifacts(selectedApp.id)
      .then((list) => {
        if (!cancelled) {
          setArtifacts(list.slice().sort((a, b) => b.version - a.version));
        }
      })
      .catch(() => {
        if (!cancelled) setArtifacts([]);
      })
      .finally(() => {
        if (!cancelled) setIsLoadingArtifacts(false);
      });

    return () => {
      cancelled = true;
    };
  }, [selectedApp]);

  async function handleStatusChange(app: Application, next: ApplicationStatus) {
    try {
      await api.updateApplicationStatus(app.id, next);
      await onApplicationsRefresh();
      onRecordActivity(
        `Status -> ${next}`,
        `${app.company} — ${app.role}`,
        "applications"
      );
      toast.success(`Updated ${app.company} to ${next}`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to update status"
      );
    }
  }

  async function handleFetchDialogUrl() {
    const trimmed = newUrl.trim();
    if (!trimmed) {
      toast.error("Enter a posting URL first.");
      return;
    }
    setIsFetchingUrl(true);
    try {
      const extracted = await api.extractApplication(
        `Job posting URL: ${trimmed}`
      );
      if (extracted.company && !newCompany.trim()) {
        setNewCompany(extracted.company);
      }
      if (extracted.role && !newRole.trim()) {
        setNewRole(extracted.role);
      }
      if (extracted.jd_text) {
        setNewJd(extracted.jd_text);
      }
      toast.success("Fetched posting preview");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Could not fetch posting URL"
      );
    } finally {
      setIsFetchingUrl(false);
    }
  }

  async function handleCreateApplication() {
    if (!newCompany.trim() || !newRole.trim()) {
      toast.error("Company and Role are required.");
      return;
    }
    setIsCreating(true);
    try {
      const created = await api.createApplication({
        company: newCompany.trim(),
        role: newRole.trim(),
        source_url: newUrl.trim() || null,
        jd_text: newJd.trim() || `${newRole.trim()} at ${newCompany.trim()}`,
      });
      await onApplicationsRefresh();
      setSelectedId(created.id);
      setNewCompany("");
      setNewRole("");
      setNewUrl("");
      setNewJd("");
      setDialogOpen(false);
      onRecordActivity(
        "Added application",
        `${created.company} — ${created.role}`,
        "applications"
      );
      toast.success(`Added ${created.company} — ${created.role}`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to create application"
      );
    } finally {
      setIsCreating(false);
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-col gap-0.5">
          <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
            Applications
          </h1>
          <p className="text-[13px] text-muted-foreground">
            Track job applications, update statuses inline, and jump back into
            Create anytime.
          </p>
        </div>

        <Dialog open={dialogOpen} onOpenChange={setDialogOpen}>
          <DialogTrigger asChild>
            <Button size="sm">
              <Plus className="size-4" />
              Add Application
            </Button>
          </DialogTrigger>
          <DialogContent className="sm:max-w-[540px]">
            <DialogHeader>
              <DialogTitle>Add Application</DialogTitle>
              <DialogDescription>
                Paste a job description or fetch details from a posting URL.
              </DialogDescription>
            </DialogHeader>

            <div className="flex flex-col gap-3.5 py-2">
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="add-app-url">Posting URL (optional)</Label>
                <div className="flex items-center gap-2">
                  <Input
                    id="add-app-url"
                    type="url"
                    placeholder="https://company.com/careers/role"
                    value={newUrl}
                    onChange={(e) => setNewUrl(e.target.value)}
                  />
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={isFetchingUrl || !newUrl.trim()}
                    onClick={() => void handleFetchDialogUrl()}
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

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="add-app-company">Company</Label>
                  <Input
                    id="add-app-company"
                    placeholder="e.g. Oxide Computer"
                    value={newCompany}
                    onChange={(e) => setNewCompany(e.target.value)}
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="add-app-role">Role</Label>
                  <Input
                    id="add-app-role"
                    placeholder="e.g. Staff Systems Engineer"
                    value={newRole}
                    onChange={(e) => setNewRole(e.target.value)}
                  />
                </div>
              </div>

              <div className="flex flex-col gap-1.5">
                <Label htmlFor="add-app-jd">Job Description</Label>
                <Textarea
                  id="add-app-jd"
                  rows={5}
                  placeholder="Paste the job description or key notes…"
                  value={newJd}
                  onChange={(e) => setNewJd(e.target.value)}
                />
              </div>
            </div>

            <DialogFooter>
              <Button
                variant="outline"
                onClick={() => setDialogOpen(false)}
              >
                Cancel
              </Button>
              <Button
                disabled={isCreating || !newCompany.trim() || !newRole.trim()}
                onClick={() => void handleCreateApplication()}
              >
                {isCreating ? (
                  <Loader2 className="size-4 animate-spin" />
                ) : (
                  <Plus className="size-4" />
                )}
                Save Application
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </div>

      {/* Status Filter Pills */}
      <div className="flex flex-wrap items-center gap-1.5">
        {(["all", ...VALID_APPLICATION_STATUSES] as const).map((status) => {
          const active = statusFilter === status;
          const count =
            status === "all"
              ? applications.length
              : applications.filter((a) => a.status === status).length;
          return (
            <button
              key={status}
              type="button"
              onClick={() => setStatusFilter(status)}
              className={cn(
                "inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-medium capitalize transition-colors cursor-pointer",
                active
                  ? "border-primary bg-primary text-primary-foreground"
                  : "border-border bg-card text-foreground/80 hover:bg-secondary"
              )}
            >
              <span>{status}</span>
              <span
                className={cn(
                  "font-mono text-[10.5px]",
                  active ? "text-primary-foreground/80" : "text-muted-foreground"
                )}
              >
                {count}
              </span>
            </button>
          );
        })}
      </div>

      {/* 2-Pane Master-Detail Grid (~60% / 40%) */}
      <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,60%)_minmax(0,40%)] items-start">
        {/* Left Pane: Applications List */}
        <Card>
          <CardHeader>
            <CardTitle>
              Tracked Applications ({filteredApps.length})
            </CardTitle>
            <CardDescription>
              Select an application to inspect its job description and artifacts.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-2.5">
            {filteredApps.length === 0 ? (
              <p className="py-6 text-center text-xs text-muted-foreground">
                No applications match this filter.
              </p>
            ) : (
              filteredApps.map((app) => {
                const isSelected = app.id === selectedApp?.id;
                return (
                  <button
                    key={app.id}
                    type="button"
                    onClick={() => setSelectedId(app.id)}
                    className={cn(
                      "flex w-full items-start justify-between gap-4 rounded-md border px-4 py-3 text-left transition-colors cursor-pointer",
                      isSelected
                        ? "border-primary bg-secondary shadow-xs"
                        : "border-border bg-card hover:bg-secondary/60"
                    )}
                  >
                    <div className="min-w-0">
                      <p className="truncate font-serif text-[15px] font-semibold text-foreground">
                        {app.role}
                      </p>
                      <p className="mt-0.5 truncate text-xs text-muted-foreground">
                        {app.company} · Updated {formatShortDate(app.updated_at)}
                      </p>
                    </div>
                    <Badge
                      variant="outline"
                      className={cn("shrink-0", statusPillClasses(app.status))}
                    >
                      {app.status}
                    </Badge>
                  </button>
                );
              })
            )}
          </CardContent>
        </Card>

        {/* Right Sticky Supporting Pane: Selected Application Detail */}
        <Card className="lg:sticky lg:top-4">
          {selectedApp ? (
            <>
              <CardHeader>
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <CardTitle>{selectedApp.role}</CardTitle>
                    <CardDescription>{selectedApp.company}</CardDescription>
                  </div>
                </div>
              </CardHeader>
              <CardContent className="flex flex-col gap-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="flex items-center gap-2">
                    <Label
                      htmlFor="detail-status"
                      className="text-xs text-muted-foreground"
                    >
                      Status
                    </Label>
                    <Select
                      value={selectedApp.status}
                      onValueChange={(v) =>
                        void handleStatusChange(
                          selectedApp,
                          v as ApplicationStatus
                        )
                      }
                    >
                      <SelectTrigger
                        id="detail-status"
                        className="h-8 w-[140px] text-xs capitalize"
                      >
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {VALID_APPLICATION_STATUSES.map((st) => (
                          <SelectItem
                            key={st}
                            value={st}
                            className="capitalize"
                          >
                            {st}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>

                  {isSafeHref(selectedApp.source_url) && (
                    <a
                      href={selectedApp.source_url!}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="inline-flex items-center gap-1 font-mono text-[11px] text-[var(--accent-text)] hover:underline"
                    >
                      View Posting
                      <ExternalLink className="size-3" />
                    </a>
                  )}
                </div>

                <div>
                  <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                    Job Description Excerpt
                  </p>
                  <p className="mt-1.5 rounded-md border border-border bg-secondary/60 p-3 text-xs leading-relaxed text-foreground/90 whitespace-pre-wrap">
                    {selectedApp.jd_text || "No job description saved."}
                  </p>
                </div>

                <Separator />

                <div>
                  <div className="flex items-center justify-between">
                    <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                      Linked Artifacts ({artifacts.length})
                    </p>
                    {isLoadingArtifacts && (
                      <Loader2 className="size-3.5 animate-spin text-muted-foreground" />
                    )}
                  </div>
                  {artifacts.length === 0 ? (
                    <p className="mt-1.5 text-xs text-muted-foreground">
                      No CV artifacts generated for this application yet.
                    </p>
                  ) : (
                    <div className="mt-2 flex flex-col gap-2">
                      {artifacts.map((art) => (
                        <div
                          key={art.id}
                          className="flex items-center justify-between gap-2 rounded-md border border-border bg-secondary/60 px-3 py-2"
                        >
                          <div className="flex items-center gap-2 min-w-0">
                            <FileText className="size-3.5 shrink-0 text-muted-foreground" />
                            <div className="min-w-0">
                              <p className="truncate font-mono text-xs font-semibold text-foreground">
                                v{art.version} · {art.page_count}p ({art.state})
                              </p>
                              <p className="truncate text-[11px] text-muted-foreground">
                                {formatShortDate(art.created_at)} · by{" "}
                                {art.created_by}
                              </p>
                            </div>
                          </div>
                          <Button
                            variant="outline"
                            size="sm"
                            onClick={() => onOpenInCreate(selectedApp.id, 3)}
                          >
                            Review Draft
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </CardContent>
              <CardFooter className="flex flex-wrap justify-end gap-2 border-t border-border/70 pt-4">
                {artifacts.length > 0 && (
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => onOpenInCreate(selectedApp.id, 3)}
                  >
                    <FileText className="size-3.5" />
                    Review Draft
                  </Button>
                )}
                <Button
                  size="sm"
                  onClick={() => onOpenInCreate(selectedApp.id, 2)}
                >
                  <PenLine className="size-3.5" />
                  Open in Create
                </Button>
              </CardFooter>
            </>
          ) : (
            <CardContent className="py-10 text-center text-xs text-muted-foreground">
              Select an application on the left to inspect its details.
            </CardContent>
          )}
        </Card>
      </div>
    </div>
  );
}
