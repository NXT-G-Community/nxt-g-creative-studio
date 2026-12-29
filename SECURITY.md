# Security

## Report a problem

Please do not open a public issue. Use [Report a vulnerability](../../security/advisories/new) on the Security page of
this repository; only the maintainers can read it. Say what you did, what happened, and which version you use. Leave out
passwords, tokens and designs of other people.

Only the newest version gets fixes. Problems in Penpot itself go to [Penpot](https://github.com/penpot/penpot/security).

## What to know as a user

**Add only servers that you trust.** The pages of a workspace come from its server. They can

- list the fonts installed on your computer and read the font files, without a question;
- open the system's file dialog for an import, and read the files that you pick there or drop on the page;
- open further windows of the workspace, and open web and mail addresses in your normal browser and mail program.

Nothing else on your computer is open to them. The rights hold only in the windows of that workspace, and only while
they show that server.

**The window has no address bar.** Company sign-in needs other sites, so a workspace window may go to any `http` or
`https` address, and its title stays the name of the workspace. Do not enter a password on a page that looks wrong.

**Use `https`.** Servers with an `http` address are accepted, and the launcher marks them as not encrypted. Certificates
are always checked.

**Claude acts without a question from the application.** It can read, change and delete everything in the open design,
create pages and files, open every workspace in your list, and read the names and addresses of your workspaces and the
list of fonts on this computer. The application asks only before it imports a `.fig` file or reconnects components to a
library. What holds everything else back are the permissions in your Claude client. Undo helps with changes on a page,
but not with new pages and files. Text inside a design can try to give Claude instructions, so be careful with designs
from strangers.

**Some secrets are stored without encryption** in the configuration folder: the values of custom HTTP headers in
`workspaces.json`, and the token of the local MCP server in `mcp-endpoint.json`. Any program that runs as you can read
them. Do not share that folder. "Work offline" has no password either.

**Local servers.** The MCP server, the local proxies and the server of "Work offline" listen on this computer only. The
MCP server needs its token, the others need a cookie that only the application's windows get. One gap is known: browsers
do not separate cookies by port, so a page of another program on `127.0.0.1` that you open inside a workspace, for
example a plugin under development, lets that program learn the cookie. It is valid until the application is closed.

**The developer tools of the web view are switched on**, also in finished builds.

**New versions** are accepted only with a valid Ed25519 signature, over a list that names the size and the SHA-256 of
the package. The key is built in. The setup itself has no Windows certificate: take it only from the Releases page, and
compare the checksum.

```powershell
Get-FileHash .\NXT-G-Creative-Studio-<version>-Setup.exe
```

## If you host studio-mcp

Its [README](studio-mcp/README.md#security) lists the protections. On a public address it needs HTTPS, a long
`STUDIO_MCP_SECRET` of your own, and a web server in front that sets `X-Real-IP` and passes on only the paths named
there.

