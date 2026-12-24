// Drives a throwaway Firefox with uBlock Origin over WebDriver BiDi.
import { spawn } from "node:child_process"; import { mkdtempSync, writeFileSync, rmSync } from "node:fs"; import { createInterface } from "node:readline"; import { once } from "node:events"; import net from "node:net";
import { join } from "node:path"; import { tmpdir } from "node:os";
// The folder holding Firefox.app and ublock.xpi.
const B=process.env.BENCH; if(!B)throw new Error("set BENCH"); const UUID="11111111-2222-4333-8444-555555555555";
const freePort=async()=>{const s=net.createServer().listen(0,"127.0.0.1");await once(s,"listening");const {port}=s.address();s.close();await once(s,"close");return port};
async function marionette(port){const sock=net.connect(port,"127.0.0.1");await once(sock,"connect");let buf=Buffer.alloc(0),id=0;const wait=new Map();let hello;const greeted=new Promise(r=>hello=r);
 sock.on("data",d=>{buf=Buffer.concat([buf,d]);for(;;){const i=buf.indexOf(58);if(i<0)return;const n=+buf.subarray(0,i);if(buf.length<i+1+n)return;const m=JSON.parse(buf.subarray(i+1,i+1+n));buf=buf.subarray(i+1+n);if(!Array.isArray(m)){hello();continue}const p=wait.get(m[1]);m[2]?p.no(new Error(m[2].error+": "+m[2].message)):p.ok(m[3])}});
 await greeted;const send=(name,params={})=>new Promise((ok,no)=>{const j=JSON.stringify([0,++id,name,params]);wait.set(id,{ok,no});sock.write(Buffer.byteLength(j)+":"+j)});
 send.session=await send("WebDriver:NewSession",{webSocketUrl:true,pageLoadStrategy:"none"});return send}
export async function firefox({ublock=true}={}) {
  const PORT=await freePort();
  const profile=mkdtempSync(join(tmpdir(),"ad150-firefox-"));
  const prefs={"network.trr.mode":3,"network.trr.uri":"https://cloudflare-dns.com/dns-query","network.trr.bootstrapAddr":"1.1.1.1","extensions.webextensions.uuids":JSON.stringify({"uBlock0@raymondhill.net":UUID}),
   "datareporting.policy.dataSubmissionEnabled":false,"toolkit.telemetry.enabled":false,"app.update.enabled":false,"browser.shell.checkDefaultBrowser":false,"browser.aboutwelcome.enabled":false,"extensions.update.enabled":false,"app.normandy.enabled":false,"marionette.port":PORT};
  prefs["network.proxy.type"]=0;
  writeFileSync(profile+"/user.js",Object.entries(prefs).map(([k,v])=>`user_pref(${JSON.stringify(k)}, ${JSON.stringify(v)});`).join("\n"));
  const child=spawn(B+"/Firefox.app/Contents/MacOS/firefox",["--headless","--marionette","--no-remote","--profile",profile,"--remote-debugging-port","0"],{env:{...process.env,MOZ_REMOTE_ALLOW_SYSTEM_ACCESS:"1"},stdio:["ignore","ignore","pipe"]});
  process.once("exit",()=>child.kill("SIGKILL"));
  const address=await new Promise((ok,no)=>{createInterface({input:child.stderr}).on("line",l=>{const m=/listening on (ws:\S+)/.exec(l);if(m)ok(m[1])});child.once("exit",()=>no(new Error("firefox exited")))});
  const mar=await marionette(PORT);
  const ws=new WebSocket(mar.session.capabilities.webSocketUrl);await once(ws,"open");let id=0;const pending=new Map(),listeners=new Set();
  ws.addEventListener("message",({data})=>{const m=JSON.parse(data);if(m.id){const p=pending.get(m.id);pending.delete(m.id);m.type==="error"?p.no(new Error(m.error+": "+m.message)):p.ok(m.result)}else listeners.forEach(f=>f(m))});
  const send=(method,params={})=>new Promise((ok,no)=>{pending.set(++id,{ok,no});ws.send(JSON.stringify({id,method,params}))});
  let ubo;
  if(ublock){await mar("Addon:Install",{path:B+"/ublock.xpi",temporary:true});
   await mar("WebDriver:SetTimeouts",{script:60000});
   const before=await mar("WebDriver:GetWindowHandles");
   await mar("Marionette:SetContext",{value:"chrome"});
   await mar("WebDriver:ExecuteAsyncScript",{args:[`moz-extension://${UUID}/dashboard.html`],script:`const [url,done]=arguments;const t=gBrowser.addTrustedTab(url);gBrowser.selectedTab=t;const l={onStateChange(b,p,r,flags){if(b===t.linkedBrowser&&(flags&Ci.nsIWebProgressListener.STATE_STOP)&&(flags&Ci.nsIWebProgressListener.STATE_IS_WINDOW)&&b.currentURI.spec===url){gBrowser.removeTabsProgressListener(l);done()}}};gBrowser.addTabsProgressListener(l);`});
   await mar("Marionette:SetContext",{value:"content"});
   const mine=(await mar("WebDriver:GetWindowHandles")).find(h=>!before.includes(h));await mar("WebDriver:SwitchToWindow",{handle:mine});
   ubo=async expression=>JSON.parse((await mar("WebDriver:ExecuteAsyncScript",{script:`const done=arguments[0];(async()=>JSON.stringify(await (${expression})))().then(done,e=>done(JSON.stringify({error:String(e)})))`,args:[],sandbox:null,newSandbox:false})).value)}
  const tab=async()=>{const {handle}=await mar("WebDriver:NewWindow",{type:"tab",focus:false});return handle};
  const open=async()=>(await send("browsingContext.create",{type:"window"})).context;
  const go=(context,url,wait="none")=>send("browsingContext.navigate",{context,url,wait});
  const run=async(context,expression)=>{const r=await send("script.evaluate",{expression:`(async()=>JSON.stringify(await (${expression})))()`,target:{context},awaitPromise:true});if(r.type==="exception")throw new Error(r.exceptionDetails.text);return r.result.value===undefined?undefined:JSON.parse(r.result.value)};
  const close=async()=>{const e=once(child,"exit");child.kill();await e;rmSync(profile,{recursive:true,force:true,maxRetries:5})};
  return {send,mar,ubo,tab,uboTab:(await mar("WebDriver:GetWindowHandle")).value,open,go,run,close,UUID,listeners,child};
}
