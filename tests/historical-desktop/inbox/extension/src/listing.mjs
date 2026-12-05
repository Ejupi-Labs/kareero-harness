export const FIXTURE_URL = 'http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1';

// This function is serialized by the browser and runs only in the selected document.
// Keep it self-contained: it must not depend on extension globals or module imports.
export function extractListing(expectedUrl, observedAt, requireVisible = false) {
  const allowed = 'http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1';
  const normalize = value => String(value ?? '').replace(/[\u0000-\u001f\u007f-\u009f\s]+/gu, ' ').trim();
  const badUnicode = value => /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/u.test(value);
  const visible = element => {
    for (let node = element; node && node.nodeType === 1; node = node.parentElement) {
      if (node.hidden || node.getAttribute('aria-hidden')?.toLowerCase() === 'true' || node.hasAttribute('inert')) return false;
      const style = getComputedStyle(node);
      if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse' || Number(style.opacity) === 0) return false;
    }
    return !!element && [...element.getClientRects()].some(rect => rect.width > 0 && rect.height > 0);
  };
  const safeText = root => {
    const parts = []; let nodes = 0, remaining = 16384, cut = false;
    const visit = node => {
      if (++nodes > 4096) throw new Error('description too complex');
      if (remaining <= 0) { cut = true; return; }
      if (node.nodeType === 3) { const value = node.nodeValue ?? ''; let text = value.slice(0, remaining); if (text.length < value.length) { cut = true; if (/[\uD800-\uDBFF]$/u.test(text) && /^[\uDC00-\uDFFF]/u.test(value.slice(text.length))) text = text.slice(0, -1); } parts.push(text); remaining = cut ? 0 : remaining - text.length; return; }
      if (node.nodeType !== 1) return;
      if (/^(A|SCRIPT|STYLE|NOSCRIPT|TEMPLATE|FORM|INPUT|TEXTAREA|SELECT|BUTTON|OPTION|IFRAME|SVG|CANVAS|DETAILS|SUMMARY)$/u.test(node.tagName) || /^(button|link|checkbox|radio|textbox|combobox|switch|menuitem|slider)$/iu.test(node.getAttribute('role') ?? '') || node.hasAttribute('tabindex') || node.isContentEditable || node.hasAttribute('contenteditable') || !visible(node)) return;
      for (const child of node.childNodes) visit(child);
      if (/^(P|DIV|LI|BR|SECTION|H2|H3|H4)$/u.test(node.tagName)) parts.push(' ');
    };
    visit(root);
    return {text: normalize(parts.join('')), cut};
  };
  if (expectedUrl !== allowed || location.href !== allowed || typeof observedAt !== 'string' || !Number.isFinite(Date.parse(observedAt))) return {kind: 'changed'};
  try {
    if (requireVisible && document.visibilityState !== 'visible') return {kind: 'unverifiable'};
    const generators = document.querySelectorAll('meta[name="generator"]');
    const ogUrls = document.querySelectorAll('meta[property="og:url"]');
    const roots = document.querySelectorAll('#wrap.js_hr_recruitment > [itemscope][itemtype="https://schema.org/JobPosting"]');
    if (generators.length !== 1 || generators[0].getAttribute('content') !== 'Odoo' || ogUrls.length !== 1 || ogUrls[0].getAttribute('content') !== allowed || roots.length !== 1) return {kind: 'unverifiable'};
    const root = roots[0], headings = root.querySelectorAll('section h1'), titles = root.querySelectorAll('meta[itemprop="title"]');
    if (headings.length !== 1 || titles.length !== 1 || !visible(headings[0])) return {kind: 'unverifiable'};
    const titleResult = safeText(headings[0]), title = titleResult.text, corroborated = normalize(titles[0].getAttribute('content'));
    if (titleResult.cut || !title || title !== corroborated || title.length > 200 || badUnicode(title)) return {kind: 'unverifiable'};
    const orgs = root.querySelectorAll('[itemprop="hiringOrganization"] meta[itemprop="name"]');
    if (orgs.length > 1) return {kind: 'unverifiable'};
    let employer = orgs.length ? normalize(orgs[0].getAttribute('content')) : '';
    if (employer.length > 200 || badUnicode(employer)) return {kind: 'unverifiable'};
    if (!employer || /^(my company|your company|company name|company|unknown|n\/a)$/iu.test(employer)) employer = null;
    const children = [...root.children];
    const sectionIndex = children.findIndex(node => node.tagName === 'SECTION' && node.contains(headings[0]));
    const structureIndex = children.findIndex((node, index) => index > sectionIndex && node.classList.contains('oe_structure'));
    if (sectionIndex < 0 || structureIndex < 0) return {kind: 'unverifiable'};
    const descriptions = children.slice(sectionIndex + 1, structureIndex);
    if (descriptions.length > 1 || descriptions.some(node => node.tagName !== 'DIV')) return {kind: 'unverifiable'};
    const excerptResult = descriptions.length ? safeText(descriptions[0]) : {text: '', cut: false};
    let excerpt = excerptResult.text;
    if (badUnicode(excerpt)) return {kind: 'unverifiable'};
    if (excerpt.length > 1000 || excerptResult.cut) { excerpt = excerpt.slice(0, 999); if (/[\uD800-\uDBFF]$/u.test(excerpt)) excerpt = excerpt.slice(0, -1); excerpt = `${excerpt.trimEnd()}…`; }
    excerpt ||= null;
    const observation = {schemaVersion: 1, source: {kind: 'odoo-recruitment', origin: 'http://127.0.0.1:18669', listingId: '1', originalUrl: allowed}, title, employer, excerpt, observedAt};
    if ((requireVisible && document.visibilityState !== 'visible') ||
        new TextEncoder().encode(JSON.stringify(observation)).length > 16384) return {kind: 'unverifiable'};
    return {kind: 'preview', observation};
  } catch { return {kind: 'unverifiable'}; }
}
