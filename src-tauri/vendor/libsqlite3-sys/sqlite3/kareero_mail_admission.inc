/* One selected, ordinary SQLite DELETE writer. The scope lasts for one COMMIT.
 * No global VFS registration, syscall substitution, or authority on other writes. */
enum KareeroAdmissionState {
  KAREERO_ADMISSION_UNPROVED=0,
  KAREERO_ADMISSION_ROLLED_BACK=1,
  KAREERO_ADMISSION_TIMELY=2,
  KAREERO_ADMISSION_FINALIZED=3,
  KAREERO_ADMISSION_LATE=4
};

enum KareeroAdmissionCheck {
  KAREERO_ADMISSION_BEFORE_FINALIZATION=0,
  KAREERO_ADMISSION_AFTER_UNLINK=1,
  KAREERO_ADMISSION_AFTER_SYNC=2
};

typedef struct KareeroMailAdmission {
  KareeroMailEnvelope *envelope;
  struct stat main;
  struct stat journal;
  int directoryFd;
  int mainMetaFd;
  int journalMetaFd;
  int changes;
  int leafWatch;
  int state;
  int (*clock)(void*,int); /* 0 is open, 1 expired, any other result unproved. */
  void *arg;
} KareeroMailAdmission;

static const char kareeroHistoryName[]="goal-agent.sqlite3";
static const char kareeroHistoryJournal[]="goal-agent.sqlite3-journal";

static int kareeroAdmissionFile(sqlite3_file *file,const sqlite3_io_methods *methods,
                               int directory,const char *name,struct stat *actual){
  if(!file || file->pMethods!=methods) return 0;
  struct stat entry;
  int fd=((unixFile*)file)->h;
  return fstat(fd,actual)==0 && kareeroPrivate(actual,0,0) &&
         fstatat(directory,name,&entry,AT_SYMLINK_NOFOLLOW)==0 && kareeroSame(actual,&entry) &&
         kareeroNoExtendedAcl(fd,0);
}

static int kareeroMailSingleHistoryWriter(sqlite3 *db,int writes){
#if defined(SQLITE_ENABLE_ATOMIC_WRITE) || defined(SQLITE_ENABLE_BATCH_ATOMIC_WRITE) || \
    defined(SQLITE_NO_SYNC) || defined(SQLITE_DISABLE_DIRSYNC)
  /* The selected proof requires an ordinary, physical rollback journal. */
  (void)db;(void)writes;
  return 0;
#else
  if(writes!=1 || db->nDb!=2 || db->pVfs!=sqlite3_vfs_find("unix") ||
     db->pVfs->xOpen!=unixOpen || db->pVfs->xDelete!=unixDelete ||
     sqlite3BtreeTxnState(db->aDb[0].pBt)!=SQLITE_TXN_WRITE ||
     sqlite3BtreeTxnState(db->aDb[1].pBt)==SQLITE_TXN_WRITE) return 0;
  Pager *pager=sqlite3BtreePager(db->aDb[0].pBt);
  return pager->journalMode==PAGER_JOURNALMODE_DELETE && pager->extraSync &&
         !pager->exclusiveMode && !pager->noSync && !pager->tempFile && !pager->noLock;
#endif
}

static int kareeroAdmissionNamesCurrent(KareeroMailAdmission *scope,int expectRemoval){
  union { struct inotify_event align; char bytes[4096]; } buffer;
  int removed=0;
  for(int batches=0;batches<16;batches++){
    ssize_t n=read(scope->changes,buffer.bytes,sizeof(buffer.bytes));
    if(n<0 && errno==EINTR) continue;
    if(n<0 && (errno==EAGAIN || errno==EWOULDBLOCK)) return removed==expectRemoval;
    if(n<=0) return 0;
    for(size_t offset=0;offset<(size_t)n;){
      const struct inotify_event *event=(const struct inotify_event*)(buffer.bytes+offset);
      if(event->wd!=scope->leafWatch || !event->len ||
         (event->mask&(IN_Q_OVERFLOW|IN_IGNORED|IN_UNMOUNT|IN_DELETE_SELF|IN_MOVE_SELF))) return 0;
      if(!strcmp(event->name,kareeroHistoryName)) return 0;
      if(!strcmp(event->name,kareeroHistoryJournal)){
        if(!expectRemoval || !(event->mask&IN_DELETE) || removed) return 0;
        removed=1;
      }
      offset+=sizeof(*event)+event->len;
    }
  }
  return 0;
}

static int kareeroAdmissionDirectoryCurrent(KareeroMailAdmission *scope){
  struct stat held, entry;
  KareeroMailEnvelope *envelope=scope->envelope;
  return kareero_sqlite_mail_envelope_verify(envelope)==SQLITE_OK &&
         fstat(scope->directoryFd,&held)==0 && fstat(envelope->path[envelope->count-1].fd,&entry)==0 &&
         kareeroSame(&held,&entry) && kareeroPrivate(&held,1,0) && held.st_dev==scope->main.st_dev;
}

