import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { Model, Plugin } from "@opencode/plugin";

const poolPath = join(homedir(), ".config", "opencode", "delegate_models");

export default Plugin.define({
  id: "delegate_pool",
  async setup(ctx) {
    const text = await readFile(poolPath, "utf8").catch(
      (error: NodeJS.ErrnoException) => {
        if (error.code === "ENOENT") return "";
        throw error;
      },
    );
    const references = new Set(text.split(/\r?\n/).map((line) => line.trim()));
    const workers = [...references].flatMap((reference) => {
      if (!/^[\w.-]+\/[\w.@:-]+(?:\/[\w.@:-]+)*$/.test(reference)) return [];
      const separator = reference.indexOf("/");
      return [
        {
          agentID: `delegate_worker/${reference}`,
          reference,
          providerID: reference.slice(0, separator),
          id: reference.slice(separator + 1),
        },
      ];
    });

    const availableWorkers = async () => {
      const { data: models } = await ctx.model.list();
      const available = new Set(
        models
          .filter(
            (model) =>
              (!("type" in model) || model.type === "chat") &&
              model.enabled &&
              model.capabilities.tools &&
              model.capabilities.output.includes("text"),
          )
          .map((model) => `${model.providerID}/${model.id}`),
      );
      return workers.filter((worker) => available.has(worker.reference));
    };

    await ctx.agent.transform((editor) => {
      for (const worker of workers) {
        editor.update(worker.agentID, (agent) => {
          agent.mode = "subagent";
          agent.description = `Delegate worker using ${worker.reference} for investigation, implementation, and verification.`;
          agent.model = {
            providerID: Model.Ref.fields.providerID.make(worker.providerID),
            id: Model.ID.make(worker.id),
          };
        });
      }
    });

    await ctx.session.hook("context", async ({ agent, model, system }) => {
      if (agent !== "delegate") return;
      const available = await availableWorkers();
      const sameProvider = available.filter(
        (worker) => worker.providerID === model.providerID,
      );
      const otherProviders = available.filter(
        (worker) => worker.providerID !== model.providerID,
      );
      const workerIDs = (group: typeof workers) =>
        group.map((worker) => worker.agentID).join(", ") || "none";
      system.push({
        type: "text",
        text: [
          `Delegate workers currently available, in pool order within each group:`,
          `Same provider (${model.providerID}): ${workerIDs(sameProvider)}.`,
          `Other selected providers: ${workerIDs(otherProviders)}.`,
        ].join("\n"),
      });
    });

    await ctx.permission.hook("evaluate", async (event) => {
      if (
        event.agent !== "delegate" ||
        event.action !== "subagent" ||
        event.effect === "deny"
      )
        return;
      const available = new Set(
        (await availableWorkers()).map((worker) => worker.agentID),
      );
      if (event.resources.every((resource) => available.has(resource))) return;
      event.effect = "deny";
      event.message =
        "That worker is not available in the active delegate model pool.";
    });

    await ctx.session.hook("model.request", ({ agent, kind, model }) => {
      if (kind !== "primary" || !agent.startsWith("delegate_worker/")) return;
      const worker = workers.find((entry) => entry.agentID === agent);
      if (worker?.reference === `${model.providerID}/${model.id}`) return;
      throw new Error(
        "Delegate workers must use their pinned model from the pool.",
      );
    });
  },
});
