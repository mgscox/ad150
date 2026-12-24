# Milestone 1: routing spike

Run on 23 December 2026 with Chrome 159.0.8154.113 (headless) on macOS, Apple silicon.

## Gate

| Gate item | Result |
| --- | --- |
| Fail-open works | Yes, including for pages already loading when the app hangs (finding 2) |
| Can an MV3 extension supply proxy credentials? | Yes for web pages, no for Chrome's own requests. So the app checks the calling process instead (finding 1) |
| Does HTTP/3 go around the proxy? | No. WebTransport doesn't either. WebRTC does (finding 4) |

## Measured

One machine, seven runs of the final version. These are observations, not test assertions.

| Event | Time |
| --- | --- |
| App killed, next page loads through Chrome's own fallback | 13 ms (one run) |
| App killed, extension switches routing off | 278-468 ms |
| App frozen, messaging host kills it | 1.9-2.0 s |
| App frozen, a page already waiting on it loads | 1.9-2.0 s |

The PRD target is 3 seconds.

## Findings

### 1. A proxy password breaks Chrome's own services, so there isn't one

The first version used a password. Chrome hides some requests from extensions, so nothing
could answer the proxy's login challenge for them. A Google background service never got
through, and the Web Store failed when it was the first page opened.

The app now checks who is calling:

1. Chrome starts the messaging host, which connects to the app's control socket.
2. The kernel tells the app which process that is. Its parent must be Google Chrome,
   proved by code signature. That browser is then paired until the link closes.
3. For each proxy connection, the app finds the process holding the other end. It must be
   the paired browser or a direct child of it. Anything else is hung up on without a reply.

Both failing services now connect. The extension also no longer needs `webRequest` or
access to all sites.

Limits, which bear on S4:

- It identifies one running Chrome, not one profile. Other profiles open in that Chrome
  would be admitted, though only a profile with the extension is routed here.
- Another program could still get in by controlling Chrome itself.
- Only Google Chrome (stable, beta, dev, canary) pairs. Chromium and Chrome for Testing
  do not.
- It is macOS-only code, kept in `app/src/process.rs`. Windows needs its own version.
- The cost per connection with many tabs open has not been measured.

### 2. A hung app traps pages that were already loading, so it is killed

Switching to direct rescues new loads only. The messaging host now sends `SIGKILL` to an
app that has not answered for 1.5 seconds, and waiting pages then load.

- A kill also cuts off downloads and other connections in progress through the app.
- Nothing restarts the app yet. Filtering stays off until it is started again. That
  belongs with start-at-login (A8).

### 3. Per-site bypass cannot work by routing alone

A PAC script sees the host requested, not the page asking. With `bank.test` bypassed, its
requests to other hosts still reached the proxy (covered by a test). From milestone 2,
those would be decrypted. The PRD's "never decrypted" promise holds for the bypassed
host only.

### 4. WebRTC ignores the proxy

It sent UDP straight out. Chrome's `privacy` API may be able to stop this, at the risk of
breaking video calls. Untested.

### 5. Chrome avoids a restarted app unless routing is set again

After a failure Chrome skips a proxy for 5 minutes, according to its documentation. With
settings untouched, it still avoided the app after a restart on the same port. When the
extension cleared and re-set the PAC script, and the app used a new port, filtering
resumed at once. Same port with a re-set script was not tested.

### 6. A proxy hides local addresses from Chrome

Chrome's protection for local services relies on seeing the real address. Behind a proxy
it cannot, so the app refuses names that resolve to this machine. It does not yet refuse
names that resolve to other devices on the local network.

## Design choices to keep

- The health timer lives in the messaging host, because Chrome can stop an extension's
  worker at any time.
- "Up" means the app *answered*. A frozen app still accepts connections.
- Routing uses the `regular_only` scope. The default would include Incognito (S7).
- Switching off *clears* the setting, which restores a proxy the user already had. The
  PAC script's own `DIRECT` fallback does not.
- The control socket is in a folder only this user can open, and callers are still checked.

## Not covered

- Windows, and Chrome with a visible window.
- Restarting Chrome with routing already on.
- HTTP/3 on a live site: the one tried never used it, even unproxied. The result above
  comes from forcing HTTP/3 and watching a local UDP socket, with an unproxied control.
- Performance, and other extensions that also set a proxy.
- HTTP/2 between Chrome and the app (A1).
