# Milestone 3: the in-page half

Run on 23 December 2026 with Chrome 159.0.8154.113 (headless) on macOS, Apple silicon.

## Gate: block rate against uBlock Origin on Firefox

**Met: every request uBlock blocked in the sample, against a target of 95%.** Measured on
24 December 2026 with Firefox 162.0.2 and uBlock Origin 1.78.2 on its default lists, over
40 sites.

| | Run 1 | Run 2 |
| --- | --- | --- |
| Requests uBlock blocked, put to ad150's filter | 514 of 514 | 501 of 501 |
| Blocked by ad150 but not by uBlock | 0 | 0 |

Live in Chrome, over the same sites, ad150 blocked all 246 addresses that uBlock blocked
in run 2 and Chrome also asked for. It blocked nothing that loaded under uBlock.

The table is the gate: the same requests, so the two browsers being shown different ads
cannot sway it. The live run checks it in real Chrome. Both use uBlock's own lists, so a
perfect score means "as good as uBlock on these pages", not "blocks every ad".

How run 2 got there: 97.6% with seven lists, 98.2% with all nine, 99.2% after blocking
browser reports, 99.4% with beacons, and all of it with real names. **Earlier versions of
this page gave 98.0%, 98.6% and 99.6% for the first three.** Those were too high. uBlock
logs the real name of a disguised server as a request of its own, and the comparison gave
ad150 credit for blocking names it would never have seen.

### What this does not show

- **Cookie banners were left unanswered.** Many UK and EU sites hold back most ads until
  visitors agree, so the ad-heaviest state of these pages was not tested.
- **It counts requests, not ads seen.** Nobody compared the pages by eye, and YouTube's
  video ads were not tested.
- **12 of the 40 sites turned the test Chrome away**, so the live row covers 28 (27 in the last
  column, where El País did too). They
  refuse plain headless Chrome in the same way, so ad150 is not the cause.
- **Firefox saw IMDb's robot check** rather than its front page.
- Addresses hidden by the network's DNS were looked up through Cloudflare instead.

### Found on the way

ad150 connects to a server before it checks the address against the rules, so it can see
the certificate. A blocked ad server therefore still sees a connection from this
machine, though not what was asked for.

### Repeat it

Put `Firefox.app` and uBlock Origin's `ublock.xpi` in a folder and name it in `BENCH`.
Each script takes one half of the sites (`0 2`, `1 2`); run the halves side by side.

    (cd app && cargo build --release && cargo build --release --example decide)
    export BENCH=/path/to/folder AD150_BUILD=release
    node spike/block-rate/ublock.mjs 0 2 & node spike/block-rate/ublock.mjs 1 2; wait
    node spike/block-rate/ad150.mjs 0 2 & node spike/block-rate/ad150.mjs 1 2; wait
    node spike/block-rate/compare.mjs

## What works

- **Hiding ads.** Site-specific and general rules, including ones CSS cannot express
  ("the box around the text *Promoted*"). Elements that arrive later are hidden too.
- **Running scripts before the page's own.** uBlock Origin's library, 100 scripts,
  including in frames.
- **The popup.** A switch for the site, a pause for every site, and a count of blocked
  requests.

Switching a site off means it goes direct, undecrypted. Its requests to other sites are not
filtered, nothing on it is hidden, and no scripts run. Turning on a site from the
never-decrypt list is possible; the popup says what that means first.

## How a page gets its scripts in time

A script that must beat the page cannot wait for an answer from the app. So the app adds
the script names and arguments to the page's own response, in a `Server-Timing` header.
The extension reads that before any of the page's code runs. The code itself ships in the
extension; only names and arguments travel.

What to hide is asked over the control link instead, which now carries questions both ways.

Only uBlock's own lists may use the scripts uBlock marks as trusted (`--trusted-list`).
EasyList and EasyPrivacy may not.

## Beacons

Pages use beacons to send tracking data as you leave. The lists have rules for them, but
Chrome does not say that a request is one.

Over HTTP/2, Chrome gives beacons a priority (`u=4`) that none of the ordinary requests
tested had. The app goes by that. It is an observation about Chrome 159, not a promise, so
a test fails if it changes. Over HTTP/1.1 there is no priority, so the app takes data sent
by a page that cannot read the reply as a likely beacon. That misses beacons carrying
JSON, and can take a page's own request for one.

## Trackers behind another name

Some trackers are given a name on the site that uses them, such as
`bytes.webmd.com` for a server that is really `v.bytes.media`. The app asks macOS for the
real name in the same lookup that finds the address, and checks that against the rules too.
It uses the Mac's own DNS settings, keeps no record, and makes no extra lookups.

The safeguards are uBlock's. The real name is not checked when:

- a rule already allows the address asked for
- it is on the same domain, or the address is the page's own host
- the lists excuse the page (`$cname`)
- the user opened the page directly

Only the name is checked, not the path, because many sites can share one server. macOS
gives only the last name in a chain, so a tracker in the middle of one is missed. uBlock
has the same limit. If the network's DNS hides a host, its real name is hidden too.

## Browser reports

A site can have Chrome report what went wrong on a page, including the page's address,
often to another company. ad150 blocks these by default, as uBlock does. The switch is on
the settings page, which the popup links to.

- Chrome labels the older kind (`report-uri`) as a report. The newer kind (`report-to`) has
  no label, so the app goes by its content type.
- The newer kind mixes security reports with others, such as crashes and network errors.
  All are blocked, which is wider than uBlock's setting.
