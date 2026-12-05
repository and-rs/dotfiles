# Bash to Nushell

Translate the intent of the Bash command. Preserve quoting, whitespace, exit status, and output when callers depend on them. Prefer Nushell lists, records, and tables when the next command can use structured data.

## Variables, quoting, and arguments

| Bash | Nushell |
| --- | --- |
| `name=alice` | `let name = 'alice'` (use `mut` if reassigned) |
| `"$name"` | `$name` for a standalone value, `$"hello ($name)"` for interpolation |
| `export NAME=alice` | `$env.NAME = 'alice'` |
| `"$NAME"` (environment variable) | `$env.NAME` |
| `NAME=alice command` | `with-env {NAME: alice} { command }` |
| `result=$(command)` | `let result = (command)` |
| `"${name^^}"` | `$name \| str uppercase` |
| `"${name,,}"` | `$name \| str lowercase` |
| `"${name//old/new}"` | `$name \| str replace --all old new` |
| `arr=(one two)` | `let arr = [one two]` |
| `"${arr[0]}"` | `$arr.0` |
| `command "${arr[@]}"` | `command ...$arr` |
| `declare -A opts=([host]=localhost)` | `let opts = {host: localhost}`; access with `$opts.host` |

Nushell does not split a variable on whitespace when passing it as an argument. Spread a list with `...$args` when each item should become a separate argument. For external command output, Bash's `$(...)` strips trailing newlines; use `str trim --right --char (char newline)` if the Nushell conversion needs that behavior.

Bash `${PORT:-8080}` falls back for both unset and empty values. `$env.PORT? | default '8080'` handles the unset case but preserves an empty string. Match both cases explicitly when needed:

```nu
let port = if ($env.PORT? | is-empty) { '8080' } else { $env.PORT }
```

## Files, globs, and redirection

| Bash | Nushell |
| --- | --- |
| `[[ -e "$file" ]]` | `$file \| path exists` |
| `[[ -f "$file" ]]` | `try { ($file \| path expand --strict \| path type) == file } catch { false }` |
| `[[ -d "$file" ]]` | `try { ($file \| path expand --strict \| path type) == dir } catch { false }` |
| `find . -name '*.rs'` | `glob **/*.rs` |
| `basename "$file"` / `dirname "$file"` | `$file \| path basename` / `$file \| path dirname` |
| `cat file.txt` | `open --raw file.txt` |
| `cmd > file.txt` / `cmd >> file.txt` | `cmd o> file.txt` / `cmd o>> file.txt` |
| `cmd 2>/dev/null` | `cmd e>\| ignore` if stdout is unused; `cmd e> /dev/null` on Unix if stdout must remain available |
| `cmd 2>&1 \| next` | `cmd o+e>\| next` |

`path exists` accepts directories too. The `-f` and `-d` translations resolve symlinks before checking the type and return `false` if the target is missing. `glob` and `find` can differ on hidden files, symlinks, and which paths they match. `open` without `--raw` may parse data based on the extension. To write structured data, serialize it explicitly (`to json | save file.json`) or use `save` with a recognized extension. `save` refuses to overwrite by default.

## Exit status and control flow

For external commands, translate `cmd && next_cmd` and `cmd || fallback` by checking `exit_code`. `complete` captures stdout and stderr; forward them explicitly if the caller expects them. For a quiet command such as `grep -q`, there is no stdout to forward:

```bash
if grep -q ready status.txt; then
    echo ready
else
    echo 'not ready or unreadable' >&2
fi
```

```nu
let result = (grep -q ready status.txt | complete)
if $result.exit_code == 0 {
  print ready
} else {
  print --stderr 'not ready or unreadable'
}
```

Use `try { ... } catch { ... }` to handle thrown errors from Nushell commands. A newline or semicolon separates commands; use an explicit status check when a later command depends on success. For status-sensitive pipelines, check failing stages before using their output.

| Bash | Nushell |
| --- | --- |
| `for x in "${arr[@]}"; do ...; done` | `for x in $arr { ... }` for side effects; `$arr \| each { ... }` to transform |
| `for ((i=0; i<10; i++)); do ...; done` | `for i in 0..<10 { ... }` |
| `while IFS= read -r line; do ...; done < file.txt` | `open --raw file.txt \| lines` followed by `for` or `each` |
| `case "$status" in ... esac` | `match $status { ... }` (use `_` for the fallback; translate glob patterns explicitly) |
| `command -v git >/dev/null` | `which git \| is-not-empty` |
| `command &` / `jobs` | `job spawn { command }` / `job list` |

## JSON and structured pipelines

| Bash with `jq` | Nushell |
| --- | --- |
| `jq '.users[] \| {name, email}' data.json` | `open data.json \| get users \| select name email` (returns a table) |
| `jq '.items \| length' data.json` | `open data.json \| get items \| length` |
| `jq '.users \| sort_by(.name)' data.json` | `open data.json \| get users \| sort-by name` |
| `cmd \| jq '.version'` | `cmd \| from json \| get version` |

Use `to json` when downstream tools need JSON instead of Nushell values. The first `jq` example emits one JSON object per user; use `each {|user| $user | to json --raw} | str join (char newline)` on the Nushell table if the caller needs newline-delimited JSON rather than a JSON array.
