# Getting ad150 for Windows into the Microsoft Store

Written on 28 December 2026, from Microsoft's, Chrome's and Edge's pages as they stood that day
(Store Policies 7.20). **Nothing here has been submitted or asked of Microsoft yet.** Where a point
is our reading and not their words, it says so.

## The route: a signed installer, not MSIX

The Store takes an app two ways. Only one suits ad150.

| | MSIX package | Installer by URL (EXE or MSI) |
| --- | --- | --- |
| Signing | The Store signs it, free | We sign the installer and every program in it |
| Where the file lives | The Store | Our own HTTPS address, one per version, never changed |
| Updates | The Store | Ours to do, and each new address is submitted again |
| Registry and files | Kept in a private copy other programs cannot see | Ordinary |

**MSIX does not fit.** The proxy setting, the startup entry and probably the certificate would be
kept where Windows and the browsers do not see them. That is our reading. The permission that lifts this
(`unvirtualizedResources`) is, in Microsoft's words, not intended for apps like ours.

**The installer route has a precedent.** AdGuard for Windows, which also decrypts, is in the Store
this way, as are several antivirus programs.

## What stands in the way

1. **ad150 changes the user's Windows proxy setting.** It has to say so before Turn On and in the
   listing, and always put it back. The extension no longer stands in the way: the app blocks without it.
2. **A certificate to sign with, which costs money.** Microsoft's own cheap service does not take
   individuals outside the US and Canada.
3. **Removing has to leave nothing behind**, the trusted certificate included, and the installer and
   uninstaller have to run silently.
4. **A reviewer or Defender may take a decrypting proxy for malware.** No policy names ad blockers,
   root certificates or decryption, but 10.2 lets Microsoft refuse what it thinks harms security.

## The work, in order

### 1. Decisions

Decided by Matt on 28 December 2026:

- **The app routes traffic itself,** by the Windows proxy setting. The full extension is not part of the
  Windows product.
- **The installer will be on <https://ad150.app>**, at an address for each version that never changes.
- **The account type and the certificate wait** until there is something to sign and upload.

For then:

- **Individual or company account.** Both are free. An individual account is for work that is not
  trade, and cannot be changed to a company one later. The coffee card may count as trade (10.14).
