import { describe, expect, it, vi } from 'vitest';
import { secondGoalVersion, version1, version2 } from './captured-application.test-fixture';
import { exportCapturedAttachments, packetAdapter, type CapturedAttachments } from './local-packets';

function review(): CapturedAttachments {
  return {
    packet: structuredClone(version2),
    attachments: [
      { name: 'CV.docx', bytes: 4187, sha256: 'a1'.repeat(32) },
      { name: 'Cover letter.docx', bytes: 5076, sha256: 'b2'.repeat(32) },
    ],
  };
}

const container = 'application-exports/packet-U0sYC6/Version 2';
const folder = '/Local/Élodie & Lin/Kareero/' + container;
function receipt() {
  const { packet: { operation, version }, attachments } = review();
  return { operation, version, attachments };
}

describe('Saving the Word pair I just reviewed', () => {
  it.each([folder, '/Local/Lin\\Work/' + container,
    'C:\\Users\\Harper\\' + container.replaceAll('/', '\\'),
    '\\\\?\\D:\\Local folder\\' + container.replaceAll('/', '\\'),
  ])('returns the original selectable folder without sending personal wording or a destination (%s)', async (location) => {
    const call = vi.fn(async () => ({ ...receipt(), folder: location }));
    expect(await packetAdapter(call).exportAttachments(review())).toBe(location);
    expect(call.mock.calls).toEqual([['export_captured_packet_attachments', { input: receipt() }]]);
  });

  it('pins the displayed operation and both receipts even if the caller changes during the write', async () => {
    const current = review();
    const response = { ...receipt(), folder };
    const call = vi.fn(async () => response);
    const saving = exportCapturedAttachments(current, call);
    current.attachments.reverse();
    current.packet.operation.digest = 'e'.repeat(64);
    expect(await saving).toBe(folder);
    expect(call.mock.calls).toEqual([['export_captured_packet_attachments', { input: receipt() }]]);
  });

  it('rejects a malformed local comparison before the write', async () => {
    for (const change of [
      (r: CapturedAttachments) => r.attachments.reverse(),
      (r: CapturedAttachments) => r.attachments.splice(1),
      (r: CapturedAttachments) => r.attachments[0].bytes = 0,
      (r: CapturedAttachments) => r.attachments[1].sha256 = 'f'.repeat(63),
      (r: CapturedAttachments) => Object.assign(r.attachments[1], { folder }),
      (r: CapturedAttachments) => Object.assign(r.packet.operation, { folder }),
      (r: CapturedAttachments) => r.packet.reviewed.source.referenceState = 'detached',
      (r: CapturedAttachments) => r.packet.version++,
    ]) {
      const current = review();
      change(current);
      const call = vi.fn();
      await expect(exportCapturedAttachments(current, call)).rejects.toThrow();
      expect(call).not.toHaveBeenCalled();
    }
  });

  it('does not trust a mismatched success message or retry it', async () => {
    const confirmed = { ...receipt(), folder };
    const [cv, letter] = confirmed.attachments;
    const different = (patch: Record<string, unknown>) => ({ ...confirmed, ...patch });
    const moved = (patch: Record<string, unknown>) => different({ operation: { ...confirmed.operation, ...patch } });
    for (const response of [
      null, [confirmed], receipt(), { folder }, Object.assign(Object.create({ extra: true }), confirmed),
      different({ cv: 'CV.docx' }), different({ operation: secondGoalVersion.operation }),
      different({ operation: version1.operation }), moved({ digest: 'c'.repeat(64) }),
      moved({ path: folder }), moved({ vacancyId: 'browser:other' }), different({ version: 1 }),
      different({ attachments: [letter, cv] }), different({ attachments: [cv] }),
      different({ attachments: [{ ...cv, bytes: 4188 }, letter] }),
      different({ attachments: [cv, { ...letter, sha256: 'd'.repeat(64) }] }),
      different({ attachments: [cv, { ...letter, path: folder }] }),
    ]) {
      const call = vi.fn(async () => response);
      await expect(exportCapturedAttachments(review(), call)).rejects.toThrow('packet_response_unavailable');
      expect(call).toHaveBeenCalledTimes(1);
    }
  });

  it.each([null, '', container, 'file:///' + container, '/' + container + '/CV.docx', '/Local/../' + container,
    '/Local/./' + container, '/Local//' + container, 'D:' + container, 'D:\\Parent\\' + container,
    '/Local/\n/' + container, '/Local/\u202e/' + container, '/Local/\0/' + container,
    folder.replace('Version 2', 'Version 1'), folder.replace('packet-U0sYC6', 'packet-'),
    folder.replace('application-exports', 'other-exports'),
  ])('keeps an unusable or unrelated folder out of the success view (%s)', async (location) => {
    const call = vi.fn(async () => ({ ...receipt(), folder: location }));
    await expect(exportCapturedAttachments(review(), call)).rejects.toThrow('packet_response_unavailable');
    expect(call).toHaveBeenCalledTimes(1);
  });

  it('reports an unknown result once without reflecting diagnostics or paths', async () => {
    const call = vi.fn(async () => { throw new Error(folder); });
    await expect(exportCapturedAttachments(review(), call)).rejects.toThrow('packet_response_unavailable');
    expect(call).toHaveBeenCalledTimes(1);
  });
});
