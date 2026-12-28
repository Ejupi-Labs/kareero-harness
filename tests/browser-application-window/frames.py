"""Bound and sanitize a synthetic WebKit viewport PNG without filesystem access."""
import io
import struct
import zlib

SIGNATURE = b'\x89PNG\r\n\x1a\n'
MAX_FILE = 8 * 1024 * 1024
META = frozenset((b'cHRM', b'gAMA', b'iCCP', b'sBIT', b'sRGB', b'pHYs',
                  b'tEXt', b'zTXt', b'iTXt', b'eXIf', b'tIME', b'bKGD'))


def clean(png_bytes, width, height):
    from PIL import Image, UnidentifiedImageError

    if (type(width) is not int or type(height) is not int or (width, height) not in ((960, 700), (600, 480))
            or type(png_bytes) is not bytes or len(png_bytes) > MAX_FILE or not png_bytes.startswith(SIGNATURE)):
        raise ValueError('invalid viewport image')
    pos, count, got_header, got_data, ended_data = 8, 0, False, False, False
    stream, channels = bytearray(), None
    while pos < len(png_bytes):
        count += 1
        if count > 4096 or pos + 12 > len(png_bytes):
            raise ValueError('invalid PNG framing')
        size = struct.unpack_from('>I', png_bytes, pos)[0]
        end = pos + 12 + size
        if size > MAX_FILE or end > len(png_bytes):
            raise ValueError('invalid PNG framing')
        kind, data = png_bytes[pos + 4:pos + 8], png_bytes[pos + 8:end - 4]
        crc = struct.unpack_from('>I', png_bytes, end - 4)[0]
        if zlib.crc32(kind + data) & 0xffffffff != crc:
            raise ValueError('invalid PNG checksum')
        if not got_header:
            if kind != b'IHDR' or size != 13:
                raise ValueError('invalid PNG header')
            w, h, depth, colour, compression, filtering, interlace = struct.unpack('>IIBBBBB', data)
            if (w, h) != (width, height) or depth != 8 or colour not in (2, 6) or (compression, filtering, interlace) != (0, 0, 0):
                raise ValueError('unsupported PNG')
            channels, got_header = (3 if colour == 2 else 4), True
        elif kind == b'IDAT':
            if ended_data:
                raise ValueError('invalid PNG data order')
            stream.extend(data)
            got_data = True
        elif kind == b'IEND':
            if size or not got_data or end != len(png_bytes):
                raise ValueError('invalid PNG end')
            break
        elif kind in META:
            ended_data |= got_data
        else:
            raise ValueError('unsupported PNG chunk')
        pos = end
    else:
        raise ValueError('missing PNG end')
    try:
        expected = height * (width * channels + 1)
        decoder = zlib.decompressobj()
        raw = decoder.decompress(stream, expected + 1)
        if len(raw) != expected or not decoder.eof or decoder.unused_data or decoder.unconsumed_tail:
            raise ValueError('invalid PNG stream')
        with Image.open(io.BytesIO(png_bytes)) as source:
            if source.format != 'PNG' or source.size != (width, height) or source.mode not in ('RGB', 'RGBA'):
                raise ValueError('unsupported image')
            source.load()
            if source.mode == 'RGBA' and source.getchannel('A').getextrema() != (255, 255):
                raise ValueError('transparent image')
            rgb = Image.frombytes('RGB', source.size, source.convert('RGB').tobytes())
            if all(low == high for low, high in rgb.getextrema()):
                raise ValueError('blank image')
            output = io.BytesIO()
            rgb.save(output, format='PNG', optimize=False, compress_level=9)
            result = output.getvalue()
        if len(result) > MAX_FILE:
            raise ValueError('image too large')
        return result
    except (OSError, zlib.error, UnidentifiedImageError, Image.DecompressionBombError) as error:
        raise ValueError('invalid viewport image') from error
