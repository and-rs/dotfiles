const MODEL_PATH: path = ("~/.config/opencode/commit_message_model" | path expand)
const DELEGATE_MODELS_PATH: path = ("~/.config/opencode/delegate_models" | path expand)

export def --wrapped main [...args] {
  opencode ...$args
}

export def aid [sesh: string] {
  opencode session delete $sesh
}

export def "ai 1s" [prompt: string] {
  let model = (open $MODEL_PATH | str trim | split row "/")
  let request = {
    input: {
      model: {
        providerID: ($model | get 0)
        id: ($model | skip 1 | str join "/")
      }
      prompt: $prompt
    }
  } | to json -r
  opencode api post /api/rpc/commit-message/generate --data $request | from json | get output | get text
}

export def "ai summarize-model" [] {
  let model = (
    opencode models
    | fzf
    --tmux
    --prompt=" Commit model > "
    --padding=1,0,0,1
    --height=100%
  )
  $model | save --force $MODEL_PATH
  $model
}

export def "ai delegate-models" [] {
  let saved = if ($DELEGATE_MODELS_PATH | path exists) {
    open --raw $DELEGATE_MODELS_PATH | lines | str trim | where {|line| $line != "" } | uniq
  } else {
    []
  }
  let available = (
    opencode api get /api/model
    | from json
    | get data
    | where {|model|
      (
        ($model.type? | default "chat") == "chat"
        and $model.enabled and $model.capabilities.tools and ("text" in $model.capabilities.output)
      )
    }
    | each {|model| $"($model.providerID)/($model.id)" }
  )
  let rows = (
    $saved | append $available | uniq | each {|model|
      if $model in $available { $model } else { $"($model)\t[unavailable]" }
    }
  )
  if ($rows | is-empty) {
    error make {msg: "OpenCode has no available tool-capable models."}
  }

  let selection = if ($saved | is-empty) {
    []
  } else {
    let actions = (1..($saved | length) | each {|position| $"pos\(($position)\)+select" } | str join "+")
    [$"--bind=load:($actions)+first"]
  }
  let hints = ([(ansi cyan) "<tab: toggle>  <enter: save>  <esc: cancel>" (ansi reset)] | str join)
  let result = (
    $rows | str join "\n" | fzf
    --tmux
    --multi
    --prompt=" Delegate models > "
    --padding=1,0,0,1
    --height=100%
    --layout=reverse
    --sync
    --footer=$hints
    --footer-border=top
    --delimiter="\t"
    --accept-nth=1
    ...$selection
    | complete
  )
  if $result.exit_code in [1 130] { return }
  if $result.exit_code != 0 {
    error make {msg: $"Model picker failed: ($result.stderr | str trim)"}
  }

  let models = ($result.stdout | lines)
  if ($models | is-empty) { return }
  let temporary = (mktemp --tmpdir-path ($DELEGATE_MODELS_PATH | path dirname) delegate_models.XXXXXXXX)
  try {
    $"($models | str join (char newline))(char newline)" | save --force $temporary
    mv --force $temporary $DELEGATE_MODELS_PATH
  } finally {
    rm --force $temporary
  }
  opencode reload
  $models
}

def generate-commit-message [model: list<string> prompt: string message: string] {
  let prompt_file = (mktemp -t ai-commit.XXXXXXXXXX)
  let response = try {
    mut result = {}
    for attempt in 0..2 {
      $prompt | save --force $prompt_file
      $result = (&spinner --structured --quiet-cancel --cleanup-file $prompt_file --msg $message -- opencode api post /api/rpc/commit-message/generate --data (
        {
          input: {
            model: {
              providerID: ($model | get 0)
              id: ($model | skip 1 | str join "/")
            }
            promptFile: $prompt_file
          }
        } | to json -r
      ) | from json)

      if ($result.cancelled? | default false) {
        break
      }
      let rpc_error = try { $result.stdout | from json } catch { null }
      if $result.exit_code == 0 or $rpc_error.type? != "rpc.unavailable" or $attempt == 2 {
        break
      }
      sleep 250ms
    }
    $result
  } finally {
    rm --force $prompt_file
  }

  if ($response.cancelled? | default false) {
    return $response
  }

  let text = try { $response.stdout | from json | get output.text } catch { null }
  if $response.exit_code != 0 or ($text | describe) != "string" {
    error make {
      msg: $"Commit message generation failed \(exit code ($response.exit_code)\).\nstdout:\n($response.stdout)\nstderr:\n($response.stderr)"
    }
  }

  {text: ($text | str trim)}
}

export def "ai gs" [] {
  let staged = (&ai_git_status | str trim)
  if ($staged | is-empty) {
    print $"(ansi yellow)nothing staged(ansi reset)"
    return
  }

  if (try { open $MODEL_PATH } | is-empty) {
    ai summarize-model
  }
  let model = (open $MODEL_PATH | str trim | split row "/")

  let system_prompt = "Generate commit messages from staged changes only.
  Follow the requested Conventional Commits format; never use commit history.
  Output exactly one commit message and nothing else. Do not add a preamble,
  label, alternatives, explanation, Markdown, code fences, or quotation marks.
  Begin with the commit header and keep every line under 60 characters."

  let base_prompt = "Output exactly one Conventional Commit message based
  solely on the staged diff. Return only the message: no preamble, label,
  alternatives, explanation, Markdown, code fences, or quotation marks. Format
  the header as <type>(<scope>): <imperative summary>; scope is optional.
  Choose an accurate type such as feat, fix, refactor, perf, docs, test, build,
  ci, chore, or revert. Keep every line under 60 characters. Add a concise body
  only when needed to capture other meaningful changes. Mark breaking changes
  with ! and a BREAKING CHANGE: footer. Cover staged changes broadly, do not
  invent details, and never use commit history. Describe documentation and
  text-only changes briefly."

  let prompt = $"
  ($system_prompt)
  ($base_prompt)

  Staged diff:
  ($staged)
  "

  let response = (generate-commit-message $model $prompt "Summarizing")
  if ($response.cancelled? | default false) {
    print $"(ansi red)response cancelled(ansi reset)"
    return
  }
  mut msg = $response.text

  loop {
    print ""
    print $msg

    let answer = (input $"(ansi cyan)commit? (ansi reset)[y]es / [r]evise / [n]o: ")
    if ($answer in ["" "y" "yes"]) {
      git commit -e -m $msg
      return
    }
    if not ($answer in ["r" "revise"]) {
      return
    }
    let revision = (input $"(ansi cyan)revise how? (ansi reset)")
    if ($revision | is-empty) {
      continue
    }

    let prompt = $"($system_prompt)\n\n($base_prompt)\n\nRevise this commit message using the requested change. Preserve accurate facts from the staged diff.\n\nStaged diff:\n($staged)\n\nCurrent commit message:\n($msg)\n\nRequested change:\n($revision)"

    let response = (generate-commit-message $model $prompt "Revising")
    if ($response.cancelled? | default false) {
      print $"(ansi red)response cancelled(ansi reset)"
      return
    }
    $msg = $response.text
  }
}
