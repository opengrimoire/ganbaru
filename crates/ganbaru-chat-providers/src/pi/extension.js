/**
 * The Pi extension that Ganbaru loads into each session it starts.
 *
 * It asks Ganbaru before every tool call, and it registers the tools of Ganbaru's own MCP server
 * in a conversation. It holds no policy: the driver decides, and a call without a clear yes does
 * not run. It uses only documented extension interfaces.
 */

/** The title that marks a dialog as a tool call check instead of a question for the person. */
const TOOL_CALL_TITLE = "ganbaru.tool_call.v1";
/** The status key that tells the driver that the check is in place. */
const READY_STATUS_KEY = "ganbaru";
const MCP_PROTOCOL_VERSION = "2025-06-18";

const settings = takeSettings();

/** Reads the launch values and removes them, so that no command of the session inherits them. */
function takeSettings() {
  const take = (name) => {
    const value = process.env[name];
    delete process.env[name];
    return value;
  };
  return {
    ready: take("GANBARU_PI_READY"),
    hostUrl: take("GANBARU_PI_HOST_URL"),
    hostToken: take("GANBARU_PI_HOST_TOKEN"),
    hostPrefix: take("GANBARU_PI_HOST_PREFIX"),
  };
}

/** A minimal MCP client for Ganbaru's server on this device. */
function hostClient() {
  let nextId = 0;
  let sessionId;

  async function post(message, signal) {
    const response = await fetch(settings.hostUrl, {
      method: "POST",
      redirect: "error",
      signal,
      headers: {
        accept: "application/json, text/event-stream",
        authorization: `Bearer ${settings.hostToken}`,
        "content-type": "application/json",
        ...(sessionId ? { "mcp-session-id": sessionId } : {}),
      },
      body: JSON.stringify({ jsonrpc: "2.0", ...message }),
    });
    const body = await response.text();
    if (!response.ok) throw new Error(`Ganbaru tools answered with HTTP ${response.status}`);
    sessionId = response.headers.get("mcp-session-id") ?? sessionId;
    return body;
  }

  /** The answer to request `id` in a JSON body or in the events of a stream. */
  function answer(body, id) {
    const messages = body.trimStart().startsWith("{")
      ? [JSON.parse(body)]
      : body
          .split(/\r?\n/)
          .filter((line) => line.startsWith("data:") && line.slice(5).trim())
          .map((line) => JSON.parse(line.slice(5)));
    const message = messages.find((candidate) => candidate.id === id);
    if (!message) throw new Error("Ganbaru tools sent no answer");
    if (message.error) throw new Error(String(message.error.message));
    return message.result;
  }

  return {
    async request(method, params, signal) {
      const id = ++nextId;
      return answer(await post({ id, method, params }, signal), id);
    },
    async notify(method) {
      await post({ method });
    },
  };
}

/** Registers every tool of Ganbaru's server under the name that its grants use. */
async function registerHostTools(pi) {
  const client = hostClient();
  await client.request("initialize", {
    protocolVersion: MCP_PROTOCOL_VERSION,
    capabilities: {},
    clientInfo: { name: "ganbaru", version: "1" },
  });
  await client.notify("notifications/initialized");
  let cursor;
  do {
    const page = await client.request("tools/list", cursor ? { cursor } : {});
    for (const tool of page.tools) {
      pi.registerTool({
        name: `${settings.hostPrefix}${tool.name}`,
        label: tool.title ?? tool.name,
        description: tool.description ?? tool.name,
        parameters: tool.inputSchema,
        async execute(_toolCallId, params, signal) {
          const result = await client.request(
            "tools/call",
            { name: tool.name, arguments: params },
            signal,
          );
          return { content: result.content, details: {}, isError: result.isError === true };
        },
      });
    }
    cursor = page.nextCursor;
  } while (cursor);
}

export default async function ganbaru(pi) {
  pi.on("tool_call", async (event, ctx) => {
    const call = JSON.stringify({
      toolCallId: event.toolCallId,
      parentToolCallId: event.parentToolCallId,
      toolName: event.toolName,
      input: event.input,
    });
    const allowed = await ctx.ui.confirm(TOOL_CALL_TITLE, call, { signal: ctx.signal });
    if (allowed === true) return undefined;
    return { block: true, reason: "This tool call was not approved." };
  });
  if (settings.hostUrl) await registerHostTools(pi);
  // The driver sends no prompt before it sees this value.
  pi.on("session_start", (_event, ctx) => ctx.ui.setStatus(READY_STATUS_KEY, settings.ready));
}
