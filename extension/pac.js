// Runs inside Chrome's PAC sandbox, so it must be self-contained.
// It sees the host being requested, never the page that asked for it.
function FindProxyForURL(url, host) {
  host = host.toLowerCase().replace(/\.$/, "");
  const inDomain = (domain) => host === domain || host.endsWith("." + domain);

  const v4 = /^(\d+)\.(\d+)\.\d+\.\d+$/.exec(host);
  if (v4) {
    const a = Number(v4[1]);
    const b = Number(v4[2]);
    if (
      a === 0 || a === 10 || a === 127 ||
      (a === 169 && b === 254) ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      (a === 100 && b >= 64 && b <= 127)
    ) return "DIRECT";
  } else if (host.includes(":")) {
    if (/^(::|f[cd]|fe[89ab])/.test(host)) return "DIRECT";
  } else if (!host.includes(".") || inDomain("localhost") || inDomain("local")) {
    return "DIRECT";
  }

  // DIRECT means the app never sees the connection, so it cannot decrypt it.
  if (NEVER_DECRYPT.some(inDomain)) return "DIRECT";
  // If nothing is listening on the port, Chrome moves on to DIRECT by itself.
  return "PROXY 127.0.0.1:" + PORT + "; DIRECT";
}

export function buildPac({ port, neverDecrypt }) {
  return `const PORT = ${Number(port)};\nconst NEVER_DECRYPT = ${JSON.stringify(neverDecrypt)};\n${FindProxyForURL}`;
}

// Firefox takes no script. It asks the extension about each request, and the function above answers
// here too, going by these.
let PORT;
let NEVER_DECRYPT;

/** Where Firefox should send a request: the same as the script says, in Firefox's words. */
export function proxiesFor(url, { port, neverDecrypt }) {
  [PORT, NEVER_DECRYPT] = [Number(port), neverDecrypt];
  // The script is given an IPv6 address without its brackets.
  const host = new URL(url).hostname.replace(/^\[|\]$/g, "");
  if (FindProxyForURL(url, host) === "DIRECT") return { type: "direct" };
  return [{ type: "http", host: "127.0.0.1", port: PORT }, { type: "direct" }];
}
