import type { Plugin } from "@opencode/plugin/tui";
import type { DialogSelectOption } from "@opencode/plugin/tui/context";
import type { ClipboardService } from "@opentui/core";
import { marked } from "marked";

type CopyContext = {
  client: Pick<Plugin.Context["client"], "message">;
  ui: {
    router: Pick<Plugin.Context["ui"]["router"], "current">;
    dialog: Pick<Plugin.Context["ui"]["dialog"], "select">;
    toast: Plugin.Context["ui"]["toast"];
  };
};

const picker = {
  response: {
    subject: "Response",
    title: "Copy an agent response",
    placeholder: "Search response snippets…",
    limit: 100,
  },
  code: {
    subject: "Code block",
    title: "Copy a code block from the latest reply",
    placeholder: "Search code blocks…",
    limit: 20,
  },
};

function codeOptions(markdown: string): DialogSelectOption<string>[] {
  const options: DialogSelectOption<string>[] = [];
  void marked.walkTokens(marked.lexer(markdown), (token) => {
    if (token.type !== "code" || token.codeBlockStyle === "indented") return;

    const firstLine = token.text.trimStart().split("\n", 1)[0];
    if (!firstLine) return;

    // Marked also accepts an unclosed fence at the end of the reply.
    const openingFence = /^ {0,3}(`{3,}|~{3,})/u.exec(token.raw)?.[1];
    const lastLine = token.raw.replace(/\n+$/u, "").split("\n").at(-1) ?? "";
    const closingFence = /^ {0,3}(`{3,}|~{3,})[ \t]*$/u.exec(lastLine)?.[1];
    if (!openingFence || !closingFence?.startsWith(openingFence)) return;

    options.push({
      title: `${options.length + 1}. ${firstLine.trimEnd().slice(0, 100)}`,
      description: token.lang || "Plain text",
      // The lexer drops the newline directly before the closing fence.
      value: `${token.text}\n`,
    });
  });
  return options;
}

export async function copyResponse(
  context: CopyContext,
  clipboard: Pick<ClipboardService, "writeText">,
  signal: AbortSignal,
  mode: "response" | "code" = "response",
): Promise<void> {
  const route = context.ui.router.current();
  if (route.type !== "session" || signal.aborted) return;

  const { subject, title, placeholder, limit } = picker[mode];
  const isCurrentSession = () => {
    const current = context.ui.router.current();
    return (
      !signal.aborted &&
      current.type === "session" &&
      current.sessionID === route.sessionID
    );
  };

  try {
    const options: DialogSelectOption<string>[] = [];
    let pagination: { order: "desc" } | { cursor: string } = { order: "desc" };
    let foundLatestReply = false;

    while (!signal.aborted) {
      const page = await context.client.message.list(
        {
          sessionID: route.sessionID,
          type: "assistant",
          limit,
          ...pagination,
        },
        { signal },
      );
      if (signal.aborted) return;

      for (const message of page.data) {
        if (message.type !== "assistant") continue;
        const text = message.content
          .filter((part) => part.type === "text")
          .map((part) => part.text)
          .join("\n\n");
        if (!text.trim()) continue;

        if (mode === "code") {
          options.push(...codeOptions(text));
          foundLatestReply = true;
          break;
        }

        let title = text.replace(/\s+/gu, " ").trim();
        if (title.length > 120) title = `${title.slice(0, 117)}...`;
        options.push({
          title,
          description: `${message.agent} · ${new Date(message.time.created).toLocaleString()}`,
          value: text,
        });
      }

      if (foundLatestReply || !page.cursor.next) break;
      pagination = { cursor: page.cursor.next };
    }

    if (!isCurrentSession()) return;
    if (options.length === 0) {
      let message = "No assistant responses to copy.";
      if (foundLatestReply) message = "No code blocks in the latest reply.";
      context.ui.toast.show({
        message,
        variant: "info",
      });
      return;
    }

    const text = await context.ui.dialog.select({
      title,
      placeholder,
      options,
    });
    if (text === undefined || !isCurrentSession()) return;

    const result = await clipboard.writeText(text, {
      destination: "best-available",
      signal,
    });
    if (signal.aborted) return;
    if (result.host.status === "written") {
      context.ui.toast.show({
        message: `${subject} copied to clipboard.`,
        variant: "success",
      });
      return;
    }
    if (result.terminal.status === "attempted") {
      context.ui.toast.show({
        message: `${subject} sent to terminal clipboard.`,
        variant: "info",
      });
      return;
    }
    throw new Error(`Clipboard write failed (${result.host.status}).`);
  } catch (error) {
    if (signal.aborted) return;
    let message = `Could not copy ${subject.toLowerCase()}.`;
    if (error instanceof Error) message = error.message;
    context.ui.toast.show({
      title: `Copy ${subject.toLowerCase()}`,
      message,
      variant: "error",
    });
  }
}
