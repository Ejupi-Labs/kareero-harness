/* This adapter is compiled in the same translation unit as the bundled Unix VFS.
 * It never obtains another read-capable fd for a database and never closes SQLite's
 * fd. The normal Unix close path owns its deferred-close list and all POSIX locks. */
#include <sys/inotify.h>
#include <sys/vfs.h>
#include <sys/xattr.h>
#include <linux/magic.h>

#if SQLITE_VERSION_NUMBER != 3054001
#error "Review the scoped Unix adapter before changing the pinned SQLite engine"
#endif

typedef struct KareeroPrivateStore {
  sqlite3_vfs vfs; /* first member of our own VFS object */
  char *rootPath;
  char *directory;
  char *leaf;
  char *fullPath;
  char *name;
  int rootFd, dirFd, changes, rootWatch, dirWatch;
  int opened, disputed, mailPolicy, leafMetaFd, mailLockFd;
  struct stat expected, originalJournal;
  int journalFd, pagerJournalFd, writable, contentWritesAdmitted, crossedCommit, durable;
  unixFile *mainFile, *journalFile;
  int (*current)(void*,int);
  void *custody;
} KareeroPrivateStore;

static int kareeroSafeName(const char *s){
  return s && s[0] && strlen(s)<=255 && strcmp(s,".") && strcmp(s,"..") && !strchr(s,'/');
}

static int kareeroSame(const struct stat *a,const struct stat *b){
  return a->st_dev==b->st_dev && a->st_ino==b->st_ino;
}

static int kareeroPrivate(const struct stat *s, int directory, int exact){
  return s->st_uid==geteuid() && !(s->st_mode & (exact ? 0077 : 0022))
      && (directory ? S_ISDIR(s->st_mode) : (S_ISREG(s->st_mode) && s->st_nlink==1));
}

/* Linux POSIX effective access is proved only on mounts that support reporting
 * both access and default ACLs. This descriptor path never opens the database. */
static int kareeroNoExtendedAcl(int fd,int directory){
  struct statfs filesystem;
  if(fstatfs(fd,&filesystem)!=0) return 0;
  switch((unsigned long)filesystem.f_type){
    case BTRFS_SUPER_MAGIC:
    case EXT4_SUPER_MAGIC:
    case F2FS_SUPER_MAGIC:
    case TMPFS_MAGIC:
    case XFS_SUPER_MAGIC:
      break;
    default:
      return 0;
  }
  char path[64];
  sqlite3_snprintf(sizeof(path),path,"/proc/self/fd/%d",fd);
  return getxattr(path,"system.posix_acl_access",0,0)<0 && errno==ENODATA &&
         (!directory || (getxattr(path,"system.posix_acl_default",0,0)<0 && errno==ENODATA));
}

static int kareeroSidecarsMatch(KareeroPrivateStore *p){
  static const char *suffix[]={"-journal","-wal","-shm"};
  char name[272]; struct stat s;
  for(unsigned i=0;i<sizeof(suffix)/sizeof(suffix[0]);i++){
    sqlite3_snprintf(sizeof(name),name,"%s%s",p->leaf,suffix[i]);
    if(i==0 && p->journalFd>=0){
      if(fstatat(p->dirFd,name,&s,AT_SYMLINK_NOFOLLOW)!=0 || !kareeroPrivate(&s,0,1)
         || !kareeroSame(&s,&p->originalJournal)) return 0;
    }else if(fstatat(p->dirFd,name,&s,AT_SYMLINK_NOFOLLOW)==0 || errno!=ENOENT) return 0;
  }
  return 1;
}

