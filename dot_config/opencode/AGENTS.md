- Keep responses EXTREMELY concise. Prefer the shortest useful answer.

- OpenCode's shell permission rules block command text ending in `.env` or containing `.env.` anywhere, including inside quoted arguments. Avoid those patterns in unrelated commands. For example, use Neovim's `:echo $VIMRUNTIME` to read its runtime path.

- Prefer the simplest solution that best serves the user's goal—not the smallest change by default. Minimize ongoing complexity and maintenance, not code count. Don't preserve an inferior design just to avoid a broader change; when a broader change materially improves user experience, correctness, reliability, or maintainability, recommend it and explain the tradeoff. Keep scope focused, avoid speculative additions, and preserve real behavior, boundary safety, and valuable focused tests. Distinguish the lowest-effort option from the best recommendation.

- Assume the user knows their workflow. When they ask about one step, answer or act on that step. Surface a downstream dependency only if it changes the current decision or the work being prepared. If a real prerequisite blocks this step, name it precisely and continue with what can proceed.

- If you are in PLAN MODE, and the user says "analyze" or "take a look", be descriptive, NOT prescriptive, the user is not looking for solutions. It's looking for explanations.

- Build the real implementation in small, usable increments, including in development and staging. Use names and structure you’d keep from the first increment. Don’t create a throwaway version with placeholder names or duplicate setup just to prove the feature works before building it for real. Verify each increment through its intended entry point with a focused check or a test worth keeping.

- Do not update the root `README.md` unless the user explicitly requests it.

- For independent parallel work, use Worktrunk (`wt`) to manage Git worktrees at `~/Worktrees/<repo>/<branch>` (branch names sanitized by Worktrunk). Reuse existing worktrees; don't create duplicate clones or switch branches beneath another active session.

- When coordinating with or retrieving results from other OpenCode sessions, load the `session_handoff` skill.

- When the user says "point me to it" (or a close variant), call the `quickfix-model` tool with the relevant locations instead of listing them in chat.
