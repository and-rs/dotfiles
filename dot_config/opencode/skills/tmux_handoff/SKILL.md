---
name: tmux Handoff
description: Launch the full OpenCode TUI in Plan mode in a new tmux window with a concise handoff from the current conversation. Use when explicitly asked to hand off work in tmux.
---

## Resolve the destination

- `--session NAME` selects an existing tmux session by exact name or session ID. Otherwise, find the session owning `$TMUX_PANE` using `tmux list-panes -a -F '#{pane_id} #{session_id} #{session_name}'`. If no pane matches, use the sole attached session if there is exactly one. If the pane belongs to multiple sessions, or the target is otherwise ambiguous, ask which to use. Resolve to a session ID before launching.
- `--dir PATH` selects the starting directory. Otherwise use the current OpenCode working directory. Resolve `~` and relative paths, and check that the directory exists. For independent edits in a repo already in use, use an appropriate Worktrunk worktree rather than sharing a writable checkout or switching another session's branch. Reuse an existing worktree when it fits.
- `--window NAME` names the new window. Otherwise use a short ticket ID or task label. The remaining text is guidance, not shell input. Ask for clarification only if the task or a destination override can't be resolved.

## Launch the handoff

1. Write a short, self-contained prompt with the desired outcome, verified facts, relevant paths and links, and the next action to consider. Carry over scope restrictions, pending approvals, and material unknowns. Omit credentials and raw tool output. Start the prompt with: “On your first turn, restate the scope and list the specific checks or tool calls you propose. Do not call tools or make changes. Wait for my go-ahead before proceeding.” Keep read-only work read-only after that go-ahead. Show the user the exact prompt and destination, then wait for confirmation before launching.
2. Resolve `opencode` from `PATH`. Create a fresh top-level session on the OpenCode server using `POST /api/session` with `agent: "plan"` and the resolved directory. Verify the response contains the new session ID and `agent: "plan"` before launching. If creation or verification fails, report the error and stop.
3. Open the full TUI in a detached window using `--session` with the **new** session ID and `--prompt` with the exact preview. Pass the prompt as one literal argument. Never use `mini`, `--continue`, the source OpenCode session ID, `eval`, or `send-keys`.

   ```bash
   session_body=$(python3 -c 'import json, sys; print(json.dumps({
       "title": sys.argv[1], "agent": "plan", "location": {"directory": sys.argv[2]}
   }))' "$window_name" "$target_directory") &&
   new_session=$("$opencode_bin" api post /api/session --data "$session_body") &&
   new_session_id=$(printf '%s\n' "$new_session" | python3 -c '
   import json, sys
   session = json.load(sys.stdin)["data"]
   if session.get("agent") != "plan" or not session.get("id"):
       sys.exit("OpenCode did not return a Plan session")
   print(session["id"])
   ') &&
   tmux new-window -d -P -F '#{session_name}:#{window_index} #{window_name} #{pane_id}' \
     -t "$target_session_id" -c "$target_directory" -n "$window_name" \
     "$opencode_bin" --session "$new_session_id" --prompt "$handoff"
   ```

4. Verify the pane is live in the intended directory and the TUI shows Plan. If verification fails, report what happened. Otherwise report the window address and scope. Leave the original window in focus.