static int kareeroObservedName(KareeroPrivateStore *p,const struct inotify_event *e){
  if(e->mask & (IN_Q_OVERFLOW|IN_IGNORED|IN_UNMOUNT|IN_DELETE_SELF|IN_MOVE_SELF)) return 0;
  if(e->len==0) return 0;
  if(p->directory && e->wd==p->rootWatch) return strcmp(e->name,p->directory)!=0;
  if(e->wd!=p->dirWatch) return 0;
  size_t n=strlen(p->leaf);
  if(strncmp(e->name,p->leaf,n)) return 1;
  const char *tail=e->name+n;
  return *tail && strcmp(tail,"-journal") && strcmp(tail,"-wal") && strcmp(tail,"-shm");
}

static int kareeroChangesClear(KareeroPrivateStore *p){
  union { struct inotify_event align; char bytes[4096]; } buffer;
  for(int batches=0;batches<16;batches++){
    ssize_t n=read(p->changes,buffer.bytes,sizeof(buffer.bytes));
    if(n<0 && errno==EINTR) continue;
    if(n<0 && (errno==EAGAIN || errno==EWOULDBLOCK)) return 1;
    if(n<=0) return 0;
    for(size_t off=0;off<(size_t)n;){
      const struct inotify_event *e=(const struct inotify_event*)(buffer.bytes+off);
      if(!kareeroObservedName(p,e)) return 0;
      off+=sizeof(*e)+e->len;
    }
  }
  return 0;
}

static int kareeroPairInactive(KareeroPrivateStore*,int);

static int kareeroDirectoryCurrent(KareeroPrivateStore *p){
  struct stat root,rootEntry,dir,dirEntry;
  if(fstat(p->dirFd,&dir)!=0) return 0;
  if(!p->directory){
    /* The compatibility caller already holds and locks this exact profile.
     * It needs no separate parent permission or mailbox/catalogue authority. */
    return lstat(p->rootPath,&dirEntry)==0 && kareeroPrivate(&dir,1,0)
        && kareeroSame(&dir,&dirEntry);
  }
  return fstat(p->rootFd,&root)==0 && lstat(p->rootPath,&rootEntry)==0
      && kareeroPrivate(&root,1,0) && kareeroSame(&root,&rootEntry)
      && fstatat(p->rootFd,p->directory,&dirEntry,AT_SYMLINK_NOFOLLOW)==0
      && kareeroPrivate(&dir,1,!p->mailPolicy) && kareeroSame(&dir,&dirEntry);
}

static int kareeroGuard(KareeroPrivateStore *p){
  struct stat leaf;
  if(!p->disputed && (!p->current || p->current(p->custody,0)) && kareeroChangesClear(p)
     && kareeroDirectoryCurrent(p)
     && fstatat(p->dirFd,p->leaf,&leaf,AT_SYMLINK_NOFOLLOW)==0
     && kareeroPrivate(&leaf,0,!p->mailPolicy) && kareeroSame(&leaf,&p->expected)
     && (!p->mailPolicy || kareeroNoExtendedAcl(p->leafMetaFd,0))
     && kareeroSidecarsMatch(p)
     && (p->journalFd<0 || p->writable || kareeroPairInactive(p,0))) return SQLITE_OK;
  p->disputed=1;
  return SQLITE_IOERR;
}

static int kareeroPrivateCheckFd(KareeroPrivateStore *p,int fd,const struct stat *original){
  struct stat actual;
  if(kareeroGuard(p)==SQLITE_OK && fstat(fd,&actual)==0 &&
     kareeroSame(&actual,original) && kareeroPrivate(&actual,0,!p->mailPolicy)) return SQLITE_OK;
  p->disputed=1;
  return SQLITE_IOERR;
}

static int kareeroPrivateWitness(unixFile *file){
  KareeroPrivateStore *p=(KareeroPrivateStore*)file->pVfs;
  const struct stat *original=file==p->journalFile ? &p->originalJournal : &p->expected;
  return kareeroPrivateCheckFd(p,file->h,original);
}

static int kareeroPrivateMainWitness(sqlite3_vfs *vfs,int fd){
  KareeroPrivateStore *p=(KareeroPrivateStore*)vfs;
  return kareeroPrivateCheckFd(p,fd,&p->expected);
}

