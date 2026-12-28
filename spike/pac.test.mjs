import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";
import { NEVER_DECRYPT } from "../extension/never-decrypt.js";
import { buildPac, proxiesFor } from "../extension/pac.js";

const context = vm.createContext({});
vm.runInContext(buildPac({ port: 8123, neverDecrypt: ["bank.example"] }), context);
const find = (host) => context.FindProxyForURL(`https://${host}/`, host);

test("sends public hosts to the proxy, with a direct fallback", () => {
  for (const host of ["example.com", "notbank.example", "8.8.8.8", "172.32.0.1", "2606:4700::1", "fd.example.com"])
    assert.equal(find(host), "PROXY 127.0.0.1:8123; DIRECT", host);
});

test("keeps never-decrypt and private hosts away from it", () => {
  for (const host of [
    "bank.example", "www.bank.example", "BANK.example.", "localhost", "a.localhost", "printer", "nas.local",
    "10.1.2.3", "127.0.0.1", "172.16.0.1", "192.168.1.1", "169.254.0.1", "100.64.0.1", "::1", "fd00::1", "fe80::1",
  ]) assert.equal(find(host), "DIRECT", host);
});

test("the built-in list is well formed and covers each kind of site", () => {
  for (const host of NEVER_DECRYPT) assert.match(host, /^[a-z0-9-]+(\.[a-z0-9-]+)*$/);
  assert.equal(new Set(NEVER_DECRYPT).size, NEVER_DECRYPT.length);
  const builtIn = vm.createContext({});
  vm.runInContext(buildPac({ port: 8123, neverDecrypt: NEVER_DECRYPT }), builtIn);
  const route = (host) => builtIn.FindProxyForURL(`https://${host}/`, host);
  for (const host of ["www.irs.gov", "www.tax.service.gov.uk", "www.nhs.uk", "secure.chase.com", "www.paypal.com"])
    assert.equal(route(host), "DIRECT", host);
  for (const host of ["notchase.com", "gov.example.com", "news.example"]) assert.match(route(host), /^PROXY/, host);
});

test("tells Firefox the same, request by request", () => {
  const route = { port: 8123, neverDecrypt: ["bank.example"] };
  const through = [{ type: "http", host: "127.0.0.1", port: 8123 }, { type: "direct" }];
  for (const url of ["https://example.com/a?b", "http://notbank.example/", "wss://[2606:4700::1]/", "https://8.8.8.8:8443/"])
    assert.deepEqual(proxiesFor(url, route), through, url);
  for (const url of ["https://www.bank.example/", "http://localhost:3000/", "https://[::1]/", "https://[fd00::1]:8443/", "http://192.168.1.1/"])
    assert.deepEqual(proxiesFor(url, route), { type: "direct" }, url);
  // What one request was told says nothing about the next.
  assert.deepEqual(proxiesFor("https://www.bank.example/", { port: 9, neverDecrypt: [] }), [{ ...through[0], port: 9 }, through[1]]);
});

// The Windows app's own script does the same, in the JavaScript of 2009 (app/src/pac.rs puts it together).
const forWindows = vm.createContext({});
const script = readFileSync(new URL("../app/data/proxy.pac", import.meta.url), "utf8");
vm.runInContext(`var PORT = 8123; var NEVER_DECRYPT = {"bank.example": 1, "gov": 1};${script}`, forWindows);
const onWindows = (url, host = new URL(url).hostname) => forWindows.FindProxyForURL(url, host);

test("the Windows app's script agrees with the extension's", () => {
  for (const host of [
    "example.com", "notbank.example", "8.8.8.8", "172.32.0.1", "2606:4700::1", "fd.example.com", "hasownproperty.example", "192.0.2.150",
    "bank.example", "www.bank.example", "BANK.example.", "localhost", "a.localhost", "printer", "nas.local", "local.example",
    "10.1.2.3", "127.0.0.1", "172.16.0.1", "192.168.1.1", "169.254.0.1", "100.64.0.1", "::1", "fd00::1", "fe80::1",
  ]) assert.equal(onWindows(`https://${host}/`, host), find(host), host);
  assert.equal(onWindows("https://www.irs.gov/"), "DIRECT");
  assert.equal(onWindows("https://gov.example.com/"), "PROXY 127.0.0.1:8123; DIRECT");
});

test("the Windows app's script leaves other protocols alone", () => {
  for (const url of ["http://a.test/", "https://a.test/", "ws://a.test/", "WSS://a.test/"]) assert.match(onWindows(url), /^PROXY/, url);
  assert.equal(onWindows("ftp://a.test/"), "DIRECT");
});
