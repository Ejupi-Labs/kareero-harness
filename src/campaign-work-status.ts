export type CampaignQuestion = { id: string; revision: number; text: string };
export type CampaignWork = { goalId: string; workId: string; revision: number; state: 'queued' | 'running' | 'waiting_for_person' | 'completed' | 'failed' | 'unknown'; activeWorker: boolean | null; milestone: string | null; question: CampaignQuestion | null };
const uuid = (value: string) => /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const revision = (value: number) => Number.isSafeInteger(value) && value > 0;
const text = (value: string, maximum: number) => typeof value === 'string' && value.trim().length > 0 && value.length <= maximum && !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/u.test(value);
function valid(work: CampaignWork, goalId: string) {
  return !!work && uuid(goalId) && work.goalId === goalId && uuid(work.workId) && revision(work.revision) && ['queued', 'running', 'waiting_for_person', 'completed', 'failed', 'unknown'].includes(work.state) && (work.activeWorker === null || typeof work.activeWorker === 'boolean') && (work.milestone === null || text(work.milestone, 500)) && (work.question === null || (work.state === 'waiting_for_person' && uuid(work.question.id) && revision(work.question.revision) && text(work.question.text, 1000)));
}
/** Local display only: opening a question does not answer it or resume a worker. */
export function mountCampaignWorkStatus(host: HTMLElement, goalId: string, work: CampaignWork | null, openQuestion: (binding: { goalId: string; workId: string; workRevision: number; questionId: string; questionRevision: number }) => void) {
  const doc = host.ownerDocument, section = doc.createElement('section'); let active = true;
  const heading = doc.createElement('h2'); heading.textContent = 'Campaign work'; section.append(heading);
  const state = doc.createElement('p');
  if (!work || !valid(work, goalId)) state.textContent = 'The current campaign status is unavailable.';
  else {
    state.textContent = work.state === 'running' && work.activeWorker !== true ? 'Work was last reported running. Current activity is not confirmed.' : ({ queued: 'Waiting to start.', running: 'Work is in progress.', waiting_for_person: 'Waiting for your input.', completed: 'This work is complete.', failed: 'This work could not finish.', unknown: 'The current outcome is not known.' } as const)[work.state];
  }
  section.append(state);
  if (work && valid(work, goalId)) {
    if (work.milestone) { const milestone = doc.createElement('p'); milestone.textContent = `Last update: ${work.milestone}`; section.append(milestone); }
    if (work.question) {
      const question = work.question, paragraph = doc.createElement('p'); paragraph.textContent = question.text; section.append(paragraph);
      const binding = { goalId, workId: work.workId, workRevision: work.revision, questionId: question.id, questionRevision: question.revision };
      const button = doc.createElement('button'); button.type = 'button'; button.className = 'button button-secondary'; button.textContent = 'Review request';
      button.onclick = () => { if (active && section.parentElement === host) openQuestion({ ...binding }); }; section.append(button);
    }
  }
  host.replaceChildren(section);
  return () => { active = false; if (section.parentElement === host) section.remove(); };
}
