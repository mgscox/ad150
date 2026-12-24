// Compares Chrome's verdict on public bad-certificate sites with and without the
// app in between (PRD S3). Needs the internet, so it is run by hand:
//   node spike/bad-certificates.mjs [SITE...]
import { createWorld } from "./world.mjs";

const badssl = `expired wrong.host self-signed untrusted-root revoked no-common-name no-subject incomplete-chain
  sha1-intermediate sha256 ecc256 ecc384 rsa4096 1000-sans 10000-sans rc4-md5 rc4 3des null dh480 dh512 dh1024 dh2048
  dh-small-subgroup dh-composite static-rsa no-sct invalid-expected-sct superfish edellroot dsdtestprovider preact-cli
  webpack-dev-server mitm-software client client-cert-missing hsts pinning-test`.split(/\s+/).map((name) => `${name}.badssl.com`);
const sites = process.argv.length > 2 ? process.argv.slice(2) : [
  ...badssl, "tls-v1-0.badssl.com:1010", "tls-v1-1.badssl.com:1011", "tls-v1-2.badssl.com:1012",
  "revoked.grc.com", "digicert-tls-ecc-p384-root-g5-revoked.chain-demos.digicert.com",
];
const PATIENCE = 6_000;
// A dropped or silent connection says nothing about the certificate. The test site
// does this to everyone when busy, so such visits go to the back of the queue.
const VISITS = 5;
const dropped = (verdict) => /CONNECTION_(RESET|CLOSED|TIMED_OUT)|no answer/.test(verdict);

async function verdicts(settings, state) {
  const world = await createWorld(settings);
  try {
    await world.state(state);
    const found = {};
    const queue = [...sites];
    const visits = {};
    const visitor = async () => {
      for (let site; (site = queue.shift()); ) {
        const page = await world.chrome.openPage();
        let timer;
        const giveUp = new Promise((resolve) => (timer = setTimeout(resolve, PATIENCE, "no answer")));
        // Leaving a visit that hangs makes it fail later, when nobody is waiting.
        const visit = page.goto(`https://${site}/`).catch(() => "no answer");
        found[site] = await Promise.race([visit, giveUp]);
        clearTimeout(timer);
        visits[site] = (visits[site] ?? 0) + 1;
        if (dropped(found[site]) && visits[site] < VISITS) queue.push(site);
      }
    };
    await Promise.all(Array.from({ length: 4 }, visitor));
    return { found, log: world.app?.log ?? [] };
  } finally {
    await world.destroy();
  }
}

const [alone, through] = await Promise.all([verdicts({ app: false }, "direct"), verdicts({}, "filtering")]);
let masked = 0;
let differ = 0;
let unanswered = 0;
for (const site of sites) {
  const [before, after] = [alone.found[site], through.found[site]];
  const how = through.log.filter(({ event, host }) => event === "connection" && host === site.split(":")[0])
    .map(({ action, reason }) => (reason ? `${action}: ${reason}` : action));
  const silent = dropped(before) || dropped(after);
  const note = before === after ? "" : silent ? "unanswered" : before !== "ok" && after === "ok" ? "MASKED" : "differs";
  masked += note === "MASKED";
  differ += note === "MASKED" || note === "differs";
  unanswered += note === "unanswered";
  console.log([site.padEnd(48), before.padEnd(38), after.padEnd(38), [...new Set(how)].join(", ").padEnd(40), note].join(" "));
}
console.log(`${sites.length} sites, ${differ} with a different verdict, ${masked} bad ones masked by the app, ${unanswered} that answered only one side`);
process.exitCode = masked ? 1 : 0;