static int kareeroAdmissionMainCurrent(KareeroMailAdmission *scope){
  struct stat entry;
  return kareeroAdmissionDirectoryCurrent(scope) &&
         fstatat(scope->directoryFd,kareeroHistoryName,&entry,AT_SYMLINK_NOFOLLOW)==0 &&
         kareeroPrivate(&entry,0,0) && kareeroSame(&entry,&scope->main);
}

static int kareeroMailDisarm(sqlite3 *db,KareeroMailAdmission *scope,
                            uint64_t *device,uint64_t *inode,int *original){
  if(!db || !scope || db->pKareeroMailAdmission!=scope) return KAREERO_ADMISSION_UNPROVED;
  db->pKareeroMailAdmission=0;
  int state=scope->state;
  if(device) *device=(uint64_t)scope->main.st_dev;
  if(inode) *inode=(uint64_t)scope->main.st_ino;
  if(original && (state==KAREERO_ADMISSION_TIMELY || state==KAREERO_ADMISSION_ROLLED_BACK)){
    *original=scope->mainMetaFd;
    scope->mainMetaFd=-1;
  }
  if(scope->changes>=0) close(scope->changes);
  if(scope->mainMetaFd>=0) close(scope->mainMetaFd);
  if(scope->journalMetaFd>=0) close(scope->journalMetaFd);
  if(scope->directoryFd>=0) close(scope->directoryFd);
  kareero_sqlite_mail_envelope_release(scope->envelope);
  sqlite3_free(scope);
  return state;
}

SQLITE_API int kareero_sqlite_mail_admission_disarm(sqlite3 *db,KareeroMailAdmission *scope,
                                                  uint64_t *device,uint64_t *inode,int *original){
  if(!db) return KAREERO_ADMISSION_UNPROVED;
  sqlite3_mutex_enter(db->mutex);
  int result=kareeroMailDisarm(db,scope,device,inode,original);
  sqlite3_mutex_leave(db->mutex);
  return result;
}

static int kareeroMailArm(sqlite3 *db,const char *appDir,int originalHistory,
                          int (*clock)(void*,int),void *arg,
                          KareeroMailAdmission **out){
  *out=0;
  if(!db || db->pKareeroMailAdmission || !clock || !appDir || !kareeroMailSingleHistoryWriter(db,1))
    return SQLITE_CANTOPEN;
  const char *opened=sqlite3_db_filename(db,"main");
  char *full=sqlite3_mprintf("%s/%s",appDir,kareeroHistoryName);
  if(!full) return SQLITE_NOMEM;
  int same=opened && !strcmp(full,opened);
  sqlite3_free(full);
  if(!same) return SQLITE_CANTOPEN;

  KareeroMailAdmission *scope=sqlite3_malloc64(sizeof(*scope));
  if(!scope) return SQLITE_NOMEM;
  memset(scope,0,sizeof(*scope));
  scope->directoryFd=scope->mainMetaFd=scope->journalMetaFd=scope->changes=-1;
  scope->clock=clock;
  scope->arg=arg;
  db->pKareeroMailAdmission=scope;
  if(kareero_sqlite_mail_envelope_open(appDir,&scope->envelope)!=SQLITE_OK) goto unavailable;
  int app=scope->envelope->path[scope->envelope->count-1].fd;
  scope->directoryFd=openat(app,".",O_RDONLY|O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC);
  if(scope->directoryFd<0) goto unavailable;
  scope->changes=inotify_init1(IN_NONBLOCK|IN_CLOEXEC);
  if(scope->changes<0) goto unavailable;
  char fdPath[64];
  sqlite3_snprintf(sizeof(fdPath),fdPath,"/proc/self/fd/%d",scope->directoryFd);
  scope->leafWatch=inotify_add_watch(scope->changes,fdPath,
      IN_ATTRIB|IN_MOVE_SELF|IN_DELETE_SELF|IN_MOVED_FROM|IN_MOVED_TO|IN_CREATE|IN_DELETE);
  if(scope->leafWatch<0) goto unavailable;
  Btree *tree=db->aDb[0].pBt;
  sqlite3BtreeEnter(tree);
  same=kareeroAdmissionFile(sqlite3BtreePager(tree)->fd,&posixIoMethods,
                           scope->directoryFd,kareeroHistoryName,&scope->main);
  sqlite3BtreeLeave(tree);
  if(!same || !kareeroAdmissionMainCurrent(scope)) goto unavailable;
  struct stat retained, original;
  if(fstat(originalHistory,&original)!=0 || !kareeroSame(&original,&scope->main)) goto unavailable;
  scope->mainMetaFd=openat(scope->directoryFd,kareeroHistoryName,O_PATH|O_NOFOLLOW|O_CLOEXEC);
  if(scope->mainMetaFd<0 || fstat(scope->mainMetaFd,&retained)!=0 ||
     !kareeroSame(&retained,&scope->main)) goto unavailable;
  *out=scope;
  return SQLITE_OK;
unavailable:
  kareeroMailDisarm(db,scope,0,0,0);
  return SQLITE_CANTOPEN;
}

