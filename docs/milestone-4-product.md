# Milestone 4: the product around it

## List updates: done

The app keeps uBlock's nine default lists up to date by itself (`app/src/lists.rs`). They
are in `lists/` in its folder. Given lists on the command line, as in the tests, it uses
those and fetches nothing.

- **When:** each list says how long it is good for, from 12 hours (URLhaus, uBlock's quick
  fixes) to 13 days. ad150 looks for lists that are due when it starts and every hour.
- **From where:** the places uBlock Origin uses, over HTTPS, with a second address for all
  but Peter Lowe's.
- **New rules apply at once.** No restart, and requests are held to the old rules meanwhile.
- **If a list cannot be had,** or what arrives is cut short, an error or a web page, the old
  copy stays and ad150 tries again an hour later.
- **On the very first start** there are no lists, so nothing is blocked until they arrive.

uBlock's own lists may use scripts that others may not, so whoever controls those addresses
has that power over pages, as with uBlock itself.

All 17 addresses answered on 24 December 2026, asked for headers only. The first
real update ran in the Safari trial that day: it fetched uBlock's quick fixes, the only list
that was due, and put them to work. The tests use a server on this machine.

Not done: lists the user adds, and the user's own rules (the rest of A6 in the PRD).

## The Mac app: done

`mac/` is a native app that starts `ad150-app` and shows how it is doing: the state, how many
requests were blocked today and in the last seven days, and the age of the filter lists. It
lives in the status bar, and in the Dock only while it has a window open.

- **It is told totals, never sites.** `ad150-app --companion` prints them, takes "update
  lists" on standard input, and stops when that closes, so it cannot outlive the app.
- **Pausing stops the blocker.** Chrome then goes direct, as it does whenever ad150 is not
  running. This is separate from the extension's own pause, and the extension's popup says
  that the app isn't running.
- **It can open at login,** if turned on in its settings.
- `AD150_PICTURES=folder` makes a debug build draw every view in every state, and quit.

It does not set Chrome up. Until there is an installer, the everyday Chrome has neither the
extension nor trust in ad150's certificate, and the app says it is waiting for a browser.

## Which browsers

`ad150-app` serves the browsers in `app/data/browsers.json`, each known by its developer's
signature: Google Chrome and Microsoft Edge, in all their release channels. To allow another
one built on Chromium, put a `browsers.json` of the same shape in
`~/Library/Application Support/ad150` and start ad150 again. A file with a mistake in it is
ignored, and `ad150-app` prints why.

- **Edge has not been tried yet.** Its identifiers come from Homebrew's package and its team
  from other Microsoft apps. The installer has to register the messaging host with Edge too.
- **Safari works,** in [its trial](safari-trial.md) on real sites, but through a program of its
  own (`app/examples/safari_trial.rs`). The Mac app does not run that yet.

## Still to do

- [Windows and Linux](windows-and-linux.md), looked at before the installer
- The installer
- Recognising Safari by pairing, parked ([notes](safari-trial.md#recognising-safari-without-the-private-call))
