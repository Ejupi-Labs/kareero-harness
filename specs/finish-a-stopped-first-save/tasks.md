# Tasks

Each task names the specification it is built from. A task is ticked when its acceptance has passed.

## Ordinary stores

- [x] T001 Specify the shared rule for ordinary stores: first save, start-up and power cut. ([spec](spec.md))
- [x] T002 Move the store file checks, header reader, end of a stopped save, its pausing test layer and the publication of a new store into the `ordinary-store` crate, without changing behaviour. The application re-exports the moved modules. (FR-01)
- [x] T003 Add the three answers, the creator, the per-store recovery and the one save-setting function to the crate. (FR-02 to FR-07, FR-14)
- [x] T004 Let OpenAI and Gmail be set up after a stopped first save: fill an empty catalog, end a journal which an earlier version left beside the marker, and give both the full setting, with a durable rename for the marker. State the rule in the [connection contract](../provider-connections/contracts/native-connections.md) first. (FR-04 to FR-06, FR-11)
- [x] T005 Let the document list, letter files and two-column saves work after a stopped first save, for the four document stores. (FR-04, FR-05, FR-08)
- [ ] T006 End interrupted saves of every ordinary store at start-up, from one table. (FR-09 to FR-13)
- [ ] T007 Open Panta after a stopped first use. ([Panta first use](contracts/panta-first-use.md))
- [x] T008 Follow-up and portal passwords after a stopped first save, with the full setting. The desktop and `kareero-cli` end a stopped save of either when they start. New password files are published at format 2 in one step, and a format 1 file still upgrades. (FR-03 to FR-07, FR-14, and FR-09 for these two stores)
- [x] T009 Browser inbox after a stopped first save, with the full setting. The browser is told "saved" only after the commit. The desktop and `kareero-cli` end a stopped save of it when they start. (FR-03 to FR-05, FR-14, and FR-09 for this store)

## Protected stores

- [x] T010 State the changed contracts of the protected stores.
- [ ] T011 Let a test see which answer refused, and add a test for each private fact which no test notices: task T008 of [the single route check](../check-private-files-once-per-operation/tasks.md). Do this before T012 to T018.
- [x] T012 Recover the protected stores at start without removing a recorded journal, one result for each store. ([reports](../record-prior-application/contracts/prior-application-history.md#recovery-at-the-next-start), [exclusions](../exclude-employer/contracts/protect-the-original-exclusion-store.md#recovery-at-the-next-start), [followed companies](../follow-companies/contracts/followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow))
- [x] T013 Set up private notes again, with the shared page module. ([notes](../exclude-employer/contracts/keep-a-private-experience.md#set-up-private-notes-again), [words](contracts/words-after-a-stopped-first-save.md))
- [x] T014 Set up application reports again. ([reports](../record-prior-application/contracts/prior-application-history.md#set-up-application-reports-again))
- [ ] T015 Finish a saved first follow, and complete a stop at the first log entry. ([followed companies](../follow-companies/contracts/followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow))
- [ ] T016 Set up followed companies again after a stop before anything was saved. ([format](../follow-companies/contracts/company-shelf-reader.md#set-up-again-entry-version-2))

## File watches and photos

- [x] T017 Share one company review between the private note and the open application. ([notes](../exclude-employer/contracts/keep-a-private-experience.md#share-one-review-with-the-open-application))
- [x] T018 Say "not saved" when nothing was written, and name a shortage of file watches. ([open application](../prepare-an-open-application/contracts/local-draft.md#a-refused-save-and-a-shortage-of-file-watches))
- [ ] T019 Keep the page open after a shortage of file watches. ([open application](../prepare-an-open-application/contracts/local-draft.md#keep-the-page-open-after-a-shortage))
- [x] T020 Delete a replaced photo in the same save. ([photo](../compose-graphical-cv-variant/contracts/retained-cv-photo.md#with-each-photo-change))
- [x] T021 Delete a removed photo when the person leaves the comparison, and clear earlier leftovers. ([photo](../compose-graphical-cv-variant/contracts/retained-cv-photo.md#when-the-person-leaves-the-page))

## Power cuts

- [ ] T022 Give every remaining ordinary store and the Panta ledger the full setting, and record the median time of 50 saves of `application-actions` before and after. (FR-14)
- [ ] T023 End a save durably on Windows and macOS. (FR-15, FR-16)
