use git_status.nu status-entries

# Browse unstaged diffs with fzf.
export def gd [] {
  review-diff
}

# Browse staged diffs with fzf.
export def gds [] {
  review-diff --staged
}

def review-diff [--staged] {
  cd (_forgit_repo_root)
  let scope = if $staged { "staged" } else { "unstaged" }
  let entries = (status-entries --staged=$staged | each {|row| $"($row.label)\t($row.path)" })

  if ($entries | is-empty) {
    print $"No ($scope) changes."
    return
  }

  let scope_flag = if $staged { "--staged " } else { "" }
  let fzf_flags = [
    ...$env.FORGIT_NU_DEFAULT_FLAGS
    $"--prompt=Git diff ($scope) > "
    "--delimiter=\t"
    "--read0"
    "--header=<enter: review>  <ctrl-y: copy draft>  <esc: copy and close>"
    "--with-shell=sh -c"
    $"--preview=_forgit_diff_preview ($scope_flag)-- {s2..}"
    $"--bind=enter:execute\('&forgit_annotate' ($scope_flag)-- {s2..}\)"
    "--bind=ctrl-y:execute-silent('&forgit_annotate' copy)"
  ]

  let review_dir = (mktemp -d -t forgit_review.XXXXXXXX | str trim --right --char (char newline))
  let draft = ($review_dir | path join "draft.md")
  with-env {FORGIT_REVIEW_DIR: $review_dir} {
    let result = ($entries | str join (char nul) | fzf ...$fzf_flags | complete)
    if $result.exit_code not-in [0 1 130] {
      error make {
        msg: ($result.stderr | str trim | default "fzf failed" -e)
        help: $"Review files kept in ($review_dir)"
      }
    }

    let copy = (&forgit_annotate copy | complete)
    if $copy.exit_code != 0 {
      let detail = ($copy.stderr | str trim | default "Clipboard command failed" -e)
      error make {
        msg: $"Could not copy the review draft: ($detail)"
        help: $"Draft kept at ($draft)"
      }
    }

    ^rm -r -- $review_dir
  }
}