static int kareeroPreparedWriterVfs(sqlite3_vfs *vfs){
  return KAREERO_PRIVATE_VFS(vfs) && ((KareeroPrivateStore*)vfs)->writable;
}

static int kareeroPrivateMayWrite(unixFile *file){
  KareeroPrivateStore *p=(KareeroPrivateStore*)file->pVfs;
  return p->writable && p->mainFile && p->mainFile->eFileLock==EXCLUSIVE_LOCK
      && (file==p->mainFile || file==p->journalFile)
      && kareeroPrivateWitness(p->mainFile)==SQLITE_OK && kareeroPrivateWitness(file)==SQLITE_OK;
}

static int kareeroPrivateMayChangeContents(unixFile *file){
  KareeroPrivateStore *p=(KareeroPrivateStore*)file->pVfs;
  if(!kareeroPrivateMayWrite(file)) return 0;
  if(p->contentWritesAdmitted) return 1;
  if(p->journalFile && kareeroPrivateWitness(p->journalFile)==SQLITE_OK
     && p->current(p->custody,5)){
    p->contentWritesAdmitted=1;
    return 1;
  }
  p->disputed=1;
  return 0;
}

#include "kareero_prepared_pair.inc"

static int kareeroPrivateOpenAt(sqlite3_vfs *vfs){
  KareeroPrivateStore *p=(KareeroPrivateStore*)vfs;
  if(kareeroGuard(p)!=SQLITE_OK){errno=EACCES;return -1;}
  for(int fd=0;fd<3;fd++){if(fcntl(fd,F_GETFD)<0){errno=EACCES;return -1;}}
  return openat(p->dirFd,p->leaf,(p->writable ? O_RDWR : O_RDONLY)|O_NOFOLLOW|O_CLOEXEC|O_NONBLOCK);
}

static int kareeroPrivateOpen(sqlite3_vfs *vfs,const char *path,sqlite3_file *file,int flags,int *outFlags){
  KareeroPrivateStore *p=(KareeroPrivateStore*)vfs;
  file->pMethods=0;
  if(flags & SQLITE_OPEN_MAIN_JOURNAL){
    if(!p->writable) return SQLITE_CANTOPEN;
    return kareeroOpenPreparedJournal(p,path,file,flags,outFlags);
  }
  const int access=p->writable ? SQLITE_OPEN_READWRITE : SQLITE_OPEN_READONLY;
  const int allowed=access|SQLITE_OPEN_MAIN_DB|SQLITE_OPEN_NOFOLLOW;
  if(!path || strcmp(path,p->fullPath) || p->opened || (flags & ~allowed)
     || (flags & (access|SQLITE_OPEN_MAIN_DB))!=(access|SQLITE_OPEN_MAIN_DB)
     || kareeroGuard(p)!=SQLITE_OK) return SQLITE_CANTOPEN;
  p->opened=1;
  /* This real unixOpen still owns inode admission, reusable fds and close. A
   * newly opened main uses openat on our held directory; creation and unanchored fallback are disabled. */
  int rc=unixOpen(vfs,path,file,flags,outFlags);
  if(rc==SQLITE_OK) p->mainFile=(unixFile*)file;
  if(rc==SQLITE_OK && (file->pMethods->xFileControl(file,KAREERO_PRIVATE_WITNESS,p)!=SQLITE_OK
                       || (p->journalFd>=0 && !kareeroPairMainFormat(p,(unixFile*)file)))){
    file->pMethods->xClose(file);
    file->pMethods=0;
    rc=SQLITE_CANTOPEN;
  }
  return rc;
}

static int kareeroPrivatePath(sqlite3_vfs *vfs,const char *path,int n,char *out){
  KareeroPrivateStore *p=(KareeroPrivateStore*)vfs;
  if(!path || strcmp(path,p->fullPath) || strlen(path)>=(size_t)n || kareeroGuard(p)!=SQLITE_OK)
    return SQLITE_CANTOPEN;
  memcpy(out,path,strlen(path)+1);
  return SQLITE_OK;
}

