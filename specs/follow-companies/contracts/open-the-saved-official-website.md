# Open the website shown on a saved company

This covers the website action in T008 for FR-006 and FR-008. It extends the [Direct company detail](open-the-company-in-this-saved-goal.md) using the [current evidence selection](check-the-saved-official-source.md). The person can visit the page in their default browser without asking Kareero to check or change the saved information.

## One visible destination

Place **Open source website** beside **Page** in the current **Official source** section. Keep the full address selectable and able to wrap. Name the company, domain and any distinguishing qualifier in the accessible action name. Associate the address, observation date and a short explanation with the button. “Opens this page in your default browser. The website may have changed.” A single keyboard or pointer activation suffices.

Use the current observation's selected page. **Final page** records a redirect seen on that date. Keep it, the application destination, earlier observations, original review and unsaved lookup text inert. A changed observation becomes eligible only when its saved detail is actually shown. After an unavailable Check, retain the last successful date and warn that the page could not be verified. After a publisher mismatch, explain why opening is withheld. Keep the saved evidence readable.

## Native handoff

- Grant `open_company_source_website` separately to the local Linux main window only. Accept the existing strict `input` object with exactly `entry`, `company` and `evidence` from the active Direct detail. Accept no URL, destination or choice of browser. Evidence retirement must work even when **Check official source** is unavailable. Neither operation grants the other.
- Immediately before handoff require the same live child, original applicant and physical owner, saved goal, Ready association, original receipt and current observation and disposition. Reuse the native detail witnesses and fresh local validation. Reject displaced, superseded or consumed evidence even if the name or address still matches. Resolve only the saved `current.sourceUrl` behind that selection. Reapply the public HTTPS company page rules locally, including allowed query fields and fragments. Refuse an unsafe or disagreeing record without substituting a newer address.
- Follow the vacancy opener's `webbrowser::open` pattern with only that address. No generic opener grant, webview navigation, private context, connector request or durable change. The browser controls subsequent requests, redirects and its own session. Report only that the address was handed to the browser. Kareero cannot confirm page load or current ownership.
- Allow one handoff at a time for the selection. Suppress overlapping activation and held-key repeats without queuing. Opening leaves an otherwise current selection usable for another deliberate open or a separate Check. A Check claims the selection as before. While checking or showing a retained pre-check view, withhold Open until a fresh local detail is shown.

## Return and recovery

Keep Back, evidence, disclosures and reading position available. Withdrawal before admission prevents handoff. Leaving after admission cannot recall it. Discard departed replies and preserve later focus and text selection. Give concise inline status without replacing the evidence or moving focus. Distinguish stale evidence, a browser error and an unconfirmed reply. Offer a local reread for stale or uncertain selection and use existing owner-loss handling on a stale parent. Never automatically open, retry or refresh.

## Verification

1. Capture the native handoff with synthetic saved records. Check exact address including permitted page fields, a distinct final page, namesakes, two goals and cold reopen. Count one call per deliberate opening and zero on passive paths, malformed or foreign input, unsafe URLs, publisher mismatch, competing Check and withdrawal before admission. Compare saved records and connector counts before and after Open.
2. Exercise the mounted Direct detail by keyboard and pointer, including compact enlarged text, delayed success, browser failure, lost reply, Back and a changed observation held behind **View saved result**. Confirm a fresh click is needed after rereading and that Check still works independently.
3. Verify effective Linux grants and the ordinary installed handoff with a controlled default-browser receiver that records the exact address without visiting a live employer.
