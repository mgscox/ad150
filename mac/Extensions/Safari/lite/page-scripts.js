// The scripts that filter lists call by name, `site.test##+js(name, arguments…)`, for ad150 Lite.
// Our own, written from what the names are documented to do and not from uBlock Origin's code, which
// the full version carries. Safari copies this one function into the page, so it can use
// nothing outside itself.
export function runInPage(calls) {
  "use strict";
  const { apply, defineProperty, getOwnPropertyDescriptor } = Reflect;
  const quietly = (run) => { try { return run(); } catch { return undefined; } };

  // ---- What the arguments mean

  // Plain text to find, or /a regular expression/. Empty finds anything.
  const pattern = (text = "") => {
    const parts = /^\/(.+)\/([a-z]*)$/s.exec(text);
    if (!parts) return (value) => String(value).includes(text);
    const expression = quietly(() => new RegExp(parts[1], parts[2].replace(/[gy]/g, "")));
    return (value) => expression?.test(String(value)) ?? false;
  };
  // The same, and a leading ! turns it round.
  const condition = (text = "") => {
    if (text[0] !== "!") return pattern(text);
    const found = pattern(text.slice(1));
    return (value) => !found(value);
  };
  const delayIs = (text = "") => {
    if (text === "") return () => true;
    const not = text[0] === "!";
    const [least, most] = text.slice(not ? 1 : 0).split("-");
    const [from, to] = [Number(least || 0), most === undefined ? Number(least) : most === "" ? Infinity : Number(most)];
    return (delay) => (Number(delay) >= from && Number(delay) <= to) !== not;
  };
  const source = (value) => quietly(() => typeof value === "function" ? Function.prototype.toString.call(value) : typeof value === "string" ? value : value?.handleEvent ? String(value.handleEvent) : String(value)) ?? "";

  // The only values that lists may give a property, a cookie or an item in storage.
  const nothing = () => {};
  const constants = {
    undefined: () => undefined, null: () => null, true: () => true, false: () => false, "": () => "", "''": () => "",
    yes: () => "yes", no: () => "no", noopFunc: () => nothing, trueFunc: () => () => true, falseFunc: () => () => false,
    throwFunc: () => () => { throw new Error(); }, noopPromiseResolve: () => () => Promise.resolve(new Response()),
    noopPromiseReject: () => () => Promise.reject(), noopCallbackFunc: () => () => nothing,
    "[]": () => [], emptyArr: () => [], "{}": () => ({}), emptyObj: () => ({}),
  };
  const constant = (text) => {
    if (Object.hasOwn(constants, text)) return { value: constants[text]() };
    const number = Number(text);
    return text.trim() !== "" && Math.abs(number) <= 0x7fff ? { value: number } : null;
  };
  const storable = /^(true|false|yes|no|y|n|on|off|ok|1|0|accept(ed)?|reject(ed)?|necessary|required|essential|allow|deny|denied|dismiss(ed)?|hide|hidden|enabled?|disabled?|closed?|done|\d{1,5}|\$remove\$|\{\}|\[\]|''|)$/i;

  // ---- Ways of getting between a page and what it uses

  // Ends the script that asked, without the page's own error reports hearing of it.
  const word = `ad150-${Math.random().toString(36).slice(2)}`;
  let listening = false;
  const abort = () => {
    if (!listening) addEventListener("error", (event) => {
      if (String(event.message).includes(word)) event.stopImmediatePropagation(), event.preventDefault();
    }, true);
    listening = true;
    throw new ReferenceError(word);
  };

  // Watches a property such as `a.b.c`, whose owners may not be there yet.
  const watch = (chain, hooks, owner = window) => {
    const dot = chain.indexOf(".");
    const name = dot < 0 ? chain : chain.slice(0, dot);
    const before = getOwnPropertyDescriptor(owner, name);
    if (before && !before.configurable) return;
    let value = before?.value;
    const read = () => (before?.get ? apply(before.get, owner, []) : value);
    const write = (next) => (before?.set ? apply(before.set, owner, [next]) : (value = next));
    if (dot < 0) {
      defineProperty(owner, name, { configurable: hooks.loose ?? false, enumerable: before?.enumerable ?? true, get: () => hooks.get(read), set: (next) => hooks.set(next, write) });
      return;
    }
    const rest = chain.slice(dot + 1);
    const follow = (next) => {
      if (next !== null && (typeof next === "object" || typeof next === "function")) quietly(() => watch(rest, hooks, next));
    };
    const now = quietly(read) ?? owner[name];
    if (now !== null && now !== undefined) return follow(now);
    defineProperty(owner, name, { configurable: true, enumerable: true, get: read, set: (next) => { write(next); follow(next); } });
  };

  // Puts `around(original, self, args)` in place of a function, which goes on looking like itself.
  const wrap = (owner, name, around) => {
    const original = owner?.[name];
    if (typeof original !== "function") return;
    owner[name] = new Proxy(original, { apply: (target, self, args) => around(target, self, args) });
  };

  // Now, and whenever the page changes.
  const keepDoing = (run) => {
    const start = () => {
      quietly(run);
      let waiting = false;
      new MutationObserver(() => {
        if (waiting) return;
        waiting = true;
        requestAnimationFrame(() => ((waiting = false), quietly(run)));
      }).observe(document.documentElement, { childList: true, subtree: true, attributes: true });
    };
    if (document.documentElement) start(); else new MutationObserver((_, observer) => document.documentElement && (observer.disconnect(), start())).observe(document, { childList: true });
  };

  // Text inside elements, as they arrive and before scripts among them run.
  const eachText = (nodeName, change) => {
    const wanted = pattern(nodeName.startsWith("/") ? nodeName : `/^${nodeName.replace(/[^\w#-]/g, "")}$/i`);
    const look = (node) => {
      if (!wanted(node.nodeName.toLowerCase()) || node === document.currentScript) return;
      const before = node.textContent;
      const after = change(before);
      if (after === before) return;
      // Pages may demand that whatever becomes a script is approved.
      const policy = node.nodeName === "SCRIPT" && self.trustedTypes ? quietly(() => trustedTypes.createPolicy(word, { createScript: (text) => text })) : null;
      quietly(() => { node.textContent = policy ? policy.createScript(after) : after; });
    };
    new MutationObserver((changes) => {
      for (const { addedNodes } of changes) for (const node of addedNodes) {
        look(node);
        if (node.firstChild) for (const walker = document.createTreeWalker(node); walker.nextNode();) look(walker.currentNode);
      }
    }).observe(document, { childList: true, subtree: true });
    for (const walker = document.createTreeWalker(document); walker.nextNode();) look(walker.currentNode);
  };

  // Requests as `url:/ads/ method:POST`, or just part of the address.
  const request = (text = "") => {
    const tests = text.split(/\s+(?=\S)/).filter(Boolean).map((part) => {
      const named = /^!?([a-z]+):(.*)$/i.exec(part);
      const known = named && ["url", "method", "mode", "credentials", "body", "referrer", "cache", "redirect"].includes(named[1]);
      return known ? [named[1], condition((part[0] === "!" ? "!" : "") + named[2])] : ["url", condition(part)];
    });
    return (details) => tests.every(([name, holds]) => holds(details[name] ?? ""));
  };
  const reply = (kind = "") => {
    const made = { "": "", emptyObj: "{}", emptyArr: "[]", emptyStr: "", true: "true" };
    return Object.hasOwn(made, kind) ? made[kind] : "";
  };

  // Removes `a.b`, `a.[].b` or `a.*.b` from an object, and says if it did.
  const prune = (object, path) => {
    const [name, ...rest] = path;
    if (object === null || typeof object !== "object") return false;
    if (name === "[]" || name === "*") return (name === "[]" && !Array.isArray(object) ? [] : Object.keys(object)).map((key) => rest.length ? prune(object[key], rest) : delete object[key]).some(Boolean);
    if (name === "[-]") return Array.isArray(object) && [...object.keys()].reverse().map((key) => has(object[key], rest) && object.splice(key, 1)).some(Boolean);
    if (!Object.hasOwn(object, name)) return false;
    return rest.length ? prune(object[name], rest) : delete object[name];
  };
  const has = (object, [name, ...rest]) => {
    if (name === undefined) return true;
    if (object === null || typeof object !== "object") return false;
    if (name === "[]" || name === "*") return Object.values(object).some((value) => has(value, rest));
    return Object.hasOwn(object, name) && has(object[name], rest);
  };
  const words = (text = "") => text.split(/\s+/).filter(Boolean).map((path) => path.split("."));
  const pruned = (object, remove, needed) => {
    if (words(needed).every((path) => has(object, path))) for (const path of words(remove)) prune(object, path);
    return object;
  };

  const timer = (name) => (text = "", delay = "") => {
    const [holds, lasts] = [condition(text), delayIs(delay)];
    // With nothing to look for, it would stop every timer on the page.
    if (text === "" && delay === "") return;
    wrap(window, name, (original, self, args) => apply(original, self, holds(source(args[0])) && lasts(args[1] ?? 0) ? [nothing, args[1]] : args));
  };
  const hurry = (name) => (text = "", delay = "1000", factor = "0.05") => {
    const holds = condition(text);
    const [any, wanted, by] = [delay === "*", Number(delay) || 1000, Math.min(Math.max(Number(factor) || 0.05, 0.001), 50)];
    wrap(window, name, (original, self, args) => apply(original, self, (any || Number(args[1]) === wanted) && holds(source(args[0])) ? [args[0], args[1] * by, ...args.slice(2)] : args));
  };
  const stop = (chain, on) => {
    const get = (read) => (on === "read" ? abort() : read());
    const set = (next, write) => (on === "write" ? abort() : write(next));
    watch(chain, { get, set });
  };

  // ---- The scripts

  const scripts = {
    "set-constant"(chain, text = "", when) {
      const made = constant(text);
      if (!made || !chain) return;
      const go = () => watch(chain, { get: () => made.value, set: nothing, loose: false });
      if (when && document.readyState === "loading") addEventListener("DOMContentLoaded", go, { once: true }); else go();
    },
    "abort-on-property-read": (chain) => chain && stop(chain, "read"),
    "abort-on-property-write": (chain) => chain && stop(chain, "write"),
    "abort-current-script"(chain, text = "", from = "") {
      if (!chain) return;
      const [holds, comes] = [pattern(text), pattern(from)];
      const ours = document.currentScript;
      const check = () => {
        const script = document.currentScript;
        if (!(script instanceof HTMLScriptElement) || script === ours) return;
        if (from ? !comes(script.src) : script.src && !script.src.startsWith("data:")) return;
        const code = script.src.startsWith("data:") ? quietly(() => decodeURIComponent(script.src)) ?? script.src : script.textContent;
        if (holds(code)) abort();
      };
      watch(chain, { get: (read) => (check(), read()), set: (next, write) => (check(), write(next)) });
    },
    "abort-on-stack-trace"(chain, text = "") {
      const holds = pattern(text);
      const check = () => holds(new Error().stack ?? "") && abort();
      if (chain && text) watch(chain, { get: (read) => (check(), read()), set: (next, write) => (check(), write(next)) });
    },
    "prevent-window-open"(text = "", delay = "", decoy = "") {
      // An older form began with 0 or 1, to say whether the text should match.
      if (text === "0" || text === "1") [text, delay, decoy] = [text === "0" ? `!${delay}` : delay, "", decoy];
      const holds = text === "" || text === "*" ? () => true : condition(text);
      wrap(window, "open", (original, self, args) => {
        if (!holds(args.join(" "))) return apply(original, self, args);
        if (delay === "" && !decoy) return null;
        // Some pages check that they were given a window.
        const frame = document.createElement("iframe");
        frame.style.cssText = "position:fixed;top:-1px;left:-1px;width:1px;height:1px;border:0;visibility:hidden";
        document.body?.append(frame);
        setTimeout(() => frame.remove(), (Number(delay) || 1) * 1000);
        return frame.contentWindow;
      });
    },
    "remove-node-text": (nodeName, text) => nodeName && text && eachText(nodeName, ((holds) => (before) => (holds(before) ? "" : before))(pattern(text))),
    "trusted-replace-node-text"(nodeName, text, replacement = "", ...options) {
      if (!nodeName || !text) return;
      const parts = /^\/(.+)\/([a-z]*)$/s.exec(text);
      const find = text === "*" ? /^[\s\S]*$/ : parts ? new RegExp(parts[1], parts[2]) : text;
      const at = options.indexOf("condition");
      const holds = at < 0 ? () => true : pattern(options[at + 1]);
      eachText(nodeName, (before) => (holds(before) ? before.replace(find, replacement) : before));
    },
    "prevent-setTimeout": timer("setTimeout"),
    "prevent-setInterval": timer("setInterval"),
    "adjust-setTimeout": hurry("setTimeout"),
    "adjust-setInterval": hurry("setInterval"),
    "prevent-addEventListener"(type = "", text = "") {
      const [named, holds] = [condition(type), condition(text)];
      // Whole names, unless it is an expression.
      const isIt = type === "" || /^!?\//.test(type) ? named : (name) => type.split("|").includes(String(name));
      wrap(EventTarget.prototype, "addEventListener", (original, self, args) => {
        if (args[1] && isIt(args[0]) && holds(source(args[1]))) return undefined;
        return apply(original, self, args);
      });
    },
    "prevent-fetch"(text = "", body = "") {
      if (!text) return;
      const holds = request(text === "*" ? "" : text);
      wrap(window, "fetch", (original, self, args) => {
        const [what, init = {}] = args;
        const from = what instanceof Request ? what : {};
        const url = quietly(() => new URL(what instanceof Request ? what.url : String(what), document.baseURI).href) ?? String(what);
        const get = (name) => init?.[name] ?? from[name];
        const details = { url, method: get("method") ?? "GET", mode: get("mode"), credentials: get("credentials"), body: typeof init?.body === "string" ? init.body : "", referrer: get("referrer"), cache: get("cache"), redirect: get("redirect") };
        if (!holds(details)) return apply(original, self, args);
        const response = new Response(reply(body), { status: 200, statusText: "OK" });
        defineProperty(response, "url", { value: url });
        return Promise.resolve(response);
      });
    },
    "prevent-xhr"(text = "", body = "") {
      if (!text) return;
      const holds = request(text === "*" ? "" : text);
      const stopped = new WeakMap();
      const { prototype } = XMLHttpRequest;
      wrap(prototype, "open", (original, self, args) => {
        const url = quietly(() => new URL(String(args[1]), document.baseURI).href) ?? String(args[1]);
        if (holds({ method: String(args[0]).toUpperCase(), url })) stopped.set(self, url); else stopped.delete(self);
        return apply(original, self, args);
      });
      wrap(prototype, "send", (original, self, args) => {
        if (!stopped.has(self)) return apply(original, self, args);
        const written = reply(body);
        const response = self.responseType === "json" ? quietly(() => JSON.parse(written)) ?? null : self.responseType === "arraybuffer" ? new ArrayBuffer(0) : self.responseType === "blob" ? new Blob([]) : written;
        const values = { readyState: 4, status: 200, statusText: "OK", response, responseURL: stopped.get(self) };
        if (self.responseType === "" || self.responseType === "text") values.responseText = written;
        for (const [name, value] of Object.entries(values)) defineProperty(self, name, { configurable: true, value });
        setTimeout(() => ["readystatechange", "load", "loadend"].forEach((type) => self.dispatchEvent(type === "readystatechange" ? new Event(type) : new ProgressEvent(type))), 1);
        return undefined;
      });
    },
    "prevent-eval-if"(text = "") {
      const holds = condition(text);
      // The page's own `eval` sees its local names only if left in place, so this one always runs apart.
      if (text) wrap(window, "eval", (original, self, args) => (holds(args[0]) ? undefined : apply(original, self, args)));
    },
    "json-prune"(remove = "", needed = "") {
      if (!remove) return;
      wrap(JSON, "parse", (original, self, args) => pruned(apply(original, self, args), remove, needed));
      wrap(Response.prototype, "json", (original, self, args) => apply(original, self, args).then((object) => pruned(object, remove, needed)));
    },
    "json-prune-fetch-response"(remove = "", needed = "", ...options) {
      if (!remove) return;
      const at = options.indexOf("propsToMatch");
      const holds = request(at < 0 ? "" : options[at + 1]);
      wrap(window, "fetch", async (original, self, args) => {
        const response = await apply(original, self, args);
        if (!holds({ url: response.url, method: args[1]?.method ?? args[0]?.method ?? "GET" })) return response;
        try {
          const made = new Response(JSON.stringify(pruned(await response.clone().json(), remove, needed)), response);
          defineProperty(made, "url", { value: response.url });
          return made;
        } catch { return response; }
      });
    },
    "remove-attr"(names = "", selector = "", when = "") {
      const list = names.split(/\s*\|\s*/).filter(Boolean);
      if (!list.length) return;
      const where = selector || list.map((name) => `[${CSS.escape(name)}]`).join(",");
      keepDoing(() => document.querySelectorAll(where).forEach((element) => list.forEach((name) => element.hasAttribute(name) && element.removeAttribute(name))));
    },
    "remove-class"(names = "", selector = "") {
      const list = names.split(/\s*\|\s*/).filter(Boolean);
      if (!list.length) return;
      const where = selector || list.map((name) => `.${CSS.escape(name)}`).join(",");
      keepDoing(() => document.querySelectorAll(where).forEach((element) => list.some((name) => element.classList.contains(name)) && element.classList.remove(...list)));
    },
    "href-sanitizer"(selector = "", from = "text") {
      if (!selector) return;
      const found = (link) => {
        if (from === "text") return link.textContent.trim();
        const attribute = /^\[(.+)\]$/.exec(from);
        if (attribute) return link.getAttribute(attribute[1]);
        const parameter = /^\?(.+)$/.exec(from);
        return parameter ? new URL(link.href).searchParams.get(parameter[1]) : null;
      };
      keepDoing(() => document.querySelectorAll(selector).forEach((link) => quietly(() => {
        const url = new URL(found(link));
        if (/^https?:$/.test(url.protocol) && link.href !== url.href) link.href = url.href;
      })));
    },
    "remove-cookie"(name = "") {
      const holds = pattern(name);
      if (!name) return;
      const clear = () => {
        for (const part of document.cookie.split(";")) {
          const key = part.split("=")[0].trim();
          if (!key || !holds(key)) continue;
          const hosts = location.hostname.split(".").map((_, index, all) => all.slice(index).join("."));
          for (const domain of ["", ...hosts.map((host) => `; domain=${host}`)]) for (const path of ["", "; path=/"]) document.cookie = `${key}=; max-age=0${domain}${path}`;
        }
      };
      clear();
      addEventListener("beforeunload", clear);
    },
    "set-cookie"(name = "", value = "", path = "") {
      if (!name || !storable.test(value) || value === "$remove$") return;
      if (document.cookie.split("; ").includes(`${name}=${value}`)) return;
      document.cookie = `${name}=${value}; path=${path === "none" ? "" : "/"}; max-age=31536000${location.protocol === "https:" ? "; secure" : ""}`;
    },
    "set-local-storage-item": (name, value = "") => store(localStorage, name, value),
    "set-session-storage-item": (name, value = "") => store(sessionStorage, name, value),
    "nowebrtc"() {
      const Nobody = function () {};
      for (const name of ["close", "createDataChannel", "createOffer", "setRemoteDescription", "setLocalDescription", "addEventListener"]) Nobody.prototype[name] = () => Promise.resolve();
      for (const name of ["RTCPeerConnection", "webkitRTCPeerConnection"]) if (window[name]) window[name] = Nobody;
    },
  };
  function store(storage, name, value) {
    if (!name || !storable.test(value)) return;
    if (value === "$remove$") storage.removeItem(name); else storage.setItem(name, value === "''" ? "" : value);
  }

  if (calls === undefined) return Object.keys(scripts);
  for (const [name, ...args] of calls) {
    if (Object.hasOwn(scripts, name)) quietly(() => scripts[name](...args));
  }
  return undefined;
}

