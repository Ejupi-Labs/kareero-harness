// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { changedBrowserChoiceWarning, watchChangedChoiceWarning } from './agent-session-warning';
import { focusWithoutMovingReadingPosition } from './workspace-focus';

function mountedWarning({ buttonTop = 486, warningTop = 526, warningHeight = 42 } = {}) {
  document.body.innerHTML = `<main><section><button>Open Connections</button>
    <div><button>Check session</button></div><p role="status"></p><button>Next action</button>
    </section></main>`;
  const panel = document.querySelector('main')!;
  const [previous, check, following] = Array.from(panel.querySelectorAll('button'));
  const warning = panel.querySelector('p')!;
  warning.textContent = changedBrowserChoiceWarning;
  warning.style.visibility = check.style.visibility = 'visible';
  const scope = new AbortController();
  const frames = new Map<number, FrameRequestCallback>();
  let frameId = 0;
  let scroll = 200;
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
  vi.stubGlobal('visualViewport', { offsetTop: 40, offsetLeft: 0, height: 480, width: 600, scale: 1 });
  vi.stubGlobal('scrollY', scroll);
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    const id = ++frameId;
    frames.set(id, callback);
    return id;
  });
  vi.stubGlobal('cancelAnimationFrame', (id: number) => frames.delete(id));
  function setScroll(top: number) {
    scroll = top;
    vi.stubGlobal('scrollY', top);
  }
  const scrollTo = vi.spyOn(window, 'scrollTo').mockImplementation((options?: number | ScrollToOptions) => {
    if (typeof options === 'object' && options.top !== undefined) setScroll(options.top);
  });
  vi.spyOn(check, 'getBoundingClientRect').mockImplementation(() => new DOMRect(30, buttonTop + 200 - scroll, 140, 28));
  vi.spyOn(warning, 'getBoundingClientRect').mockImplementation(() => new DOMRect(30, warningTop + 200 - scroll, 320, warningHeight));
  const invalidate = watchChangedChoiceWarning(panel, check, warning, scope.signal);

  function tab(shiftKey = false, focus: () => void = () => check.focus()) {
    const origin = shiftKey ? following : previous;
    origin.focus();
    origin.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey, bubbles: true }));
    focus();
    check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', shiftKey, bubbles: true }));
  }
  function tick() {
    const callbacks = Array.from(frames.values());
    frames.clear();
    callbacks.forEach(callback => callback(0));
  }
  return { panel, check, warning, previous, following, scope, tab, tick, invalidate, setScroll, scrollTo };
}

afterEach(() => {
  document.body.replaceChildren();
  document.getSelection()?.removeAllRanges();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('changed Browser choice warning', () => {
  it('reveals the existing status and Check session together after Tab settles', () => {
    const visit = mountedWarning();
    const click = vi.fn();
    visit.check.addEventListener('click', click);
    visit.tab();
    visit.tick();
    expect(visit.scrollTo).not.toHaveBeenCalled();
    visit.tick();
    expect(visit.scrollTo).toHaveBeenCalledExactlyOnceWith({ top: 258, behavior: 'instant' });
    expect(document.activeElement).toBe(visit.check);
    expect(visit.panel.querySelectorAll('[role="status"]')).toHaveLength(1);
    expect(click).not.toHaveBeenCalled();
    visit.scope.abort();
  });

  it('clears the upper viewport edge on Shift+Tab', () => {
    const visit = mountedWarning({ buttonTop: 14, warningTop: 51 });
    visit.tab(true);
    visit.tick();
    visit.tick();
    expect(visit.scrollTo).toHaveBeenCalledExactlyOnceWith({ top: 164, behavior: 'instant' });
    visit.scope.abort();
  });

  it('adds only the missing clearance after browser scrolling settles', () => {
    const visit = mountedWarning({ buttonTop: 510, warningTop: 550 });
    visit.tab();
    visit.tick();
    visit.setScroll(245);
    visit.tick();
    expect(visit.scrollTo).toHaveBeenCalledExactlyOnceWith({ top: 282, behavior: 'instant' });
    visit.scope.abort();
  });

  it('keeps the recovery action visible when the warning is taller than the viewport', () => {
    const visit = mountedWarning({ warningHeight: 540 });
    visit.tab();
    visit.tick();
    visit.tick();
    expect(visit.scrollTo).toHaveBeenCalledExactlyOnceWith({ top: 204, behavior: 'instant' });
    visit.scope.abort();
  });

  it('leaves already visible and unrelated feedback at the browser position', () => {
    const fitting = mountedWarning({ buttonTop: 150, warningTop: 186 });
    fitting.tab();
    fitting.tick();
    fitting.tick();
    expect(fitting.scrollTo).not.toHaveBeenCalled();
    fitting.scope.abort();
    fitting.warning.textContent = 'Saved session checked.';
    const scope = new AbortController();
    watchChangedChoiceWarning(fitting.panel, fitting.check, fitting.warning, scope.signal);
    fitting.tab(true);
    fitting.tick();
    fitting.tick();
    expect(fitting.scrollTo).not.toHaveBeenCalled();
    scope.abort();
  });

  it('does not reposition pointer focus, passive restoration or a background warning', () => {
    const visit = mountedWarning();
    visit.check.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    visit.check.focus();
    visit.tick();
    visit.tick();
    visit.tab(false, () => focusWithoutMovingReadingPosition(visit.check));
    visit.tick();
    visit.tick();
    visit.warning.textContent = 'Checking the saved session…';
    visit.invalidate();
    visit.tab();
    visit.warning.textContent = changedBrowserChoiceWarning;
    visit.invalidate();
    visit.tick();
    visit.tick();
    expect(visit.scrollTo).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(visit.check);
    visit.scope.abort();
  });

  it.each(['focus', 'click', 'wheel', 'selection', 'reply', 'disable', 'replacement', 'blur', 'dispose'])(
    'cancels the queued reveal when %s interrupts the original focus',
    interruption => {
      const visit = mountedWarning();
      visit.tab();
      visit.tick();
      switch (interruption) {
        case 'focus': visit.following.focus(); break;
        case 'click': visit.following.click(); break;
        case 'wheel': window.dispatchEvent(new WheelEvent('wheel', { deltaY: 40 })); break;
        case 'selection': {
          const range = document.createRange();
          range.selectNodeContents(visit.warning);
          const selection = document.getSelection()!;
          selection.removeAllRanges();
          selection.addRange(range);
          expect(selection.toString()).toBe(changedBrowserChoiceWarning);
          expect(selection.isCollapsed).toBe(false);
          break;
        }
        case 'reply': visit.warning.textContent = 'Saved session checked.'; visit.invalidate(); break;
        case 'disable': visit.check.setAttribute('aria-disabled', 'true'); break;
        case 'replacement': visit.warning.replaceWith(visit.warning.cloneNode(true)); break;
        case 'blur': window.dispatchEvent(new Event('blur')); break;
        case 'dispose': visit.scope.abort(); break;
      }
      visit.tick();
      expect(visit.scrollTo).not.toHaveBeenCalled();
      visit.scope.abort();
    },
  );

  it('does not counter a scrollbar move from an already visible control', () => {
    const visit = mountedWarning({ buttonTop: 450, warningTop: 487 });
    visit.tab();
    visit.tick();
    visit.setScroll(174);
    visit.tick();
    expect(visit.scrollTo).not.toHaveBeenCalled();
    visit.scope.abort();
  });
});
