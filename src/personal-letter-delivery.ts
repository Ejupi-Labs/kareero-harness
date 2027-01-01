// A letter drafted from a saved writing direction is checked against the person
// who wrote it, which sending and application companions cannot do yet.
export const personalLetterNotice = 'Personal letter: Kareero cannot send it yet. A packet which includes it cannot be emailed or used for an application from Kareero. If you have not applied for the job yet, you can copy its wording into your own email or the employer’s website. You can also prepare a packet without it.';

/** `applied` leaves out the other ways to use the letter, once an application is recorded. */
export function personalLetterRefusal(version?: string, applied = false): string {
  const letter = version ? `Cover letter.docx, version ${version},` : 'The cover letter in this packet';
  return `${letter} is a personal letter, which Kareero cannot send yet. Nothing was sent.` +
    (applied ? '' : ' Copy its wording into your own email or the employer’s website, or prepare a packet without this letter.');
}
