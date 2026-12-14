/*
 * Linux-only qualification fixture for a pre-existing, privately owned database
 * and rollback journal. Build it in the translation unit of the tested bundled
 * SQLite source so its observations refer to the real Unix handles and locks.
 * This executable has no registration in the application.
 */
#define _GNU_SOURCE 1
#include "sqlite3.c"

#include <inttypes.h>
#include <limits.h>

#if SQLITE_VERSION_NUMBER != 3054001 || !defined(__linux__)
#error "Review this Linux qualification fixture against the selected bundled SQLite version"
#endif

static sqlite3_vfs enrollmentVfs;
static sqlite3_vfs *unixVfs;
static sqlite3_io_methods journalMethods;
static sqlite3_file *mainFile;
static int rootHandle = -1;
static int mainWitness = -1;
static int journalHandle = -1;
static char databasePath[PATH_MAX];
static char journalPath[PATH_MAX];
static char walPath[PATH_MAX];
static char shmPath[PATH_MAX];
static const char *action;
static int expectingCommit;
static int invalidatedHeader;
static int syncedHeader;
static int heldHotJournal;

static void require(int predicate, const char *condition) {
  if (!predicate) {
    fprintf(stderr, "%s: %s\n", action, condition);
    exit(1);
  }
}

static void checkedSql(sqlite3 *db, const char *statement) {
  char *error = NULL;
  int rc = sqlite3_exec(db, statement, NULL, NULL, &error);
  if (rc != SQLITE_OK) {
    fprintf(stderr, "%s: %s: %s (%d)\n", action, statement, error, rc);
    exit(1);
  }
}

static void expectValue(sqlite3 *db, const char *sql, const char *expected) {
  sqlite3_stmt *statement = NULL;
  require(sqlite3_prepare_v2(db, sql, -1, &statement, NULL) == SQLITE_OK, sql);
  require(sqlite3_step(statement) == SQLITE_ROW, "first row");
  const unsigned char *text = sqlite3_column_text(statement, 0);
  require(text && strcmp((const char *)text, expected) == 0, expected);
  require(sqlite3_step(statement) == SQLITE_DONE, "exactly one row");
  require(sqlite3_finalize(statement) == SQLITE_OK, "finish read");
}

static int isPrivateOriginal(int original, int actual) {
  struct stat expected, observed;
  return fstat(original, &expected) == 0 && fstat(actual, &observed) == 0
      && S_ISREG(observed.st_mode) && observed.st_nlink == 1
      && observed.st_uid == geteuid() && !(observed.st_mode & 0077)
      && expected.st_dev == observed.st_dev && expected.st_ino == observed.st_ino;
}

static void recordFinalization(const char *event, sqlite3_file *journal) {
  unixFile *file = (unixFile *)journal;
  struct stat info;
  require(mainFile && ((unixFile *)mainFile)->eFileLock == EXCLUSIVE_LOCK,
          "original main still has the exclusive write lock");
  require(isPrivateOriginal(mainWitness, ((unixFile *)mainFile)->h), "original locked main");
  require(isPrivateOriginal(journalHandle, file->h) && fstat(file->h, &info) == 0,
          "original journal at finalization");
  printf("%s journal=%ju:%ju lock=exclusive\n", event, (uintmax_t)info.st_dev,
         (uintmax_t)info.st_ino);
  fflush(stdout);
}

static int observeJournalWrite(sqlite3_file *file, const void *bytes, int length, sqlite3_int64 offset) {
  static const unsigned char zeroHeader[28];
  if (!isPrivateOriginal(journalHandle, ((unixFile *)file)->h)) return SQLITE_IOERR_WRITE;
  if (!expectingCommit || offset != 0 || length != sizeof(zeroHeader)
      || memcmp(bytes, zeroHeader, sizeof(zeroHeader)) != 0) {
    return unixWrite(file, bytes, length, offset);
  }
  unsigned char header[sizeof(aJournalMagic)];
  require(pread(journalHandle, header, sizeof(header), 0) == sizeof(header)
          && memcmp(header, aJournalMagic, sizeof(header)) == 0, "active original rollback header");
  recordFinalization("before-header-invalidation", file);
  if (strcmp(action, "interrupt-before-header-write") == 0) _exit(42);
  int rc = unixWrite(file, bytes, length, offset);
  if (rc == SQLITE_OK) {
    invalidatedHeader++;
    recordFinalization("after-header-invalidation", file);
  }
  return rc;
}

