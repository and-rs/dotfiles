---
name: zellij_handoff
description: Launch the full OpenCode TUI in Plan mode in a new Zellij tab with a concise handoff from the current conversation. Use when explicitly asked to hand off work in Zellij.
---

## Resolve the destination

- `--session NAME` selects an existing Zellij session by exact name. Otherwise use `$ZELLIJ_SESSION_NAME`, or the sole running session if that variable is unset. Compare names against `zellij list-sessions --short` and verify the target responds to `zellij --session="$target_session" action list-tabs --json`. Ask for a session if the target is missing or ambiguous.
- `--dir PATH` selects the starting directory. Otherwise use the current OpenCode working directory. Resolve `~` and relative paths, and check that the directory exists. For independent edits in a repo already in use, use an appropriate Worktrunk worktree rather than sharing a writable checkout or switching another session's branch. Reuse an existing worktree when it fits.
- `--tab NAME` names the new tab. Otherwise use a short ticket ID or task label. The remaining text is guidance, not shell input. Ask for clarification only if the task or a destination override can't be resolved.
- Before previewing, resolve `opencode` from `PATH` and check that `zellij action new-tab --help` supports `--no-focus` and an initial command. Stop if either is unavailable.

## Launch the handoff

1. Write a short, self-contained prompt with the desired outcome, verified facts, relevant paths and links, and the next action to consider. Carry over scope restrictions, pending approvals, and material unknowns. Omit credentials and raw tool output. Start the prompt with: “On your first turn, restate the scope and list the specific checks or tool calls you propose. Do not call tools or make changes. Wait for my go-ahead before proceeding.” Keep read-only work read-only after that go-ahead. Show the user the exact prompt, Zellij session, tab name, and directory. Wait for confirmation before creating the OpenCode session or Zellij tab.
2. Create and verify a fresh top-level Plan session, then launch the full TUI in the background. Pass the approved prompt as one literal argument. Never use `mini`, `--continue`, the source OpenCode session ID, `eval`, or terminal input injection.

   ```bash
   session_body=$(python3 -c 'import json, sys; print(json.dumps({
       "title": sys.argv[1], "agent": "plan", "location": {"directory": sys.argv[2]}
   }))' "$tab_name" "$target_directory") &&
   new_session=$("$opencode_bin" api post /api/session --data "$session_body") &&
   new_session_id=$(printf '%s\n' "$new_session" | python3 -c '
   import json, sys
   session = json.load(sys.stdin)["data"]
   if session.get("agent") != "plan" or not session.get("id"):
       sys.exit("OpenCode did not return a Plan session")
   print(session["id"])
   ') &&
   zellij --session="$target_session" action new-tab --no-focus \
     --name="$tab_name" --cwd="$target_directory" -- \
     "$opencode_bin" --session "$new_session_id" --prompt "$handoff"
   ```

3. Use the returned tab ID with `zellij --session="$target_session" action list-panes --all --json` to identify the OpenCode terminal pane by `tab_id`. Verify the pane is live and in the intended directory, then check that the TUI shows Plan with `zellij --session="$target_session" action dump-screen --pane-id "terminal_$pane_id"`. Report the session, tab name and ID, and handoff scope. If launch or verification fails, report what succeeded, including any created OpenCode session or tab ID. Leave the original tab in focus.
