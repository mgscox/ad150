#!/usr/bin/python3
"""What a real Firefox makes of ad150, as browser.test.mjs asks of the others. Run by hand on a desktop
with Firefox as a normal package: test.sh's containers have none. Needs the internet, and only Python.
    firefox.py EXTENSION_FOLDER PROFILE [installed|proxied|without]
EXTENSION_FOLDER is extension-firefox as installed. PROFILE is a folder for a profile that ad150 looks in,
such as ~/.config/mozilla/firefox/test: run it once with "without", which makes the profile, then have
ad150 put its certificate there (log in again, or install.sh), then run it with "installed".
"proxied" is for Windows, where ad150 is the PC's proxy and needs no extension: PAC is the address of
its script, which Windows' setting would have, and EXTENSION_FOLDER is not used.
IDLE=75 also waits that many seconds and looks again. QUICK=1 leaves out the sites with bad certificates.
FIREFOX is the program, if not "firefox". ROOT is a certificate for Firefox to accept in this profile,
where nothing else has seen to that. ENTERPRISE=1 says which certificates Firefox takes from the system.
Firefox has no window, and gets the extension over Marionette, not in about:debugging."""
import glob, json, os, socket, subprocess, sys, time
ext, prof, phase = sys.argv[1], sys.argv[2], (sys.argv[3] if len(sys.argv) > 3 else "installed")
os.makedirs(prof, exist_ok=True)
prefs = {"marionette.port": 2829, "browser.shell.checkDefaultBrowser": False, "browser.aboutwelcome.enabled": False,
         "datareporting.policy.dataSubmissionEnabled": False, "browser.cache.disk.enable": False, "browser.cache.memory.enable": False,
         "network.captive-portal-service.enabled": False, "app.update.enabled": False,
         **({"network.proxy.type": 2, "network.proxy.autoconfig_url": os.environ["PAC"]} if phase == "proxied" else {}), "devtools.console.stdout.content": True, "devtools.console.stdout.chrome": True}
open(prof + "/user.js", "w").write("".join(f"user_pref({json.dumps(k)}, {json.dumps(v)});\n" for k, v in prefs.items()))
env = dict(os.environ, MOZ_REMOTE_ALLOW_SYSTEM_ACCESS="1")
ff = subprocess.Popen([os.environ.get("FIREFOX", "firefox"), "--headless", "--marionette", "--no-remote", "--profile", prof], env=env,
                      stdout=open(prof + "/../ff.log", "w"), stderr=subprocess.STDOUT)
s = None
for _ in range(60):
    try: s = socket.create_connection(("127.0.0.1", 2829)); break
    except OSError: time.sleep(1)
buf = b""
def rd():
    global buf
    while True:
        i = buf.find(b":")
        if i > 0 and len(buf) >= i + 1 + int(buf[:i]):
            n = int(buf[:i]); m = json.loads(buf[i+1:i+1+n]); buf = buf[i+1+n:]; return m
        buf += s.recv(65536)
rd(); n = 0
def cmd(name, **p):
    global n; n += 1; j = json.dumps([0, n, name, p]).encode(); s.sendall(str(len(j)).encode() + b":" + j); m = rd()
    if m[2]: raise Exception(m[2]["error"] + ": " + m[2]["message"][:300])
    return m[3]
def chrome(body):
    cmd("Marionette:SetContext", value="chrome")
    try: return cmd("WebDriver:ExecuteAsyncScript", script="const [done]=arguments;(async()=>{" + body + "})().then(done,e=>done('err '+e))", args=[])["value"]
    finally: cmd("Marionette:SetContext", value="content")
def page(body, args=[]):
    return cmd("WebDriver:ExecuteAsyncScript", script="const done=arguments[arguments.length-1];(async()=>{" + body + "})().then(done,e=>done('err '+e))", args=args, sandbox=None, newSandbox=False)["value"]
def visit(url):
    try: cmd("WebDriver:Navigate", url=url)
    except Exception as e: return {"outcome": str(e)[:160]}
    issuer = chrome("const s=gBrowser.selectedBrowser.securityUI; const c=s.secInfo?.serverCert; return JSON.stringify({issuer:c?.issuerCommonName, state:s.state & 7})")
    return {"outcome": "ok", **json.loads(issuer)}
loads = """const [url]=arguments; return await new Promise(r=>{const e=Object.assign(document.createElement('script'),{src:url}); e.onload=()=>r(true); e.onerror=()=>r(false); document.head.append(e)})"""
AD = "https://cdn.jsdelivr.net/npm/prebid-universal-creative@1.16.0/dist/creative.js"
NOT_AD = "https://cdn.jsdelivr.net/npm/jquery@3.7.1/dist/jquery.min.js"
ok = True
def check(what, good, detail=""):
    global ok; ok = ok and bool(good); print(("PASS " if good else "FAIL ") + what + (": " + str(detail) if detail != "" else ""), flush=True)