static int observeJournalSync(sqlite3_file *file, int flags) {
  if (!isPrivateOriginal(journalHandle, ((unixFile *)file)->h)) return SQLITE_IOERR_FSYNC;
  int rc = unixSync(file, flags);
  if (rc == SQLITE_OK && expectingCommit && invalidatedHeader) {
    unsigned char header[28];
    static const unsigned char expected[28];
    require((flags & SQLITE_SYNC_DATAONLY) && pread(journalHandle, header, sizeof(header), 0) == sizeof(header)
            && memcmp(header, expected, sizeof(expected)) == 0, "synced original invalidated header");
    syncedHeader++;
    recordFinalization("after-header-sync", file);
    if (strcmp(action, "interrupt-after-header-sync") == 0) _exit(43);
  }
  return rc;
}

static int openOriginal(sqlite3_vfs *vfs, const char *path, sqlite3_file *file, int flags, int *outFlags) {
  (void)vfs;
  if (!path || (flags & SQLITE_OPEN_DELETEONCLOSE)) return SQLITE_CANTOPEN;
  if ((flags & SQLITE_OPEN_MAIN_DB) && strcmp(path, databasePath) == 0
      && !(flags & (SQLITE_OPEN_CREATE | SQLITE_OPEN_EXCLUSIVE))) {
    int rc = unixVfs->xOpen(unixVfs, path, file, flags, outFlags);
    if (rc != SQLITE_OK) return rc;
    if (!isPrivateOriginal(mainWitness, ((unixFile *)file)->h)) {
      file->pMethods->xClose(file);
      return SQLITE_CANTOPEN;
    }
    mainFile = file;
    return SQLITE_OK;
  }
  if (!(flags & SQLITE_OPEN_MAIN_JOURNAL) || strcmp(path, journalPath) != 0) return SQLITE_CANTOPEN;
  /* Hand the engine a duplicate of the original journal description. No name
   * lookup, creation or deletion supplies the journal to this transaction. */
  int descriptor = fcntl(journalHandle, F_DUPFD_CLOEXEC, 3);
  if (descriptor < 0) return SQLITE_CANTOPEN;
  if (!isPrivateOriginal(journalHandle, descriptor)) {
    close(descriptor);
    return SQLITE_CANTOPEN;
  }
  memset(file, 0, sizeof(unixFile));
  int controls = UNIXFILE_NOLOCK | ((flags & SQLITE_OPEN_READONLY) ? UNIXFILE_RDONLY : 0);
  int rc = fillInUnixFile(unixVfs, descriptor, file, path, controls);
  if (rc != SQLITE_OK) return rc;
  journalMethods = *file->pMethods;
  journalMethods.xWrite = observeJournalWrite;
  journalMethods.xSync = observeJournalSync;
  file->pMethods = &journalMethods;
  if (outFlags) *outFlags = flags & ~SQLITE_OPEN_CREATE;
  return SQLITE_OK;
}

static int observedAccess(sqlite3_vfs *vfs, const char *path, int flags, int *exists) {
  (void)vfs;
  if (strcmp(path, journalPath) == 0) {
    unsigned char first = 0;
    ssize_t count = pread(journalHandle, &first, 1, 0);
    if (count < 0) return SQLITE_IOERR_ACCESS;
    if (first != 0) {
      heldHotJournal = 1;
      return SQLITE_IOERR_ACCESS;
    }
    /* The Unix VFS reports an existing zero-length journal as absent for its
     * hot-journal probe. The physical original stays pinned for any later open. */
    *exists = count > 0;
    return SQLITE_OK;
  }
  if (strcmp(path, databasePath) != 0 && strcmp(path, walPath) != 0
      && strcmp(path, shmPath) != 0) return SQLITE_IOERR_ACCESS;
  int rc = unixVfs->xAccess(unixVfs, path, flags, exists);
  if (rc == SQLITE_OK && strcmp(path, databasePath) != 0 && *exists) return SQLITE_IOERR_ACCESS;
  return rc;
}

static int denyDelete(sqlite3_vfs *vfs, const char *path, int syncDirectory) {
  (void)vfs; (void)path; (void)syncDirectory;
  return SQLITE_IOERR_DELETE;
}

