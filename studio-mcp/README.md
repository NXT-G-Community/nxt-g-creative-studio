# NXT-G Creative Studio MCP

An MCP server that draws in [Penpot](https://penpot.app) files on the server. No browser and no open Penpot window is needed: an assistant such as Claude opens a file, draws in it, looks at the result, and the changes are saved. People who have the file open see them live.

This is an independent project for use with Penpot. It is not made or endorsed by Penpot or Kaleidos.

## How it works

It runs Penpot's own app code in Node, together with Penpot's layout engine without a screen. Components, variants, tokens, layouts and text sizes are therefore the same as in the editor. Apart from `src/penpot-utils.js`, the files of Penpot are not in this folder: the image is built from the official Penpot images of your version.

| Tool | What it does |
| --- | --- |
| `get_guide`, `api_info` | How to draw, and the documentation of the drawing API |
| `list_files`, `create_file` | Find a file, or make a new one |
| `file_overview` | Pages, boards, components, colours and typographies of a file |
| `run_code` | Draws with the Penpot plugin API, and answers after the changes are saved |
| `screenshot` | A picture of a board, a shape or a page |
| `import_image` | Places an image |

## Install

You need Docker, a self-hosted Penpot 2.20.0, and about 1 GB of free memory for each file that is open at the same time.

1. In your Penpot settings, add `enable-access-tokens` to `PENPOT_FLAGS` and restart Penpot.
2. `cp .env.example .env`, and set `PENPOT_URL` to the address of your Penpot.
3. `docker compose up -d --build`
4. In Penpot, open Your account, then Integrations, and make an access token. In NXT-G Creative Studio it is Settings, Access, New token. Treat it like a password.
5. Connect Claude Code: `claude mcp add --transport http nxt-g-studio http://127.0.0.1:4410/mcp --header "Authorization: Bearer <token>"`

### Penpot on the same computer

Inside the container, `localhost` is the container itself. Set two addresses in `.env`: `PENPOT_URL=http://host.docker.internal:9001` for this server, and `PENPOT_PUBLIC_URL=http://localhost:9001` for the links that people open. When the port of Penpot is published only on `127.0.0.1`, containers cannot reach it: publish it on Docker's own address as well, usually `172.17.0.1` (`"172.17.0.1:9001:8080"`). Do not open it on all addresses, because then anyone in your network, or on the internet, reaches Penpot without HTTPS.

### Connect like a cloud service

With a public address people need no token and no command. In Claude they choose "Add custom connector", paste the address, log in to Penpot in the browser, and click Allow.

1. Set `STUDIO_MCP_PUBLIC_URL`, for example to `https://studio.example.com/studio-mcp`, and add its host name to `STUDIO_MCP_ALLOWED_HOSTS`. Claude accepts only addresses on port 443. The host must be the one of Penpot, on any port, because the page uses the login of Penpot.
2. Set `STUDIO_MCP_SECRET` to a long random text: `openssl rand -base64 48`. Changing it ends all connections.
3. In your web server, pass on these paths and nothing else: the address itself to `/mcp`; `<address>/oauth/authorize`, `<address>/oauth/token` and `<address>/oauth/register` to `/oauth/authorize`, `/oauth/token` and `/oauth/register`, without the path of the address in front; and `/.well-known/oauth-protected-resource<path>` and `/.well-known/oauth-authorization-server` as they are. No other program may answer on the same host and port.

Allow creates an access token in the Penpot account, valid for 180 days. Deleting it there ends the connection.

Only Penpot 2.20.0 has been tried. For another version, set `PENPOT_VERSION` in `.env`. The build stops when one of the main parts is missing, but a build without an error does not mean that the version works: try it with a copy of a file first.

## Settings

| Name | Default | |
| --- | --- | --- |
| `PENPOT_URL` | none | Address of Penpot |
| `PENPOT_PUBLIC_URL` | `PENPOT_URL` | Address of Penpot as people open it, when it is another one |
| `STUDIO_MCP_PORT` | 4410 | Port on this computer |
| `STUDIO_MCP_ALLOWED_HOSTS` | localhost | Host names under which this server is reached |
| `STUDIO_MCP_PUBLIC_URL` | none | Public address. Turns on the login in the browser, together with the secret |
| `STUDIO_MCP_SECRET` | none | Protects the logins that were given out |
| `STUDIO_MCP_REDIRECTS` | none | More addresses that may receive a login, separated by commas. Claude and programs on the same computer are allowed already |
| `STUDIO_MCP_MAX_FILES` | 1 | Files open at the same time. For each one more, raise `STUDIO_MCP_CONTAINER_MEMORY` by about 1 GB |
| `STUDIO_MCP_CONTAINER_MEMORY` | 1300m | Memory limit of the whole container |
| `STUDIO_MCP_IDLE_SECONDS` | 600 | A file closes after this time without work |

## Security

- Every request needs a personal access token that Penpot itself accepts. The server stores no accounts and no tokens. A token gives the same rights as the person who made it, and it can be revoked in Penpot.
- With the login in the browser, the assistant never gets the Penpot token. It holds an encrypted one that only this server can open, valid for one hour and renewed by itself. Nothing about it is stored on the server.
- Drawing code runs in Penpot's plugin sandbox. It cannot reach files, the network, or the token.
- Each user and file has its own process, without the right to write files or start programs. A call that takes too long is stopped.
- The container has no root rights, a read-only disk, its own network, and a memory limit. It cannot reach the Penpot database.
- It listens on this computer only. To use it from elsewhere, put a web server with HTTPS in front of it, and add the host name to `STUDIO_MCP_ALLOWED_HOSTS`. That web server must set the header `X-Real-IP` to the address of the visitor: wrong tokens are counted for each address, and 20 in a minute stop that address for a while.

## Development

`npm test` runs the tests that need no Penpot. `test/sandbox.live.test.mjs` also checks the sandbox against a running Penpot; the settings it needs are listed at the top of the file.

## Licence

MPL-2.0. `src/penpot-utils.js` comes from Penpot (Copyright KALEIDOS SUBSIDIARY SL, MPL-2.0).
