"""Inert in-memory controls for synthetic viewport sanitization."""
import io
from pathlib import Path
import struct
import subprocess
import sys
from textwrap import dedent
import unittest
import zlib
from PIL import Image, PngImagePlugin
import frames


def image(size, mode='RGB', blank=False, metadata=False, alpha=255):
    base = (255, 255, 255, alpha) if mode == 'RGBA' else (255, 255, 255)
    source = Image.new(mode, size, base)
    if not blank:
        source.putpixel((10, 10), (0, 0, 0, alpha) if mode == 'RGBA' else (0, 0, 0))
    info = PngImagePlugin.PngInfo()
    if metadata:
        info.add_text('synthetic', 'discard this')
    output = io.BytesIO()
    source.save(output, format='PNG', pnginfo=info)
    return output.getvalue()


def chunk(kind, value):
    return struct.pack('>I', len(value)) + kind + value + struct.pack('>I', zlib.crc32(kind + value) & 0xffffffff)


class ReaderIsolationTests(unittest.TestCase):
    def without_packages(self, check, data=b''):
        setup = """
            from importlib.util import find_spec
            import sys
            sys.path.insert(0, sys.argv[1])
            assert sys.flags.isolated and sys.flags.no_site and find_spec('PIL') is None
            import compare
        """
        subprocess.run([sys.executable, '-I', '-S', '-B', '-c', dedent(setup) + dedent(check),
                        str(Path(__file__).resolve().parent)], input=data, check=True, timeout=10)

    def test_inventory_hashes_all_six_files_without_a_reader(self):
        self.without_packages("""
            from hashlib import sha256
            from pathlib import Path
            from tempfile import TemporaryDirectory
            names = ('index.html', 'assets/index-12345678.js', 'assets/index-12345678.css',
                     'assets/kareero-mark-12345678.png', 'assets/vortex-12345678.png',
                     'assets/vortex-static-12345678.png')
            with TemporaryDirectory() as directory:
                root = Path(directory)
                (root / 'assets').mkdir()
                for name in names:
                    (root / name).write_bytes(name.encode())
                assert compare.discover(root) == {name: sha256(name.encode()).hexdigest() for name in names}
        """)

    def test_valid_viewport_still_requires_the_reader(self):
        self.without_packages("""
            try:
                compare.receipt.frames.clean(sys.stdin.buffer.read(), 600, 480)
            except ModuleNotFoundError as error:
                assert error.name == 'PIL'
            else:
                raise AssertionError('Decoded a frame without the required reader')
        """, image((600, 480)))


class FramesTests(unittest.TestCase):
    def test_sizes_and_opaque_alpha_are_canonical(self):
        for size in ((960, 700), (600, 480)):
            for mode in ('RGB', 'RGBA'):
                source = image(size, mode, metadata=True)
                result = frames.clean(source, *size)
                self.assertEqual(result, frames.clean(source, *size))
                self.assertEqual(result, frames.clean(result, *size))
                self.assertNotIn(b'tEXt', result)
                with Image.open(io.BytesIO(result)) as decoded:
                    self.assertEqual(decoded.mode, 'RGB')
                    self.assertEqual(decoded.getpixel((10, 10)), (0, 0, 0))

    def test_bad_geometry_blank_transparency_and_trailing(self):
        size = (600, 480)
        png = image(size)
        for value, width, height in ((image(size, blank=True), *size), (image(size, 'RGBA', alpha=254), *size),
                                     (png + b'junk', *size), (png[:-1], *size),
                                     (png, 960, 700), (png, True, 480), (png, 599, 480)):
            with self.subTest(width=width, height=height), self.assertRaises(ValueError):
                frames.clean(value, width, height)

    def test_rejects_animation_checksum_and_palette(self):
        source = image((600, 480))
        animated = source[:33] + chunk(b'acTL', struct.pack('>II', 1, 0)) + source[33:]
        damaged = bytearray(source)
        damaged[29] ^= 1
        palette = Image.new('P', (600, 480))
        encoded = io.BytesIO()
        palette.save(encoded, format='PNG')
        for value in (animated, bytes(damaged), encoded.getvalue()):
            with self.assertRaises(ValueError):
                frames.clean(value, 600, 480)


if __name__ == '__main__':
    unittest.main()
