# What to enter in the Chrome Web Store

The name and the short description come from `manifest.json`.

## Store listing

**Category:** Privacy & Security. **Language:** English.

**Description:**

> ad150 answers cookie banners so that you don’t have to. It says no.
>
> • Presses “Reject all” where there is one
> • Otherwise opens the choices, turns them off and saves
> • Hides banners that only let you accept or pay, without answering
> • Switch it off for one site, or pause it everywhere, from its menu
>
> It knows six common kinds of banner. Others stay for you to answer. Bank, health and government sites are left alone unless you turn it on there.
>
> Everything happens on your computer. The developer receives nothing about the sites you visit.
>
> ad150 does not block ads by itself. If you use the separate ad150 app for Mac or Windows, it shows how many banners were dealt with. The app is not needed.
>
> Uses the engine and rules of Consent-O-Matic, by Aarhus University, under the MIT license.

Do not list the banner makers by name here: the store rejected that as keyword spam (“Yellow Argon”).

**Pictures**, in `listing/`: `screenshot-1.png`, `screenshot-2.png`, and `tile-small.png` as the small promo tile. The icon is `icons/128.png`.

## Privacy

**Single purpose:** Refuses cookie banners on the pages the user visits.

| Permission | Why |
| --- | --- |
| `storage` | Keeps the user’s choices: whether the extension is paused, and the sites where it is switched on or off. |
| `scripting` | Runs the packaged script that answers a cookie banner, and adds styles that hide a banner with no way to refuse. Only on pages where the extension is on. |
| `alarms` | On a Mac or a Windows PC only: once a minute, tells the optional ad150 app on the same computer that the extension is on, so that the app can show it. |
| Host permission, all sites | Cookie banners can be on any site, and often sit in frames from other sites. The extension has to find and answer them without a click on each page. It also sends the message above to 192.0.2.150, a reserved address that the ad150 app answers on the computer itself. |

**Remote code:** No, I am not using remote code. All scripts are in the package.

**Data use:** tick *Website content* and *Web history*. The extension reads the page to find a banner, and its address to respect the user’s choice of sites. Chrome wants use on the user’s own device disclosed too. Then tick all three certifications: nothing is sold, used for another purpose, or used for lending.

**Privacy policy:** `https://ad150.app/privacy`

## Test instructions

> No account is needed. Open a site with a OneTrust, Cookiebot, Didomi, Sourcepoint or Quantcast banner, from a country where it is shown, such as the UK or Germany. The banner is refused within a few seconds. The menu switches the extension off for that site.
>
> On a Mac or a Windows PC, the extension sends a short request to https://192.0.2.150/ once a minute, and when it has dealt with a banner. That address is reserved for documentation (RFC 5737), so without the optional ad150 app the request fails, which is expected. It holds the browser’s name and whether the extension is on, and no browsing data.
