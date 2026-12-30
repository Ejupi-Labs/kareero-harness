# Desktop document selection

## Scope and outcome

From the ordinary Documents view, a person can choose a local PDF, DOCX, plain-text or Markdown file, inspect it and explicitly import the reviewed snapshot into the private document library. A retained PDF or DOCX can then be selected in the existing campaign packet for an eligible assessment. This work does not submit, transmit, change the original, or assert that statements in an imported document are confirmed facts. No CLI, developer mode, preseeded profile or installed helper is required.

## Interaction and custody

- An explicit Choose a file action opens the operating system file chooser for the main application window. Cancel returns to Documents with no imported record. If the platform cannot distinguish cancellation from an unavailable chooser, report that neither a file nor an import was obtained without claiming why. Unsupported, malformed, oversized, nonregular or unsafe input has a fixed visible refusal and leaves existing sources intact. File types are validated by the native inspector, not by the filename filter alone.
- The chooser path and source bytes remain native. A bounded native owner reads one explicitly selected regular file using an opened handle, refuses symlinks/reparse points and changes during the read, and retains the exact inspected snapshot in memory. Renderer receives only a fresh opaque inspection token, filename, format, length, digest, text for an explicitly chosen text source, and duplicate-check result. The selected file's path and PDF/DOCX bytes never enter the renderer, logs or the operation ledger.
- Import requires the current inspection token and digest, a new operation ID, selected interpretation and optional valid parent. The native owner resolves the token to its retained snapshot and imports that same snapshot through DocumentStore. No import is triggered by choosing or inspecting. Unsupported format, cancelled choice and stale token cannot cause a write. Duplicate information is advisory; a separate reviewed version is allowed.
- The controller keeps an uncertain import non-actionable and offers Check for the same operation, token and digest. A missing receipt alone does not authorize replay. A confirmed receipt must match the inspected name, digest, size, interpretation and parent. On restart, previously saved versions remain visible; an in-memory inspection that no longer exists must be chosen and reviewed again. Selection, cancellation, navigation or a later import cannot reattribute a stale response or replace a newer snapshot.
- Only the bundled main window receives the dedicated choose/import command permissions. The dialog's lifetime and native owner are bounded; navigation, concurrent requests, missing owner or unavailable native facilities are explicit refusals, never a fallback to an arbitrary renderer-supplied path. Opening the library is read-only.
- The Linux implementation uses the application's existing GTK native chooser on its main thread with the application window as parent. Windows and macOS use their native dialogs. Do not depend on launching an unbundled chooser helper or silently fall back to an unparented dialog when the platform chooser cannot be opened.

## Verification

Use only synthetic files and an empty isolated profile. At the renderer/service boundary exercise empty library → chooser → explicit review → import → refreshed library → selection and review in the normal eligible packet; compare the retained PDF and DOCX bytes and digest to the selected originals and repeat the read after a cold restart. Cover keyboard focus and status for selection, cancel, malformed/unsupported/oversized input, duplicate, unavailable chooser, stale/foreign token and a lost import response. Check that opening and cancellation create no document records and that Check never performs an import.

Native tests use a deterministic picker seam and actual DocumentStore to exercise the same ownership, bounded reads, original replacement, exact-snapshot custody, concurrency and operation correlation without invoking a real dialog. Separately qualify the actual native chooser and app path on supported desktop platforms, including cancellation and focus return. ACL tests establish main-window-only command registration. A seam or build alone is not evidence that an installed application's native dialog was exercised.

## Find the import and understand a saved file

I want to bring in my CV from the place where I notice that I need it, and to know what each saved file is for.

- **Career profile** and **Prepare documents** offer **Bring in a CV**. On **Prepare documents** it follows the message while no saved PDF or Word document is listed, and is a quieter control after the list otherwise, so that a person whose only file is a letter finds it. An open application which finds no saved CV offers it too; after returning I choose **Prepare an open application** again. Career profile says that the file is kept in Career documents and that its text is not added to the confirmed facts.
- Both open the one Career documents page, the same as from Settings, over the page which asked for it. Nothing about an import differs. **Back** returns to that page with what I had typed or chosen there. Focus returns to **Bring in a CV**, and Prepare documents reads the saved documents again, so a PDF or Word file which I brought in is listed there.
- **Today** and **Settings** leave as they would from the page underneath, with its own questions about unsaved words.
- A text or Markdown file is offered only as a text source, with no choice of another use, because no page reviews a text for facts. Before the import the view says that passages of it can go into a document prepared from confirmed facts and that a packet takes PDF or Word files only.
- In the list, a text source says the same. A text which was imported earlier for a fact review says that Kareero cannot use it, and that bringing the same file in again makes its passages usable.
- A personal letter says in the list, as in Prepare documents, that Kareero cannot send it yet. No other file carries that notice.

Verify from a new profile, from an empty packet, from a packet which lists only a letter and from an open application without a CV: reach the import, bring in a synthetic Word file, return and find it in the packet; keep a choice and a fact draft across the visit; and list one personal and one ordinary letter, with the notice on the first only.

## Choose a retained document for a packet

After import, use the [packet choice and return rules](packet-document-identity.md) for retained PDF and DOCX versions. The existing chooser, inspection token and import recovery stay independent of packet selection.
