import type { Data } from "@opencode/plugin/tui/context";

type SessionData = Pick<Data["session"], "root" | "family" | "status">;

export function runningAgents(
  sessions: SessionData,
  sessionID: string | undefined,
): number {
  if (!sessionID) return 0;
  const root = sessions.root(sessionID);
  return sessions
    .family(root)
    .filter((id) => id !== root && sessions.status(id) === "running").length;
}
