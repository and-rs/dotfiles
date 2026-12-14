import { Plugin } from "@opencode/plugin/tui";
import type { ColorInput } from "@opentui/core";
import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  Show,
} from "solid-js";
import stringWidth from "string-width";
import { runningAgents } from "./agent_count";
import { branchMarqueeCycleLength, branchMarqueeFrame } from "./branch_marquee";
import { compactPath } from "./text_width";

const spinnerWidth = 2;
const titleWidthReserve = 24;
const pathWidthLimit = 24;
const branchWidthLimit = 12;
const branchScrollInterval = 200;
const locationMinWidth = 70;

function randomSpinnerFrame() {
  // Sample the Unicode box-drawing block (U+2500–U+257F).
  return Array.from({ length: spinnerWidth }, () =>
    String.fromCharCode(0x2500 + Math.floor(Math.random() * 128)),
  ).join("");
}

function TurnSpinner() {
  const [frame, setFrame] = createSignal(randomSpinnerFrame());
  const timer = setInterval(() => {
    setFrame(randomSpinnerFrame());
  }, 50);
  onCleanup(() => clearInterval(timer));

  return <>{frame()}</>;
}

function formatTokens(tokens: number): string {
  if (tokens >= 1_000_000) {
    return `${(tokens / 1_000_000).toFixed(1)}M`;
  }
  if (tokens >= 1_000) {
    return `${(tokens / 1_000).toFixed(1)}K`;
  }
  return tokens.toString();
}

function BranchTicker(props: { branch: string; maxWidth: number }) {
  const [offset, setOffset] = createSignal(0);
  const frame = () =>
    branchMarqueeFrame(props.branch, props.maxWidth, offset());

  createEffect(() => {
    const branch = props.branch;
    const width = props.maxWidth;
    setOffset(0);
    if (stringWidth(branch) <= width) return;

    const cycleLength = branchMarqueeCycleLength(branch);
    const timer = setInterval(() => {
      setOffset((current) => (current + 1) % cycleLength);
    }, branchScrollInterval);
    onCleanup(() => clearInterval(timer));
  });

  return <>{frame()}</>;
}

const noBranchLabelWidth = stringWidth(" Ρ ·  (no branch) ");
const branchLabelWidth = stringWidth(" Ρ ·  () ");

function FooterLocation(props: {
  path: string;
  branch: string | undefined;
  width: number;
  bg: ColorInput;
  fg: ColorInput;
}) {
  const noBranchPath = () =>
    compactPath(
      props.path,
      Math.min(pathWidthLimit, props.width - noBranchLabelWidth),
    );

  return (
    <Show when={props.width > noBranchLabelWidth}>
      <text bg={props.bg} fg={props.fg} wrapMode="none">
        <Show
          when={props.branch}
          fallback={` Ρ · ${noBranchPath()} (no branch) `}
        >
          {(branch: () => string) => {
            const availableWidth = () => props.width - branchLabelWidth;
            const path = () =>
              compactPath(
                props.path,
                Math.min(pathWidthLimit, Math.floor(availableWidth() * 0.6)),
              );
            const branchWidth = () =>
              Math.max(
                1,
                Math.min(
                  branchWidthLimit,
                  availableWidth() - stringWidth(path()),
                ),
              );

            return (
              <>
                {` Ρ · ${path()} (`}
                <BranchTicker branch={branch()} maxWidth={branchWidth()} />
                {`) `}
              </>
            );
          }}
        </Show>
      </text>
    </Show>
  );
}

