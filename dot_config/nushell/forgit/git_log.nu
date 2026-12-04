# git log viewer with fzf
export def glo [...args: string] {
  cd (_forgit_repo_root)
  let log_format = "%C(auto)%h%d %s %C(blue)%C(italic)%cr%Creset%x1f%H"
  let fzf_flags = [
    ...$env.FORGIT_NU_DEFAULT_FLAGS
    "--prompt=Git log > "
    "--no-sort"
    "--tiebreak=index"
    $"--delimiter=(char --integer 31)"
    "--with-nth=1"
    "--with-shell=sh -c"
    "--preview=_forgit_log_show {-1} --preview"
    "--preview-window=right,50%"
    "--header=<enter: show commit>  <ctrl-y: copy hash>  <esc: close>"
    "--bind=enter:execute(_forgit_log_show {-1})"
    "--bind=ctrl-y:execute-silent(_forgit_log_show {-1} --copy)"
  ]

  git log --graph --color=always $"--format=($log_format)" ...$args | fzf ...$fzf_flags | ignore
}
