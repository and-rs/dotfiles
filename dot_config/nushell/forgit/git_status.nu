export def status-entries [--staged] {
  let untracked = if $staged { "-uno" } else { "-u" }
  let fields = (git status --porcelain -z $untracked | split row (char nul))
  mut entries = []
  mut skip_source = false
  for field in ($fields | enumerate) {
    if $skip_source {
      $skip_source = false
      continue
    }

    let row = ($field.item | parse --regex '(?s)^(?P<x>.)(?P<y>.) (?P<path>.+)$' | get 0?)
    if $row == null { continue }
    $skip_source = ($row.x in ["R" "C"] or $row.y in ["R" "C"])

    let status = if $staged { $row.x } else { $row.y }
    if $status == " " or ($staged and $status == "?") { continue }
    let source = if $status == "R" { $fields | get ($field.index + 1) } else { null }
    let label = if $staged {
      $"(if $status == "D" { ansi red } else { ansi green })($row.x)($row.y)"
    } else {
      $"(ansi yellow)($row.x)(if $status == "D" { ansi red })($row.y)"
    }
    $entries ++= [{label: $"(ansi reset)[($label)(ansi reset)]", path: $row.path, source: $source}]
  }
  $entries
}
