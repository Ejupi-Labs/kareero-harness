# Guided search desktop preflight through WebDriver

## Scope

Qualify the ordinary saved-goal entry point through tauri-driver and WebKitWebDriver on Ubuntu 26.04 x86-64 before considering another model run. The product reference is commit `6d5ab9f82c295ea286f0691b6e0643a9821450a4`, tree `7db0d8b32de56055cad2be3d64076e479e0d7b29`. Use a privately seeded synthetic goal and the native application store. Keep the product source, the model qualification, and the original ARM64 verifier intact.

The desktop preflight ends on the guided search view. It issues no model request, permits no external traffic, and writes no application or email. A WebDriver script may read the renderer's location and the visible DOM. All control activation goes through WebDriver's normal element commands. The verifier may seed the isolated store while the app is closed using the existing native seed entry point. It may inspect the store read-only between launches.

## Acceptance

| Observation | Evidence |
| --- | --- |
| The ordinary application and the matching WebKitWebDriver run in one isolated graphical login | Record the source/tree, executable identities, session binding and ordinary-user execution. Verify the app process uses the same profile the closed-store seeder populated. |
| The application renders the seeded saved goal | Observe the app origin, Today heading, unique saved-goal card and exact synthetic title. Activate its Open goal control through WebDriver. Verify the goal detail and activate the Agent session control. |
| The guided search entrance works without inference | Observe the exact goal session and guided search option, select it through WebDriver and observe the resulting search controls. Establish that the fixture has made zero model POSTs and the native store contains no agent turn. |
| Saved state survives a normal close and cold reopen | Close through the owned window manager, verify process exit, then reopen with the same profile and read the matching goal again. Verify orderly driver/display handback. |
| Diagnostic observations narrow the earlier ARM64 failure | Obtain bounded, separate facts about file custody, renderer readiness and the graphical/D-Bus accessibility session. Compare independent DOM and AT-SPI observations where available. Treat historical failure cause as unresolved unless evidence identifies it. |

## Ordered work

1. Read the previous seeded ARM64 result and the known Linux x86-64 WebDriver verifier, then confirm which local environments and exact artifacts are available.
2. Exercise the different WebDriver boundary locally with the real app if possible. Label any ARM64 mechanism control or older x86-64 artifact by its exact platform and revision. A synthetic WebKit control only tests the driver boundary.
3. Retain the smallest reproducible preflight and its phase outcomes. Protect private evidence and keep receipts confined to fixed outcomes and digests.
4. Obtain independent review on the exact proposed carrier before selecting any new hosted job. A successful interface preflight can inform a later, separately authorized model qualification.
