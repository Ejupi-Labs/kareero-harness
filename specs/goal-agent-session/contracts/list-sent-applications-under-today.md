# List sent applications under Today, Applications

## Outcome and boundaries

Today → Applications lists the applications which may have reached an employer, from every goal: email sent through Gmail after a review, email sent by an automatic Gmail approval, and browser forms which were submitted. A person who applied never reads **No applications recorded yet.**

The list is read from the histories which already hold these applications. Nothing is copied, and reading sends, saves and repairs nothing. No new store, schema or file is added.

## What is listed

| Application | Listed when | Confirmed when |
|---|---|---|
| Reviewed Gmail email | being sent, sent or unconfirmed | Gmail accepted it |
| Automatic Gmail approval | every recorded attempt except one which was not sent | Gmail accepted it |
| Browser form | submitted without a confirmation, or confirmed | the site confirmed it |

An email which was only drafted, approved or not sent, and a form which was only filled in or stopped, are not applications and are not listed. The imported application history and test portal attempts are not part of this list.

Each row shows the job title as it was saved with the application, the goal, how it was sent and **Confirmed as sent.** or **Not confirmed as sent.** The rows of the newest goal come first, and within one kind the latest first. Twenty are shown, and **Show more Gmail and browser applications** shows the next twenty.

## Opening a record

Each row has one button, with the words the packet pages use for the same places:

- A reviewed Gmail email: **Open that goal’s applications**. The goal opens in its Agent session with the focus on that application.
- An automatic approval: **Open Manage Gmail approvals** of that goal.
- A browser form: **Open that browser form**. The browser form page of its saved documents opens, with **Back to applications**. When the saved documents cannot be read, the list stays and says that Kareero could not open that browser form.

Because browser forms are now listed, the sentences which named a browser form as one which no list shows say that it is listed under Today, Applications.

## Test portal attempts

The test portal is for trying Kareero. Its attempts are listed only while a test portal is paired with this computer, or its saved pairing cannot be read. Without a pairing nothing is removed: the attempts and their follow-ups stay saved and are listed again after pairing. The ways to apply then name such an attempt as a job which is kept reserved and which no list shows.

## What cannot be read

- A goal whose history cannot be read hides only its own rows. The page names the goal, says that its applications are not shown, and says to check the sent mail of the Gmail account before applying again to a job of that goal.
- When the history cannot be read at all, the page says that the Gmail and browser applications could not be read. It does not say that none are recorded.

Both offer **Try reading applications again**. The test portal attempts are read on their own and stay as before when only this list fails.

## Verification

Native tests save, in two goals, a sent and an unconfirmed reviewed email, and check the rows, their states and that reading leaves every saved file as it was; they cover one unreadable goal, an unreadable history and the test portal with and without a pairing. The journeys of an automatic approval and of a submitted browser form check that each appears with its state. Interface tests drive the list, each button, the focus after it, both unreadable cases and the empty list.
