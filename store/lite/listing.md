# What to enter in App Store Connect

**Name:** ad150 Lite. **Subtitle:** Ad blocker for Safari. **Language:** English (U.K.).
**Category:** Utilities. **Price:** free, with no purchases in the app.

**Promotional text:**

> Blocks ads and trackers in Safari, and says no to cookie banners for you. Free and open source.

**Description:**

> ad150 Lite blocks ads and trackers in Safari, and answers cookie banners so that you don’t have to. It says no.
>
> • Blocks ads and trackers before they load
> • Hides the gaps they leave
> • Presses “Reject all” on common cookie banners
> • Shows how much it blocked today and this week
> • Lives in the system bar, where you can pause it
> • Keeps its filter lists up to date, and lets you add your own
>
> PRIVATE
> Safari does the blocking, by rules that ad150 Lite writes on your Mac. The developer receives nothing: no browsing history, no page content, no usage figures. There is no account.
>
> SETTING IT UP
> Open ad150 Lite, press the button, and tick it in Safari’s settings. Keep it open in the system bar for cookie banners and for hiding what is left of ads.
>
> GOOD TO KNOW
> Some ads get through, such as those in many video players. Cookie banners on bank, health and government sites are left for you to answer.
>
> Open source, under the MIT licence.

**Keywords:** `adblock,ads,tracker,cookie,banner,consent,privacy,filter,extension,content,web,browser`

**Support address:** `https://ad150.app`. **Marketing address:** `https://ad150.app`.
**Copyright:** the year and the account's name.

**Pictures**, 2880 × 1800, in this order: `1-blocks.jpg`, `2-banners.jpg`, `3-bar.jpg`, `4-lists.jpg`.

## App privacy

**Privacy policy:** `https://ad150.app/privacy#lite`

**Do you collect data from this app?** No. Apple counts data as collected when it leaves the device and is
kept longer than answering the request takes. Lite only asks for its filter lists, and says nothing about
the user or the sites they visit.

## Other answers

- **Encryption:** the app says in its `Info.plist` that it uses none that needs papers. It fetches lists
  over macOS's own HTTPS, and `mac/store.sh` checks that it has no other. The answer is the account
  holder's to give.
- **Age rating:** No or None to everything. It shows no web pages itself.
- **Content rights:** it has content by others, the filter lists, and may use it. It fetches them from
  their publishers, who put them out for blockers to use.

## Notes for App Review

> No account is needed.
>
> 1. Open the app and press the button. Safari’s settings open. Tick ad150 Lite there and allow it on every website.
> 2. Open any news site with ads. The app’s window counts what Safari blocked, after up to a minute.
> 3. For cookie banners, open a site with a OneTrust, Cookiebot or Didomi banner from a country where it is shown, such as the UK. It is refused within a few seconds.
>
> Why every website: ads, trackers and cookie banners can be on any site.
>
> How it blocks: the app fetches public filter lists over HTTPS and writes declarativeNetRequest rules from them. Lists are data. They can name one of the small scripts that are in the app’s Safari extension, and give it settings. No code is downloaded.
>
> Opening at login is off until the user switches it on.
>
> The app’s window has a card, which can be hidden for good, that mentions a separate free app by the same developer for other browsers. Nothing in this app depends on it, and nothing is sold in either.
>
> The source is at https://github.com/mgscox/ad150.
