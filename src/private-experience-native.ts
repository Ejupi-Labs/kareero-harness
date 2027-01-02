import type { Invoke } from './local-goals';
import type { NoteResult, PrivateExperiencePort } from './private-experience';
import { isStoppedState } from './stopped-first-save';
import {
  exact, isPrivateNoteResult, isPrivateNoteText, isSelector, object,
} from './excluded-employers-native-validation';

type UseEntry = <T>(work: (entry: string) => Promise<T>) => Promise<T | null>;
type Location = 'company' | 'history';
type Mutation = 'save' | 'remove' | 'check';
type Request =
  | { action: 'open-company' | 'set-up' | 'finish-save'; evidence: string }
  | { action: 'open-history'; note: string }
  | { action: 'save'; editor: string; location: Location; text: string }
  | { action: 'remove' | 'check'; editor: string; location: Location };

function projectReply(request: Request, value: unknown): NoteResult | null {
  const writing = request.action === 'save' || request.action === 'remove';
  if (writing && object(value) && exact(value, ['status', 'editor'])
    && value.status === 'recorded' && isSelector(value.editor)) {
    return {
      status: 'ready',
      editor: value.editor,
      text: request.action === 'save' ? request.text : null,
    };
  }
  if (!isPrivateNoteResult(value)
    || writing && (value.status === 'ready' || isStoppedState(value.status))) return null;
  return value;
}

const unavailable = { status: 'unavailable' } as const;
const unconfirmed = { status: 'not-confirmed' } as const;
const invalid = { status: 'invalid' } as const;
const replyLimit = 12_000;

type Editor = {
  entry: string;
  view: AbortSignal;
  state: 'ready' | 'waiting' | 'check';
  retire: () => void;
};

function awaitReply<T>(pending: Promise<T | null>, view: AbortSignal): Promise<T | null> {
  return new Promise(resolve => {
    const finish = (value: T | null) => {
      clearTimeout(timer);
      view.removeEventListener('abort', abort);
      resolve(view.aborted ? null : value);
    };
    const abort = () => finish(null);
    const timer = setTimeout(abort, replyLimit);
    if (view.aborted) abort();
    else view.addEventListener('abort', abort, { once: true });
    void pending.then(finish, abort);
  });
}

export function createPrivateExperiencePort(
  invoke: Invoke,
  useEntry: UseEntry,
  location: Location,
  admitsHistory: (selector: string, entry: string) => boolean = () => false,
): PrivateExperiencePort {
  return createNotePort(invoke, useEntry, location, admitsHistory);
}

export function createCompanyNotePort(
  invoke: Invoke, useEntry: UseEntry, document: Document, onOwnerLoss: () => void,
): PrivateExperiencePort {
  return createNotePort(invoke, useEntry, 'company', () => false, { document, onOwnerLoss });
}

