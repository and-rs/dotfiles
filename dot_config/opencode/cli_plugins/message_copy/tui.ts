import { Plugin } from "@opencode/plugin/tui";
import {
  createClipboard,
  createHostClipboard,
  createRendererClipboardAdapter,
} from "@opentui/core";
import { copyResponse } from "./copy_response";

export default Plugin.define({
  id: "message-copy",
  setup(context) {
    const controller = new AbortController();
    const clipboard = createClipboard({
      host: createHostClipboard(),
      terminal: createRendererClipboardAdapter(context.renderer),
    });
    let copying = false;

    async function copy(mode: "response" | "code") {
      if (copying) return;
      copying = true;
      try {
        await copyResponse(context, clipboard, controller.signal, mode);
      } finally {
        copying = false;
      }
    }

    const enabled = () =>
      context.ui.router.current().type === "session" && !copying;

    context.keymap.layer(() => ({
      mode: "global",
      commands: [
        {
          id: "message-copy.pick",
          title: "Copy an agent response",
          palette: true,
          slash: { name: "copy-response" },
          enabled,
          run: () => copy("response"),
        },
        {
          id: "message-copy.code",
          title: "Copy a code block from the latest reply",
          bind: "ctrl+y",
          palette: true,
          slash: { name: "copy-code" },
          enabled,
          run: () => copy("code"),
        },
      ],
      bindings: ["message-copy.pick", "message-copy.code"],
    }));

    return () => {
      controller.abort();
      return clipboard.dispose();
    };
  },
});
