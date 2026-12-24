import { deflateSync } from 'node:zlib';

function crc32(data: Buffer) {
  let crc = 0xffffffff;
  for (const byte of data) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) === 1 ? 0xedb88320 : 0);
  }
  return (crc ^ 0xffffffff) >>> 0;
}
function chunk(name: string, value: Buffer) {
  const body = Buffer.concat([Buffer.from(name, 'ascii'), value]);
  const bounds = Buffer.alloc(8);
  bounds.writeUInt32BE(value.length);
  bounds.writeUInt32BE(crc32(body), 4);
  return Buffer.concat([bounds.subarray(0, 4), body, bounds.subarray(4)]);
}
export function png(width = 512, height = 342, metadata = false) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width); header.writeUInt32BE(height, 4); header[8] = 8; header[9] = 2;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', header),
    ...(metadata ? [chunk('tEXt', Buffer.from('camera\0synthetic marker'))] : []),
    chunk('IDAT', deflateSync(Buffer.alloc(height * (width * 3 + 1)))), chunk('IEND', Buffer.alloc(0))]).toString('base64');
}
