// Takes the place of the browser's loader for Penpot's layout engine: reads it from disk and starts it without a screen.
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

export default async function load(options) {
  const { dir, log } = globalThis.studioWasm;
  const { default: factory } = await import(pathToFileURL(path.join(dir, 'render-wasm.js')).href);
  const bytes = fs.readFileSync(path.join(dir, 'render-wasm.wasm'));
  return withoutScreen(await factory({ ...options, locateFile: (p) => path.join(dir, p), print: (s) => log('wasm', s), printErr: (s) => log('wasm', s), instantiateWasm: (imports, done) => { WebAssembly.instantiate(bytes, imports).then((r) => done(r.instance)); return {}; } }));
}

// Calls that only draw on a screen. There is none here, and the engine stops when it is asked to use one.
const SCREEN_ONLY = `render render_from_cache render_loading_overlay render_blurred_snapshot render_preview render_ui_only render_from_backbuffer
  set_render_options set_preview_mode reset_canvas resize_viewbox set_view set_view_start set_view_end set_modifiers_start set_modifiers_end
  set_canvas_background set_guides show_grid hide_grid set_rulers_colors set_rulers_frame_visible set_rulers_offsets set_rulers_selection
  set_rulers_visible set_focus_mode clear_focus_mode set_modifiers`.split(/\s+/);

function withoutScreen(module) {
  const typing = Object.keys(module).filter((k) => k.startsWith('_text_editor_')).map((k) => k.slice(1)); // nobody types here
  for (const name of [...SCREEN_ONLY, ...typing]) if (module[`_${name}`]) module[`_${name}`] = () => (module._free_bytes(), 0);
  // The original also refreshes the picture. What layout needs from it is an empty list of pending structure changes,
  // and one entry for a shape that does not exist leaves exactly that.
  module._clean_modifiers = () => {
    const at = module._alloc_bytes(44);
    module.HEAPU8.fill(0xff, at, at + 44); module.HEAPU32.set([1, 0], at >> 2);
    module._set_structure_modifiers(); return 0;
  };
  // Pictures are rendered on the processor instead of a graphics card.
  module._export_target = () => 0;
  module._render_shape_pixels = (a, b, c, d, scale, format) => module._render_shape_raster(a, b, c, d, scale, format);
  imagesWithoutTextures(module);
  return module;
}

// The app decodes images into graphics-card textures. Here the "texture" keeps the original bytes, and the engine decodes them.
function imagesWithoutTextures(module) {
  let current = null, last = 0;
  const gl = new Proxy({}, { get: (_, k) => (k === 'createTexture' ? () => ({}) : k === 'bindTexture' ? (_t, x) => { current = x; } : k === 'texImage2D' ? (...a) => { if (current) current.image = a.at(-1); } : /^[A-Z]/.test(String(k)) ? 0 : () => null) });
  module.GL.currentContext = { GLctx: gl };
  globalThis.createImageBitmap = async (blob) => ({ width: 1, height: 1, bytes: new Uint8Array(await blob.arrayBuffer()), close() {} });
  const alloc = module._alloc_bytes; module._alloc_bytes = (n) => (last = alloc(n));
  module._store_image_from_texture = () => {
    const at = last >> 2, ids = module.HEAPU32.slice(at, at + 9), texture = module.GL.textures[module.HEAPU32[at + 9]], bytes = texture?.image?.bytes;
    module.GL.textures[module.HEAPU32[at + 9]] = null; module._free_bytes();
    if (!bytes) return 0;
    const to = module._alloc_bytes(36 + bytes.length); module.HEAPU8.set(new Uint8Array(ids.buffer), to); module.HEAPU8.set(bytes, to + 36);
    return module._store_image();
  };
}
