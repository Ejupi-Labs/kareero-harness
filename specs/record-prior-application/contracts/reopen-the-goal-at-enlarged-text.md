# Reopen the goal before reviewing a personal application

A person coming back to change a reported application must be able to open the saved goal from Today when only part of its button fits at the bottom of the window. This precedes [record another application](record-another-application-without-losing-the-posting.md) and [correct or withdraw](correct-or-withdraw-one-personal-report.md). Preserve the [workspace navigation contract](../../return-to-goals-and-saved-listings/contracts/desktop-interaction.md).

## Observed failure

In the real 600 × 480 WebKit renderer at twice the normal text size an ordinary pointer press on the visible centre of **Open goal** focused the button. The workspace reveal then moved the page from 183 to 235 pixels before release. The pointer stayed at (190, 439). Release and click hit the containing article. The goal never opened. This is a missed activation, independent of application or storage status.

## Required behavior

- Keep the original recent and separately confirmed **Open goal** controls stationary during an ordinary primary press. Neither the focus handler nor its queued reveal or resize follow-up may move the target before the browser decides the click. Apply the same rule to the earlier-goal opener where it shares the reveal behavior. Preserve native focus, default activation, accessible name, scrolling, text selection and browser cancellation.
- Only a genuine browser activation on an eligible current control opens that exact saved goal. Preserve the existing pending and repeated-open guards. An outside release, cancellation, unrelated pointer, window loss, hidden document, retired route or disposed application must neither open a goal by itself nor leave a later keyboard action suppressed. Never manufacture a click, move focus to force a result or postpone a reveal into the next page. Keep ordinary keyboard, programmatic focus and recovery actions visible.
- Keep scope to these Today controls. Preserve ordinary focus handling for unrelated targets, including the personal History child. No command, authority, saved record or other navigation change.

## Verification

First show that a primary press followed by focus and a frame moves the target before release in the mounted workspace. Exercise a partially visible control, release on and off the target, older or cancelled presses, lost ownership, a following keyboard or programmatic focus, resize and disposal. Require one open on an intentional click and none on a press alone. Keep real ordinary keyboard navigation.

Repeat the observed physical click with its centre visible but bottom clipped, at the same scroll and pointer position, and check matching press, release and click on the original control with one correctly selected goal. Retain the single physical gesture, real wheel steps and existing two same-title applications without scrolling farther or retrying the click to hide a miss. Complete personal Save, correction, cancelled and confirmed withdrawal, History, Back and reopening. Verify compact and regular light and enlarged dark windows independently. Keep the synthetic command boundary distinct from native installed acceptance.
