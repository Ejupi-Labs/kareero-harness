# Plan for trying an external vacancy source

[Specification](spec.md) · [Definition format](contracts/source-trial.md) · [Interaction](contracts/reading-the-preview.md) · [Tests](quickstart.md)

## Architecture and ownership

Build one end-to-end route from the existing Settings workspace in `src/main.ts` to an isolated source-trial view. Use normal navigation, the project’s focus utilities, real buttons, labels and textareas, plus the shared settings typography and palette. Scope layout styles to this page. Keep all draft and reading state on that mounted view. Use the existing native invocation convention with a typed result and explicit unavailable state.

Use a pure Rust interpreter and narrow command in `src-tauri/src` with existing serde dependencies. Keep the interpreter independent of the window and of storage, external transport, accounts, model clients, source fetchers and the application pipeline. Decode only the admitted string inputs. Reject duplicate keys before converting a document to a map. Preserve structural page boundaries so a semantically invalid later page can yield a useful prefix. Bound the total input and output and the number of examples before expensive work.

Register the command once in the application and one named permission on the existing local main window. Cover compiled registration, exact protocol and permission checks independently. Existing browser and native listing interfaces remain unchanged. No schema migration, background job, new dependency or release action is needed.

## Delivery sequence

1. Obtain architecture and interaction review of the format and the user-visible comparison. Record corrections before code.
2. Use test-first native interpretation on the two independent sample sets, ambiguity and page-error controls. Include command and permission tests. Record exact shape and limits.
3. Independently exercise the Settings route, all loading and recovery states, final content, copying and ownership with deferred replies. Use the same sample texts in the application and the contributor guide. Preserve the existing return paths.
4. Integrate and verify the installed route on the exact candidate. Compare source examples against independent expected rows, browser compatibility, full local checks, CI, UX and architecture reviews. Record partial or missing platform evidence by name.

## Constitution check

The unit of delivery is one observable local comparison. All inputs are supplied for this action. Existing durable work must be identical on return. The [verification matrix](quickstart.md) separates deterministic, installed and hosted observations. Keep the independent verdicts tied to the exact candidate and review affected results again when it changes. Use purpose-based names and synthetic fixtures. A successful comparison never approves publication or collection.

## Verify the actual rendered state

Use a CSS rule that keeps inactive fields hidden under the real cascade and retains normal form layout. Test computed visibility as well as native hidden state. Present the entire result using the existing focus path and a semantically named target. Keep the next step accessible without duplicating live information. Distinguish built-in layout changes from user reading while replacing an earlier result. Preserve list navigation and text size. Correct any build diagnostics without changing the source format, native authority or runtime dependencies.

## Field visibility on keyboard entry

Use the shared workspace focus geometry within the source screen. Bound the initial height of a multiline control by the available compact viewport and preserve the ordinary wide form. Avoid global changes to control styles or keyboard handling. Keep pointer input, selection, editing and pending reply ownership independent of viewport adjustment.

## Compile the same trial test on supported desktops

The source trial's mock desktop check uses the framework's test utilities on every desktop. The existing pinned test feature was declared only for Linux. Windows passed the multiline form tests and then could not compile the test import. Move the same already pinned development feature into the desktop package's shared development dependencies. Keep the product dependency, capability, invocation contract and lockfile unchanged. Keep the full test enabled on each desktop rather than skipping coverage for a target.

## Run the registered command in a desktop integration target

On the hosted Windows ARM64 job the shared desktop test feature fixed compilation, but the library test process then stopped before the first case with status 0xc0000139. That status alone cannot name the missing entry point. The pinned Windows packaging chain links the desktop resource to application binaries. The new command test is the first Windows library test to construct the desktop mock and its associated menu runtime.

Keep the interpreter checks in the library. Move the mock and its unchanged assertions to one Cargo integration test for all desktops. Follow the saved file test's direct source inclusion pattern for the actual command, with the same generated handler and application context. Keep the whole registration and capability checks. Route in-process interpreter tests through the same borrowed input and label dispatch, without exporting a public application API.

On the MSVC Windows target only, attach the existing compiled desktop resource to the integration test executables through Cargo's test-only linker instruction. The pinned build currently emits the resource in its output directory. Fail clearly if that input is absent. Do not generate a second manifest, change application resource linking or request different permissions. This is a hypothesis to verify on the actual runner.

## Retain unchanged evidence across a deliberate repeat

The compact dark desktop sometimes exposed the correct focused heading while the reader dropped both focus events. Two consecutive 24-opening replies produced the Return echo alone. Avoid tearing down and rebuilding the entire accessible list when its evidence is unchanged. Keep one screen-local representation of the current list and its exact values, separate from the new summary and actions. Resolve currency from the actual fresh response. Do not cache a decision or skip a command.

