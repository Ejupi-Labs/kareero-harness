# Offer only usable applicant pages

## Scope

Followed companies, Previously verified openings, Requirements and evidence for them, and Application history of a shortlisted job read the original applicant's records. They need Linux and a confirmed applicant profile. A person must never meet one of these entries without a way to use it.

Open applications, company priorities and private company notes are reached only through a followed company. Personal application reports and their responses are reached only through Application history. They follow the same rule through their parent entry. Employer replies on a sent application, and the accepted applications of a saved listing in an agent session, read the session's own records. They need no applicant profile and stay as they are.

## Behavior

The native host states whether applicant records can ever be read here. A Linux build sets the `__KAREERO_APPLICANT_RECORDS__` marker on the local main window. The interface does not infer this from the browser.

Without the marker, a desktop build does not show these four entries, on a saved goal or in an agent session.

With the marker, the entries stay. When one of their pages opens, a passive native read states the profile as `confirmed`, `needed` or `unverified`. The read creates and changes nothing and returns no identity.

- `needed`: the page says that it needs applicant setup, which is not done yet. Career facts confirmed by the person are not this step, so the message does not ask for a confirmed profile.
- `unverified`, or a read that fails: the page says that applicant setup could not be verified and that nothing saved is removed.
- `confirmed`: the page is unchanged.

Both messages come with the sentence about what applicant setup unlocks and with **Open applicant setup**, as named in [Enroll a local applicant profile](../../enroll-applicant-profile/spec.md). It opens the setup page in Career profile. Career profile offers **Back to goal**, which reopens the same saved goal, with focus on the entry that was used, or on the shortlist for Application history. After a confirmation there, it also offers **Back to** followed companies, previously verified openings, requirements and evidence, or application history, which reopens that page for the same saved goal. A page opened from an agent session is reopened from the saved goal.

## Profiles confirmed with an earlier version

The records which let a person keep private company notes and report applications sent elsewhere are issued only while a profile is being confirmed. A profile confirmed by an earlier version has none, and they cannot be issued later. When a private note or this history cannot be read, the page also says that such a profile cannot use it yet and that nothing saved is removed. Checked by renderer tests.

The **No storage** state of [words after a stopped first save](../../finish-a-stopped-first-save/contracts/words-after-a-stopped-first-save.md) replaces this sentence. A stop while confirming can leave the same state. The private note page shows that state now. The history page does not yet: see [tasks](../../finish-a-stopped-first-save/tasks.md).

## After a stop during a first save

Today Kareero keeps a partial first save, so a stop during the first follow, the first private note or the first report can leave that record unavailable. The page does not know which cause made a record unavailable, so it names this one as a possibility: when followed companies, a private note or this history cannot be read, it says that it can stay unavailable after such a stop and that nothing saved is removed. The private note page now names its state instead, as described below. Checked by renderer tests.

This will change. The pages will read the state and offer at most one deliberate action, with [the shared words](../../finish-a-stopped-first-save/contracts/words-after-a-stopped-first-save.md). Kareero still never completes or retries a save by itself. Each page removes the sentence above when it receives its states. The private note page has them. Followed companies and application history do not yet: see [tasks](../../finish-a-stopped-first-save/tasks.md).

## Acceptance

1. Without the marker the four entries are absent. Checked by a renderer test.
2. With the marker and no confirmed profile, each page shows the message and the action. Followed companies announces the message once. Checked by renderer tests.
3. The action opens applicant setup in Career profile, and Back to goal reopens the same goal and restores focus. After a confirmation, one press reopens the page which was chosen. Checked by renderer tests with the keyboard activating native buttons.
4. The native read returns `needed` before an enrollment, `confirmed` after it and `unverified` when the original receipt no longer passes its checks. Checked by a native fixture test.
5. The command is registered with a permission for the local main window only. Checked by `renderer_command_permissions`.
