// What Windows' proxy setting points to, for every program that goes by it. Windows' own programs run
// this with a JavaScript engine from 2009, so it is written for that. PORT and NEVER_DECRYPT come before it.
function FindProxyForURL(url, host) {
  host = host.toLowerCase().replace(/\.$/, "");
  // The proxy speaks no other language, such as FTP.
  if (!/^(http|ws)s?:/i.test(url)) return "DIRECT";

  var v4 = /^(\d+)\.(\d+)\.\d+\.\d+$/.exec(host);
  if (v4) {
    var a = Number(v4[1]), b = Number(v4[2]);
    if (
      a === 0 || a === 10 || a === 127 ||
      (a === 169 && b === 254) ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      (a === 100 && b >= 64 && b <= 127)
    ) return "DIRECT";
  } else if (host.indexOf(":") >= 0) {
    if (/^\[?(::|f[cd]|fe[89ab])/.test(host)) return "DIRECT";
  } else {
    if (host.indexOf(".") < 0 || /\.(localhost|local)$/.test(host)) return "DIRECT";
    // DIRECT means that ad150 never sees the connection, so it cannot decrypt it.
    for (var dot = -1; ; ) {
      if (NEVER_DECRYPT.hasOwnProperty(host.substring(dot + 1))) return "DIRECT";
      dot = host.indexOf(".", dot + 1);
      if (dot < 0) break;
    }
  }
  // If nothing is listening on the port, a program moves on to DIRECT by itself.
  return "PROXY 127.0.0.1:" + PORT + "; DIRECT";
}
