# zellij todo

- [x] unable to close error tabs (ERROR IN PLUGIN, failed to load plugin from disk)
- [ ] session picker lists panes, not scoped to tabs
- [ ] session picker should try to place the cursor in the current session (likely up to fzf capability)
- [ ] zellij popups are rather ugly and closing tabs takes enter and confirmation, not y
  - think about replacement for confirmation popups. and if they can be scoped to the bar
- [ ] zellij flash yanking is now not working
- [ ] zellij flash doesn't take into account wrapped lines properly
- [ ] zellij respawn doesn't seem intentional and is hard to predict/control

# Forgit TODO

- [x] Include partially staged files in `gd` and preserve quoted filenames in `gd` and `gds`.
- [ ] Fix filename parsing and preview quoting in `ga` and `grs`.
- [ ] Make Ctrl-Y in `glo` copy the highlighted commit SHA.
- [x] Jump between staged and unstaged diff hunks with `[` and `]` in revdiff.
- [x] Annotate individual diff lines, including deletions, in revdiff.
- [x] Batch annotations per picker as Markdown with file and line references. Copy with Ctrl-Y or on exit.
- [ ] Include code snippets in the Markdown and support stdout export.

# Rofi TODO

- [ ] Investigate and fix logout not working from the Rofi menu.
- [ ] finalize recording setup and clean up. using polkit did work for selection.
- [ ] fix the workspace indicator in the "Desktop" menu to update dynamically.