// Other names that lists use for the same scripts, and those that only lists we trust may call.
export const ALIASES = {
  "set-constant": ["set"], "abort-on-property-read": ["aopr"], "abort-on-property-write": ["aopw"],
  "abort-current-script": ["acs", "acis", "abort-current-inline-script"], "abort-on-stack-trace": ["aost"],
  "prevent-window-open": ["nowoif", "no-window-open-if", "window.open-defuser"], "remove-node-text": ["rmnt"],
  "trusted-replace-node-text": ["trusted-rpnt", "replace-node-text", "rpnt"],
  "prevent-setTimeout": ["nostif", "no-setTimeout-if", "setTimeout-defuser"], "prevent-setInterval": ["nosiif", "no-setInterval-if", "setInterval-defuser"],
  "adjust-setTimeout": ["nano-stb", "nano-setTimeout-booster"], "adjust-setInterval": ["nano-sib", "nano-setInterval-booster"],
  "prevent-addEventListener": ["aeld", "addEventListener-defuser"], "prevent-fetch": ["no-fetch-if"], "prevent-xhr": ["no-xhr-if"],
  "prevent-eval-if": ["noeval-if"], "remove-attr": ["ra"], "remove-class": ["rc"], "remove-cookie": ["cookie-remover"],
};
export const TRUSTED = ["trusted-replace-node-text"];
