"""Lossless physical-client evidence. Never persist the private desktop."""

import hashlib
import io
import os
import stat

from PIL import Image, ImageChops, ImageGrab

from installed_desktop_package import CheckFailure, require


FRAMES = ('pending.png', 'saved.png', 'sample-1.png', 'sample-2.png',
          'sample-3.png', 'quiet.png', 'returned.png')
SIZE = (960, 480)
FOCUS = (21, 78, 117)
INK = (43, 33, 28)
MUTED = (96, 84, 76)
SOFT = (243, 229, 219)
SURFACE = (255, 253, 249)
SUCCESS = (49, 94, 77)
LIMIT = 2 * 1024 * 1024
PAINT = 'order-paint'
SHIFT = 'order-displacement'
FILES = 'order-images'
SCALE = 'order-scale'


def capture(client):
    x, y, w, h = client
    require((w, h) == SIZE and 0 <= x <= 1280 - w and 0 <= y <= 800 - h, PAINT)
    # Force XCB. Pillow's automatic fallback may invoke an external utility.
    with ImageGrab.grab(xdisplay=os.environ['DISPLAY']) as desktop:
        require(desktop.mode == 'RGB' and desktop.size == (1280, 800), PAINT)
        return desktop.crop((x, y, x + w, y + h))


def encode(image):
    require(image.mode == 'RGB' and image.size == SIZE, FILES)
    buffer = io.BytesIO()
    image.save(buffer, 'PNG')
    data = buffer.getvalue()
    require(len(data) <= LIMIT, FILES)
    return data


def write(folder, name, image):
    data = encode(image)
    with os.fdopen(os.open(folder / name, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), 'wb') as out:
        require(out.write(data) == len(data), FILES)
    return hashlib.sha256(data).hexdigest()


def read(path, digest):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_uid == os.geteuid()
            and stat.S_IMODE(info.st_mode) == 0o600 and 0 < info.st_size <= LIMIT, FILES)
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW), 'rb') as stream:
        require(os.path.samestat(info, os.fstat(stream.fileno())), FILES)
        data = stream.read(LIMIT + 1)
    require(len(data) == info.st_size and hashlib.sha256(data).hexdigest() == digest, FILES)
    with Image.open(io.BytesIO(data), formats=['PNG']) as image:
        require(image.size == SIZE and image.mode == 'RGB' and not image.info
                and getattr(image, 'n_frames', 1) == 1 and encode(image) == data, FILES)
        return image.copy()


def box(row, inset=0):
    x, y, w, h = row[:4]
    require(0 <= x + inset < x + w - inset <= 960 and 0 <= y + inset < y + h - inset <= 480, PAINT)
    return x + inset, y + inset, x + w - inset, y + h - inset


def pigment(image, rgb):
    channels = ImageChops.difference(image, Image.new('RGB', image.size, rgb)).split()
    return ImageChops.lighter(ImageChops.lighter(*channels[:2]), channels[2]).point([255] + [0] * 255)


def outline(image, row):
    x, y, w, h = row[:4]
    # The stock button has a 3px ring and 3px offset. AT-SPI rounds edges.
    area = box(row, -6)
    mask = pigment(image.crop(area), FOCUS)
    edges = mask.getbbox()
    require(edges and edges[0] <= 1 and edges[1] <= 1 and edges[2] >= w + 11
            and edges[3] >= h + 11 and not mask.crop((6, 6, w + 6, h + 6)).getbbox(), PAINT)
    for side in ((24, 0, w - 12, 6), (24, h + 6, w - 12, h + 12),
                 (0, 24, 6, h - 12), (w + 6, 24, w + 12, h - 12)):
        strip = mask.crop(side)
        axis = 0 if strip.height == 6 else 1
        require(all(strip.getprojection()[axis]), PAINT)
    # Do not align or shift the outline to make it fit.
    return area, mask.tobytes()


