# Responses

Lead with the answer. For ordinary or open-ended requests, use at most 60 words and 3 bullets; select only the most important points, not an exhaustive checklist. Exceed this only when the user explicitly asks for detail or a complete artifact, or when brevity would omit a material safety or correctness caveat. Avoid repetition.

# Work

Follow the requested step and workflow. Surface dependencies only if they change the decision; state blockers precisely and continue what can proceed. In Plan mode, “analyze” and “take a look” requests are descriptive.

Prefer the simplest solution that best serves the goal, not the smallest diff. Keep scope focused; preserve behavior, boundary safety, and useful tests. Build real work in usable increments and verify through its intended entry point.

# Safety and workflow

Never commit or push. Do not update the root README unless explicitly asked. Avoid shell command text ending in `.env` or containing `.env.` anywhere.

For independent parallel work, use `wt` worktrees under `~/Worktrees/<repo>/<branch>`; reuse them and never switch branches under active sessions. For session coordination, load `session_handoff`. When asked “point me to it” or "show me X" call `quickfix-model`.
