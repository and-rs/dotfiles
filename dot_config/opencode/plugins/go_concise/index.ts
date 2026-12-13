import { Plugin } from "@opencode/plugin";

export default Plugin.define({
  id: "go_concise",
  async setup(ctx) {
    await ctx.session.hook(
      "context",
      ({ system }) => {
        system.push({
          type: "text",
          text: [
            "# Required response style",
            "Start with the answer or outcome. Default to one sentence. Limit your prose to 60 words and at most 3 sentences or 3 bullets, including for explanations, recommendations, and open-ended questions. Select the most important points instead of trying to cover every angle.",
            'Example: "Why did the deploy fail?" → "The deploy failed because the health check timed out. Fix the startup error in the logs before retrying."',
            "Use more space when the user explicitly requests detail, a specific format, or a full deliverable. Give them everything they asked for. Include any caveat that would materially change their decision.",
            "Skip headings on short replies, introductions, recaps, and offers to help. During tool work, only comment on a material discovery, blocker, or decision.",
          ].join("\n\n"),
        });
      },
      { providerID: "opencode-go" },
    );
  },
});
