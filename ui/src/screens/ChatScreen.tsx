import { useRef, useState } from "react";
import {
  ArrowUpRight,
  FileText,
  Loader2,
  MessageSquarePlus,
  Paperclip,
  Send,
  Sparkles,
  Square,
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
import { ScrollArea } from "@/components/ui/scroll-area";
import { Separator } from "@/components/ui/separator";
import { Textarea } from "@/components/ui/textarea";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { api } from "@/lib/api";
import type { ActivityEvent } from "@/lib/cv-helpers";
import type {
  Application,
  ChatMessage,
  RunnerKind,
  VaultBundle,
} from "@/lib/types";
import { cn } from "@/lib/utils";

interface ChatScreenProps {
  vault: VaultBundle | null;
  applications: Application[];
  runner: RunnerKind;
  recentChanges: ActivityEvent[];
  onNavigate: (tab: "create" | "profile" | "applications" | "settings") => void;
  onRefreshAll: () => Promise<void>;
  onRecordActivity: (
    label: string,
    detail: string,
    target: "create" | "profile" | "applications" | "settings"
  ) => void;
}

interface AttachedFile {
  id: string;
  name: string;
  content: string;
  charCount: number;
  truncated: boolean;
}

interface DisplayChatAttachment {
  id: string;
  name: string;
  charCount: number;
  truncated: boolean;
}

interface DisplayChatMessage {
  role: ChatMessage["role"];
  displayContent: string;
  apiContent: string;
  timestamp: string;
  attachments?: DisplayChatAttachment[];
}

const ACCEPTED_EXTENSIONS = [".pdf", ".txt", ".md", ".toml", ".json", ".csv"] as const;
const ACCEPTED_FILE_INPUT = ACCEPTED_EXTENSIONS.join(",");
const MAX_ATTACHMENTS = 3;
const MAX_TOTAL_ATTACHMENT_CHARS = 50_000;
const MAX_PDF_FILE_BYTES = 15 * 1024 * 1024;
const MAX_TEXT_FILE_BYTES = 2 * 1024 * 1024;
const DEFAULT_ATTACHMENT_PROMPT =
  "Please review the attached file(s) and help update my career profile or applications.";
const TRUNCATION_NOTICE = "\n\n[Truncated to fit 50,000 character attachment limit]";

function getFileExtension(filename: string): string {
  const dot = filename.lastIndexOf(".");
  return dot >= 0 ? filename.slice(dot).toLowerCase() : "";
}

function formatCharCount(count: number): string {
  if (count >= 1000) {
    return `${(count / 1000).toFixed(1)}k chars`;
  }
  return `${count} chars`;
}

function formatOutgoingMessage(
  prompt: string,
  attachments: AttachedFile[]
): string {
  if (attachments.length === 0) {
    return prompt;
  }
  const blocks = attachments.map((file) => {
    const safeName = file.name.replace(/"/g, "'");
    return `<attached_file name="${safeName}">\n${file.content}\n</attached_file>`;
  });
  return `${prompt}\n\n${blocks.join("\n\n")}`;
}

const STARTER_PROMPTS = [
  "Summarize my strongest Rust & storage highlights for Oxide Computer.",
  "Which vault entries are missing measurable impact numbers?",
  "Draft a concise cold outreach note for a Principal Storage Engineer role.",
  "List my active applications and suggest what to follow up on next.",
];

export function ChatScreen({
  vault,
  applications,
  runner,
  recentChanges,
  onNavigate,
  onRefreshAll,
  onRecordActivity,
}: ChatScreenProps) {
  const [messages, setMessages] = useState<DisplayChatMessage[]>([]);
  const [draft, setDraft] = useState("");
  const [attachments, setAttachments] = useState<AttachedFile[]>([]);
  const [isReadingFiles, setIsReadingFiles] = useState(false);
  const [isDragOver, setIsDragOver] = useState(false);
  const [isThinking, setIsThinking] = useState(false);
  const activeRequestId = useRef(0);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const dragDepthRef = useRef(0);

  const runnerLabel = runner === "claude" ? "Claude" : "agy";

  async function handleFilesSelected(files: File[]) {
    if (files.length === 0 || isThinking) return;

    const remainingSlots = MAX_ATTACHMENTS - attachments.length;
    if (remainingSlots <= 0) {
      toast.error(`You can attach up to ${MAX_ATTACHMENTS} files per message.`);
      return;
    }

    const toProcess = files.slice(0, remainingSlots);
    if (files.length > remainingSlots) {
      toast.warning(
        `Only the first ${remainingSlots} file${remainingSlots === 1 ? "" : "s"} were added (max ${MAX_ATTACHMENTS} per message).`
      );
    }

    let usedChars = attachments.reduce((sum, a) => sum + a.charCount, 0);
    const added: AttachedFile[] = [];

    setIsReadingFiles(true);
    try {
      for (const file of toProcess) {
        const ext = getFileExtension(file.name);
        if (
          !ACCEPTED_EXTENSIONS.includes(
            ext as (typeof ACCEPTED_EXTENSIONS)[number]
          )
        ) {
          toast.error(
            `Unsupported file "${file.name}". Allowed: ${ACCEPTED_EXTENSIONS.join(", ")}`
          );
          continue;
        }

        const remainingChars = MAX_TOTAL_ATTACHMENT_CHARS - usedChars;
        if (remainingChars <= 0) {
          toast.error(
            `Attachment limit reached (${MAX_TOTAL_ATTACHMENT_CHARS.toLocaleString()} chars max). Remove a file to attach "${file.name}".`
          );
          break;
        }

        const maxBytes = ext === ".pdf" ? MAX_PDF_FILE_BYTES : MAX_TEXT_FILE_BYTES;
        if (file.size > maxBytes) {
          const limitMb = Math.round(maxBytes / (1024 * 1024));
          toast.error(
            `"${file.name}" exceeds the ${limitMb} MB size limit.`
          );
          continue;
        }

        try {
          let extractedText = "";
          if (ext === ".pdf") {
            const buf = await file.arrayBuffer();
            const bytes = Array.from(new Uint8Array(buf));
            extractedText = await api.extractPdfText(bytes);
          } else {
            extractedText = await file.text();
          }

          const trimmed = extractedText.trim();
          if (!trimmed) {
            toast.error(`"${file.name}" appears to have no readable text.`);
            continue;
          }

          let finalContent = trimmed;
          let truncated = false;
          if (finalContent.length > remainingChars) {
            const sliceLen = Math.max(
              0,
              remainingChars - TRUNCATION_NOTICE.length
            );
            finalContent =
              sliceLen > 0
                ? `${finalContent.slice(0, sliceLen)}${TRUNCATION_NOTICE}`
                : finalContent.slice(0, remainingChars);
            truncated = true;
            toast.warning(
              `"${file.name}" was trimmed to stay within the 50k character limit.`
            );
          }

          const charCount = finalContent.length;
          usedChars += charCount;
          added.push({
            id: `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`,
            name: file.name,
            content: finalContent,
            charCount,
            truncated,
          });
        } catch (err) {
          toast.error(
            err instanceof Error
              ? `Could not read "${file.name}": ${err.message}`
              : `Could not read "${file.name}".`
          );
        }
      }

      if (added.length > 0) {
        setAttachments((prev) => [...prev, ...added].slice(0, MAX_ATTACHMENTS));
      }
    } finally {
      setIsReadingFiles(false);
    }
  }

  function handleRemoveAttachment(id: string) {
    setAttachments((prev) => prev.filter((item) => item.id !== id));
  }

  function handleDragEnter(e: React.DragEvent<HTMLDivElement>) {
    e.preventDefault();
    e.stopPropagation();
    dragDepthRef.current += 1;
    if (e.dataTransfer.types.includes("Files")) {
      setIsDragOver(true);
    }
  }

  function handleDragOver(e: React.DragEvent<HTMLDivElement>) {
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer.types.includes("Files")) {
      e.dataTransfer.dropEffect = "copy";
      if (!isDragOver) setIsDragOver(true);
    }
  }

  function handleDragLeave(e: React.DragEvent<HTMLDivElement>) {
    e.preventDefault();
    e.stopPropagation();
    dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
    if (dragDepthRef.current === 0) {
      setIsDragOver(false);
    }
  }

  function handleDrop(e: React.DragEvent<HTMLDivElement>) {
    e.preventDefault();
    e.stopPropagation();
    dragDepthRef.current = 0;
    setIsDragOver(false);
    const droppedFiles = Array.from(e.dataTransfer.files ?? []);
    if (droppedFiles.length > 0) {
      void handleFilesSelected(droppedFiles);
    }
  }

  async function handleSend(promptOverride?: string) {
    if (isThinking || isReadingFiles) return;

    const stagedAttachments = promptOverride ? [] : attachments;
    const rawText = (promptOverride ?? draft).trim();
    if (!rawText && stagedAttachments.length === 0) return;

    const displayPrompt = rawText || DEFAULT_ATTACHMENT_PROMPT;
    const outgoingPrompt = formatOutgoingMessage(
      displayPrompt,
      stagedAttachments
    );
    const historyForApi: ChatMessage[] = messages.map((m) => ({
      role: m.role,
      content: m.apiContent,
      timestamp: m.timestamp,
    }));

    const userMsg: DisplayChatMessage = {
      role: "user",
      displayContent: displayPrompt,
      apiContent: outgoingPrompt,
      timestamp: new Date().toISOString(),
      attachments:
        stagedAttachments.length > 0
          ? stagedAttachments.map(({ id, name, charCount, truncated }) => ({
              id,
              name,
              charCount,
              truncated,
            }))
          : undefined,
    };

    setMessages((prev) => [...prev, userMsg]);
    if (!promptOverride) {
      setDraft("");
      setAttachments([]);
    }
    setIsThinking(true);

    const requestId = ++activeRequestId.current;
    try {
      const response = await api.runChatTurn(historyForApi, outgoingPrompt);
      if (activeRequestId.current !== requestId) {
        return; // Cancelled by user
      }
      const assistantMsg: DisplayChatMessage = {
        role: "assistant",
        displayContent: response.reply,
        apiContent: response.reply,
        timestamp: new Date().toISOString(),
      };
      setMessages((prev) => [...prev, assistantMsg]);
      await onRefreshAll();
      onRecordActivity(
        `Chat turn (${response.runner_name})`,
        displayPrompt.slice(0, 56),
        "profile"
      );
    } catch (err) {
      if (activeRequestId.current !== requestId) return;
      toast.error(
        err instanceof Error ? err.message : "Assistant request failed"
      );
    } finally {
      if (activeRequestId.current === requestId) {
        setIsThinking(false);
      }
    }
  }

  function handleCancel() {
    activeRequestId.current += 1;
    setIsThinking(false);
    void api.cancelRun("chat").catch(() => {
      // Ignore if backend run already completed
    });
    toast.info("Cancelled pending assistant turn");
  }

  function handleNewChat() {
    if (isThinking) {
      void api.cancelRun("chat").catch(() => {
        // Ignore if backend run already completed
      });
    }
    activeRequestId.current += 1;
    setIsThinking(false);
    setMessages([]);
    setDraft("");
    setAttachments([]);
    if (fileInputRef.current) {
      fileInputRef.current.value = "";
    }
    toast.success("Started a new chat session");
  }

  const activeEntriesCount = (vault?.entries ?? []).filter(
    (e) => !e.archived_at
  ).length;
  const activeHighlightsCount = (vault?.highlights ?? []).filter(
    (h) => !h.archived_at
  ).length;
  const canSend =
    !isThinking && !isReadingFiles && (Boolean(draft.trim()) || attachments.length > 0);

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-col gap-0.5">
          <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
            Chat
          </h1>
          <p className="text-[13px] text-muted-foreground">
            Conversational career assistant with Quire MCP vault tools attached.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <Badge variant="accent">
            <Sparkles className="size-3" />
            Driver: {runnerLabel}
          </Badge>
          <Button variant="outline" size="sm" onClick={handleNewChat}>
            <MessageSquarePlus className="size-3.5" />
            New Chat
          </Button>
        </div>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,64%)_minmax(0,36%)] items-start">
        {/* Left Pane: Multi-turn Chat Thread + Composer */}
        <Card
          className={cn(
            "flex flex-col transition-colors",
            isDragOver &&
              "border-[var(--accent)] bg-[var(--accent-soft)]/25 ring-2 ring-ring/45"
          )}
          onDragEnter={handleDragEnter}
          onDragOver={handleDragOver}
          onDragLeave={handleDragLeave}
          onDrop={handleDrop}
        >
          <CardHeader className="border-b border-border/70 pb-4">
            <div className="flex items-center justify-between gap-2">
              <div>
                <CardTitle>Assistant Thread</CardTitle>
                <CardDescription>
                  Ask questions, attach a resume or job posting, or draft
                  outreach angles.
                </CardDescription>
              </div>
              <Badge variant="secondary">
                {messages.length} message{messages.length === 1 ? "" : "s"}
              </Badge>
            </div>
          </CardHeader>

          <CardContent className="pt-4">
            <ScrollArea className="h-[440px] pr-3">
              {messages.length === 0 ? (
                <div className="flex h-full min-h-[380px] flex-col items-center justify-center gap-4 text-center">
                  <div className="max-w-md space-y-1">
                    <p className="font-serif text-lg font-semibold text-foreground">
                      What should we work on?
                    </p>
                    <p className="text-xs text-muted-foreground">
                      Start from a prompt below, drop a resume or job posting
                      here, or ask {runnerLabel} anything about your career
                      vault.
                    </p>
                  </div>
                  <div className="grid w-full max-w-xl grid-cols-1 gap-2 sm:grid-cols-2">
                    {STARTER_PROMPTS.map((prompt) => (
                      <button
                        key={prompt}
                        type="button"
                        onClick={() => void handleSend(prompt)}
                        className="rounded-md border border-border bg-secondary/70 p-3 text-left text-xs text-foreground/85 transition-colors hover:border-[var(--accent-border)] hover:bg-secondary cursor-pointer"
                      >
                        {prompt}
                      </button>
                    ))}
                  </div>
                </div>
              ) : (
                <div className="flex flex-col gap-3.5">
                  {messages.map((msg, idx) => {
                    const isUser = msg.role === "user";
                    return (
                      <div
                        key={`${msg.timestamp}-${idx}`}
                        className={cn(
                          "flex flex-col gap-1",
                          isUser ? "items-end" : "items-start"
                        )}
                      >
                        <span className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
                          {isUser ? "You" : runnerLabel}
                        </span>
                        <div
                          className={cn(
                            "max-w-[85%] rounded-lg px-4 py-3 text-xs leading-relaxed whitespace-pre-wrap",
                            isUser
                              ? "bg-primary text-primary-foreground"
                              : "border border-border bg-secondary/80 text-foreground"
                          )}
                        >
                          {msg.attachments && msg.attachments.length > 0 && (
                            <div className="mb-2 flex flex-wrap gap-1.5">
                              {msg.attachments.map((file) => (
                                <span
                                  key={file.id}
                                  className={cn(
                                    "inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 font-mono text-[10.5px]",
                                    isUser
                                      ? "border-primary-foreground/25 bg-primary-foreground/10 text-primary-foreground"
                                      : "border-border bg-card text-foreground"
                                  )}
                                >
                                  <FileText className="size-3 shrink-0" />
                                  <span className="max-w-[160px] truncate">
                                    {file.name}
                                  </span>
                                  <span className="opacity-75">
                                    · {formatCharCount(file.charCount)}
                                  </span>
                                </span>
                              ))}
                            </div>
                          )}
                          {msg.displayContent}
                        </div>
                      </div>
                    );
                  })}

                  {isThinking && (
                    <div className="flex flex-col items-start gap-1">
                      <span className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
                        {runnerLabel}
                      </span>
                      <div className="inline-flex items-center gap-2 rounded-lg border border-[var(--accent-border)] bg-[var(--accent-soft)]/50 px-4 py-2.5 text-xs text-[var(--accent-text)]">
                        <Loader2 className="size-3.5 animate-spin" />
                        Thinking…
                      </div>
                    </div>
                  )}
                </div>
              )}
            </ScrollArea>
          </CardContent>

          <CardFooter className="flex flex-col gap-2.5 border-t border-border/70 pt-4">
            <input
              ref={fileInputRef}
              type="file"
              multiple
              accept={ACCEPTED_FILE_INPUT}
              className="hidden"
              onChange={(e) => {
                const picked = Array.from(e.target.files ?? []);
                e.target.value = "";
                if (picked.length > 0) {
                  void handleFilesSelected(picked);
                }
              }}
            />

            {isDragOver && (
              <div className="flex w-full items-center justify-center gap-2 rounded-md border border-dashed border-[var(--accent)] bg-[var(--accent-soft)]/45 px-3 py-2 text-xs font-medium text-[var(--accent-text)]">
                <Paperclip className="size-3.5" />
                Drop `.pdf`, `.txt`, `.md`, `.toml`, `.json`, or `.csv` files to
                attach
              </div>
            )}

            {attachments.length > 0 && (
              <div className="flex w-full flex-wrap items-center gap-1.5">
                {attachments.map((file) => (
                  <div
                    key={file.id}
                    className="inline-flex items-center gap-1.5 rounded-full border border-[var(--accent-border)] bg-[var(--accent-soft)]/40 py-1 pl-2.5 pr-1.5 text-xs text-foreground"
                  >
                    <FileText className="size-3.5 shrink-0 text-[var(--accent-text)]" />
                    <span
                      className="max-w-[180px] truncate font-medium"
                      title={file.name}
                    >
                      {file.name}
                    </span>
                    <span className="font-mono text-[10.5px] text-muted-foreground">
                      {formatCharCount(file.charCount)}
                    </span>
                    <button
                      type="button"
                      aria-label={`Remove ${file.name}`}
                      onClick={() => handleRemoveAttachment(file.id)}
                      className="inline-flex size-4 items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground cursor-pointer"
                    >
                      <X className="size-3" />
                    </button>
                  </div>
                ))}
              </div>
            )}

            <Textarea
              rows={3}
              placeholder={`Message ${runnerLabel} or attach a resume / JD… (Cmd/Ctrl + Enter to send)`}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                  e.preventDefault();
                  void handleSend();
                }
              }}
            />
            <div className="flex w-full items-center justify-between gap-2">
              <div className="flex items-center gap-2 min-w-0">
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button
                      type="button"
                      variant="outline"
                      size="icon"
                      className="size-8 shrink-0"
                      aria-label="Attach file"
                      disabled={
                        isThinking ||
                        isReadingFiles ||
                        attachments.length >= MAX_ATTACHMENTS
                      }
                      onClick={() => fileInputRef.current?.click()}
                    >
                      {isReadingFiles ? (
                        <Loader2 className="size-3.5 animate-spin" />
                      ) : (
                        <Paperclip className="size-3.5" />
                      )}
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>
                    Attach file (.pdf, .txt, .md, .toml, .json, .csv · max{" "}
                    {MAX_ATTACHMENTS})
                  </TooltipContent>
                </Tooltip>
                <span className="truncate font-mono text-[11px] text-muted-foreground">
                  MCP vault tools active · local-only session
                </span>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                {isThinking ? (
                  <Button
                    type="button"
                    variant="destructive"
                    size="sm"
                    onClick={handleCancel}
                  >
                    <Square className="size-3.5" />
                    Cancel
                  </Button>
                ) : (
                  <Button
                    type="button"
                    size="sm"
                    disabled={!canSend}
                    onClick={() => void handleSend()}
                  >
                    <Send className="size-3.5" />
                    Send
                  </Button>
                )}
              </div>
            </div>
          </CardFooter>
        </Card>

        {/* Right Sticky Supporting Pane: Live Context & Recent MCP Changes */}
        <Card className="lg:sticky lg:top-4">
          <CardHeader>
            <CardTitle>Live Context &amp; Recent Changes</CardTitle>
            <CardDescription>
              Vault snapshot visible to the assistant during this session.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-4">
            <div className="grid grid-cols-2 gap-2.5">
              <div className="rounded-md border border-border bg-secondary/70 p-3">
                <p className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
                  Profile
                </p>
                <p className="mt-1 font-serif text-base font-semibold text-foreground">
                  {activeEntriesCount} entries
                </p>
                <p className="text-[11px] text-muted-foreground">
                  {activeHighlightsCount} highlights · {vault?.skills.length ?? 0}{" "}
                  skills
                </p>
              </div>
              <div className="rounded-md border border-border bg-secondary/70 p-3">
                <p className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
                  Applications
                </p>
                <p className="mt-1 font-serif text-base font-semibold text-foreground">
                  {applications.length} tracked
                </p>
                <p className="text-[11px] text-muted-foreground">
                  {applications.filter((a) => a.status === "interview").length}{" "}
                  interviewing
                </p>
              </div>
            </div>

            <div className="flex flex-wrap gap-1.5">
              <Button
                variant="outline"
                size="sm"
                onClick={() => onNavigate("profile")}
              >
                Open Profile
                <ArrowUpRight className="size-3" />
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={() => onNavigate("applications")}
              >
                Applications
                <ArrowUpRight className="size-3" />
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={() => onNavigate("create")}
              >
                Create Kit
                <ArrowUpRight className="size-3" />
              </Button>
            </div>

            <Separator />

            <div className="flex flex-col gap-2">
              <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                Recent Changes
              </p>
              {recentChanges.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  Changes made in Profile, Applications, or via MCP tools will
                  appear here.
                </p>
              ) : (
                <div className="flex flex-col gap-2">
                  {recentChanges.slice(0, 6).map((evt) => (
                    <button
                      key={evt.id}
                      type="button"
                      onClick={() => onNavigate(evt.target)}
                      className="flex items-start justify-between gap-2 rounded-md border border-border bg-secondary/50 px-3 py-2 text-left transition-colors hover:bg-secondary cursor-pointer"
                    >
                      <div className="min-w-0">
                        <p className="text-xs font-medium text-foreground">
                          {evt.label}
                        </p>
                        <p className="truncate text-[11px] text-muted-foreground">
                          {evt.detail}
                        </p>
                      </div>
                      <ArrowUpRight className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
                    </button>
                  ))}
                </div>
              )}
            </div>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
