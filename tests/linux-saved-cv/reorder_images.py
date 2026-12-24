"""Bind two read-only test images to their native draft writers."""

from pathlib import Path
import re
import stat

import observe


SCOPE = Path('/kareero-cv-scope')
IMAGES = re.compile(rb'earlier ([a-f0-9]{64})\ncurrent ([a-f0-9]{64})\n')


def installed_owner(info):
    return info.st_uid == info.st_gid == 0


def installed_file(path, mode):
    info = path.lstat()
    observe.require(stat.S_ISREG(info.st_mode) and installed_owner(info)
                    and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == mode, 'IMAGE')


def checked_images(primary_digest, primary_identity):
    """The observer can neither choose paths nor substitute the application."""
    try:
        index = SCOPE / 'writer-images'
        installed_file(index, 0o444)
        with index.open('rb') as stream:
            witness = IMAGES.fullmatch(stream.read(256))
        observe.require(witness is not None, 'IMAGE')
        result = {}
        identities = {primary_identity}
        digests = {primary_digest}
        for role, raw in zip(('earlier', 'current'), witness.groups(), strict=True):
            path = SCOPE / (role + '-writer')
            installed_file(path, 0o555)
            digest = raw.decode('ascii')
            identity = observe.installed_image(path, digest)
            observe.require(identity not in identities and digest not in digests, 'IMAGE')
            result[role] = (path, identity, digest)
            identities.add(identity)
            digests.add(digest)
        return result
    except OSError:
        raise observe.Refusal('IMAGE') from None
