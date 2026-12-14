/* Included only by the standalone Linux qualification executable.
 * The external fixture controller supplies a non-authorizing reservation on
 * Confirm. Its independently captured creation evidence is required for Check.
 * Neither record is a proposed application storage format.
 */
#include <sys/xattr.h>

typedef struct {
  uintmax_t device, inode;
} FirstUseObject;

static FirstUseObject firstUseObject(int descriptor, mode_t kind) {
  struct stat observed;
  require(fstat(descriptor, &observed) == 0 && (observed.st_mode & S_IFMT) == kind
          && (observed.st_mode & 0777) == (kind == S_IFDIR ? 0700 : 0600)
          && observed.st_uid == geteuid() && (kind == S_IFDIR || observed.st_nlink == 1),
          "private original under current user");
  char pinned[64];
  snprintf(pinned, sizeof(pinned), "/proc/self/fd/%d", descriptor);
  const char *attributes[] = {"system.posix_acl_access", "system.posix_acl_default"};
  for (size_t i = 0; i < (kind == S_IFDIR ? 2 : 1); ++i) {
    require(getxattr(pinned, attributes[i], NULL, 0) < 0 && (errno == ENODATA || errno == ENOTSUP),
            "owner-private effective access for this fixture");
  }
  return (FirstUseObject){observed.st_dev, observed.st_ino};
}

static int matchingObject(FirstUseObject a, FirstUseObject b) {
  return a.device == b.device && a.inode == b.inode;
}

