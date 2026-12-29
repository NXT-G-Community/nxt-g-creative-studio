# Contributing

Bug reports and changes are welcome. For something larger, please open an issue first, so that nobody works in vain.
Security problems go the way that [SECURITY.md](SECURITY.md) describes.

## Reporting a bug

Say which version you use, which version of Penpot, what you did and what happened. Use a made-up design to show it. Do
not post designs, server addresses or names of other people, and do not attach `.fig` files that are not yours.

## Changing something

- Code, comments and texts are in English.
- The supported engine is Penpot 2.20.0. In `launcher-ui/studio/`, only `engine.js` and the files `engine-*.js` may
  touch Penpot; everything else asks them. Read [its README](launcher-ui/studio/README.md) first.
- There is no bundler and no framework. The launcher and the screens are plain JavaScript.
- Tests must not need a server, an account or a real `.fig` file.

Before you send a change, run these from the main folder. The last two need Node.js 22.18 or newer, and on Windows Git
Bash:

```bash
cargo test --manifest-path src-tauri/Cargo.toml
```

```bash
(cd studio-mcp && npm install && npm test)
```

```bash
for f in launcher-ui/*.js launcher-ui/studio/*.js; do node --check "$f" || echo "$f"; done
```

By sending a change you agree that it is available under the Mozilla Public License 2.0.

## Giving out your own version

Use your own name and logo, and change these places. Otherwise your version shares its data with ours, and the two
replace each other:

- `src-tauri/src/brand.rs`, `src-tauri/tauri.conf.json` and `installer/setup.nsi`: name and identifier
- `APP_FOLDER` in `src-tauri/src/mcp/server/endpoint.rs`: the same identifier once more
- `FIG` and `PENPOT` in `src-tauri/src/setup/install.rs`: the names of the file types in Windows
- `launcher-ui/` and `scripts/make-icons.sh`: the visible name and the logo
- `src-tauri/update-key.pub`: the public half of your own key
- `src-tauri/update-address.txt`: where your copies look for new versions. While it is empty, they do not look

Leave `APP_EXE` and `BRIDGE_EXE` in `brand.rs` as they are: other files name the two programs too.

