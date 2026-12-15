# zellij todo

- [x] unable to close error tabs (ERROR IN PLUGIN, failed to load plugin from disk)
- [ ] session picker lists panes, not scoped to tabs
- [ ] session picker should try to place the cursor in the current session (likely up to fzf capability)

# Forgit TODO

- [x] Include partially staged files in `gd` and preserve quoted filenames in `gd` and `gds`.
- [ ] Fix filename parsing and preview quoting in `ga` and `grs`.
- [ ] Make Ctrl-Y in `glo` copy the highlighted commit SHA.
- [ ] Add manual refresh and opt-in watch mode to `gd` and `gds`. Refresh the file list and preview while keeping the highlighted file selected when possible.
- [x] Jump between staged and unstaged diff hunks with `[` and `]` in revdiff.
- [x] Annotate individual diff lines, including deletions, in revdiff.
- [ ] Support annotations on arbitrary line ranges.
- [x] Batch annotations per picker as Markdown with file and line references. Copy with Ctrl-Y or on exit.
- [ ] Include code snippets in the Markdown and support stdout export.
- [ ] Create pending GitHub PR reviews from inline annotations. Validate each note against the reviewed PR revision before sending it.

# Rofi TODO

- [ ] Investigate and fix logout not working from the Rofi menu.
