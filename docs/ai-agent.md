# AI Agent Integration (MCP and CLI)

Luna Land includes a local Model Context Protocol (MCP) server and command-line interface. You can connect coding agents like Antigravity, Claude Code, or Cursor so they notify you on the Dynamic Island or drop finished build outputs straight into your Phone Transfer shelf.

## MCP server configuration

Add Luna Land to your agent's MCP configuration file (or copy the exact path straight from the **AI Agent** page inside the Luna Land desktop app):

```json
{
  "mcpServers": {
    "luna-land": {
      "command": "C:\\Users\\<YOUR_USER>\\AppData\\Local\\Programs\\Luna Land\\Luna Land.exe",
      "args": ["--mcp"]
    }
  }
}
```

## Available MCP tools

| Tool | Purpose |
| --- | --- |
| `lunare_drop_file` | Copies a local file into the Phone Transfer shelf and optionally opens the Transfer tab with QR |
| `lunare_send_note` | Sends a link, build summary, or short snippet to Phone Transfer notes |
| `lunare_set_activity` | Displays a live task title, detail, and percentage progress bar inside the Dynamic Island |
| `lunare_clear_activity` | Clears the active agent progress indicator and optionally shows a completion toast |

## CLI commands

You can also invoke Luna Land from PowerShell, batch files, or build scripts without MCP:

```powershell
# Drop a finished build onto the Phone Transfer shelf and open the QR tab
"Luna Land.exe" send .\app-release.apk --open

# Show live progress inside the Dynamic Island
"Luna Land.exe" status -t "Building" -d "Compiling release" -p 75

# Clear the progress indicator when done
"Luna Land.exe" status --clear -m "Build complete"

# Send a quick notification toast
"Luna Land.exe" toast -t "Agent" "Tests passed"

# Send a note or URL to Phone Transfer
"Luna Land.exe" note "https://lunare.web.id/luna-land"
```
