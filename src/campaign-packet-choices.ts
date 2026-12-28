import type { SavedDocument } from './career-documents';
import type { PacketMember, PacketRole } from './campaign-document-packet';

type DocumentChoice = { document: SavedDocument; role: PacketRole | null };
type FileIdentity = Pick<SavedDocument, 'filename' | 'fileVersionId' | 'contentDigest'>;

export const packetRoles: Record<PacketRole, string> = { cv: 'CV', cover_letter: 'Cover letter', other: 'Other document' };

function sameFile(original: FileIdentity, current: FileIdentity) {
  return original.fileVersionId === current.fileVersionId && original.filename === current.filename &&
    original.contentDigest === current.contentDigest;
}

export function samePacketDocument(earlier: SavedDocument, doc: SavedDocument) {
  return sameFile(earlier, doc) && earlier.byteLength === doc.byteLength &&
    earlier.format === doc.format && earlier.interpretation === doc.interpretation &&
    earlier.parentVersionId === doc.parentVersionId && (earlier.duplicateOf ?? null) === (doc.duplicateOf ?? null);
}

/** One mounted selection. The original and its role survive a refresh or an unloaded page. */
export class PacketChoices {
  private readonly original = new Map<string, SavedDocument>();
  private readonly retained = new Map<string, FileIdentity>();
  private readonly conflicts = new Set<string>();
  private readonly selected = new Map<string, DocumentChoice>();
  private current = new Map<string, SavedDocument>();

  private matches(doc: SavedDocument) {
    const member = this.retained.get(doc.fileVersionId);
    if (member && (doc.interpretation !== 'document' || !sameFile(member, doc))) return false;
    const earlier = this.original.get(doc.fileVersionId);
    return !earlier || samePacketDocument(earlier, doc);
  }

  // A receipt may identify a file long before its library page is loaded.
  // Its three fields can rule out a substitution, never qualify a selection.
  rememberMembers(members: PacketMember[]) {
    for (const { fileVersionId, filename, contentDigest } of members) {
      this.retained.set(fileVersionId, { fileVersionId, filename, contentDigest });
    }
  }

  accept(documents: SavedDocument[], append = false) {
    if (!append) this.current.clear();
    for (const doc of documents) {
      const id = doc.fileVersionId;
      if (!this.matches(doc)) {
        this.conflicts.add(id);
        this.current.delete(id);
        continue;
      }
      this.conflicts.delete(id);
      if (!this.original.has(id)) this.original.set(id, doc);
      if (doc.interpretation === 'document') this.current.set(id, doc);
    }
  }

  reject(documents: SavedDocument[]) {
    for (const doc of documents) {
      if (doc && !this.matches(doc)) {
        this.conflicts.add(doc.fileVersionId);
        this.current.delete(doc.fileVersionId);
      }
    }
  }

  conflicting(id: string) { return this.conflicts.has(id); }
  checked(id: string) { return this.selected.get(id); }
  held() { return [...this.selected.values()].filter(({ document }) => !this.current.has(document.fileVersionId)); }
  clear(id: string) { this.selected.delete(id); }
  choose(id: string) {
    const document = this.current.get(id);
    if (document) this.selected.set(id, { document, role: null });
  }
  setRole(id: string, value: string) {
    const choice = this.selected.get(id);
    if (choice && this.current.has(id) && (!value || Object.hasOwn(packetRoles, value))) {
      choice.role = value ? value as PacketRole : null;
    }
  }

  members(): PacketMember[] | null {
    if (!this.selected.size || this.selected.size > 32) return null;
    const result: PacketMember[] = [];
    for (const [fileVersionId] of this.current) {
      const choice = this.selected.get(fileVersionId);
      if (!choice?.role) continue;
      const { filename, contentDigest } = choice.document;
      result.push({ role: choice.role, fileVersionId, filename, contentDigest });
    }
    return result.length === this.selected.size ? result : null;
  }

  agrees(member: PacketMember) {
    const known = this.original.get(member.fileVersionId);
    const prior = this.retained.get(member.fileVersionId);
    return !this.conflicting(member.fileVersionId) && (!prior || sameFile(prior, member)) &&
      (!known || (known.interpretation === 'document' && sameFile(known, member)));
  }
}
