import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import assert from 'node:assert/strict';

const data = new Map(), requests = [];
const localStorage = { getItem: k => data.get(k) ?? null, setItem: (k,v) => data.set(k,String(v)) };
const ctx = { window:{}, localStorage, performance, setTimeout, clearTimeout, AbortController, FormData, Blob };
for (const file of ['shared','voice']) runInNewContext(readFileSync('ui/'+file+'.js','utf8'),ctx);
const { RA, VOICE } = ctx.window;
ctx.fetch = async (url, init) => {
  requests.push({url, body: JSON.parse(init.body)});
  return {ok:true, json:async()=>({choices:[{message:{content:'Hello'}}]}),
    text:async()=>JSON.stringify({code:200,text:'Hello'})};
};
const proxy = 'https://script.google.com/macros/s/test/exec';
RA.setAuth({vk:'gsk_test',vu:'',chat:true});
const s = {...RA.load(), tiny:true, tr:'en', smart:true, fillers:'как его зовут'};
RA.save(s);
assert.equal(s.tinyTranslate,false);
assert.equal(await VOICE.translate('Привет','en',true),null);
await assert.rejects(VOICE.translate('Привет','en'));
assert.equal(requests.length,0);
s.tinyTranslate=true; RA.save(s);
assert.equal(await VOICE.translate('Привет','de',true),null);
for (const partial of [true,false]) await assert.rejects(VOICE.recognize(new Blob(['audio']),{partial}));
await VOICE.polish('Ну как его зовут привет').catch(()=>{});
assert.equal(requests.length,0);
assert.equal(await VOICE.translate('Привет','en',true),'Hello');
assert.match(requests[0].url,/chat\/completions$/);
assert.equal(requests[0].body.messages[1].content,'Привет');
RA.setAuth({vk:'gsk_test',vu:proxy,chat:true});
assert.equal(await VOICE.translate('Привет','en',true),'Hello');
assert.equal(requests[1].url,proxy);
assert.deepEqual(Object.keys(requests[1].body).sort(),['chat','key']);
assert.equal(requests[1].body.chat.messages[1].content,'Привет');
RA.setAuth({vk:'gsk_test',vu:proxy,chat:false});
assert.equal(await VOICE.translate('Привет','en',true),null);
assert.equal(requests.length,2);
console.log('OK: TinyASR opt-in translation, direct and proxy, no cloud audio or smart cleanup');
