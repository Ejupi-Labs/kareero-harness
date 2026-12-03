# Linux WebKitGTK display checks

`runDisplayChecks({ startSession, record, selection })` runs each selected scenario in its own session. The driver binds the app window, WebKit document, display and profile. The checks use renderer observations and, where required, a capture of the owned window to assess keyboard focus, reflow, motion preferences and the bundled artwork.

The result identifies the scenario and its observed outcome. A missing window, unsupported capability or failed observation prevents that case from passing. The workflow reports whether the owned processes and display closed.

Run the fixture tests from the repository root with `node --test tests/linux-desktop/display-checks/index.seam.mjs`. They exercise the comparison logic with synthetic sessions. Runtime results come from running the desktop workflow. [Display checks](index.mjs) · [Ubuntu desktop workflow](../../../.github/workflows/linux-desktop.yml)
