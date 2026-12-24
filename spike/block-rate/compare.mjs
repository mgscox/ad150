// Compares the two: the same requests put to ad150's filter, then the live runs.
import {readFileSync} from "node:fs"; import {lists} from "./lists.mjs"; import {execFileSync} from "node:child_process";
const A=import.meta.dirname+"/../../app/",B=process.env.BENCH;
const log=[0,1].flatMap(i=>JSON.parse(readFileSync(`${B}/ublock-${i}.json`)).log.map(e=>({...e,tabId:i+":"+e.tabId}))).filter(e=>e.realm==="network"&&/^(https?|wss?):/.test(e.url)&&e.type!=="main_frame");
const dest={script:"script",image:"image",imageset:"image",stylesheet:"style",font:"font",media:"video",sub_frame:"iframe",xmlhttprequest:"empty",beacon:"empty",ping:"empty",websocket:"websocket",csp_report:"report",object:"object",other:"empty",fetch:"empty"};
// One request can have several log lines: keep the verdict, not the notes on it. When
// uBlock sees through another name it logs the real server as a request of its own.
// Chrome never asks for that one, so its verdict belongs to the address asked for.
const seen=new Map();for(const e of log){const url=e.aliasURL??e.url,k=[e.tabId,e.type,e.docHostname,url].join(" ");const v=e.filter?.modifier?null:e.filter?.result;const o=seen.get(k)??{e,url,verdict:0};
 if(e.aliasURL)o.alias=e.hostname;if(v===1)Object.assign(o,{verdict:1,e});else if(v===2&&!o.verdict)o.verdict=2;seen.set(k,o)}
const reqs=[...seen.values()].filter(r=>dest[r.e.type]);
const site=h=>h.split(".").slice(-2).join(".");
const lines=(aliases)=>reqs.map(({e,url,alias})=>{const host=new URL(url).hostname;return JSON.stringify({method:e.method.toUpperCase(),url,alias:aliases?alias:undefined,headers:{"sec-fetch-dest":dest[e.type],"sec-fetch-mode":e.type==="beacon"?"no-cors":"cors","sec-fetch-site":host===e.docHostname?"same-origin":site(host)===site(e.docHostname)?"same-site":"cross-site",referer:`https://${e.docHostname}/`}})}).join("\n");
const run=(aliases)=>execFileSync(A+"target/release/examples/decide",lists,{input:lines(aliases),maxBuffer:1e9}).toString().trim().split("\n").map(x=>x==="true");
const sets={"Same requests, names as asked for":false,"Same requests, with the real names":true};
const theirs=reqs.map(r=>r.verdict===1);
for(const [name,aliases] of Object.entries(sets)){const v=run(aliases);const both=v.filter((b,i)=>b&&theirs[i]).length,t=theirs.filter(Boolean).length;
 const miss=reqs.filter((_,i)=>theirs[i]&&!v[i]),extra=reqs.filter((_,i)=>!theirs[i]&&v[i]);
 console.log(`\n## ${name}: requests ${reqs.length}, uBlock blocked ${t}, ad150 blocks ${both} of them = ${(100*both/t).toFixed(1)}%; extra ${extra.length}`);
 const show=(rs)=>{const g=new Map();for(const {e,url} of rs){const k=(e.filter?.raw??"-")+" ["+(e.filter?.source??"")+"] "+e.type;(g.get(k)??g.set(k,[]).get(k)).push({url,docHostname:e.docHostname})}[...g].sort((a,b)=>b[1].length-a[1].length).slice(0,22).forEach(([k,es])=>console.log(String(es.length).padStart(4),k.slice(0,110),"|",es[0].url.slice(0,80),"| on",es[0].docHostname))};
 console.log("missed:");show(miss);console.log("extra:");show(extra);}

// The live runs.
const j=f=>JSON.parse(readFileSync(f)).log;const key=u=>u.split("?")[0];
const ff=[0,1].flatMap(i=>j(`${B}/ublock-${i}.json`)).filter(e=>e.realm==="network"&&e.type!=="main_frame"&&!e.filter?.modifier);const b=new Map(),ok=new Set();for(const e of ff)e.filter?.result===1?b.set(key(e.aliasURL??e.url),e):ok.add(key(e.aliasURL??e.url));
const cr=[0,1].flatMap(i=>j(`${B}/ad150-${i}.json`)).filter(e=>e.event==="request");const cb=new Set(cr.filter(e=>e.action==="blocked").map(e=>key(e.url))),cf=new Set(cr.filter(e=>e.action==="forwarded").map(e=>key(e.url)));
const common=[...b.keys()].filter(k=>cb.has(k)||cf.has(k)),leak=common.filter(k=>cf.has(k)&&(b.get(k).aliasURL||!ok.has(k)));
console.log("addresses uBlock blocked that Chrome also asked for:",common.length,"| ad150 blocked",common.length-leak.length,"| let through",leak.length);for(const k of leak)console.log("  ",b.get(k).type,b.get(k).filter.raw,"|",k.slice(0,100),"| on",b.get(k).docHostname);
const tun=[0,1].flatMap(i=>j(`${B}/ad150-${i}.json`)).filter(e=>e.event==="connection"&&e.action!=="decrypted");const bh=new Set([...b.values()].map(e=>e.hostname));console.log("not decrypted:",[...new Set(tun.map(e=>e.host+" "+e.action+" "+(e.reason??"")+(bh.has(e.host)?" [uBlock blocks here]":"")))].join("\n  "));
const over=[...cb].filter(k=>ok.has(k)&&!b.has(k));console.log("blocked by ad150, loaded under uBlock:",over.length,over.slice(0,12));
