import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import assert from 'node:assert/strict';

const main = readFileSync('src-tauri/src/main.rs', 'utf8');
const fallback = 'hook::set_hotkey("Ctrl+Win", true)';
assert.equal(main.split(fallback).length, 2);
assert(main.indexOf(fallback) < main.indexOf('WebviewWindowBuilder::new(app, "capsule"'));

const js = readFileSync('ui/capsule.js', 'utf8');
const calls = [];
const ctx = {
  setTimeout, log: () => {},
  invoke: async (_, a) => {
    calls.push(a.combo);
    if (calls.length === 1) throw Error('not ready');
    return true;
  }
};
runInNewContext(js.slice(js.indexOf('  let app ='), js.indexOf('  const appName')) +
  '\nthis.drain = () => hotkeyQueue;', ctx);
const saved = {hk:'Ctrl+`', mode:'toggle'};
ctx.syncHotkey(saved);
ctx.syncHotkey(saved);
await ctx.drain();
assert.deepEqual(calls, [saved.hk,saved.hk]);
ctx.syncHotkey({hk:'Alt+F9',mode:'hold'});
ctx.syncHotkey(saved);
ctx.syncHotkey(saved,true);
await ctx.drain();
assert.deepEqual(calls.slice(2), ['Alt+F9',saved.hk,saved.hk]);
console.log('OK: startup order, retry, fast changes and explicit rebind');