def ink(image, row, scale, disabled):
    area = box(row, 6 * scale)
    patch = image.crop(area)
    fg, bg = (MUTED, SOFT) if disabled else (INK, SURFACE)
    mask = pigment(patch, fg)
    edges = mask.getbbox()
    require(edges and edges[0] > 0 and edges[1] > 0 and edges[2] < patch.width and edges[3] < patch.height
            and mask.histogram()[255] >= 24 * scale and pigment(patch, bg).histogram()[255] > patch.width, PAINT)
    return area, mask, patch


def check_paint(image, group, scale, pending, focused='check'):
    ring = outline(image, group[focused])
    for key in group:
        if key != 'cue':
            ink(image, group[key], scale, key in ('undo', 'save') or pending)
    cue = image.crop(box(group['cue']))
    # Exclude the coloured rule on the inline edge.
    text = pigment(cue.crop((6, 0, cue.width, cue.height)), INK if pending else SUCCESS)
    require(text.histogram()[255] >= 20 * scale, PAINT)
    return ring


def compare(first, later, group, scale):
    row = group['check']
    require(outline(first, row) == outline(later, row), SHIFT)
    # The two palettes have different contrast. Preserve each absolute glyph
    # edge by undoing only that palette change, without image registration.
    _, mask, before = ink(first, row, scale, True)
    _, after_mask, after = ink(later, row, scale, False)
    require(mask.getbbox() == after_mask.getbbox(), SHIFT)
    for channel, (a, b) in enumerate(zip(before.split(), after.split())):
        dark = SOFT[channel] - MUTED[channel]
        light = SURFACE[channel] - INK[channel]
        # Independent 8-bit source-over rounding at both contrasts.
        for old, new in zip(a.tobytes(), b.tobytes()):
            require(MUTED[channel] <= old <= SOFT[channel] and INK[channel] <= new <= SURFACE[channel]
                    and abs((SOFT[channel] - old) * light - (SURFACE[channel] - new) * dark)
                    <= 2 * (dark + light), SHIFT)


def reference(image, group, scale):
    _, mask, _ = ink(image, group['save'], scale, True)
    x, y, r, b = mask.getbbox()
    width, height = group['save'][2:4]
    require(50 * scale <= r - x <= 125 * scale and 8 * scale <= b - y <= 16 * scale
            and 44 * scale <= height <= 58 * scale and 80 * scale <= width <= 175 * scale, SCALE)
    return [r - x, b - y, width, height]


def compare_scales(regular, doubled):
    require(regular['scale'] == 1 and doubled['scale'] == 2, SCALE)
    for first, second in zip(regular['frames'], doubled['frames'], strict=True):
        for i, (a, b) in enumerate(zip(first['reference'], second['reference'], strict=True)):
            require(abs(b - 2 * a) <= (3 if i == 1 else 8), SCALE)


def verify_images(folder, rows, scale):
    info = folder.lstat()
    require(stat.S_ISDIR(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o700
            and info.st_uid == os.geteuid() and folder.resolve(strict=True) == folder
            and {entry.name for entry in folder.iterdir()} == set(FRAMES), FILES)
    first = saved = None
    for name, row in zip(FRAMES, rows, strict=True):
        image = read(folder / name, row['sha256'])
        group = row['group']
        check_paint(image, group, scale, first is None)
        require(reference(image, group, scale) == row['reference'], SCALE)
        if first is None:
            first = image
        elif saved is None:
            compare(first, image, group, scale)
            saved = image
        else:
            for key, rect in group.items():
                area = box(rect, -6 if key == 'check' else 0)
                require(saved.crop(area).tobytes() == image.crop(area).tobytes(), SHIFT)


def arrived(image, group, pending, focus):
    area = box(group[focus], -6)
    marker = pigment(image.crop(area), FOCUS)
    cue = image.crop(box(group['cue']))
    words = pigment(cue.crop((6, 0, cue.width, cue.height)), INK if pending else SUCCESS)
    return marker.getbbox() is not None and words.histogram()[255] >= 20