Keep ordinary WebKit keyboard arrival and native selection behavior except where an existing multiline editing position was demonstrably reset. Cancel any pending adjustment before newer input or navigation. Preserve the controls intended for supplied and created definitions.

## Keep the trial responsive during the check

On the installed Linux ARM64 desktop a three-opening first check and a changed 24-opening result each showed a focused heading. Their separate audio recordings captured the Return echo alone. During the shorter case the reader processed a paragraph addition and then discarded focus events after accessibility queries stopped receiving timely replies. No long key hold preceded that failure. These observations do not establish which process caused the delay.

Keep the command name, caller and envelope checks, size bounds, parser, serialized result and permission unchanged. Validate the main window and a bounded request before retaining any work. Keep expensive interpretation and result serialization away from the window thread. Turn a worker failure into the existing unavailable outcome. Apply the same eligibility checks at presentation for an immediate result and a genuinely delayed one. Use the existing request lifetime and release condition. Avoid adding and withdrawing a temporary accessible paragraph within one paint. Preserve pending layout and document position, including on an identical repeat. Cancel scheduled work on invalidation. Do not use timed speech retries or a fixed wait for a particular reader.

Test presentation and native responsiveness separately. Observe the installed result before attributing any improvement to a particular change. A visible heading, a focus event or a successful command alone cannot qualify speech.

## Integrate compact progress with the existing pending paint

Use the existing trial-specific frame and workspace geometry. Measure the painted action and progress in the same viewport and refresh only the originating action's own scroll measurement after its correction. Keep the earlier controller identity, edit cancellation and document and editor scroll witnesses. Keep the change local to the source trial. No new timers, dependencies, commands, shared focus rules or storage.

## Coordinate a native drag with result presentation

Limit the change to the trial that owns an existing opening list. Use the existing request controller to scope gesture listeners and completion to that request. Leave the native pointer and selection behavior available to the browser. Preserve the exact list node and existing scroll witness for equal evidence. A released or canceled gesture may never activate a new request. Include an independent check of actual copied text using a synthetic fixture only.

## Bound the work to present a changed list

A compact physical trial with a long held activation and a later wheel left the previous answer quiet as intended. A subsequent ordinary change from Lausanne to Denens retained the correct 24 opening count and visible heading but produced only the Return echo. Reproduction with independently timed release and no synchronous inspection during the hold also dropped the focus events. These records establish the symptom without assigning the stall to a particular process.

Measure the difference between constructing a new multi-page result and retaining an identical one. Separate the bounded local preparation from input handling. Use ordinary browser task or rendering turns to allow other work, with no delay tied to assumed speech duration. Keep the existing command and one visible publication. Carry the original reader and pending ownership through this work, including native reply before release, selection across the previous list and retirement by a newer edit. No partial stale content, cache of a decision, unbounded new task queue, repeated focus, synthetic second status, additional transport, storage or permission.

## Preserve a primary mouse press before its range exists

The installed desktop changed the heading and moved a previous line by 444 pixels with the primary button and Return down. The recording establishes those observations and cannot identify the events received by the renderer. Distinguish an in-list mouse press delivered alone from an ordinary pointer press followed by its associated mouse event. Establish a failing example on the first path before changing the trial controller.

Use one request-scoped gesture owner. For an eligible primary mouse press without an active pointer, acquire the visible previous list before focus, key repeats or a collapsing selection can allow a prepared reply to appear. Leave any existing pointer identity and its matching end rules intact. Finish mouse ownership on primary release, observed loss of the primary button or interruption. Preserve the final native selection turn, the existing list position calculation and cancellation when the request ends. Do not consume native input, guess a release using elapsed time, change parsing or alter the installed interface. A press outside the list that has already caused publication cannot be undone by this rule.

## Reduce the accessibility work when publishing a fresh list

On an installed 960 × 700 light comparison, two fresh long checks showed the right focused summary but produced no spoken result. The incoming accessibility event trace was much longer than on two successful equal repeats. This is a working explanation. Event counts alone cannot diagnose the engine or predict success.

Compare the current list with the [paragraph representation](contracts/reading-the-preview.md#present-each-observation-in-one-readable-paragraph). Change the observation rendering and its style only. Preserve the trial interpreter, validation, preparation budget, reuse decision, ownership of the ongoing input, scrolling and result timing. Compare the exposed list and readable text, live event stream, audible answer, visual hierarchy and clipboard. A smaller tree that loses accuracy or a supported reading path fails.