- Before sending the newer kind to another site, Chrome asks that site's permission. That
  request is not blocked. It names the site you are on, but not the page.
- If two copies of Chrome use the app and one turns the setting off, reports are let
  through for both, because the app cannot tell whose request is whose.

## Cookie banners

"Reject cookie banners" on the settings page is on by default, as adding the extension is the
choice. With it on, the extension
runs Consent-O-Matic's engine in each page and refuses every kind of consent. It has rules
for OneTrust, Cookiebot, Didomi, Sourcepoint and Quantcast. ad150 itself adds the banner on
Google's own sites, such as developer.chrome.com. With it off, none of that code
is loaded. It never runs on a site where ad150 is off. In Chrome it works without the app too.

Where a banner has a button that refuses everything, ad150 presses that first. It does not
if the button mentions paying or logging in: 20 Minutes, in France, calls "refuse and
subscribe" by the same name inside its page as others use for plain "refuse". The engine's
rules may not press such a button either.

**It hides a banner with no free way to refuse:** one that offers only to accept or to pay, or
only says OK. The site is given no answer, and the page can scroll. As nothing is saved, the
banner is hidden afresh on each page. Every other control must be a way to pay or log in, or a
link to information. Anything else, even a button ad150 cannot place, leaves the banner for
the user. The check is in `tools/consent-driver.js`.

**Some sites may not work with the banner hidden.** List them in `ACCEPT_ON` in
`extension/cookie-banners.js`, and ad150 accepts there instead. The list is empty: no such site
has been found. Where a listed site's Sourcepoint banner has options, ad150 opens them, accepts
only the uses marked "consent required", refuses the rest and saves. It does not object to
"legitimate interest", which is on a separate screen.

Some of Consent-O-Matic's rules accept everything when they do not recognise a banner.
ad150 stops them pressing the accept buttons it knows of, so that check always comes first.

The tests use small copies of each kind of banner. On real sites, from the UK on
24 December 2026:

| Site | Result |
| --- | --- |
| onetrust.com, Stack Overflow (OneTrust) | Refused all but the necessary cookies |
| Speedtest (OneTrust) | Hidden: it offers only OK. Its cookie has every use on without an answer |
| 20 Minutes (Didomi) | Hidden: refusing means subscribing |
| cookiebot.com (Cookiebot) | Refused all but the necessary cookies |
| The Guardian, The Independent (Sourcepoint) | Hidden: they offer only "accept" or "pay" |
| Der Spiegel (Sourcepoint) | Hidden: the uses it insists on are accept or pay |
| TechRadar (Sourcepoint) | Refused, with its "Essential Cookies Only" button |

Didomi has not been seen refusing on a real site, and Quantcast has not been seen at all.

- **Choices are found by name** where there is no refuse button. A OneTrust category with a name the rules do not know keeps
  the site's own setting.
- **The engine stops looking** five seconds after the page is ready, unless it finds a banner.

## The lists

The app now takes uBlock's nine default lists: seven from before, plus Peter Lowe's ad and
tracking servers (`--hosts-list`, one host a line) and URLhaus's malicious addresses. Both
came with uBlock Origin 1.78.2. The copies the tests use sit in `app/lists/`, which is not in
the repository. The app now [updates its own](milestone-4-product.md).

**Peter Lowe's list may not be used to make money.** Its licence says so plainly. Drop it,
or ask him, before ad150 is sold. URLhaus's list is free for any use (CC0).

## Measurements

| | Result |
| --- | --- |
| Real sites opened with the first seven lists | 10 of 10, same status as plain Chrome |
| Added time to first byte, optimised build | -32 to +24 ms (six sites, median of three) |
| Test app start to filtering, all lists | about 0.8 s, optimised |
| List rules the engine cannot read | about 1,100 of 175,000 |
| Script rules naming something outside the library | 70 of 10,559 |

The unoptimised build is several times slower, so measure speed with
`cargo build --release` and `AD150_BUILD=release`. The sample is small and shows only that
there is no large slowdown.

## Known gaps

- **Redirects, address clean-up and header rules (A4)** are read but not applied. Pages
  that check for a harmless replacement script may notice the blocker.
- **Rules that rewrite HTML (A9)** are not applied.
- **Pages can detect us.** A page can read its own `Server-Timing`, and so see `ad150` and
  the rules used on it.
- **Chrome's saved pages keep their old script list.** The popup's reload button fetches a
  fresh copy, but other tabs and later visits can use the old one until it expires. The
  same goes for pages a site serves from its own offline copy; that case is untested.
- **Frames inside frames.** On a site switched off, requests made by another site's frame
  are still filtered, because the app sees only the frame's address.
- **The extension now asks for access to every site**, which hiding needs. Chrome will show
  that when it is installed.
- **Pages blocked whole** are still let through, as there is no warning page yet.

## Licence

The extension contains uBlock Origin 1.78.2 code, so it is GPLv3 (`extension/LICENSE`).
The unmodified originals are in `vendor/ublock/`. After changing them, run
`node tools/build-scriptlets.mjs`, then rebuild the app.

Consent-O-Matic is MIT. The unmodified originals are in `vendor/consent-o-matic/`. After
changing them or `tools/consent-driver.js`, run `node tools/build-consent.mjs`.

## A test failure worth knowing about

Once, macOS refused to start one of the Chromes the tests launch: "library load denied by
system policy", on the temporary copy Chrome makes of itself. The next 11 full runs were
clean. The tests now report such an exit at once; before, they hung.