static int kareeroPrivateAccess(sqlite3_vfs *vfs,const char *path,int mode,int *exists){
  KareeroPrivateStore *p=(KareeroPrivateStore*)vfs; *exists=0;
  if(!path || kareeroGuard(p)!=SQLITE_OK) return SQLITE_IOERR_ACCESS;
  const size_t n=strlen(p->fullPath);
  if(strncmp(path,p->fullPath,n)) return SQLITE_IOERR_ACCESS;
  const char *tail=path+n;
  if(!*tail){*exists=p->writable || mode!=SQLITE_ACCESS_READWRITE;return SQLITE_OK;}
  if(p->journalFd>=0 && !strcmp(tail,"-journal")){
    /* An inactive original needs no recovery. Any other header is held;
     * this VFS cannot play it back or delete it on a cold open. */
    return kareeroPairInactive(p,1) ? SQLITE_OK : SQLITE_IOERR_ACCESS;
  }
  if(!strcmp(tail,"-journal") || !strcmp(tail,"-wal") || !strcmp(tail,"-shm")) return SQLITE_OK;
  return SQLITE_IOERR_ACCESS;
}

static int kareeroPrivateDelete(sqlite3_vfs *vfs,const char *path,int syncDir){
  (void)vfs;(void)path;(void)syncDir;
  return SQLITE_READONLY;
}

static void kareeroPrivateFree(KareeroPrivateStore *p){
  if(!p) return;
  if(p->pagerJournalFd>=0) close(p->pagerJournalFd);
  if(p->journalFd>=0) close(p->journalFd);
  if(p->changes>=0) close(p->changes);
  if(p->leafMetaFd>=0) close(p->leafMetaFd);
  if(p->dirFd>=0) close(p->dirFd);
  if(p->rootFd>=0) close(p->rootFd);
  sqlite3_free(p->name);sqlite3_free(p->rootPath);sqlite3_free(p->directory);
  sqlite3_free(p->leaf);sqlite3_free(p->fullPath);sqlite3_free(p);
}

