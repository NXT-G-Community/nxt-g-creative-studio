// Documentation of the plugin API, taken from the Penpot MCP image when the app files are fetched.
import fs from 'node:fs';
import { UserError } from './penpot.mjs';

const read = (n) => fs.readFileSync(new URL(`../vendor/docs/${n}`, import.meta.url), 'utf8');
let types;
const load = () => (types ??= JSON.parse(read('api_types.json')));

export function apiInfo(type, member) {
  const all = load(), name = Object.keys(all).find((k) => k.toLowerCase() === String(type).toLowerCase());
  if (!name) throw new UserError(`There is no type "${type}". Types: ${Object.keys(all).join(', ')}`);
  const { overview = '', members = {} } = all[name], list = Object.values(members).flatMap((g) => Object.entries(g ?? {}));
  if (!member) { const full = [overview, ...list.map(([k, v]) => `### ${k}\n${v}`)].join('\n\n'); return full.length < 6000 ? full : `${overview}\n\nMembers with their own page (pass "member"): ${list.map(([k]) => k).join(', ')}`; }
  const hit = list.find(([k]) => k === member) ?? list.find(([k]) => k.toLowerCase() === member.toLowerCase());
  if (!hit) throw new UserError(`"${name}" has no member "${member}". Members: ${list.map(([k]) => k).join(', ')}`);
  return hit[1];
}

export function guide() {
  let t = read('initial_instructions.md');
  const cut = (from, to) => { const a = t.indexOf(from), b = to ? t.indexOf(to, a) : t.length; if (a >= 0 && b > a) t = t.slice(0, a) + t.slice(b); };
  cut('You have access to Penpot tools', '# Executing Code'); cut('# The `penpotMgmt` Object');
  t = t.replaceAll('`penpot_api_info`', '`api_info`').replaceAll('`execute_code`', '`run_code`').replace('$api_types', Object.keys(load()).join(', ')).replace(/That automatic save wait defaults[\s\S]*?raise that env var\.\n/, '');
  return `You draw directly in Penpot files on the server. No browser and no open Penpot window is needed: pass the file (its id or link) to each tool. People who have the file open see the changes live.

- Colours are uppercase hex. Prefer flex layouts over manual positions, components over copies, and tokens or library colours over loose values.
- Work in steps of at most a few dozen shapes, then look at the result once with \`screenshot\`.
- \`storage\` keeps values between calls while the file stays open on the server (it closes after some idle minutes).
- To draw on another page: \`await penpot.openPage(page)\`.

${t}`;
}