try:
    cmd("WebDriver:NewSession"); cmd("WebDriver:SetTimeouts", script=60000, pageLoad=60000)
    print("Firefox", chrome("return Services.appinfo.version + ' ' + Services.appinfo.OS"))
    if os.environ.get("ROOT"):
        body = "".join(l.strip() for l in open(os.environ["ROOT"]) if "-----" not in l)
        print("certificate", chrome("Cc['@mozilla.org/security/x509certdb;1'].getService(Ci.nsIX509CertDB).addCertFromBase64(%s, 'C,,'); return 'accepted in this profile'" % json.dumps(body)))
    if os.environ.get("ENTERPRISE"):
        print("from the system", chrome("""const db=Cc['@mozilla.org/security/x509certdb;1'].getService(Ci.nsIX509CertDB);
          const roots=Cc['@mozilla.org/psm;1'].getService(Ci.nsINSSComponent).getEnterpriseRoots();
          const names=roots.map(der=>db.constructX509(der).commonName);
          return JSON.stringify({on:Services.prefs.getBoolPref('security.enterprise_roots.enabled'), count:names.length, ad150:names.filter(n=>/ad150/i.test(n))})"""))
    if phase == "installed":
        print("addon", cmd("Addon:Install", path=ext, temporary=True)["value"])
        host = chrome('return WebExtensionPolicy.getByID("ad150@ad150.app").mozExtensionHostname')
        granted = chrome('return JSON.stringify(WebExtensionPolicy.getByID("ad150@ad150.app").allowedOrigins.patterns.map(p=>p.pattern))')
        print("host permissions", granted)
        cmd("WebDriver:Navigate", url=f"moz-extension://{host}/settings.html")
        status = page("for (let i=0;i<150;i++){const s=(await chrome.storage.session.get('status')).status; if(s?.state==='filtering') return JSON.stringify({state:s.state,n:s.neverDecrypt.length}); await new Promise(r=>setTimeout(r,200))} return JSON.stringify((await chrome.storage.session.get('status')).status ?? null)")
        check("the extension reaches ad150 and routes through it", '"filtering"' in str(status), status)
        main = ff.pid
        fam = []
        for p in glob.glob("/proc/[0-9]*"):  # Only Linux has these.
            try:
                if "ad150" in os.readlink(p + "/exe"): fam.append((p[6:], os.readlink(p + "/exe"), [l.split()[1] for l in open(p + "/status") if l.startswith("PPid")][0]))
            except OSError: pass
        print("firefox pid", main, "ad150 processes", fam)
    seen = visit("https://example.com/")
    check("a site that ad150 may decrypt", seen["outcome"] == "ok" and (("ad150" in str(seen.get("issuer"))) == (phase != "without")), seen)
    ad, other = page(loads, [AD]), page(loads, [NOT_AD])
    check("a script that is no ad loads", other is True, other)
    check("an ad is blocked" if phase != "without" else "an ad loads without ad150", ad is (phase == "without"), ad)
    if phase == "installed":
        hidden = page("""await new Promise(r=>setTimeout(r,1500)); const names=['ad-banner','adsbox','banner_ad','ad_unit','AdHeader','adsbygoogle','textads'];
          const made=names.map(n=>{const d=document.createElement('div'); d.className=n; d.textContent='x'; document.body.append(d); return d});
          const i=document.createElement('div'); i.id='ad-banner'; i.textContent='x'; document.body.append(i);
          await new Promise(r=>setTimeout(r,3000)); return JSON.stringify([...made.map(d=>d.className+'='+getComputedStyle(d).display), 'id='+getComputedStyle(i).display])""")
        check("an ad's element is hidden in the page", "ad_unit=none" in hidden, hidden)
        first = cmd("WebDriver:GetWindowHandle")["value"]
        cmd("WebDriver:SwitchToWindow", handle=cmd("WebDriver:NewWindow", type="tab", focus=True)["handle"])
        cmd("WebDriver:Navigate", url=f"moz-extension://{host}/popup.html?site=example.com")
        note = page("for (let i=0;i<100;i++){ if('ready' in document.body.dataset) return document.getElementById('note').textContent; await new Promise(r=>setTimeout(r,50))} return 'not ready'")
        check("the extension's button counts what was blocked", note[:1].isdigit() and "blocked" in note, note)
        cmd("WebDriver:CloseWindow"); cmd("WebDriver:SwitchToWindow", handle=first)
    seen = visit("https://www.gov.uk/")
    check("a site that ad150 never decrypts", seen["outcome"] == "ok" and "ad150" not in str(seen.get("issuer")), seen)
    for h in ([] if os.environ.get("QUICK") else ["expired", "self-signed", "untrusted-root", "wrong.host"]):
        out = None
        for t in range(6):
            out = visit(f"https://{h}.badssl.com/")
            if "nsecure" in out["outcome"] or "rror" in out["outcome"] and "imeout" not in out["outcome"]: break
            time.sleep(5)
        check(f"{h}.badssl.com is turned away", out["outcome"] != "ok" and "imeout" not in out["outcome"], out)
    if os.environ.get("IDLE"):
        time.sleep(float(os.environ["IDLE"]))
        seen = visit("https://example.org/")
        check(f"still filtering after {os.environ['IDLE']} s idle", "ad150" in str(seen.get("issuer")), seen)
finally:
    try: cmd("Marionette:Quit")
    except Exception as e: print("quit:", e)
    try: ff.wait(20)
    except Exception: ff.kill()
print("ALL PASSED" if ok else "SOME FAILED"); sys.exit(0 if ok else 1)
