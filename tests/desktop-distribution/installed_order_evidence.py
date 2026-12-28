"""Carry closed synthetic client frames across private account retirement."""

import base64
import hashlib
import json
import os
import stat

from installed_desktop_package import bounded_bytes, private_object, read_json, require

REPORT = 'focus.json'
REPORT_LIMIT = 60 * 1024
FRAME_LIMIT = 2 * 1024 * 1024
TRANSFER_LIMIT = 20 * 1024 * 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encode(value):
    return json.dumps(value, allow_nan=False, sort_keys=True, separators=(',', ':')).encode('ascii')


def put(path, data):
    with path.open('xb') as stream:
        os.fchmod(stream.fileno(), 0o600)
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())


def get(path, limit):
    private_object(path, False)
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o600)
    return bounded_bytes(path, limit)


def bind(home, sampler, scale):
    from installed_order_focus import validate

    report = sampler.report
    validate(report, home / 'order-focus', scale)
    data = encode(report)
    require(0 < len(data) <= REPORT_LIMIT)
    put(home / REPORT, data)
    return digest(data)


def inspect(root, receipt):
    from installed_order_focus import FRAMES, validate

    data = get(root / REPORT, REPORT_LIMIT)
    require(digest(data) == receipt['focusSha256'])
    report = read_json(data)
    require(encode(report) == data)
    folder = root / 'order-focus'
    private_object(folder, True)
    require(folder.resolve(strict=True) == folder and {p.name for p in folder.iterdir()} == set(FRAMES))
    validate(report, folder, receipt['scale'])
    return report


def transfer(home, receipt):
    """Read only fixed filenames, as the private account, after its service stops."""
    bundle = {'receipt': receipt, 'report': None, 'images': {}}
    if receipt['outcome'] == 'PASS':
        from installed_order_focus import FRAMES

        bundle['report'] = inspect(home, receipt)
        for name in FRAMES:
            raw = get(home / 'order-focus' / name, FRAME_LIMIT)
            bundle['images'][name] = base64.b64encode(raw).decode('ascii')
    data = encode(bundle)
    require(len(data) <= TRANSFER_LIMIT)
    return data


def unpack(data, destination, checked):
    """Accept only a complete validated set from a retired account."""
    require(0 < len(data) <= TRANSFER_LIMIT)
    bundle = read_json(data)
    require(type(bundle) is dict and set(bundle) == {'receipt', 'report', 'images'} and encode(bundle) == data)
    receipt = checked(bundle['receipt'])
    require(receipt is not None)
    if receipt['outcome'] != 'PASS':
        require(bundle['report'] is None and bundle['images'] == {})
        return receipt
    from installed_order_focus import FRAMES

    require(type(bundle['images']) is dict and set(bundle['images']) == set(FRAMES))
    raw = encode(bundle['report'])
    require(len(raw) <= REPORT_LIMIT and receipt['focusSha256'] == digest(raw))
    destination.mkdir(mode=0o700)
    folder = destination / 'order-focus'
    folder.mkdir(mode=0o700)
    put(destination / REPORT, raw)
    for name in FRAMES:
        body = base64.b64decode(bundle['images'][name], validate=True)
        require(0 < len(body) <= FRAME_LIMIT and base64.b64encode(body).decode('ascii') == bundle['images'][name])
        put(folder / name, body)
    inspect(destination, receipt)
    put(destination / 'receipt.json', encode(receipt))
    return receipt