SQLITE_API int kareero_sqlite_mail_admission_arm(sqlite3 *db,const char *appDir,int originalHistory,
                                               int (*clock)(void*,int),void *arg,
                                               KareeroMailAdmission **out){
  if(!db || !out) return SQLITE_CANTOPEN;
  sqlite3_mutex_enter(db->mutex);
  int result=kareeroMailArm(db,appDir,originalHistory,clock,arg,out);
  sqlite3_mutex_leave(db->mutex);
  return result;
}

static int kareeroMailReadyToFinalize(Pager *pager,KareeroMailAdmission *scope){
  if(pager->eState!=PAGER_WRITER_FINISHED || pager->eLock!=EXCLUSIVE_LOCK ||
     pager->journalMode!=PAGER_JOURNALMODE_DELETE || !pager->extraSync || pager->setSuper ||
     pager->exclusiveMode || pager->noSync || !kareeroAdmissionMainCurrent(scope) ||
     !kareeroAdmissionNamesCurrent(scope,0)) return 0;
  struct stat main;
  if(!kareeroAdmissionFile(pager->fd,&posixIoMethods,scope->directoryFd,kareeroHistoryName,&main) ||
     !kareeroSame(&main,&scope->main) ||
     !kareeroAdmissionFile(pager->jfd,&nolockIoMethods,scope->directoryFd,kareeroHistoryJournal,&scope->journal) ||
     scope->journal.st_size<=0 || scope->journal.st_dev!=main.st_dev) return 0;
  scope->journalMetaFd=openat(scope->directoryFd,kareeroHistoryJournal,O_PATH|O_NOFOLLOW|O_CLOEXEC);
  struct stat retained;
  return scope->journalMetaFd>=0 && fstat(scope->journalMetaFd,&retained)==0 &&
         kareeroSame(&retained,&scope->journal);
}

static int kareeroMailCommitHistory(Btree *tree,KareeroMailAdmission *scope){
  sqlite3BtreeEnter(tree);
  Pager *pager=sqlite3BtreePager(tree);
  int ready=kareeroMailReadyToFinalize(pager,scope);
  int clock=ready ? scope->clock(scope->arg,KAREERO_ADMISSION_BEFORE_FINALIZATION) : -1;
  sqlite3BtreeLeave(tree);
  if(clock!=0){
    /* Journal playback is still available. Keep the actual rollback return,
     * since normal VDBE cleanup discards it. Cold attribution is separate. */
    int rc=sqlite3BtreeRollback(tree,SQLITE_ABORT_ROLLBACK,0);
    if(clock==1 && rc==SQLITE_OK && kareeroAdmissionMainCurrent(scope)){
      scope->state=KAREERO_ADMISSION_ROLLED_BACK;
    }
    return rc==SQLITE_OK ? SQLITE_CONSTRAINT_COMMITHOOK : rc;
  }
  sqlite3BtreeEnter(tree);
  pager->pKareeroMailAdmission=scope;
  int rc=sqlite3BtreeCommitPhaseTwo(tree,0);
  pager->pKareeroMailAdmission=0;
  sqlite3BtreeLeave(tree);
  return rc;
}

static int kareeroMailFinalizeJournal(KareeroMailAdmission *scope){
  struct stat entry,journal;
  if(!kareeroAdmissionMainCurrent(scope) || !kareeroAdmissionNamesCurrent(scope,0) ||
     fstatat(scope->directoryFd,kareeroHistoryJournal,&entry,AT_SYMLINK_NOFOLLOW)!=0 ||
     !kareeroPrivate(&entry,0,0) || !kareeroSame(&entry,&scope->journal)) return SQLITE_IOERR_DELETE;
  if(unlinkat(scope->directoryFd,kareeroHistoryJournal,0)!=0) return SQLITE_IOERR_DELETE;
  scope->state=KAREERO_ADMISSION_FINALIZED;
  int atUnlink=scope->clock(scope->arg,KAREERO_ADMISSION_AFTER_UNLINK);
  if(fsync(scope->directoryFd)!=0) return SQLITE_IOERR_DIR_FSYNC;
  if(!kareeroAdmissionMainCurrent(scope) || !kareeroAdmissionNamesCurrent(scope,1) ||
     fstat(scope->journalMetaFd,&journal)!=0 || journal.st_nlink!=0 ||
     fstatat(scope->directoryFd,kareeroHistoryJournal,&entry,AT_SYMLINK_NOFOLLOW)==0 || errno!=ENOENT)
    return SQLITE_IOERR_DIR_FSYNC;
  int clock=scope->clock(scope->arg,KAREERO_ADMISSION_AFTER_SYNC);
  if(atUnlink==0 && clock==0) scope->state=KAREERO_ADMISSION_TIMELY;
  if((atUnlink==0 || atUnlink==1) && clock==1) scope->state=KAREERO_ADMISSION_LATE;
  return SQLITE_OK;
}
