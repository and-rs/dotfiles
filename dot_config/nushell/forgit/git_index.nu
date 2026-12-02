use git_status.nu status-entries

export def ga [...files: string] {
  let root = (_forgit_repo_root)
  if ($files | is-not-empty) {
    git add ...$files
  } else {
    cd $root
    let paths = (select-paths)
    if ($paths | is-empty) { return }
    git --literal-pathspecs add -- ...$paths
  }
  git status -s
}

export def grs [...files: string] {
  let root = (_forgit_repo_root)
  if ($files | is-not-empty) {
    git restore --staged ...$files
  } else {
    cd $root
    let paths = (select-paths --staged)
    if ($paths | is-empty) { return }
    git --literal-pathspecs restore --staged -- ...$paths
  }
  git status -s
}

def select-paths [--staged] {
  let entries = (status-entries --staged=$staged)
  if ($entries | is-empty) {
    print (if $staged { "No staged changes to restore." } else { "Nothing to add." })
    return []
  }

  let prompt = if $staged { "Git restore staged" } else { "Git add" }
  let action = if $staged { "unstage" } else { "stage" }
  let scope = if $staged { "--staged " } else { "" }
  let flags = [
    ...$env.FORGIT_NU_DEFAULT_FLAGS
    $"--prompt=($prompt) > "
    $"--header=<tab: mark>  <enter: ($action)>  <esc: cancel>"
    "--delimiter=\t"
    "--with-nth=2.."
    "--accept-nth=1"
    "--read0"
    "--print0"
    "--with-shell=sh -c"
    $"--preview=_forgit_diff_preview ($scope)-- {s3..}"
  ]
  let result = (
    $entries | enumerate | each {|row| $"($row.index)\t($row.item.label)\t($row.item.path)" }
    | str join (char nul)
    | fzf ...$flags | complete
  )
  if $result.exit_code in [1 130] {
    print (if $staged { "Nothing restored." } else { "Nothing to add." })
    return []
  }
  if $result.exit_code != 0 {
    error make {msg: ($result.stderr | str trim | default "fzf failed" -e)}
  }
  $result.stdout | split row (char nul) | compact --empty | each {|id|
    let entry = ($entries | get ($id | str trim | into int))
    [$entry.path $entry.source] | compact
  } | flatten | uniq
}