export default Plugin.define({
  id: "context-footer",
  setup(context) {
    context.ui.slot({
      replace: "prompt.footer",
      render: (props) => {
        const textColor = context.theme.background.raised.high;
        const backgroundColor = context.theme.text.feedback.info.base;
        const [width, setWidth] = createSignal(0);
        const session = createMemo(() => {
          if (props.sessionID) return context.data.session.get(props.sessionID);
        });
        const sessionLocation = createMemo(
          () =>
            session()?.location ??
            context.location ??
            context.data.location.default(),
        );
        createEffect(() => {
          const location = sessionLocation();
          void Promise.all([
            context.data.location.model.sync(location),
            context.data.location.vcs.sync(location),
          ]).catch((error: unknown) => {
            context.ui.toast.show({
              title: "Context footer",
              message: `Failed to load location data: ${String(error)}`,
              variant: "error",
            });
          });
        });
        const title = () => session()?.title || "New session";
        const titleWidth = () =>
          Math.min(titleWidthReserve, stringWidth(title()));

        const stats = createMemo(() => {
          if (!props.sessionID) return;
          const messages = context.data.session.message.list(props.sessionID);
          let end = messages.length;
          const revert = session()?.revert;
          if (revert) {
            const revertedMessage = messages.findIndex(
              (message) => message.id === revert.messageID,
            );
            if (revertedMessage !== -1) end = revertedMessage;
          }

          for (let index = end - 1; index >= 0; index--) {
            const message = messages[index];
            if (
              message?.type === "compaction" &&
              message.status === "completed"
            ) {
              return;
            }
            if (message?.type !== "assistant" || !message.tokens) continue;

            const { input, output, reasoning, cache } = message.tokens;
            const tokens =
              input + output + reasoning + cache.read + cache.write;
            if (tokens <= 0) continue;

            const { providerID, id } = message.model;
            const model = context.data.location.model
              .list(sessionLocation())
              ?.find(
                (entry) => entry.providerID === providerID && entry.id === id,
              );
            const contextWindow = model?.limit.context;
            if (!contextWindow || contextWindow <= 0) return;

            const percentage = Math.round((tokens / contextWindow) * 100);
            return ` Σ · ${formatTokens(tokens)} / ${formatTokens(contextWindow)} (${percentage}%) `;
          }
        });

        const branch = () =>
          context.data.location.vcs.info(sessionLocation())?.branch.current;
        const path = () => context.ui.format.path(sessionLocation().directory);
        const isRunning = () => {
          if (!props.sessionID) return false;
          return context.data.session.status(props.sessionID) === "running";
        };
        const statusWidth = () => {
          if (isRunning()) return spinnerWidth + 2;
          return stringWidth(" β ");
        };
        const agentsLabel = createMemo(() => {
          const count = runningAgents(context.data.session, props.sessionID);
          if (count === 0) return;
          if (count === 1) return " 1 agent ";
          return ` ${count} agents `;
        });
        const agentsWidth = () => {
          const label = agentsLabel();
          if (!label) return 0;
          return stringWidth(label) + 1;
        };
        const visibleStats = () => {
          const value = stats();
          if (
            value &&
            width() >=
              statusWidth() +
                titleWidth() +
                agentsWidth() +
                stringWidth(value) +
                2
          ) {
            return value;
          }
        };
        const locationWidth = () => {
          if (width() < locationMinWidth) return 0;
          return (
            width() -
            statusWidth() -
            titleWidth() -
            agentsWidth() -
            stringWidth(visibleStats() ?? "") -
            3
          );
        };

        return (
          <box
            flexDirection="row"
            justifyContent="space-between"
            width="100%"
            gap={1}
            onSizeChange={function () {
              setWidth(this.width);
            }}
          >
            <box
              flexDirection="row"
              flexGrow={1}
              flexShrink={1}
              minWidth={0}
              gap={1}
            >
              <text
                bg={textColor}
                fg={backgroundColor}
                wrapMode="none"
                flexShrink={0}
              >
                {" "}
                <Show when={isRunning()} fallback="β">
                  <TurnSpinner />
                </Show>{" "}
              </text>

              <Show when={agentsLabel()}>
                {(label: () => string) => (
                  <text
                    bg={textColor}
                    fg={backgroundColor}
                    wrapMode="none"
                    flexShrink={0}
                  >
                    {label()}
                  </text>
                )}
              </Show>

              <text
                fg={backgroundColor}
                wrapMode="none"
                truncate
                flexGrow={1}
                flexShrink={1}
                minWidth={0}
              >
                {title()}
              </text>
            </box>

            <box
              flexDirection="row"
              justifyContent="flex-end"
              flexShrink={0}
              gap={1}
            >
              <Show when={visibleStats()}>
                {(value: () => string) => (
                  <text bg={textColor} fg={backgroundColor} wrapMode="none">
                    {value()}
                  </text>
                )}
              </Show>
              <FooterLocation
                path={path()}
                branch={branch()}
                width={locationWidth()}
                bg={textColor}
                fg={backgroundColor}
              />
            </box>
          </box>
        );
      },
    });
  },
});