function createNotePort(
  invoke: Invoke,
  useEntry: UseEntry,
  location: Location,
  admitsHistory: (selector: string, entry: string) => boolean,
  ordinary?: { document: Document; onOwnerLoss: () => void },
): PrivateExperiencePort {
  const editors = new Map<string, Editor>();
  const issued = new Set<string>();

  function track(reply: NoteResult, entry: string, view: AbortSignal, previous: string): NoteResult {
    if (reply.status !== 'ready') return reply;
    if (reply.editor === entry || reply.editor === previous || issued.has(reply.editor)) return unavailable;
    issued.add(reply.editor);
    const retire = () => {
      editors.delete(reply.editor);
      view.removeEventListener('abort', retire);
    };
    editors.set(reply.editor, { entry, view, state: 'ready', retire });
    view.addEventListener('abort', retire, { once: true });
    return reply;
  }

  function send(request: Request, view: AbortSignal, admit: (entry: string) => boolean) {
    // Cancel dispatch too if the route lookup finishes only after its deadline.
    const document = ordinary?.document;
    let allowed = !document?.hidden;
    const visibilityChanged = () => { if (document?.hidden) allowed = false; };
    document?.addEventListener('visibilitychange', visibilityChanged);
    const current = () => allowed && !view.aborted && !document?.hidden;
    const pending = Promise.resolve().then(() => useEntry(async entry => {
      if (!current() || !isSelector(entry) || !admit(entry)) return null;
      const command = ordinary ? 'visit_company_note' : 'visit_private_experience';
      let received: unknown;
      try {
        received = await invoke(command, { input: { entry, ...request } });
      } catch (error) {
        if (error === 'stale_parent' && ordinary && !view.aborted) ordinary.onOwnerLoss();
        // The command waited too long for its turn and was not run.
        return error === 'busy' && current() ? { entry, value: { status: 'busy' as const } } : null;
      }
      if (!current()) return null;
      const value = projectReply(request, received);
      return value ? { entry, value } : null;
    }));
    return awaitReply(pending, view).then(reply => current() ? reply : null).finally(() => {
      allowed = false;
      document?.removeEventListener('visibilitychange', visibilityChanged);
    });
  }

  async function mutate(action: Mutation, editor: string, view: AbortSignal, text?: string): Promise<NoteResult> {
    if (!isSelector(editor) || view.aborted) return unavailable;
    const held = editors.get(editor);
    if (!held || held.view !== view || held.state !== (action === 'check' ? 'check' : 'ready')) return unavailable;
    if (action === 'save' && !isPrivateNoteText(text)) return invalid;
    held.state = 'waiting';
    const request: Request = action === 'save'
      ? { action, editor, location, text: text as string }
      : { action, editor, location };
    const reply = await send(request, view, entry => held.entry === entry && editors.get(editor) === held);
    if (view.aborted || editors.get(editor) !== held) return unavailable;
    if (reply?.value.status === 'busy') {
      held.state = action === 'check' ? 'check' : 'ready';
      return reply.value;
    }
    if (!reply || reply.value.status === 'not-confirmed') {
      held.state = 'check';
      return unconfirmed;
    }
    const value = track(reply.value, reply.entry, view, editor);
    if (reply.value.status === 'ready' && value.status !== 'ready') {
      held.state = 'check';
      return unconfirmed;
    }
    if (action === 'check' && (value.status === 'unavailable' || value.status === 'invalid')) held.state = 'check';
    else if (action === 'save' && value.status === 'invalid') held.state = 'ready';
    else held.retire();
    return value;
  }

  return {
    async open(target, view) {
      if (view.aborted || !object(target)) return unavailable;
      let request: Request;
      let selector: string;
      if (location === 'company' && exact(target, ['kind', 'evidence'])
        && target.kind === 'company' && isSelector(target.evidence)) {
        selector = target.evidence;
        request = { action: 'open-company', evidence: selector };
      } else if (location === 'history' && exact(target, ['kind', 'note'])
        && target.kind === 'history' && isSelector(target.note)) {
        selector = target.note;
        request = { action: 'open-history', note: selector };
      } else {
        return unavailable;
      }
      const reply = await send(request, view, entry =>
        entry !== selector && (location === 'company' || admitsHistory(selector, entry)));
      if (reply && (isStoppedState(reply.value.status) || reply.value.status === 'busy')
        && !view.aborted) return reply.value;
      return reply?.value.status === 'ready' && !view.aborted
        && (location === 'company' || admitsHistory(selector, reply.entry))
        ? track(reply.value, reply.entry, view, selector) : unavailable;
    },
    async recover(action, target, view) {
      if (location !== 'company' || view.aborted || !object(target)
        || !exact(target, ['kind', 'evidence']) || target.kind !== 'company'
        || !isSelector(target.evidence)) return unavailable;
      const selector = target.evidence;
      const request: Request = { action: action === 'set-up' ? 'set-up' : 'finish-save', evidence: selector };
      const reply = await send(request, view, entry => entry !== selector);
      if (view.aborted) return unavailable;
      if (!reply) return unconfirmed;
      return reply.value.status === 'ready'
        ? track(reply.value, reply.entry, view, selector) : reply.value;
    },
    save: (editor, text, view) => mutate('save', editor, view, text),
    remove: (editor, view) => mutate('remove', editor, view),
    check: (editor, view) => mutate('check', editor, view),
  };
}
