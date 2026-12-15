use git_status.nu status-entries
use ../nushelter/clip.nu clip-copy

# Review unstaged changes, including untracked files.
export def gd [] {
  review-diff
}

# Review staged changes.
export def gds [] {
  review-diff --staged
}

def review-diff [--staged] {
  cd (_forgit_repo_root)
  let scope = if $staged { ["--staged"] } else { ["--untracked"] }
  let files = (status-entries --staged=$staged | each {|row| $"--only=($row.path)" })
  if ($files | is-empty) {
    let label = if $staged { "staged" } else { "unstaged" }
    print $"No ($label) changes."
    return
  }
  let review = (revdiff --start-at-change ...$scope ...$files | complete)
  if $review.exit_code not-in [0 10] {
    error make {msg: ($review.stderr | str trim | default "revdiff failed" -e)}
  }
  if ($review.stdout | is-empty) { return }

  try {
    # Clipboard backends can fork and keep output pipes open.
    $review.stdout | clip-copy out> /dev/null
  } catch {|error|
    print --no-newline $review.stdout
    error make {msg: $"Could not copy review annotations: ($error.msg)"}
  }
}
