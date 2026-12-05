function performDomAction({ action, name, value }) {
  const normalize = text => String(text ?? '').replace(/\s+/gu, ' ').trim();
  const all = (root, selector) => Array.from(root.querySelectorAll(selector));
  const result = (status, choice = 0) => ({ status, choice });
  const visible = element => {
    if (element.closest('[hidden], [inert], [aria-hidden="true"]')) return false;
    for (let node = element; node; node = node.parentElement) {
      const style = window.getComputedStyle(node);
      if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse') return false;
      if (node.tagName === 'DETAILS' && !node.open && !node.querySelector(':scope > summary')?.contains(element)) return false;
    }
    return true;
  };
  const enabled = element => !element.matches(':disabled') && !element.closest('[aria-disabled="true"]');
  const text = element => normalize(element.textContent);
  const buttonName = el => normalize(el.getAttribute('aria-label') || el.textContent);
  function fieldName(element) {
    if (element.hasAttribute('aria-label')) return normalize(element.getAttribute('aria-label'));
    return normalize(Array.from(element.labels ?? [], label => {
      const copy = label.cloneNode(true);
      for (const control of all(copy, 'select, input, textarea, button, [hidden], [aria-hidden="true"]')) control.remove();
      return copy.textContent;
    }).join(' '));
  }
  function target(elements, run) {
    const matches = elements.filter(el => visible(el) && enabled(el));
    if (matches.length === 0) return result('waiting');
    if (matches.length > 1) return result('ambiguous');
    return run(matches[0]);
  }
  const buttons = root => all(root, 'button');
  const click = el => { el.focus(); el.click(); return result('done'); };
  const emit = (element, event) => element.dispatchEvent(new Event(event, { bubbles: true }));
  switch (action) {
    case 'goal_detail': {
      const headings = all(document, 'main h1').filter(visible);
      if (headings.length !== 1) return result(headings.length ? 'ambiguous' : 'waiting');
      const heading = headings[0], title = text(heading);
      if (title === 'Today' && heading.closest('section.today-intro')) return { ...result('waiting'), page: 'today' };
      const detail = heading.closest('section.detail');
      if (!detail) return result('waiting');
      const feedback = all(detail, 'p').filter(visible).map(text);
      if (title === 'Opening goal' && feedback.includes('Loading saved goal…')) return { ...result('waiting'), page: 'loading' };
      if (title === 'Goal unavailable') {
        if (feedback.includes('This goal could not be found. Your saved work has not been changed.'))
          return { ...result('unavailable'), page: 'missing' };
        if (feedback.includes('Can’t open this goal right now. Your saved work has not been changed.'))
          return { ...result('unavailable'), page: 'unavailable' };
      }
      if (title === name && feedback.includes('Saved on this device') &&
          buttons(detail).filter(b => visible(b) && enabled(b) && buttonName(b) === 'Open agent session').length === 1)
        return { ...result('done'), page: 'detail-ready' };
      return result('waiting');
    }
    case 'heading':
    case 'text': {
      const selector = action === 'heading' ? 'h1,h2,h3,h4,h5,h6' : 'p,dt,dd,span,strong';
      // The announcer may repeat the same text. These are passive observations.
      return result(all(document, selector).some(el => text(el) === name && visible(el)) ? 'done' : 'waiting');
    }
    case 'press':
    case 'choice': {
      const names = action === 'choice' ? [name, value] : [name];
      return target(buttons(document).filter(el => names.includes(buttonName(el))), el => {
        const index = names.indexOf(buttonName(el));
        click(el);
        return result('done', action === 'choice' ? index + 1 : 0);
      });
    }
    case 'candidate': {
      const rows = all(document, 'li').filter(el =>
        all(el, ':scope > strong').some(title => visible(title) && text(title) === name) &&
        all(el, ':scope > p').some(line => visible(line) && !line.querySelector('a') && text(line) === value));
      return target(rows.flatMap(row => buttons(row).filter(el => buttonName(el) === 'Prepare application')), click);
    }
    case 'fill':
    case 'select':
    case 'check': {
      const selector = action === 'select' ? 'select' : action === 'check' ? 'input[type="checkbox"]'
        : 'input:not([type]),input[type="text"],input[type="email"],input[type="number"],textarea';
      return target(all(document, selector).filter(el => fieldName(el) === name), el => {
        if (action === 'check') {
          if (el.checked || el.indeterminate) return result('invalid');
          return click(el);
        }
        if (action === 'select') {
          const options = Array.from(el.options).filter(opt => text(opt) === value && !opt.disabled && !opt.closest('optgroup[disabled]'));
          if (!options.length) return result('waiting');
          if (options.length !== 1) return result('ambiguous');
          el.focus();
          el.selectedIndex = options[0].index;
          emit(el, 'input'); emit(el, 'change');
          // A dependent control may have been replaced by the change handler.
          const current = all(document, 'select').filter(item => fieldName(item) === name && visible(item) && enabled(item));
          return result(current.length === 1 && normalize(current[0].selectedOptions[0]?.textContent) === value ? 'done' : 'uncertain');
        }
        if (el.readOnly) return result('waiting');
        el.focus(); el.value = value;
        if (el.value !== value) return result('invalid');
        emit(el, 'input'); emit(el, 'change');
        return result('done');
      });
    }
    default: return result('invalid');
  }
}
