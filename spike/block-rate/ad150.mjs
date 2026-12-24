// Loads the sites in Chrome through ad150 and records what it decides.
import {createWorld} from "../world.mjs"; import {readFileSync,writeFileSync} from "node:fs"; import {lists} from "./lists.mjs"; import dns from "node:dns/promises";
const [,,part,of]=process.argv;setTimeout(()=>{console.log("TIMEOUT");process.exit(1)},105000).unref();const wait=ms=>new Promise(r=>setTimeout(r,ms));
const B=process.env.BENCH;const sites=JSON.parse(readFileSync(import.meta.dirname+"/sites.json")).filter((_,i)=>i%of==part);
const args=[...lists];
// The network's DNS hides ad hosts. For those, give the app Cloudflare's answer.
const hosts=[...new Set([0,1].flatMap(i=>JSON.parse(readFileSync(`${B}/ublock-${i}.json`)).log).filter(e=>e.realm==="network").map(e=>e.hostname))];let hidden=0;
for(let i=0;i<hosts.length;i+=40)await Promise.all(hosts.slice(i,i+40).map(async h=>{const s=await dns.lookup(h,{family:4}).catch(()=>null);if(s&&s.address!=="0.0.0.0")return;
 const a=await fetch(`https://cloudflare-dns.com/dns-query?name=${h}&type=A`,{headers:{accept:"application/dns-json"}}).then(r=>r.json()).catch(()=>null);const ip=a?.Answer?.find(x=>x.type===1);if(ip){hidden++;const name=ip.name.replace(/\.$/,"");args.push("--resolve",`${h}=${ip.data}:443${name===h?"":"="+name}`)}}));
const w=await createWorld({appArgs:args});await w.state("filtering");const S=w.chrome.send;const queue=[...sites],info={};
await Promise.all([1,2,3,4].map(async()=>{for(let h;h=queue.shift();){const {targetId}=await S("Target.createTarget",{url:"about:blank",newWindow:true});const {sessionId}=await S("Target.attachToTarget",{targetId,flatten:true});
 const ev=x=>Promise.race([S("Runtime.evaluate",{expression:`JSON.stringify(${x})`,returnByValue:true},sessionId).then(r=>r.result.value&&JSON.parse(r.result.value)).catch(e=>({error:e.message})),wait(2000).then(()=>({error:"stuck"}))]);
 const from=w.app.log.length;S("Page.navigate",{url:`https://${h}/`},sessionId).catch(()=>{});await wait(7000);for(let i=0;i<4;i++){await ev("scrollBy(0,innerHeight*1.5)");await wait(900)}
 info[h]=await ev(`({title:document.title.slice(0,50),text:document.body.innerText.length})`);await S("Target.closeTarget",{targetId});}}));
writeFileSync(`${B}/ad150-${part}.json`,JSON.stringify({info,log:w.app.log}));const c={};for(const e of w.app.log)c[e.event+":"+e.action]=(c[e.event+":"+e.action]??0)+1;console.log(part,"hidden hosts",hidden,"of",hosts.length,JSON.stringify(c));
for(const h of sites)if(info[h].error||info[h].text<1000)console.log(h,JSON.stringify(info[h]));
await w.destroy();process.exit(0)