- **Which certificate.** Chosen: SignPath Foundation, which is free but is named as the publisher, if it
  accepts ad150. [What is ready for it](../README.md#releasing-the-windows-app). Whether the Store minds
  a publisher other than the listing's is not known. Otherwise Certum's open-source one (about €49,
  issued to a person) fits if all of ad150 stays open source, and an ordinary one is about $150 to $300
  a year.

### 2. The extension, which is optional

- The cookie banner version (`store/`) is in the Chrome Web Store, as version 1.0.0 and unlisted: the
  store published it on 30 December 2026. It has not been submitted to Edge Add-ons.
- Edge can add it from the Chrome Web Store, once the user allows other stores. The app says so.
- It reports to the Windows app from version 1.0.1, which is not in the store yet and has to be for that:
  [the store extension on Windows](windows-and-linux.md#the-store-extension-on-windows).
- **Add Extension** in the app opens the store page in that browser, as on the Mac.

### 3. Close the gaps in the app

Found while building it ([what was tested](windows-and-linux.md)):

- **Remove after real trust.** Tried on Windows 10 on 28 December 2026: Windows asks before it deletes a
  trusted root, though Microsoft's pages do not say so, and after Yes nothing of ad150 is left. An ordinary
  uninstall lets it ask. A silent one leaves the
  certificate, with its key destroyed: [why](windows-and-linux.md#the-installer).
- ~~**Take `AD150_ROOTS` out of release builds.**~~ Done. Only debug builds know it.
- ~~**Another program of the same user could swap the browser's file.**~~ Done: only a file that
  administrators alone can change is accepted. That refuses a browser installed for one user, so the
  listing has to say so. Code put into a running browser is
  [still possible](windows-and-linux.md#is-it-really-the-browser), and withdrawn signatures are not
  looked up.
- ~~**Keep the root key in Windows' keystore**~~ (CNG, not exportable). Done. A copy with a key file gets a
  new certificate at the next Turn On. Try that once on a PC where the old one is trusted.
- ~~**A screen for choosing filter lists**, as the Mac app has.~~ Done.
- ~~**If the engine hangs**, start the app again.~~ Done, up to three times in ten minutes.
- ~~**A keyboard-only pass through the window.**~~ Done with messages sent to it. Try it once by hand, and
  with Narrator.
- **Signing out and in again**, and a screen really set above 100%. So far the windows were only laid out
  for 150% and 200%.
- ~~**Admitting a connection takes about 12 ms.**~~ Now 0.15 to 0.4 ms.
- ~~**The real proxy setting** and a VPN.~~ Both worked on Windows 10. **A company proxy** is
  [not tried yet](windows-and-linux.md#the-windows-app).

### 4. Installer and signing

- ~~A per-user installer that needs no administrator, installs silently and offline, and adds an entry to
  Apps > Installed apps.~~ Done: [how it works and what was tried](windows-and-linux.md#the-installer).
- ~~Its uninstaller does what **Remove** does and then deletes the files, the settings included.~~ Done.
- ~~Updates: the app looks for a newer version and offers it.~~ Done, from `https://ad150.app/windows.json`.
  The Store does not update this kind of app.
- **Sign** `ad150.exe`, the installer and the uninstaller. `build.ps1` does so once it is
  [given a certificate](../README.md#releasing-the-windows-app), which was tried only as far as "no such
  certificate". The workflow has SignPath do it instead, in stages that **have never been run**: neither
  on Windows nor against SignPath.

### 5. Before submitting

- Try the real installer on a PC that can be put back: turn ad150 on, install over it, uninstall it, and once
  more with `/VERYSILENT`. See whether Windows asks about the certificate, and what is left.
- Send the signed files to Microsoft Defender's submission page, and scan them elsewhere, to find a
  false alarm before a reviewer does.
- Try a clean Windows 11 PC and a Windows 10 one, each with a common antivirus, and one with Smart App
  Control on.
- Install, turn on, block, remove and uninstall as a standard user, then look for anything left in
  the registry, the certificate store and the user's folders.
- A privacy policy page for the Windows app on <https://ad150.app> (10.5.1 requires one).

### 6. Submitting

- The description says in its first lines that ad150 decrypts pages on the PC and sets Windows' proxy, and
  that the extension is optional.
- Notes for the reviewer: what the certificate is for, that it is made on this PC and never leaves
  it, that only Chrome and Edge are decrypted while other programs pass through, and steps to see it block.
- The licences page in the app and the source address, for the GPLv3 parts.
- Allow up to three working days, and expect questions about the certificate.

#### The Store's form

| Field | Value |
| --- | --- |
| Package URL | `https://ad150.app/download/vVERSION/ad150-setup-VERSION-x64.exe`, as in `windows.json`. It redirects to the GitHub release: if the Store wants no redirect, give it the address it leads to |
| Architecture | x64 |
| App type | EXE |
| Installer parameters | `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-` |
| Languages | English |
| Codes: successful | 0 |
| Codes: cancelled by the user | 2, 5 |
| Codes: other failures | 1 could not start, 3 and 4 failed, 7 ad150 could not be closed, 8 Windows has to restart first |

The form has no field for uninstalling. To do that without a window:

    "%LOCALAPPDATA%\Programs\ad150\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART

It ends with 0 if it is done, and otherwise the program is still there. If ad150 was turned on, this leaves
its certificate, so ask reviewers in the notes to uninstall from Windows' settings and answer Yes.

### What is left for the owner

1. The account, and with it the publisher's name.
2. The certificate, and the vendor's step in the workflow.
3. The privacy policy page. It has to say that the app asks ad150.app for a new version once a day.
4. A published GitHub release with `windows.json` and the installer in it. Until then the app says that it could not find out.
5. The clean PCs, the real settings and Microsoft Defender, as under 5 above.

## Not known yet

- Whether a reviewer minds that a silent uninstall leaves the certificate, as Windows asks before deleting
  one and a silent uninstall cannot answer. Policy 10.2.7 asks for a clean uninstall.
- Whether Microsoft's reviewers accept the certificate step. AdGuard's listing suggests so.
- Whether a reviewer objects to an app that sets the proxy. We have not looked for a rule on it.
- Whether Edge reads an extension offered from the current user's registry. We do not plan to need it.

## Sources

- [Choosing a distribution path](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/choose-distribution-path)
- [Installer requirements](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msi/app-package-requirements)
  and [certification](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msi/app-certification-process)
- [Microsoft Store Policies](https://learn.microsoft.com/en-us/windows/apps/publish/store-policies)
- [How MSIX keeps registry writes apart](https://learn.microsoft.com/en-us/windows/msix/desktop/flexible-virtualization)
  and [the restricted permission](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/app-capability-declarations)
- [Deleting a certificate](https://learn.microsoft.com/en-us/windows/win32/api/wincrypt/nf-wincrypt-certdeletecertificatefromstore)
  and [opening a store](https://learn.microsoft.com/en-us/windows/win32/api/wincrypt/nf-wincrypt-certopenstore),
  neither of which mentions a question, [the package form](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msi/upload-app-packages),
  [Inno Setup's codes](https://jrsoftware.org/ishelp/topic_setupexitcodes.htm)
- [Code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options),
  [Artifact Signing, who may use it](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart),
  [Certum for open source](https://shop.certum.eu/open-source-code-signing-on-simplysign.html)
- [AdGuard in the Microsoft Store](https://adguard.com/en/blog/adguard-ad-blocker-in-microsoft-store.html)
- [Chrome Web Store policies](https://developer.chrome.com/docs/webstore/program-policies/policies),
  [Edge Add-ons policies](https://learn.microsoft.com/en-us/legal/microsoft-edge/extensions/developer-policies)
- [What Defender calls unwanted](https://learn.microsoft.com/en-us/defender-xdr/criteria),
  [sending it a file](https://www.microsoft.com/wdsi/filesubmission)
