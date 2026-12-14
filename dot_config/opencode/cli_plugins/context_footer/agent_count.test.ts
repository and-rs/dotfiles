import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { runningAgents } from "./agent_count";

type Status = "idle" | "running";

describe("running agents count", () => {
  it("recalculates for the current session's root family, excluding the root and other sessions", () => {
    const running = new Set(["root", "child", "grandchild", "other-child"]);
    const roots = new Map([
      ["child", "root"],
      ["idle-child", "root"],
      ["grandchild", "root"],
      ["other-child", "other-root"],
    ]);
    const families = new Map([
      ["root", ["root", "child", "idle-child", "grandchild"]],
      ["other-root", ["other-root", "other-child"]],
    ]);
    const sessions = {
      root: (id: string) => roots.get(id) ?? id,
      family: (id: string) => families.get(id) ?? [],
      status(id: string): Status {
        if (running.has(id)) return "running";
        return "idle";
      },
    };

    assert.equal(runningAgents(sessions, "root"), 2);
    assert.equal(runningAgents(sessions, "child"), 2);
    assert.equal(runningAgents(sessions, "grandchild"), 2);
    assert.equal(runningAgents(sessions, "other-root"), 1);
    assert.equal(runningAgents(sessions, "other-child"), 1);
    assert.equal(runningAgents(sessions, undefined), 0);
  });

  it("recalculates as family members start, finish, and restart", () => {
    const running = new Set<string>();
    const family = ["root", "child", "late-child"];
    const sessions = {
      root: () => "root",
      family: () => family,
      status(id: string): Status {
        if (running.has(id)) return "running";
        return "idle";
      },
    };

    assert.equal(runningAgents(sessions, "child"), 0);
    running.add("child");
    assert.equal(runningAgents(sessions, "child"), 1);
    running.delete("child");
    assert.equal(runningAgents(sessions, "child"), 0);
    running.add("child");
    running.add("late-child");
    assert.equal(runningAgents(sessions, "child"), 2);
    running.add("root");
    assert.equal(runningAgents(sessions, "child"), 2);
    running.delete("late-child");
    assert.equal(runningAgents(sessions, "child"), 1);
  });
});
