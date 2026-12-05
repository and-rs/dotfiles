---
name: nu_syntax
description: Nushell syntax, common patterns, and command formatting. Use when writing, editing, or debugging Nushell scripts or config, or translating Bash to Nushell.
---

# Nushell Syntax Reference

Official docs: https://www.nushell.sh/book/ Command reference: https://www.nushell.sh/commands/ Cookbook: https://www.nushell.sh/cookbook/

For Bash or POSIX shell conversions, read [bash_to_nushell.md](bash_to_nushell.md) before translating.

Check the project's supported Nu versions before using newer syntax; `nu --version` reports the local version.
For a saved script, run `nu-check --debug path/to/script.nu` from Nushell (add `--as-module` for a module).
This checks parsing without running the script; test runtime behavior separately.

## Variables

```nu
let x = 5 # immutable
mut y = 5 # mutable
$y += 1

$env.HOME # env vars, not $HOME
$env.PATH ++= ["/extra/bin"]
$env.FOO? | default "fallback" # safe access with default
```

## String Interpolation

```nu
$"hello ($name)" # parens, not braces
$"path: ($env.HOME)/bin"
```

## Pipelines

```nu
ls | where type == dir | get name
[1 2 3] | each {|x| $x * 2}
"hello" | str uppercase
cmd | str trim
```

No `$()` substitution. Use `(expr)` inline or `let result = (cmd)`.

Multiline expressions wrap in `()`:

- BEWARE DO NOT USE BACKTICKS (`) OR BACKSLASHES (\)

```nu
let result = (
  ls
  | where type == dir
  | get name
  | str uppercase
)
```

or

```nu
(
   gh workflow run workflow.yml
   --ref branch
   --field force_reconcile=true
)
```

Pipelines can also continue on lines that begin with `|`, without parens:

```nu
ls
| where type == dir
| get name
```

## Sequencing and Exit Status

```nu
# sequential: newline or semicolon
cmd1
cmd2

# branch on the exit status of an external command
let result = (cmd | complete)
if $result.exit_code == 0 { next-cmd }

# or / and in conditions
if $a > 0 and $b < 10 { ... }
if $a == "" or $b == "" { ... }
```

## Conditionals

`if` is an expression and returns a value.

```nu
let label = if $x > 0 { "pos" } else { "neg" }

if $x > 0 {
  print "positive"
} else if $x == 0 {
  print "zero"
} else {
  print "negative"
}
```

## Loops

```nu
for item in $list { print $item }
for i in 0..<10 { print $i }

while $cond { ... }

# functional style (preferred)
$list | each {|x| $x * 2}
$list | where {|x| $x > 0}
$list | reduce {|item acc| $acc + $item}
```

## Closures

```nu
{|x| $x * 2}
{|| some-expr }   # no args
```

## Data Types

```nu
let list = [1 2 3]
let rec = {name: "alice", age: 30}
let table = [[name age]; [alice 30] [bob 25]]

# access
$rec.name
$list.0
$table | get name
```

## Comparison & Matching

```nu
== != < > <= >=
=~ "regex"      # matches
!~ "regex"      # not matches
in [a b c]      # membership
not-in [a b c]
```

## Type Annotations & Defs

```nu
def greet [name: string, --loud (-l)] {
  if $loud { $"HELLO ($name | str uppercase)" } else { $"hello ($name)" }
}

def --env set-cwd [path: string] {
  cd $path
}

export def my-cmd [] { ... }
```

## Modules

```nu
use my-module *          # imports all exports + runs export-env
use my-module [cmd1]     # selective import
source file.nu           # inline include, no isolation
```

## Error Handling

```nu
try {
  rm important-file.txt
} catch {|e|
  print $e.msg
}

let result = try { risky-cmd } catch { null }
```

## Common Checks

```nu
which nvim | is-not-empty          # command exists?
($path | path exists)              # path exists?
($list | is-empty)                 # empty?
($str | str contains "sub")        # substring?
```

## export-env

```nu
export-env {
  $env.FOO = "bar"
  $env.PATH ++= [$"($env.HOME)/.local/bin"]
}
```

## Running External Commands

```nu
git status             # external command works directly
^ls                    # force external only when bypassing Nushell command/alias
nu -c 'ls | get name'  # run nushell from within nushell/bash
```

## User-facing Command Formatting

- In fenced `nu` blocks, do not indent command lines unless syntax requires indentation.
- Multiple sequential commands are not multiline command syntax. Put one command per line:

```nu
touch keep.txt
git add keep.txt
rm keep.txt
zig build run -- files --cwd .
```

- Never use PowerShell-style backtick line continuation in Nushell.
- Use wrapped `(` `)` form when one external command is split across lines. Keep command plus fixed subcommands on first line, then flags or long arguments:

```nu
(
  az devops invoke
  --area build
  --resource artifacts
  --route-parameters project=b90e608b-ac63-4052-819e-ca677fed3f4c buildId=181039
) | get value
```

- If whole pipeline needs grouping, wrap whole pipeline instead of adding backticks:

```nu
(
  az devops invoke
  --area build
  --resource artifacts
  --route-parameters project=b90e608b-ac63-4052-819e-ca677fed3f4c buildId=181039
  | get value
)
```

- Use `do { ... }` only when block semantics are needed, not for ordinary sequential commands.
- Do not prefix external commands with `^` unless you must bypass Nushell command/alias resolution.
