"""Admit only the reviewed comparison driver and the original stock helper set."""

from hashlib import sha256
import os
from pathlib import Path
import stat
import sys


SOURCE = '183706980c2b79bad66164c5aa89b375abf1a62d'
TREE = 'da74db8dea8a9e41ac75e1ef9af925905d960010'
HELPERS = {
    'installed_capture_records.py': '4243222b9fb09caae1570f83b24e3c101a95ae3fb827dce095e1168865762258',
    'installed_capture_window.py': '31df334266221edc1c3e91f3e62fa238296ec796b871f143f5e5ecef6e8fcdfe',
    'installed_desktop_window.py': 'c23bd11172bb1b12b5967d30224db930d817c212965068a1ed9f004614f6ea9b',
    'installed_first_fact.py': 'a3af99f34787adcdae256e3d1ec3986b872e5878e72cfd8e57a5aee6b1d93f42',
    'installed_form_reader.py': 'ab6216758cbaaa2b8217823983e02f7d56a5c7d77cf7d63c1168937f156728f5',
    'installed_inbox_check.py': '4d6767cd639b8ea3ff174cbf41b401b4253e2b1ac318e03e7ab07c70704ac590',
    'installed_inbox_receipts.py': '75c7642a5bc18b7bee49ac205145af5b1bd9b9b30346612a249e3bf79e244490',
    'installed_inbox_window.py': 'aecf55ff339c4e00faabef1db36fe8b04479f9c1ba758dc40354922fe7293bd2',
    'installed_packet_check.py': '78a71d784fb918b68c42ed9c3cdc4136e2eec36da56431a9479c562bbed94225',
    'installed_packet_question.py': 'b72edda43d4ea06b1e59dbfa4cd9737f3f51f8a6cca16741eddc26b6e2b2f569',
    'installed_packet_records.py': '6eadc49ad54cab24884128db25c59032512d8d194471f826bed0031a5b0e1124',
    'installed_webkit_bridge.py': 'd286e3c0c3dfacdd78ff4f41cecc9b1f3a85f12d991978fcd9dc6bc26f328179',
    'linux_installed.py': '4bea7cae3eaeef1762f958408b51a3691084d3435b3d600fa62040840930d504',
    'linux_package_smoke.py': '241ac7185bb7e5f61d07774e8cde2922b082b22a0d70d948c927c7b46a876724',
}
DRIVER = ('choice_inputs.py', 'choice_check.py', 'choice_receiver.py', 'choice_records.py', 'choice_listing.py',
          'choice_headings.py', 'choice_packet.py', 'choice_owners.py', 'choice_settings.py', 'choice_stages.py')
SOURCES = tuple(HELPERS) + DRIVER


def inventory(folder, *, staged):
    digest = sha256()
    for name in SOURCES:
        path = folder / name
        before = path.lstat()
        if (not stat.S_ISREG(before.st_mode) or before.st_nlink != 1 or not 0 < before.st_size <= 512 * 1024
                or (staged and (before.st_uid != 0 or stat.S_IMODE(before.st_mode) != 0o440))):
            raise ValueError('driver-verification')
        with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
            raw = stream.read(before.st_size + 1)
            if (not os.path.samestat(before, os.fstat(stream.fileno())) or not os.path.samestat(before, path.lstat())
                    or len(raw) != before.st_size):
                raise ValueError('driver-verification')
        value = sha256(raw).digest()
        if name in HELPERS and value.hex() != HELPERS[name]:
            raise ValueError('driver-verification')
        digest.update(name.encode('ascii') + b'\0' + value)
    return digest.hexdigest()


if __name__ == '__main__':
    if len(sys.argv) != 1 or len(SOURCES) != 24 or len(set(SOURCES)) != 24:
        sys.exit(2)
    print(inventory(Path(__file__).resolve().parent, staged=False), *SOURCES)
