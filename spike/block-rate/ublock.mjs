// Records what uBlock Origin decides for each request on the sites.
import {firefox} from "./firefox.mjs"; import {writeFileSync,readFileSync} from "node:fs";
const [,,part,of]=process.argv; const out=process.env.BENCH+"/ublock-"+part+".json"; const sites=JSON.parse(readFileSync(import.meta.dirname+"/sites.json")).filter((_,i)=>i%of==part);
setTimeout(()=>{console.log("TIMEOUT");process.exit(1)},105000).unref();
const wait=ms=>new Promise(r=>setTimeout(r,ms)); const f=await firefox();
const lists=await f.ubo(`vAPI.messaging.send("dashboard",{what:"userSettings",name:"autoUpdate",value:false}).then(()=>vAPI.messaging.send("dashboard",{what:"getLists"})).then(l=>l.netFilterCount)`);
const log=[];const read=async()=>{for(const e of (await f.ubo(`vAPI.messaging.send("loggerUI",{what:"readAll",ownerId:1})`)).entries)log.push(JSON.parse(e))};await read();
let stop=false;const reader=(async()=>{while(!stop){await read();await wait(1000)}})();
const queue=[...sites],info={};
await Promise.all([1,2,3,4].map(async()=>{for(let h;h=queue.shift();){const c=await f.open();try{
 await f.go(c,`https://${h}/`);await wait(7000);
 for(let i=0;i<4;i++){await Promise.race([f.run(c,`scrollBy(0,innerHeight*1.5)`).catch(()=>{}),wait(1500)]);await wait(900);}
 info[h]=await Promise.race([f.run(c,`({title:document.title.slice(0,50),text:document.body.innerText.length,url:location.href})`).catch(e=>({error:e.message})),wait(2000).then(()=>({error:"stuck"}))]);
 }catch(e){info[h]={error:e.message}} await f.send("browsingContext.close",{context:c}).catch(()=>{});}}));
stop=true;await reader;await read();writeFileSync(out,JSON.stringify({lists,info,log}));
const net=log.filter(e=>e.realm==="network");console.log(out,"filters",lists,"network",net.length,"blocked",net.filter(e=>e.filter?.result===1).length);
for(const h of sites)console.log(h.padEnd(26),JSON.stringify(info[h]));
await f.close();process.exit(0)
