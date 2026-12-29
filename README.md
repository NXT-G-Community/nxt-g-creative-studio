<img src="src-tauri/icons/icon.png" alt="NXT-G Creative Studio logo" width="96">

# NXT-G Creative Studio

A design studio for your own [Penpot](https://penpot.app) server, as a Windows application. Penpot opens, draws and
saves the files; Home, the editor panels, team pages and presentations are screens of our own.

- **Workspaces.** Several servers and accounts side by side, each with its own login.
- **Editor.** Layers, components, libraries, design tokens, prototype, inspect, comments, versions, presentations.
- **Light and dark.** Choose a theme, or follow the one of Windows.
- **Fonts.** The fonts of your computer work in your designs without uploading them.
- **Import.** `.fig` files become Penpot files on your computer, without a detour through another service.
- **Work offline.** A studio without a server, for files that stay on your computer.
- **Claude.** An MCP server for Claude Code and Claude Desktop that reads and draws in the open design.

<img src="docs/images/editor.png" alt="The editor with three screens of a travel app: layers on the left, tools at the bottom, design settings on the right">

| Start window | Home |
|---|---|
| <img src="docs/images/start.png" alt="The start window with one workspace, a place to drop .fig files, and the connection to Claude"> | <img src="docs/images/home.png" alt="Home of a team with three projects and six design files"> |

| Prototype | Presentation |
|---|---|
| <img src="docs/images/prototype.png" alt="Two connections between three screens, with the interaction of the chosen picture on the right"> | <img src="docs/images/presentation.png" alt="A presentation of the second screen, with all four screens listed on the left"> |

| Dark theme |
|---|
| <img src="docs/images/dark.png" alt="The editor in the dark theme, with the same three screens"> |

These are the real screens of version 2.4.1, pictured in development builds. The team and its designs are samples.

This is a vibe coder's product: the ideas and decisions come from a person, and the code was written with AI, using
Claude Code.

NXT-G Creative Studio is an independent project. It is not made, endorsed or supported by Penpot, Kaleidos, Figma,
Anthropic or Microsoft. Their names only say what it works with.

## Before you start

| You need | |
|---|---|
| Windows 10 or 11, 64-bit | With the WebView2 runtime, which is part of Windows 11. Linux builds are for development only |
| Penpot **2.20.0** | On your own server. Penpot explains [how to host it](https://help.penpot.app/technical-guide/getting-started/) |

**The version matters.** Our screens rely on the inside of Penpot 2.20.0. On any other version, the application shows
Penpot's own pages instead, and that way has hardly been tested: a design may not open. This includes design.penpot.app
when it runs another version.

What nobody has tried so far: Windows 10, two people in one file at the same time, and real full screen in a
presentation.

## Install

There is no finished setup to download yet. It will appear under [Releases](../../releases). Until then, build the
application [from source](#build-from-source).

The setup will not be signed with a Windows certificate at first, so Windows will warn before it starts. Only take it
from the Releases page of this repository, and compare its checksum with the one listed there.

1. Start the application and choose "Add workspace".
2. Enter the address of your Penpot server, for example `https://penpot.example.com`, and save.
3. Open the workspace and sign in with your Penpot account.

Add only servers that you trust. The pages of a workspace can read the fonts installed on your computer;
[SECURITY.md](SECURITY.md) says what else to know.

## Import `.fig` files

Drop files on the launcher, or click "Choose files" there. In a workspace, choose Import on Home. The `.fig` format has
no public description and can change at any time, so expect differences and check the result. Import only files that you
are allowed to use. The preview names fonts that are missing: install them, choose Quit in the tray menu, and start the
application again.

Penpot gives a font that you upload to a team a new id. For people who use Penpot in a browser, upload the font on the
Fonts page and choose it again for the text.

## Work with Claude

The Penpot server needs the flag `enable-mcp`. "Work offline" needs neither the flag nor a key.

1. In a workspace open Settings, Access, and switch on "Claude works in your files".
2. Open a design file, click Claude in the toolbar at the bottom, then Connect.
3. Connect your Claude client, once:

   **Claude Code:** click Connect in the Claude box of the launcher, copy the command under Claude Code, and run it once
   in a terminal. It contains the right path, also for a copy that you built yourself.

   **Claude Desktop:** click "Copy Claude config" in the launcher, paste it under Settings, Developer, Edit Config, and
   start Claude Desktop again. If the file already has `mcpServers`, add only the entry `nxt-g-creative-studio`, as in
   [claude_desktop_config.example.json](claude_desktop_config.example.json).

Then ask, for example, "Create a 320 by 200 frame named Card with a title and a button, then show me a screenshot."
Claude draws and deletes without a further question from the application. Undo in the editor takes back what it changed
on a page. Pages and files that it created have to be deleted by hand.

| Message | Meaning |
|---|---|
| `APP_NOT_RUNNING` | The application is not running and could not be started. Start it and try again |
| `CANVAS_OFFLINE` | No design file is open in that workspace, or it is not connected. The message says what to do |
| `WORKSPACE_NOT_FOUND` | The `workspace_id` is not in the list. Call `list_workspaces` first |

To let Claude draw on the server while no window is open, see [studio-mcp](studio-mcp/README.md).

## Privacy

The application has no telemetry and no account of its own. It contacts the servers that you add, and:

- **Google Fonts**, only while you work offline and a design uses such a font for the first time. Google receives the
  name of the font and the internet address of your computer.
- **An address for new versions**, only in copies that were built with one. You can switch this off in Settings.
- **Microsoft**, on Windows: the web view checks the addresses of workspace pages and downloads with SmartScreen, as the
  Edge browser does.

What Claude reads, such as layers, texts, screenshots and the names and addresses of your workspaces, goes to your
Claude client and from there to its provider. When you sign in, the application marks Penpot's welcome windows, release
notes and promotion banner as seen in your Penpot profile.

| Data | Windows | Linux |
|---|---|---|
| Workspaces, MCP token | `%APPDATA%\dev.nxt-g.creative-studio` | `~/.config/dev.nxt-g.creative-studio` |
| Logins, offline files, downloaded fonts, logs | `%LOCALAPPDATA%\dev.nxt-g.creative-studio` | `~/.local/share/dev.nxt-g.creative-studio` |

## Build from source

You need Rust 1.94 or newer, `cargo install tauri-cli --locked`, and:

- **Windows:** Visual Studio Build Tools with "Desktop development with C++". So far the application has only been built
  on Linux, so tell us when something fails here.
- **Debian or Ubuntu:** `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev build-essential`

Build both programs once, so that the connection for Claude lies next to the application:

```bash
cargo build --manifest-path src-tauri/Cargo.toml --bins
```

Then start the application. It starts again when a Rust file or a script for the workspace pages changes:

```bash
cargo tauri dev
```

Run the tests:

```bash
cargo test --manifest-path src-tauri/Cargo.toml
```

"Work offline" uses the original Penpot 2.20.0 editor, about 100 MB, which is not part of this repository. This fetches
it from Penpot's Docker image; Docker is needed, a running Penpot is not:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-offline-frontend.ps1 -Output "$env:LOCALAPPDATA\dev.nxt-g.creative-studio\penpot-frontend"
```

```bash
scripts/fetch-offline-frontend.sh --output ~/.local/share/dev.nxt-g.creative-studio/penpot-frontend
```

A build of your own uses the same folders as an installed copy, so it sees the same workspaces and files. Only one copy
runs at a time: choose Quit in the tray menu of the other one first. Closing its windows is not enough.

| Folder | Content |
|---|---|
| `src-tauri/` | Rust: windows, local proxy, `.fig` converter, offline studio, MCP server |
| `launcher-ui/` | The launcher, the setup window, and in `studio/` the screens that run in front of Penpot |
| `studio-mcp/` | A separate MCP server that draws in Penpot files on the server, without a window |
| `installer/`, `scripts/` | The Windows setup and tools for building |

[CONTRIBUTING.md](CONTRIBUTING.md) says how to help, and [docs/RELEASING.md](docs/RELEASING.md) how a setup is made.

## When something does not work

- **A login page comes back again and again.** A workspace with custom HTTP headers runs through a local proxy. After
  three returns within a minute the window stays at the real address: Penpot works there, but without local fonts and
  Claude. The header is then usually wrong or not accepted.
- **A company proxy.** Workspaces with custom headers, the server check, and Google Fonts understand only a fixed proxy
  address, not a configuration script (PAC). In that case set `HTTPS_PROXY` for the application.
- **The log** is `%LOCALAPPDATA%\dev.nxt-g.creative-studio\logs\studio.log`, or on Linux
  `~/.local/share/dev.nxt-g.creative-studio/logs/studio.log`. `RUST_LOG=debug` makes it more detailed. Remove server
  addresses and names before you post parts of it.

## Licence

The source code is available under the [Mozilla Public License 2.0](LICENSE). [NOTICE](NOTICE) names the parts that come
from others. The name NXT-G Creative Studio and its logo are not covered by the licence: please use your own for changed
versions that you give out.

