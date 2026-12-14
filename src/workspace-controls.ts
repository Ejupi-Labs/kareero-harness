export function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (character) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[character]!);
}

export function button(label: string, action: string, options: { secondary?: boolean; focus?: string; extra?: string } = {}): string {
  return `<button type="button" class="button ${options.secondary ? 'button-secondary' : 'button-primary'}" data-action="${action}" data-focus="${options.focus ?? action}" ${options.extra ?? ''}>${label}</button>`;
}