static void registerOriginals(const char *root) {
  struct stat metadata;
  rootHandle = open(root, O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
  require(rootHandle >= 0 && fstat(rootHandle, &metadata) == 0
          && metadata.st_uid == geteuid() && !(metadata.st_mode & 0077), "private fixture directory");
  mainWitness = openat(rootHandle, "state.sqlite3", O_PATH | O_NOFOLLOW | O_CLOEXEC);
  int reading = strncmp(action, "cold-", 5) == 0 || strcmp(action, "first-use-cold-check") == 0;
  int accessMode = reading ? O_RDONLY : O_RDWR;
  journalHandle = openat(rootHandle, "state.sqlite3-journal", accessMode | O_NOFOLLOW | O_CLOEXEC);
  require(isPrivateOriginal(mainWitness, mainWitness), "pre-existing original database");
  require(isPrivateOriginal(journalHandle, journalHandle), "pre-existing original journal");
  require(!isPrivateOriginal(mainWitness, journalHandle), "distinct journal");
  unixVfs = sqlite3_vfs_find("unix");
  require(unixVfs && unixVfs->xOpen == unixOpen, "bundled Unix VFS");
  enrollmentVfs = *unixVfs;
  enrollmentVfs.zName = "enrollment-transaction-fixture";
  enrollmentVfs.pNext = NULL;
  enrollmentVfs.xOpen = openOriginal;
  enrollmentVfs.xAccess = observedAccess;
  enrollmentVfs.xDelete = denyDelete;
  require(sqlite3_vfs_register(&enrollmentVfs, 0) == SQLITE_OK, "register scoped fixture");
}

static void makePath(char *destination, size_t bytes, const char *root, const char *leaf) {
  int count = snprintf(destination, bytes, "%s/%s", root, leaf);
  require(count > 0 && (size_t)count < bytes, "fixture path");
}

#include "first_use_preparation.h"

int main(int argc, char **argv) {
  if (argc != 3 || argv[2][0] != '/' || geteuid() == 0) return 2;
  action = argv[1];
  umask(0077);
  const char *root = argv[2];
  makePath(databasePath, sizeof(databasePath), root, "state.sqlite3");
  makePath(journalPath, sizeof(journalPath), root, "state.sqlite3-journal");
  makePath(walPath, sizeof(walPath), root, "state.sqlite3-wal");
  makePath(shmPath, sizeof(shmPath), root, "state.sqlite3-shm");
  if (strncmp(action, "first-use-", 10) == 0) return compareFirstUse(root);
  sqlite3 *db = NULL;
  const char *readValue = "SELECT value FROM transaction_control WHERE id=1";
  if (strcmp(action, "seed") == 0) {
    require(access(databasePath, F_OK) == -1 && errno == ENOENT, "new private seed");
    require(sqlite3_open_v2(databasePath, &db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE,
                            "unix") == SQLITE_OK, "seed connection");
    expectValue(db, "PRAGMA journal_mode=PERSIST", "persist");
    checkedSql(db, "PRAGMA synchronous=FULL; BEGIN; CREATE TABLE transaction_control("
                   "id INTEGER PRIMARY KEY, value TEXT NOT NULL);"
                   "INSERT INTO transaction_control VALUES(1,'prior'); COMMIT;");
    expectValue(db, readValue, "prior");
  } else if (strcmp(action, "recover-separate-copy") == 0) {
    require(sqlite3_open_v2(databasePath, &db, SQLITE_OPEN_READWRITE, "unix") == SQLITE_OK,
            "open separate offline recovery copy");
    expectValue(db, readValue, "prior");
  } else {
    registerOriginals(root);
    int reading = strncmp(action, "cold-", 5) == 0;
    int flags = reading ? SQLITE_OPEN_READONLY : SQLITE_OPEN_READWRITE;
    require(sqlite3_open_v2(databasePath, &db, flags | SQLITE_OPEN_NOFOLLOW,
                            enrollmentVfs.zName) == SQLITE_OK, "open scoped original");
    if (strcmp(action, "cold-held") == 0) {
      char *error = NULL;
      int rc = sqlite3_exec(db, readValue, NULL, NULL, &error);
      sqlite3_free(error);
      require((rc & 0xff) == SQLITE_IOERR && heldHotJournal, "cold hold on hot original");
      puts("cold-original-held");
    } else if (reading) {
      require(strcmp(action, "cold-current") == 0, "recognized cold read");
      expectValue(db, readValue, "current");
      puts("cold-row=current");
    } else {
      require(strcmp(action, "commit") == 0 || strcmp(action, "interrupt-before-header-write") == 0
              || strcmp(action, "interrupt-after-header-sync") == 0, "recognized transaction");
      expectValue(db, "PRAGMA journal_mode=PERSIST", "persist");
      checkedSql(db, "PRAGMA synchronous=FULL; PRAGMA journal_size_limit=-1; PRAGMA temp_store=MEMORY;");
      expectValue(db, readValue, "prior");
      checkedSql(db, "BEGIN IMMEDIATE; UPDATE transaction_control SET value='current' WHERE id=1;");
      expectingCommit = 1;
      checkedSql(db, "COMMIT");
      expectingCommit = 0;
      require(invalidatedHeader == 1 && syncedHeader == 1, "one original header finish and sync");
      expectValue(db, readValue, "current");
    }
  }
  require(sqlite3_close(db) == SQLITE_OK, "close original connection");
  if (journalHandle >= 0) {
    require(sqlite3_vfs_unregister(&enrollmentVfs) == SQLITE_OK, "unregister fixture");
    close(journalHandle);
    close(mainWitness);
    close(rootHandle);
  }
  printf("complete %s\n", action);
  return 0;
}
