import type { GoalSummary } from './local-goals';
import type { VacancyBrief } from './vacancy-reads';

export const emptyPantaForm = (): VacancyBrief => ({ terms: '', canton: null, location: null, internshipOnly: false });

function copyForm({ terms, canton, location, internshipOnly }: VacancyBrief): VacancyBrief {
  return { terms, canton, location, internshipOnly };
}

export interface CurrentPantaForm {
  read(): VacancyBrief;
  remember(values: VacancyBrief): void;
  clear(): void;
  close(): void;
}

/** Each app instance owns its working forms. Only the currently mounted view can write. */
export function createCurrentPantaForms() {
  const goals = new Map<string, { createdAt: string; values: VacancyBrief }>();
  let active: object | null = null;
  let alive = true;
  return {
    open(goal: Pick<GoalSummary, 'id' | 'createdAt'>): CurrentPantaForm {
      const previous = goals.get(goal.id);
      const record = previous && previous.createdAt === goal.createdAt ? previous
        : { createdAt: goal.createdAt, values: emptyPantaForm() };
      const owner = {};
      if (alive) {
        goals.set(goal.id, record);
        active = owner;
      }
      const current = () => alive && active === owner;
      return {
        read: () => current() ? copyForm(record.values) : emptyPantaForm(),
        remember(values) { if (current()) record.values = copyForm(values); },
        clear() { if (current()) record.values = emptyPantaForm(); },
        close() { if (current()) active = null; },
      };
    },
    dispose() {
      alive = false;
      active = null;
      goals.clear();
    },
  };
}