static int kareeroRegisterStore(const char *root,const char *dir,const char *leaf,
                                const char *vfsName,int originalRoot,int originalDir,
                                int originalLeaf,int mailPolicy,int journal,int writable,
                                int (*current)(void*,int),void *custody,KareeroPrivateStore **out){
  *out=0;
  sqlite3_vfs *base=sqlite3_vfs_find("unix");
  if(!base || base->xOpen!=unixOpen || base->pAppData!=(void*)&posixIoFinder || !root || root[0]!='/' ||
     (dir && !kareeroSafeName(dir)) || (!dir && (mailPolicy || journal>=0)) ||
     (mailPolicy && journal>=0) || !kareeroSafeName(leaf) ||
     !vfsName || strncmp(vfsName,"kareero-private-",16) || strlen(vfsName)>90 || geteuid()==0)
    return SQLITE_CANTOPEN;
  KareeroPrivateStore *p=sqlite3_malloc64(sizeof(*p));
  if(!p) return SQLITE_NOMEM;
  memset(p,0,sizeof(*p));p->rootFd=p->dirFd=p->changes=p->journalFd=p->pagerJournalFd=-1;
  p->leafMetaFd=p->mailLockFd=-1;
  p->mailPolicy=mailPolicy;
  p->rootPath=sqlite3_mprintf("%s",root);
  p->directory=dir ? sqlite3_mprintf("%s",dir) : 0;
  p->leaf=sqlite3_mprintf("%s",leaf);p->name=sqlite3_mprintf("%s",vfsName);
  p->fullPath=dir ? sqlite3_mprintf("%s/%s/%s",root,dir,leaf) : sqlite3_mprintf("%s/%s",root,leaf);
  if(!p->rootPath || (dir && !p->directory) || !p->leaf || !p->name || !p->fullPath){kareeroPrivateFree(p);return SQLITE_NOMEM;}
  /* Only metadata handles may witness the main file. Closing a second ordinary
   * readable database fd here could drop process-wide POSIX locks. */
  int leafFlags=fcntl(originalLeaf,F_GETFL);
  if(leafFlags<0 || !(leafFlags & O_PATH) || fstat(originalLeaf,&p->expected)!=0 ||
     !kareeroPrivate(&p->expected,0,!mailPolicy)) goto unavailable;
  if(mailPolicy){
    p->leafMetaFd=fcntl(originalLeaf,F_DUPFD_CLOEXEC,3);
    if(p->leafMetaFd<0) goto unavailable;
  }
  if(journal>=0){
    int flags=fcntl(journal,F_GETFL);
    if(!current || flags<0 || (flags & (O_PATH|O_APPEND|O_DIRECT|O_NONBLOCK))
       || (flags & O_ACCMODE)!=(writable ? O_RDWR : O_RDONLY)
       || fstat(journal,&p->originalJournal)!=0 || !kareeroPrivate(&p->originalJournal,0,1)
       || kareeroSame(&p->originalJournal,&p->expected)) goto unavailable;
    p->journalFd=fcntl(journal,F_DUPFD_CLOEXEC,3);
    if(p->journalFd<0) goto unavailable;
    if(writable){
      /* Reserve the exact descriptor that the pager will adopt, before its
       * first main read. The existing journal cannot be opened by pathname. */
      p->pagerJournalFd=fcntl(journal,F_DUPFD_CLOEXEC,3);
      if(p->pagerJournalFd<0) goto unavailable;
    }
    p->writable=writable;p->current=current;p->custody=custody;
    if(!kareeroPairInactive(p,writable)) goto unavailable;
  }
  if(dir){
    p->rootFd=fcntl(originalRoot,F_DUPFD_CLOEXEC,3);
    if(p->rootFd<0) goto unavailable;
  }
  p->dirFd=fcntl(originalDir,F_DUPFD_CLOEXEC,3);
  if(p->dirFd<0) goto unavailable;
  p->changes=inotify_init1(IN_NONBLOCK|IN_CLOEXEC);
  if(p->changes<0) goto unavailable;
  char fdPath[64];
  const uint32_t events=IN_ATTRIB|IN_MOVE_SELF|IN_DELETE_SELF|IN_MOVED_FROM|IN_MOVED_TO|IN_CREATE|IN_DELETE;
  if(dir){
    sqlite3_snprintf(sizeof(fdPath),fdPath,"/proc/self/fd/%d",p->rootFd);
    p->rootWatch=inotify_add_watch(p->changes,fdPath,events);
    if(p->rootWatch<0) goto unavailable;
  }
  sqlite3_snprintf(sizeof(fdPath),fdPath,"/proc/self/fd/%d",p->dirFd);
  p->dirWatch=inotify_add_watch(p->changes,fdPath,events);
  if(p->dirWatch<0 || (dir && p->rootWatch==p->dirWatch) ||
     kareeroGuard(p)!=SQLITE_OK) goto unavailable;
  p->vfs=*base;p->vfs.zName=p->name;p->vfs.pNext=0;
  p->vfs.xOpen=kareeroPrivateOpen;p->vfs.xFullPathname=kareeroPrivatePath;
  p->vfs.xAccess=kareeroPrivateAccess;p->vfs.xDelete=kareeroPrivateDelete;
  /* In particular, this VFS cannot alter the Unix VFS's process-wide syscall table. */
  p->vfs.iVersion=2;
  p->vfs.xSetSystemCall=0;p->vfs.xGetSystemCall=0;p->vfs.xNextSystemCall=0;
  if(sqlite3_vfs_find(vfsName)!=0 || sqlite3_vfs_register(&p->vfs,0)!=SQLITE_OK) goto unavailable;
  *out=p;return SQLITE_OK;
unavailable:
  kareeroPrivateFree(p);return SQLITE_CANTOPEN;
}

