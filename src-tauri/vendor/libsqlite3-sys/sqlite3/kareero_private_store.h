/* Included inside the pinned Unix VFS. Only explicitly registered named connections
 * call these helpers. The stock VFS retains its own open, pooling and lock behavior. */
#if defined(__linux__)
#define KAREERO_PRIVATE_WITNESS 0x4b500001
#define KAREERO_MAIL_LOCK 0x4b500002
#define KAREERO_MAIL_UNLOCK 0x4b500003
static int kareeroPrivateOpen(sqlite3_vfs*,const char*,sqlite3_file*,int,int*);
static int kareeroPrivateOpenAt(sqlite3_vfs*);
static int kareeroPrivateWitness(unixFile*);
static int kareeroPrivateMayWrite(unixFile*);
static int kareeroPrivateMayChangeContents(unixFile*);
static int kareeroMailLock(sqlite3_vfs*,int,int);
#define KAREERO_PRIVATE_VFS(v) ((v)->xOpen==kareeroPrivateOpen)
#define KAREERO_PRIVATE_CHECK(f) \
  do { if( KAREERO_PRIVATE_VFS((f)->pVfs) && \
           kareeroPrivateWitness(f)!=SQLITE_OK ) return SQLITE_IOERR; } while(0)
#define KAREERO_PRIVATE_WRITE(f) \
  do { if( KAREERO_PRIVATE_VFS((f)->pVfs) && !kareeroPrivateMayWrite(f) ) return SQLITE_READONLY; } while(0)
#define KAREERO_PRIVATE_CHANGE_CONTENTS(f) \
  do { if( KAREERO_PRIVATE_VFS((f)->pVfs) && !kareeroPrivateMayChangeContents(f) ) return SQLITE_READONLY; } while(0)
#else
#define KAREERO_PRIVATE_WRITE(f) ((void)0)
#define KAREERO_PRIVATE_CHANGE_CONTENTS(f) ((void)0)
#define KAREERO_PRIVATE_VFS(v) 0
#define KAREERO_PRIVATE_CHECK(f) ((void)0)
#endif
