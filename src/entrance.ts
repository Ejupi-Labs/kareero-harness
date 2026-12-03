import animationUrl from './assets/vortex.png';
import staticUrl from './assets/vortex-static.png';

/** Decorative artwork never owns input and never gates the working interface. */
export function mountEntrance(host: HTMLElement, view: Window = window, isUserInteraction: (event: Event) => boolean = (event) => event.isTrusted): () => void {
  const staticImage = host.ownerDocument.createElement('img');
  staticImage.src = staticUrl;
  staticImage.alt = '';
  staticImage.className = 'entrance-static';
  host.setAttribute('aria-hidden', 'true');
  host.replaceChildren(staticImage);

  const reduced = typeof view.matchMedia === 'function' ? view.matchMedia('(prefers-reduced-motion: reduce)') : null;
  const constrained = typeof view.matchMedia === 'function' ? view.matchMedia('(max-width: 900px), (max-height: 600px)') : null;
  let stopped = !reduced || !constrained || reduced.matches || constrained.matches;
  let animated: HTMLImageElement | null = null;

  function stop() {
    stopped = true;
    animated?.remove();
    animated = null;
  }
  function onPreferenceChange() {
    if (reduced?.matches || constrained?.matches) stop();
  }
  function onInteraction(event: Event) {
    if (isUserInteraction(event)) stop();
  }
  if (!stopped) {
    animated = host.ownerDocument.createElement('img');
    animated.alt = '';
    animated.className = 'entrance-animated';
    animated.addEventListener('error', stop, { once: true });
    animated.src = animationUrl;
    host.append(animated);
  }
  reduced?.addEventListener('change', onPreferenceChange);
  constrained?.addEventListener('change', onPreferenceChange);
  host.ownerDocument.addEventListener('pointerdown', onInteraction, true);
  host.ownerDocument.addEventListener('keydown', onInteraction, true);
  return () => {
    stop();
    reduced?.removeEventListener('change', onPreferenceChange);
    constrained?.removeEventListener('change', onPreferenceChange);
    host.ownerDocument.removeEventListener('pointerdown', onInteraction, true);
    host.ownerDocument.removeEventListener('keydown', onInteraction, true);
  };
}