SQLITE_API int kareero_sqlite_private_register(const char *root,const char *dir,const char *leaf,
                                              const char *name,int rootFd,int dirFd,int leafFd,
                                              KareeroPrivateStore **out){
  if(!dir){ *out=0; return SQLITE_CANTOPEN; }
  return kareeroRegisterStore(root,dir,leaf,name,rootFd,dirFd,leafFd,0,-1,0,0,0,out);
}

SQLITE_API int kareero_sqlite_history_reader_register(const char *profile,const char *vfsName,
                                                      int originalProfile,int originalMain,
                                                      KareeroPrivateStore **out){
  return kareeroRegisterStore(profile,0,"goal-agent.sqlite3",vfsName,-1,originalProfile,originalMain,
                              0,-1,0,0,0,out);
}

SQLITE_API int kareero_sqlite_history_reader_finished(KareeroPrivateStore *p){
  if(!p || p->directory || !p->opened) return SQLITE_IOERR;
  return kareeroGuard(p);
}

SQLITE_API int kareero_sqlite_pair_register(const char *root,const char *dir,const char *leaf,
                                           const char *name,int rootFd,int dirFd,int leafFd,
                                           int journal,int writable,int (*current)(void*,int),
                                           void *custody,KareeroPrivateStore **out){
#ifdef SQLITE_NO_SYNC
  if(writable) return SQLITE_CANTOPEN;
#endif
  if(journal<0 || (writable!=0 && writable!=1)) return SQLITE_CANTOPEN;
  return kareeroRegisterStore(root,dir,leaf,name,rootFd,dirFd,leafFd,0,journal,writable,current,custody,out);
}

/* Writers retain the actual main's EXCLUSIVE lock past COMMIT or ROLLBACK.
 * Readers keep a real SHARED snapshot until SQLite closes the connection. */
SQLITE_API int kareero_sqlite_pair_before_close(sqlite3 *db,KareeroPrivateStore *p){
  if(!db || !p || p->journalFd<0 || !p->mainFile || !p->current(p->custody,4)
     || kareeroPrivateWitness(p->mainFile)!=SQLITE_OK) return 0;
  if(p->writable){
    return sqlite3_get_autocommit(db) && p->mainFile->eFileLock==EXCLUSIVE_LOCK;
  }
  return p->mainFile->eFileLock==SHARED_LOCK && sqlite3_txn_state(db,"main")==SQLITE_TXN_READ;
}

/* Remains usable after sqlite3_close. No pointer to a closed SQLite file
 * is dereferenced. The independently held originals outlive the connection. */
SQLITE_API int kareero_sqlite_pair_finished(KareeroPrivateStore *p,int committed){
  return p && p->journalFd>=0 && p->current(p->custody,3) && kareeroGuard(p)==SQLITE_OK
      && kareeroPairInactive(p,!committed && p->writable)
      && (committed ? p->durable : !p->crossedCommit);
}

SQLITE_API int kareero_sqlite_private_verify(sqlite3 *db,KareeroPrivateStore *p){
  if(!db || !p || !p->opened || p->disputed) return SQLITE_IOERR;
  return sqlite3_file_control(db,"main",KAREERO_PRIVATE_WITNESS,p);
}

/* Called only from the borrowed lifetime of this ordinary scoped read
 * transaction, on its own thread. A different prepared pager may be inside
 * its VFS callback: do not call SQLite or open another database descriptor. */
SQLITE_API int kareero_sqlite_private_held_read_witness(KareeroPrivateStore *p){
  if(!p) return SQLITE_IOERR;
  if(!p->opened || p->disputed || p->writable || p->mailPolicy || !p->directory ||
     p->journalFd>=0 || p->current || !p->mainFile ||
     p->mainFile->pVfs!=&p->vfs || p->mainFile->eFileLock!=SHARED_LOCK){
    p->disputed=1;
    return SQLITE_IOERR;
  }
  return kareeroPrivateWitness(p->mainFile);
}

