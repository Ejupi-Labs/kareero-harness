/** The person's own calendar day, which near midnight is not the UTC one. */
export function localDay(when = new Date()): string {
  const two = (part: number) => String(part).padStart(2, '0');
  return `${when.getFullYear()}-${two(when.getMonth() + 1)}-${two(when.getDate())}`;
}

/** For an application date: nobody can have applied after today. */
export const futureDayMessage = 'Enter today or an earlier date.';
export const futureDay = (value: string) => value > localDay();
