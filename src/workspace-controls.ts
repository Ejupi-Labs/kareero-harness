/** A command of the page waited too long for the one before it. */
export const stillBusy = 'Kareero was still busy with your previous step, so this one was not started. Nothing was changed. Try again in a moment.';

export function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (character) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[character]!);
}

export function button(label: string, action: string, options: { secondary?: boolean; focus?: string; extra?: string } = {}): string {
  return `<button type="button" class="button ${options.secondary ? 'button-secondary' : 'button-primary'}" data-action="${action}" data-focus="${options.focus ?? action}" ${options.extra ?? ''}>${label}</button>`;
}

export type StatusPublication = { current(): boolean; retire(): void };

export function createStatusPublisher(region: HTMLElement) {
  let latest = 0;
  return (message: string): StatusPublication => {
    // Identical messages can belong to distinct requests. Give each its own
    // lifetime without making assistive technology read the same text twice.
    const id = ++latest;
    if (region.textContent !== message) region.textContent = message;
    const content = region.firstChild;
    const current = () => latest === id && region.firstChild === content && region.textContent === message;
    return {
      current,
      retire() {
        if (!current()) return;
        latest++;
        region.textContent = '';
      },
    };
  };
}