/* Each public reader admits one fixed store under the profile already held
 * by History. Neither reader can select another leaf or recover the file. */
static const char kareeroPacketLeaf[]="campaign-document-packets.sqlite3";
static const char kareeroVacancyLeaf[]="goal-vacancies.sqlite3";

SQLITE_API int kareero_sqlite_packet_reader_register(const char *profile,const char *vfsName,
                                                     int originalProfile,int originalMain,
                                                     KareeroPrivateStore **out){
  return kareeroRegisterStore(profile,0,kareeroPacketLeaf,vfsName,-1,originalProfile,originalMain,
                              0,-1,0,0,0,out);
}

SQLITE_API int kareero_sqlite_vacancy_reader_register(const char *profile,const char *vfsName,
                                                      int originalProfile,int originalMain,
                                                      KareeroPrivateStore **out){
  return kareeroRegisterStore(profile,0,kareeroVacancyLeaf,vfsName,-1,originalProfile,originalMain,
                              0,-1,0,0,0,out);
}

static int kareeroOriginalReadActive(sqlite3 *db,KareeroPrivateStore *p,const char *leaf){
  if(!db || !p || p->directory || strcmp(p->leaf,leaf) || p->mailLockFd<0 ||
     kareero_sqlite_private_verify(db,p)!=SQLITE_OK || !p->mainFile ||
     p->mainFile->h!=p->mailLockFd || p->mainFile->eFileLock!=SHARED_LOCK ||
     sqlite3_txn_state(db,"main")!=SQLITE_TXN_READ) return SQLITE_IOERR;
  return SQLITE_OK;
}

/* The pager has closed. Only the retained namespace witness is still live. */
static int kareeroOriginalReadFinished(KareeroPrivateStore *p,const char *leaf){
  if(!p || p->directory || !p->opened || strcmp(p->leaf,leaf) || p->mailLockFd>=0)
    return SQLITE_IOERR;
  return kareeroGuard(p);
}

SQLITE_API int kareero_sqlite_packet_reader_active(sqlite3 *db,KareeroPrivateStore *p){
  return kareeroOriginalReadActive(db,p,kareeroPacketLeaf);
}

SQLITE_API int kareero_sqlite_packet_reader_finished(KareeroPrivateStore *p){
  return kareeroOriginalReadFinished(p,kareeroPacketLeaf);
}

SQLITE_API int kareero_sqlite_vacancy_reader_active(sqlite3 *db,KareeroPrivateStore *p){
  return kareeroOriginalReadActive(db,p,kareeroVacancyLeaf);
}

SQLITE_API int kareero_sqlite_vacancy_reader_finished(KareeroPrivateStore *p){
  return kareeroOriginalReadFinished(p,kareeroVacancyLeaf);
}

SQLITE_API void kareero_sqlite_private_release(KareeroPrivateStore *p){
  if(p && sqlite3_vfs_unregister(&p->vfs)==SQLITE_OK) kareeroPrivateFree(p);
}

/* The mail envelope uses an existing read-only leaf and a main-fd witness. */
static int kareeroRegister(const char *root,const char *dir,const char *leaf,
                           const char *vfsName,int originalRoot,int originalDir,
                           int originalLeaf,int mailPolicy,KareeroPrivateStore **out){
  return kareeroRegisterStore(root,dir,leaf,vfsName,originalRoot,originalDir,originalLeaf,
                              mailPolicy,-1,0,0,0,out);
}

#define kareeroPrivateWitness kareeroPrivateMainWitness
#include "kareero_mail_store.inc"
#undef kareeroPrivateWitness
#include "kareero_mail_writer.inc"
#include "kareero_ordinary_budget.inc"
