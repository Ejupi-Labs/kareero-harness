import type { RetainedDestinationChecks } from './retained-destination-checks';

type Options = { api: RetainedDestinationChecks; goalTitle: string; status: HTMLElement; active: () => boolean };

export function mountRetainedDestinationChecks(_area: HTMLElement, _options: Options): { dispose(): void } {
  return { dispose() {} };
}
