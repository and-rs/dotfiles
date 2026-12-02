---
name: tmux Handoff
description: Launch a fresh OpenCode session in a new tmux window with a concise handoff from the current conversation. Use when explicitly asked to hand off work in tmux.
---

## Resolve the destination

- `--session NAME` selects an existing tmux session by exact name or session ID. Otherwise, find the session owning `$TMUX_PANE` using `tmux list-panes -a -F '#{pane_id} #{session_id} #{session_name}'`. If no pane matches, use the sole attached session if there is exactly one. If the pane belongs to multiple sessions, or the target is otherwise ambiguous, ask which to use. Resolve to a session ID before launching.
- `--dir PATH` selects the starting directory. Otherwise use the current OpenCode working directory. Resolve `~` and relative paths, and check that the directory exists. For independent edits in a repo already in use, use an appropriate Worktrunk worktree rather than sharing a writable checkout or switching another session's branch. Reuse an existing worktree when it fits.
- `--window NAME` names the new window. Otherwise use a short ticket ID or task label. The remaining text is guidance, not shell input. Ask only if the task or a destination override can't be resolved.

## Launch the handoff

1. Write a short, self-contained prompt with the desired outcome, what has been verified, the most relevant paths and links, and the next concrete action. Carry over scope restrictions, pending approvals, and any material unknowns. Keep a read-only handoff read-only, and don't imply approval for changes that weren't authorized. Omit credentials, irrelevant history, and raw tool dumps.
2. Resolve `opencode` from `PATH`. Use a detached `tmux new-window` with the resolved session, directory, and window name, and run OpenCode directly with `--prompt`. Pass the handoff as one literal argument, even when it contains newlines, quotes, dollar signs, or backticks. Use proper shell quoting or an argument-vector API; don't use `eval`, `send-keys`, shell blocks in the slash command, `--continue`, or the source OpenCode session ID.

   ```bash
   tmux new-window -d -P -F '#{session_name}:#{window_index} #{window_name} #{pane_id}' \
     -t "$target_session_id" -c "$target_directory" -n "$window_name" \
     "$opencode_bin" --prompt "$handoff"
   ```

3. Check that the returned pane is live and starts in the intended directory. If launch fails or the pane exits immediately, report that instead of claiming the handoff succeeded. Report the window address and scope, and leave the original window in focus.
