# Use llx in your editor

Run the same Localix CLI agent in Zed, VS Code or any client that can start an Agent Client
Protocol (ACP) agent. The editor launches `llx acp` directly; there is no daemon, port or relay
to set up.

## Before connecting

1. [Install llx](install.md) 0.7.0 or later and check that `llx acp --help` works.
2. Sign in once. The editor offers it when you open the first thread (OpenRouter or ChatGPT in the
   browser, or a terminal sign-in), or run `llx` and `/login` in a terminal beforehand. Editor
   sessions use the saved choice. For a local model that needs no sign-in, add provider and model
   flags to the editor's arguments: `["acp", "--provider", "ollama", "-m", "qwen3:8b"]`.
3. Get the executable path with `command -v llx`. Paste the absolute path into your editor when
   it does not share your terminal's `PATH`. Do not put credentials in project settings.

For a first run, open a project and send: “Read the README and summarize the project in two
sentences. Do not change files.” To enforce read-only operation, use
`["acp", "--mode", "plan"]`.

## Zed

1. Open **Settings → AI → General → External Agents**. Choose **Add Agent → Add Custom Agent**.
2. Set **Agent Name** to `Localix CLI`, **Command** to your `llx` path, and **Arguments** to `acp`.
   No extra environment variables are needed when you have already signed in to `llx`.
3. Open the **Agent Panel** and start a **new** thread with **Localix CLI**.

If Zed opens `settings.json`, merge this entry into your user settings (keep any existing agents):

```json
{
  "agent_servers": {
    "Localix CLI": {
      "type": "custom",
      "command": "/absolute/path/to/llx",
      "args": ["acp"]
    }
  }
}
```

Replace any previous `localixd` command and remove `--embedded` and `LOCALIXD_HOME` from that
agent's entry. ACP v1 works without an experimental feature flag.

## VS Code

### Localix Code for VS Code

[Localix Code for VS Code](https://github.com/localixai/localix-code/releases) is the lab's own
chat for VS Code, Cursor and Windsurf. It runs agents through
[localixd](https://localixd.localix.ai), which it downloads and checks by signature on first use.

1. Take `code-<version>.vsix` from the newest `vscode-v` release and run
   **Extensions: Install from VSIX…**.
2. Add `llx` to localixd's agents. Put this entry in `~/.localixd/harnesses.toml` (create the file
   if it is not there):

   ```toml
   [[harness]]
   id = "llx"
   name = "Localix CLI"
   argv = ["llx", "acp"]
   requires = [{ command = "llx" }]
   ```

   If `llx` is not on the daemon's `PATH`, put its absolute path (`command -v llx`) first in
   `argv`.
3. Open the Localix Code view and pick **Localix CLI** in the chat's agent menu.

### ACP Client

The [ACP Client extension](https://marketplace.visualstudio.com/items?itemName=formulahendry.acp-client)
(`formulahendry.acp-client`) starts `llx acp` itself, without localixd. It adds a separate ACP
panel; `llx` is not registered as a Copilot agent or an MCP server.

1. Install **ACP Client** from VS Code's Extensions view.
2. Run **Preferences: Open User Settings (JSON)**. Merge this into your settings:

   ```json
   {
     "acp.agents": {
       "Localix CLI": {
         "command": "/absolute/path/to/llx",
         "args": ["acp"]
       }
     },
     "acp.autoApprovePermissions": "ask",
     "acp.logTraffic": false
   }
   ```

3. Open the **ACP Client** view in the Activity Bar and select **Localix CLI**, or run
   **ACP: Connect to Agent** from the Command Palette. Open a folder before sending the first
   prompt.

## Check the connection without an editor

This sends a one-shot prompt from the current directory. It checks the same ACP process,
working directory and saved model as an editor:

```sh
npx --yes acpx@0.22.0 --agent 'llx acp --mode plan' \
  exec 'Read the README and summarize the project in two sentences.'
```

For another ACP client, configure the executable as `llx` and pass `acp` as one argument.
The client and agent negotiate v1 or v2 automatically.

## In the thread

- **Mode, model and reasoning:** the thread's selectors change them from the next message on.
  `plan` is read-only, `bypass` runs everything without asking. A model chosen here is saved for
  the next `llx` session too.
- **Commands:** type `/` for `/init`, `/diff`, `/status`, `/usage` and `/mode`.
- **Agents:** when the agent starts agents of its own, an editor that shows subagents lists each
  one with its task, its work and its state, and asks you on its behalf. You can stop one; it
  stays in the list.

## Local MCP tools

If the client forwards a local stdio MCP server, `llx` connects to it on the first prompt and
can list and call its tools. Configure the server in the client, not in `llx`. When testing a
local server, ask “List your connected MCP servers and show each one's tools.” The child runs
under [the session's normal mode and command rules](modes.md). For example, a server that needs
network access does not get it from the default sandbox just because it came from an editor.
Connection settings are not carried across sessions. See the [ACP reference](reference.md#llx-acp)
for the stdio format and limits.

## If it does not connect

- **Agent could not start:** use the absolute executable path and check `llx acp --help`.
- **Sign-in required:** pick a sign-in the editor offers, or run `llx` and `/login` on the machine
  that runs the editor's agent process.
- **Old agent or settings:** start a new thread after changing the command or arguments.
- **Unsupported MCP transport:** remove any HTTP or SSE MCP servers from the servers forwarded
  to this agent. They can still be used by the editor separately.
