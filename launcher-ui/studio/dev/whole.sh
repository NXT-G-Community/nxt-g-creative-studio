#!/bin/bash
# The whole script of a workspace window, as src-tauri/src/windows.rs makes it, for a test in a browser.
# Use: whole.sh <out.js> <origin>. `Engine`, `Shell` and the rest are put on globalThis for the console.
set -euo pipefail
cd "$(dirname "$0")/../.."
python3 - "$1" "$2" <<'PY'
import base64, json, re, sys
read = lambda p: open(p, encoding='utf-8').read()
order = json.loads(read('studio/order.json'))
skin = read('workspace-skin.css')
for mark, name in [('__SANS__', 'Geist-latin'), ('__SANS_EXT__', 'Geist-latin-ext'), ('__MONO__', 'Geist-Mono-latin'), ('__MONO_EXT__', 'Geist-Mono-latin-ext')]:
    skin = skin.replace(mark, 'data:font/woff2;base64,' + base64.b64encode(open(f'fonts/{name}.woff2', 'rb').read()).decode())
js = '(() => {\n' + '\n'.join(read(p) for p in ['bars3d.js', 'stage.js', 'workspace-dressing.js'])
js += '\n' + ''.join(read('studio/' + n) for n in order['early']) + '\nconst studio = () => {\nconst CSS_OF_STUDIO = __STUDIO_CSS__;\n' + ''.join(read('studio/' + n) for n in order['js'])
js += "\nObject.assign(globalThis, { Engine, Kit, ICONS, Shell, Tabs, Left, Right, Tools, Assets, Libraries, Component, Tokens, Prototype, Inspect, Comments, Pins, Versions, Rulers, Handles, Color, Route, Server, Home, Login, Import, Thumbs, People, Fonts, Account, Export, Share, Grid, Notices, Present });\nShell.start();\n};\nbegin(studio);\n})();"
js = js.replace('__STUDIO_SKIN__', json.dumps(skin)).replace('__STUDIO_CSS__', json.dumps(''.join(read('studio/' + n) for n in order['css']))).replace('__STUDIO_CONFIG__', json.dumps({'origin': sys.argv[2]}))
open(sys.argv[1], 'w', encoding='utf-8').write(js)
PY
