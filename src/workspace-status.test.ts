// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { createStatusPublisher } from './workspace-controls';

it('gives a fresh owner to identical announcements without repeating the live change', () => {
  const region = document.createElement('div'), publish = createStatusPublisher(region);
  const first = publish('Checking a file…');
  const message = region.firstChild;
  const second = publish('Checking a file…');
  first.retire();
  expect(region.firstChild).toBe(message);
  expect(region.textContent).toBe('Checking a file…');
  second.retire();
  expect(region.textContent).toBe('');
  publish('Checking a file…');
  second.retire();
  expect(region.textContent).toBe('Checking a file…');
});

it('preserves independent live text even if it reuses a previous message', () => {
  const region = document.createElement('div'), publish = createStatusPublisher(region);
  for (const later of ['New result', 'Saving…']) {
    const operation = publish('Saving…');
    region.textContent = later;
    operation.retire();
    expect(region.textContent).toBe(later);
  }
  const operation = publish('Saving…');
  region.firstChild!.textContent = 'Other work';
  operation.retire();
  expect(region.textContent).toBe('Other work');
});

it('recognizes the current publication without taking the next one', () => {
  const region = document.createElement('div'), publish = createStatusPublisher(region);
  const first = publish('Reviewing…');
  expect(first.current()).toBe(true);
  const node = region.firstChild;
  const second = publish('Reviewing…');
  expect(region.firstChild).toBe(node);
  expect(first.current()).toBe(false);
  expect(second.current()).toBe(true);
  first.retire();
  expect(second.current()).toBe(true);
  region.textContent = 'Reviewing…';
  expect(second.current()).toBe(false);
  const third = publish('Checking…');
  region.firstChild!.textContent = 'Another review';
  expect(third.current()).toBe(false);
  const last = publish('Checking…');
  last.retire();
  expect(last.current()).toBe(false);
  const blank = publish('');
  blank.retire();
  expect(blank.current()).toBe(false);
});
