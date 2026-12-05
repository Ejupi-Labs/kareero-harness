export type PortalCheckpoint = 'not_reported' | 'portal_access_required';

/** Projects the current discovery-only capability. It does not configure a mandate. */
export function mountCampaignActionStatus(host: HTMLElement, checkpoint: PortalCheckpoint, openPortalSettings: () => void) {
  const doc = host.ownerDocument; let active = true;
  const section = doc.createElement('section');
  const heading = doc.createElement('h2'); heading.textContent = 'Actions and permissions'; section.append(heading);
  const summary = doc.createElement('p'); summary.textContent = 'The current campaign can discover opportunities. These separate actions are not available yet:'; section.append(summary);
  const list = doc.createElement('ul');
  for (const name of ['Sign in to a portal', 'Create a portal account', 'Share documents', 'Submit an application']) {
    const item = doc.createElement('li'); item.textContent = `${name} — not yet available`; list.append(item);
  }
  section.append(list);
  const detail = doc.createElement('p'); detail.textContent = 'When supported, each action will need its own reviewed permission.'; section.append(detail);
  if (checkpoint === 'portal_access_required') {
    const status = doc.createElement('div'); status.className = 'feedback';
    const text = doc.createElement('p'); text.textContent = 'This campaign needs access to the portal. Open portal settings to review access.'; status.append(text);
    const button = doc.createElement('button'); button.type = 'button'; button.className = 'button button-secondary'; button.textContent = 'Open portal settings'; button.onclick = () => { if (active && section.parentElement === host) openPortalSettings(); }; status.append(button); section.append(status);
  }
  host.replaceChildren(section);
  return () => { active = false; if (section.parentElement === host) section.remove(); };
}
