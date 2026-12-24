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

## Still to do

- [Windows and Linux](windows-and-linux.md), looked at before the installer
- The installer, and starting at login
- Recognising Safari by pairing, parked ([notes](safari-trial.md#recognising-safari-without-the-private-call))
