"""Start only the reviewed Linux account checks, with no site or user import paths."""

import os
import sys


HELPERS = "/kareero-cv-scope/helpers"
INTERPRETER = "/usr/bin/python3"


def allowed_start(arguments, uid, gid, pid):
    if (uid, gid, pid) != (61001, 61001, 1) or len(arguments) != 8:
        return False
    role, user, group, digest, *namespaces = arguments
    return (role in ("native", "observe") and user == str(uid) and group == str(gid)
            and len(digest) == 64 and not set(digest).difference("0123456789abcdef")
            and len(set(namespaces)) == 4 and all(0 < len(value) <= 20 and value.isascii()
            and value.isdecimal() and not value.startswith("0") for value in namespaces))


def entry():
    flags = sys.flags
    if not (flags.isolated and flags.no_site and flags.dont_write_bytecode
            and __file__ == HELPERS + "/account_bootstrap.py" and sys.executable == INTERPRETER
            and allowed_start(sys.argv[1:], os.geteuid(), os.getegid(), os.getpid())):
        return 100
    for name in ("/kareero-cv-scope", HELPERS):
        info = os.lstat(name)
        if (info.st_uid, info.st_gid, info.st_mode) != (0, 0, 0o40755):
            return 100
    # The interpreter itself supplies all standard modules. Append only the
    # immutable helper directory staged and verified by the outer runner.
    sys.path.append(HELPERS)
    role = sys.argv.pop(1)
    if role == "native":
        try:
            import native_scope
        except Exception:
            return 101
        sys.argv[0] = native_scope.__file__
        try:
            return native_scope.main()
        except Exception:
            return 103
    try:
        import observe
    except Exception:
        return 102
    sys.argv[:] = [observe.__file__, "--executable", "/kareero-cv-scope/test-image",
                   "--home", "/kareero-cv-scope/home", "--gate", "/kareero-cv-scope/observation",
                   "--uid", sys.argv[1], "--gid", sys.argv[2], "--digest", sys.argv[3]]
    try:
        return observe.main()
    except Exception:
        return 104


if __name__ == "__main__":
    try:
        raise SystemExit(entry())
    except Exception:
        raise SystemExit(100) from None
