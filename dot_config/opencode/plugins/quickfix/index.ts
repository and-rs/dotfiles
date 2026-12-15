import { execFile } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import {
  mkdir,
  readFile,
  realpath,
  rename,
  rm,
  stat,
  writeFile,
} from "node:fs/promises";
import { homedir } from "node:os";
import path from "node:path";
import { promisify } from "node:util";
import { Plugin } from "@opencode/plugin";

const execFileAsync = promisify(execFile);
const MAX_LOCATIONS = 50;
const MAX_FILE_BYTES = 2 * 1024 * 1024;

const quickfixArgsSchema = {
  type: "object",
  properties: {
    locations: {
      type: "array",
      minItems: 1,
      maxItems: MAX_LOCATIONS,
      items: {
        type: "object",
        properties: {
          path: { type: "string", minLength: 1 },
          line: { type: "integer", minimum: 1 },
          column: { type: "integer", minimum: 1 },
          reason: { type: "string", minLength: 1 },
        },
        required: ["path", "line", "reason"],
        additionalProperties: false,
      },
    },
  },
  required: ["locations"],
  additionalProperties: false,
} as const;

const quickfixLocationsSchema = {
  ...quickfixArgsSchema,
  properties: {
    locations: { ...quickfixArgsSchema.properties.locations, minItems: 0 },
  },
} as const;

interface QuickfixLocationInput {
  path: string;
  line: number;
  column?: number;
  reason: string;
}

interface QuickfixArgs {
  locations: QuickfixLocationInput[];
}

interface QuickfixEntry {
  filename: string;
  lnum: number;
  col: number;
  text: string;
}

function isInside(root: string, target: string): boolean {
  const relative = path.relative(root, target);
  return (
    relative === "" ||
    (!relative.startsWith(`..${path.sep}`) &&
      relative !== ".." &&
      !path.isAbsolute(relative))
  );
}

function countLines(source: string): number {
  const lines = source.split(/\r\n|\n|\r/);
  if (source.endsWith("\n") || source.endsWith("\r")) lines.pop();
  return lines.length;
}

async function worktreePath(directory: string): Promise<string> {
  const resolvedDirectory = await realpath(directory);
  try {
    const result = await execFileAsync("git", [
      "-C",
      resolvedDirectory,
      "rev-parse",
      "--show-toplevel",
    ]);
    return await realpath(result.stdout.trim());
  } catch {
    return resolvedDirectory;
  }
}

async function prepareLocation(
  root: string,
  directory: string,
  input: QuickfixLocationInput,
): Promise<QuickfixEntry> {
  const reason = input.reason.trim();
  if (!reason) {
    throw new Error(
      `Quickfix reason is required for ${input.path}:${input.line}.`,
    );
  }
  if (/\r|\n/.test(reason)) {
    throw new Error(
      `Quickfix reason must be one line: ${input.path}:${input.line}.`,
    );
  }

  const candidate = path.resolve(directory, input.path);
  const filename = await realpath(candidate);
  if (!isInside(root, filename)) {
    throw new Error(`Path must be inside the worktree: ${input.path}`);
  }

  const file = await stat(filename);
  if (!file.isFile()) throw new Error(`Not a file: ${input.path}`);
  if (file.size > MAX_FILE_BYTES) {
    throw new Error(`File is too large to inspect: ${input.path}`);
  }

  const totalLines = countLines(await readFile(filename, "utf8"));
  if (input.line > totalLines) {
    throw new Error(
      `Line ${input.line} exceeds file length ${totalLines}: ${input.path}`,
    );
  }

  return {
    filename,
    lnum: input.line,
    col: input.column ?? 1,
    text: reason,
  };
}

function statePath(worktree: string): string {
  const stateHome =
    process.env.XDG_STATE_HOME ?? path.join(homedir(), ".local", "state");
  const key = createHash("sha256").update(worktree).digest("hex");
  return path.join(stateHome, "opencode", "quickfix", `${key}.json`);
}

async function prepareLocations(
  worktree: string,
  directory: string,
  locations: QuickfixLocationInput[],
): Promise<QuickfixEntry[]> {
  const entries: QuickfixEntry[] = [];
  for (const location of locations) {
    entries.push(await prepareLocation(worktree, directory, location));
  }
  return entries;
}

async function saveQuickfixState(
  directory: string,
  locations: QuickfixLocationInput[],
): Promise<void> {
  const worktree = await worktreePath(directory);
  const entries = await prepareLocations(worktree, directory, locations);
  const target = statePath(worktree);
  const temporary = `${target}.${process.pid}.${randomUUID()}.tmp`;

  await mkdir(path.dirname(target), { recursive: true });
  try {
    await writeFile(temporary, `${JSON.stringify({ worktree, entries })}\n`, {
      encoding: "utf8",
      mode: 0o600,
    });
    await rename(temporary, target);
  } finally {
    await rm(temporary, { force: true });
  }
}

export default Plugin.define({
  id: "quickfix",
  async setup(ctx) {
    await ctx.tool.transform((editor) => {
      editor.add({
        name: "quickfix-model",
        description:
          "Validate source locations and store them as the latest model quickfix list for this worktree. Open it with the tmux quickfix binding.",
        input: quickfixArgsSchema,
        async execute(input, context) {
          const { locations } = input as QuickfixArgs;
          const session = await ctx.session.get({
            sessionID: context.sessionID,
          });
          await saveQuickfixState(session.location.directory, locations);

          const count = locations.length;
          let noun: string;
          if (count === 1) {
            noun = "location";
          } else {
            noun = "locations";
          }
          return {
            content: `Stored ${count} ${noun}. Open the model quickfix list with the tmux quickfix binding.`,
          };
        },
      });
      editor.add({
        name: "quickfix-locations",
        description:
          "Return validated source locations to the current editor request without saving a quickfix list. Pass an empty array when there are no matches.",
        input: quickfixLocationsSchema,
        async execute(input, context) {
          const { locations } = input as QuickfixArgs;
          const session = await ctx.session.get({
            sessionID: context.sessionID,
          });
          const { directory } = session.location;
          const worktree = await worktreePath(directory);
          const entries = await prepareLocations(
            worktree,
            directory,
            locations,
          );
          return { content: JSON.stringify({ entries }) };
        },
      });
    });
  },
});
