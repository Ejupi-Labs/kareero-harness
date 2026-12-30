# Implementation plan · Compare a followed company

**Branch** `compare-a-followed-company-against-this-goal` · **Date** 2026-12-27 · [Specification](spec.md)

## Summary

Extend the saved company detail with a deliberate, keyboard-accessible comparison. Let the person define priorities for this goal, select a saved quotation or record a personal attribution, review an assessment and recover the same result after a restart. Assessments are local decisions. Retain the current company, note, draft and application controls.

## Technical context

- The Linux desktop owns saved goals and applicant enrollment. Use the existing Rust company shelf, SQLite prepared pair and native command handlers. Keep the TypeScript presentation in the ordinary goal detail. Preserve the existing architecture and locked dependencies.
- The current saved goal has an identity, title, optional aim and creation date. Store its criterion revisions independently of the original goal content. The durable owner is the same verified applicant and association. Source references use the exact retained observation under that association. A display title, source URL or window handle cannot replace an association.
- Add a bounded optional immutable event table and a separate singleton head table to the existing protected shelf following its open-application extension. Install both tables, the exact head and first requested change in one verified transaction. Never install on read. Read both supported shelf layouts with and without draft history. A prior client can open a never-upgraded shelf. After a confirmed upgrade it must refuse the unfamiliar schema without mutation. Show this effect on first review and check the frozen client before integration.
- Preserve the standard project build, strict types, CSS, Vitest controls, native workspace checks and Linux installed package. The first target is Linux Direct. Unsupported parents and other platforms gain no callable authority or preference storage. Keep Agent’s return to the same Direct detail.
- Prefer serial operations on the original evidence. Use the existing entry lifetime, exact pending operation identity and retained-reply checks. Resolve each wire handle inside the original company visit. Verify expected criteria and judgment heads inside the write. A completed native call is released only to the same active owner.

## Constitution check

1. **One verified behavior.** One person can prioritize a followed company per saved goal, explain it and recover it. The comparison never acquires employer instructions.
2. **Local ownership.** Preserve reviewed local authority, immutable revisions, exact operation lookup and no automatic source activity. Decline an ambiguous or changed parent.
3. **Platform evidence.** Qualify Linux from a clean prior shelf through an ordinary installed restart. Label other environments separately. Test the old reader on both sides of the optional extension.
4. **Independent acceptance.** Review the specification before implementation. At the final revision require separate implementation, quality, architecture and design verdicts. Include native storage, installed keyboard and presentation evidence and defensive checks for affected languages.
5. **Purposeful naming.** Keep descriptions, code and tests in terms of priorities, source passages, goals and followed companies.

## Project structure

### Documentation

[Decisions](research.md), [records](data-model.md), [interaction and ownership](contracts/compare-priorities.md), [independent verification](quickstart.md) and [tasks](tasks.md).

### Source code

- Native comparison rules belong to `src-tauri/src/company_priorities.rs` and its modules. The existing `applicant_enrollment_bootstrap/linux/company_shelf` owns the optional extension and exact observations. Reuse the shelf’s protected read, change, release and check lifecycle.
- The `saved_goal_entries/feature/company_records` child owns review handles and the verified result. Register only the current Linux commands for a live company detail through the existing construction path and keep explicit capabilities.
- `src/company-priorities.ts` and its related view and style files own the presentation. Keep parent integration narrow in `src/followed-companies.ts` and the existing composition root. The full official evidence remains available. A comparison can never substitute for it.
- Reuse the installed synthetic comparison workspace and two distinct goals. Separate source and native outcome evidence from what the running window actually shows.

## Complexity tracking

The protected shelf already refuses unknown objects. One optional extension couples comparison writes with the exact source and current criteria. The separate head and the append commit in one transaction. A second store would need cross-store recovery and an independent durable absence witness. Preserve a clear compatibility boundary, explicit first use and cold tests. If the original client writes through the incompatible schema, hold activation.
