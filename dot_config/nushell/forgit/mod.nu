export use git_add.nu *
export use git_diff.nu *
export use git_log.nu *
export use git_restore_staged.nu *

export def _forgit_repo_root [] {
  let result = (git rev-parse --show-toplevel | complete)
  if $result.exit_code != 0 {
    error make {msg: "Not in a git repository"}
  }
  $result.stdout | str trim --right --char (char newline)
}

export-env {
  $env.FORGIT_NU_DEFAULT_FLAGS = [
    "--padding=1,0,0,1"
    "--ansi"
    "--cycle"
    "--multi"
    "--preview-window=right,60%"
    "--header-border=bottom"
    "--color=header:6"
    "--bind=ctrl-d:half-page-down,ctrl-u:half-page-up"
    "--bind=ctrl-alt-d:preview-page-down,ctrl-alt-u:preview-page-up"
  ]
}