static FILE *openEvidence(const char *leaf) {
  int dir = open("control", O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
  firstUseObject(dir, S_IFDIR);
  int fd = openat(dir, leaf, O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
  firstUseObject(fd, S_IFREG);
  require(close(dir) == 0, "close control directory");
  FILE *stream = fdopen(fd, "r");
  require(stream != NULL, "read controlled original evidence");
  return stream;
}

static void bindFirstUseReservation(int parent, int cold, FirstUseObject *mainId, FirstUseObject *journalId) {
  FILE *stream = openEvidence("reservation");
  uintmax_t principal;
  FirstUseObject workspace;
  char request[33], applicant[33], intent[65], excess;
  int fields = fscanf(stream, "confirm-empty-pair %ju %ju %ju %32[0-9a-f] %32[0-9a-f] %64[0-9a-f] %c",
                      &principal, &workspace.device, &workspace.inode, request, applicant, intent, &excess);
  require(fields == 6 && strlen(request) == 32 && strlen(applicant) == 32 && strlen(intent) == 64
          && strcmp(request, applicant) && principal == geteuid()
          && matchingObject(workspace, firstUseObject(parent, S_IFDIR)), "exact synthetic Confirm reservation");
  require(fclose(stream) == 0, "close original reservation");
  if (cold) {
    stream = openEvidence("created-pair");
    char originalRequest[33], originalApplicant[33], originalIntent[65];
    fields = fscanf(stream, "prepared-empty-pair %32[0-9a-f] %32[0-9a-f] %64[0-9a-f] %ju %ju %ju %ju %c",
                    originalRequest, originalApplicant, originalIntent,
                    &mainId->device, &mainId->inode, &journalId->device, &journalId->inode, &excess);
    require(fields == 7 && !strcmp(originalRequest, request) && !strcmp(originalApplicant, applicant)
            && !strcmp(originalIntent, intent), "same controlled original creation and frozen intent");
    require(fclose(stream) == 0, "close independent creation observation");
  }
}

static int exclusivePrivateLeaf(int parent, const char *leaf) {
  int fd = openat(parent, leaf, O_CREAT | O_EXCL | O_RDWR | O_NOFOLLOW | O_CLOEXEC, 0600);
  require(fd >= 0, "exclusive new private leaf");
  firstUseObject(fd, S_IFREG);
  require(fsync(fd) == 0, "sync original empty leaf");
  return fd;
}

static void inspectEmptyParent(int parent) {
  const char *names[] = {"state.sqlite3", "state.sqlite3-journal", "state.sqlite3-wal", "state.sqlite3-shm"};
  struct stat st;
  for (size_t i = 0; i < sizeof(names) / sizeof(*names); ++i) {
    require(fstatat(parent, names[i], &st, AT_SYMLINK_NOFOLLOW) < 0 && errno == ENOENT,
            "fixture has no enrollment storage");
  }
}

static void verifyScopedFiles(FirstUseObject mainId, FirstUseObject journalId) {
  require(matchingObject(mainId, firstUseObject(mainWitness, S_IFREG))
          && matchingObject(journalId, firstUseObject(journalHandle, S_IFREG)),
          "original prepared database and journal");
}

static int compareFirstUse(const char *root) {
  int parent = open(root, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
  FirstUseObject originalParent = firstUseObject(parent, S_IFDIR);
  if (!strcmp(action, "first-use-review") || !strcmp(action, "first-use-check-empty")) {
    inspectEmptyParent(parent);
    puts(!strcmp(action, "first-use-review") ? "review-only" : "held-no-enrollment-proof");
    require(close(parent) == 0, "close original parent");
    return 0;
  }

  int cold = !strcmp(action, "first-use-cold-check");
  require(cold || !strcmp(action, "first-use-deliberate-confirm"), "allowed first-use action");
  FirstUseObject mainId = {0}, journalId = {0};
  bindFirstUseReservation(parent, cold, &mainId, &journalId);
  if (!cold) {
    inspectEmptyParent(parent);
    int main = exclusivePrivateLeaf(parent, "state.sqlite3");
    mainId = firstUseObject(main, S_IFREG);
    int journal = exclusivePrivateLeaf(parent, "state.sqlite3-journal");
    journalId = firstUseObject(journal, S_IFREG);
    require(!matchingObject(mainId, journalId) && fsync(parent) == 0, "persist exact distinct new leaves");
    /* Release the ordinary creation fds before SQLite obtains any POSIX locks. */
    require(close(journal) == 0 && close(main) == 0, "close original creation handles");
  }
  registerOriginals(root);
  require(matchingObject(originalParent, firstUseObject(rootHandle, S_IFDIR)), "same control parent");
  verifyScopedFiles(mainId, journalId);
  sqlite3 *db = NULL;
  int mode = cold ? SQLITE_OPEN_READONLY : SQLITE_OPEN_READWRITE;
  require(sqlite3_open_v2(databasePath, &db, mode | SQLITE_OPEN_NOFOLLOW, enrollmentVfs.zName)
          == SQLITE_OK, "existing-only original SQLite open");
  if (!cold) {
    expectValue(db, "PRAGMA journal_mode=PERSIST", "persist");
    checkedSql(db, "PRAGMA synchronous=FULL; BEGIN IMMEDIATE;"
                   "CREATE TABLE preparation_control(marker TEXT NOT NULL); COMMIT;");
  }
  checkedSql(db, "BEGIN");
  expectValue(db, "SELECT count(*) FROM preparation_control", "0");
  expectValue(db, "SELECT count(*) FROM sqlite_schema WHERE type='table'", "1");
  require(mainFile && ((unixFile *)mainFile)->eFileLock == SHARED_LOCK
          && isPrivateOriginal(mainWitness, ((unixFile *)mainFile)->h), "original SQLite shared read lock");
  verifyScopedFiles(mainId, journalId);
  checkedSql(db, "COMMIT");
  require(sqlite3_close(db) == SQLITE_OK, "close existing-only original connection");
  unsigned char header[28], zero[28] = {0};
  require(pread(journalHandle, header, sizeof(header), 0) == sizeof(header)
          && !memcmp(header, zero, sizeof(header)), "cold inactive persistent journal");
  if (!cold) require(fsync(parent) == 0, "directory durable before prepared result");
  require(sqlite3_vfs_unregister(&enrollmentVfs) == SQLITE_OK, "unregister controlled VFS");
  require(close(journalHandle) == 0 && close(mainWitness) == 0 && close(rootHandle) == 0
          && close(parent) == 0, "close all original handles");
  printf("prepared-objects %ju %ju %ju %ju\n", mainId.device, mainId.inode, journalId.device, journalId.inode);
  puts("existing-only-baseline rows=0 active-bindings=0 receipts=0");
  return 0;
}
