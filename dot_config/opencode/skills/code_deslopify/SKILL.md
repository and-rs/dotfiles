---
name: code_deslopify
description: Critically simplify existing code by removing unnecessary implementation and maintenance surface, especially redundant wrappers, checks, layers, and speculative abstractions.
---

# Code Deslopify

Reduce the code and concepts the project has to maintain while preserving real behavior, contracts, and safeguards. Judge the resulting design, not the line count or patch size.

**Scope:** Review the requested target. With no explicit target, including an unspecified "current change," inspect only unstaged tracked changes (`git diff`). If that diff is empty, say so and stop. Read callers and tests for evidence without expanding the cleanup. Review by default; edit only when asked. Preserve unrelated changes.

## Run every check

| Ask | Do |
| --- | --- |
| **Is a wrapper keeping obsolete code alive?** | Trace what real callers still need. Remove dead code, stale setup, and any wrappers or tests that only prop them up. A wrapper or test reference alone doesn't justify keeping a dependency. |
| **Does this indirection earn its place?** | Inline pass-through wrappers and single-use helpers, types, or interfaces unless they clarify code or enforce a real contract. Remove same-error rethrows without cleanup or useful context, unused options, and speculative hooks. |
| **Does this abstraction solve a coherent problem?** | Demand a concrete responsibility and a clear contract. Reuse an existing primitive that fits. If the abstraction only papers over a design problem, fix the cause within scope. Prefer clear duplication over a forced abstraction. |
| **Who guarantees this invariant?** | Validate at trust boundaries. If downstream code depends on a guarantee, establish and preserve it in the representation or API where practical. Delete checks that only re-prove a guarantee the code just established. |
| **Is required data hidden in an extra bag?** | Trace what callers put in or read out of catch-all maps, tuples, and side channels. Make relied-on data part of the named, documented contract and type it where possible. Drop unused extras. |
| **Is this string trick doing a parser's job?** | Replace regex extraction, split chains, and hand-rolled escaping for structured formats with the proper parser, serializer, or encoder. Trace why the workaround exists and verify supported inputs and errors. |
| **What real regression would this assertion catch?** | Prefer checking the expected result to ruling out arbitrary wrong results. Keep negative assertions only when they cover a real failure mode or contract. Remove mocks that bypass the behavior under test. |
| **Would this test fail after a harmless refactor?** | Remove assertions that replay call order, exact logs, metric calls, or other incidental steps unless that detail is part of the contract. Keep coverage of the behavior those steps implement. |
| **Is the name inventing a distinction?** | Use the simplest familiar domain term. Add a qualifier only when it distinguishes something readers actually need to distinguish. |
| **Is brevity making this harder to read?** | Spell out names unless the abbreviation is established and obvious in context. Unpack dense expressions. Delete comments and boilerplate that only restate the code. |

**Before cutting:** Check callers, invariants, boundaries, and tests. Investigate unclear behavior before changing it. Preserve safeguards and tests that catch real failures.

**Report:** Give actionable findings with location, evidence, and impact. Flag uncertainty; skip style preferences. When editing, run focused checks, inspect the final diff, and report what changed and what was verified.
