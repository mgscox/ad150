import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { NEVER_DECRYPT } from "../extension/never-decrypt.js";
import { buildPac } from "../extension/pac.js";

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
