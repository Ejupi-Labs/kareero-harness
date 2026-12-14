/* One original application-history main. The kernel range stays exclusively
 * owned until SQLite closes its dedicated file description. */
typedef struct KareeroMailWriter {
  sqlite3_vfs vfs;
  KareeroMailEnvelope *envelope;
  char *name, *path;
  struct stat main;
  int directory, metadata, changes, directoryWatch, mainFd;
  int opened, active, closed, disputed;
} KareeroMailWriter;

static const char kareeroMailWriterLeaf[]="goal-agent.sqlite3";

static int kareeroMailWriterNamesUnchanged(const KareeroMailWriter *writer){
  union { struct inotify_event align; char bytes[4096]; } buffer;
  for(int batches=0;batches<16;batches++){
    ssize_t n=read(writer->changes,buffer.bytes,sizeof(buffer.bytes));
    if(n<0 && errno==EINTR) continue;
    if(n<0 && (errno==EAGAIN || errno==EWOULDBLOCK)) return 1;
    if(n<=0) return 0;
    for(size_t offset=0;offset<(size_t)n;){
      const struct inotify_event *event=(const struct inotify_event*)(buffer.bytes+offset);
      if(event->wd!=writer->directoryWatch || !event->len ||
         (event->mask&(IN_Q_OVERFLOW|IN_IGNORED|IN_UNMOUNT|IN_DELETE_SELF|IN_MOVE_SELF))) return 0;
      size_t leafLength=sizeof(kareeroMailWriterLeaf)-1;
      if(!strncmp(event->name,kareeroMailWriterLeaf,leafLength)){
        const char *suffix=event->name+leafLength;
        if(!*suffix || !strcmp(suffix,"-journal") || !strcmp(suffix,"-wal") || !strcmp(suffix,"-shm")) return 0;
      }
      offset+=sizeof(*event)+event->len;
    }
  }
  return 0;
}

static int kareeroMailWriterUnchanged(KareeroMailWriter *writer){
  struct stat directory, entry;
  if(writer->disputed || !kareeroMailWriterNamesUnchanged(writer) ||
     kareero_sqlite_mail_directory_matches(writer->envelope,writer->directory)!=SQLITE_OK ||
     fstat(writer->directory,&directory)!=0 || directory.st_dev!=writer->main.st_dev ||
     fstatat(writer->directory,kareeroMailWriterLeaf,&entry,AT_SYMLINK_NOFOLLOW)!=0 ||
     !kareeroSame(&entry,&writer->main) || !kareeroPrivate(&entry,0,0) ||
     !kareeroNoExtendedAcl(writer->metadata,0) || !kareeroMailWriterNamesUnchanged(writer)){
    writer->disputed=1;
    return 0;
  }
  return 1;
}

static int kareeroMailWriterNoSidecars(KareeroMailWriter *writer){
  static const char *names[]={"goal-agent.sqlite3-journal","goal-agent.sqlite3-wal","goal-agent.sqlite3-shm"};
  struct stat entry;
  for(unsigned i=0;i<sizeof(names)/sizeof(names[0]);i++){
    if(fstatat(writer->directory,names[i],&entry,AT_SYMLINK_NOFOLLOW)==0 || errno!=ENOENT){
      writer->disputed=1;
      return 0;
    }
  }
  return 1;
}

/* Caller holds unixBigLock. SQLite can cache a same-process SHARED owner
 * after an unrelated POSIX close has released its real kernel lock. */
static unixInodeInfo *kareeroMailWriterStockInode(const KareeroMailWriter *writer){
  for(unixInodeInfo *inode=inodeList;inode;inode=inode->pNext){
    if(inode->fileId.dev==writer->main.st_dev && inode->fileId.ino==(u64)writer->main.st_ino)
      return inode;
  }
  return 0;
}

static int kareeroMailWriterOpenLocked(KareeroMailWriter *writer,int *result){
  int rc=SQLITE_CANTOPEN;
  *result=-1;
#ifdef F_OFD_SETLK
  unixEnterMutex();
  unixInodeInfo *inode=kareeroMailWriterStockInode(writer);
  if(inode) sqlite3_mutex_enter(inode->pLockMutex);
  if(inode && (inode->nShared || inode->nLock || inode->eFileLock!=NO_LOCK || inode->bProcessLock ||
               inode->pUnused || inode->pShmNode)){
    rc=SQLITE_BUSY;
  }else if(kareeroMailWriterUnchanged(writer) && kareeroMailWriterNoSidecars(writer)){
    /* Reopen the original metadata handle's object under the inode gates.
     * Closing a newly opened alias can release its owner's POSIX lock. */
    char source[64];
    sqlite3_snprintf(sizeof(source),source,"/proc/self/fd/%d",writer->metadata);
    int fd=open(source,O_RDWR|O_CLOEXEC|O_NONBLOCK);
    if(fd>=0){
      struct stat opened;
      struct flock lock={0};
      lock.l_type=F_WRLCK;
      lock.l_whence=SEEK_SET;
      lock.l_start=PENDING_BYTE;
      lock.l_len=2+SHARED_SIZE;
      if(fd>=3 && fstat(fd,&opened)==0 && kareeroSame(&opened,&writer->main) &&
         kareeroPrivate(&opened,0,0)){
        int locked;
        do{ locked=fcntl(fd,F_OFD_SETLK,&lock); }while(locked<0 && errno==EINTR);
        if(locked==0 && kareeroMailWriterUnchanged(writer) && kareeroMailWriterNoSidecars(writer)){
          *result=fd;
          rc=SQLITE_OK;
        }else if(locked<0 && (errno==EACCES || errno==EAGAIN)){
          rc=SQLITE_BUSY;
        }
      }
      if(*result<0 && close(fd)!=0) writer->disputed=1;
    }
  }
  if(inode) sqlite3_mutex_leave(inode->pLockMutex);
  unixLeaveMutex();
#else
  (void)writer;
#endif
  return rc;
}

static int kareeroMailWriterClose(sqlite3_file *id){
  unixFile *file=(unixFile*)id;
  KareeroMailWriter *writer=(KareeroMailWriter*)file->pVfs;
  unixEnterMutex();
  unixInodeInfo *inode=kareeroMailWriterStockInode(writer);
  if(inode) sqlite3_mutex_enter(inode->pLockMutex);
  /* Keep the OFD through close so a stock waiter cannot acquire a POSIX
   * lock in an unlock-to-close gap and lose that lock on our close. */
  int status=close(file->h);
  file->h=-1;
  writer->mainFd=-1;
  writer->active=0;
  writer->closed=status==0;
  if(inode) sqlite3_mutex_leave(inode->pLockMutex);
  unixLeaveMutex();
  closeUnixFile(id);
  return status==0 ? SQLITE_OK : SQLITE_IOERR_CLOSE;
}

static int kareeroMailWriterLock(sqlite3_file *id,int level){
  unixFile *file=(unixFile*)id;
  KareeroMailWriter *writer=(KareeroMailWriter*)file->pVfs;
  if(!writer->active || !kareeroMailWriterUnchanged(writer)) return SQLITE_IOERR_LOCK;
  if(level>file->eFileLock) file->eFileLock=(u8)level;
  return SQLITE_OK;
}

static int kareeroMailWriterUnlock(sqlite3_file *id,int level){
  unixFile *file=(unixFile*)id;
  file->eFileLock=(u8)level;
  return SQLITE_OK;
}

static int kareeroMailWriterCheckReserved(sqlite3_file *id,int *reserved){
  unixFile *file=(unixFile*)id;
  *reserved=file->eFileLock>=RESERVED_LOCK;
  return SQLITE_OK;
}

static int kareeroMailWriterControl(sqlite3_file *id,int op,void *arg){
  unixFile *file=(unixFile*)id;
  if(op==SQLITE_FCNTL_LOCKSTATE){
    *(int*)arg=file->eFileLock;
    return SQLITE_OK;
  }
  if(op==SQLITE_FCNTL_HAS_MOVED){
    *(int*)arg=!kareeroMailWriterUnchanged((KareeroMailWriter*)file->pVfs);
    return SQLITE_OK;
  }
  return SQLITE_NOTFOUND;
}

static int kareeroMailWriterRead(sqlite3_file *id,void *buffer,int length,sqlite3_int64 offset){
  unixFile *file=(unixFile*)id;
  if(!kareeroMailWriterUnchanged((KareeroMailWriter*)file->pVfs)) return SQLITE_IOERR_READ;
  return unixRead(id,buffer,length,offset);
}

/* History changes require independently qualified creation, finalization and
 * recovery of the original journal on this writer. Until then refuse writes. */
static int kareeroMailWriterNoWrite(sqlite3_file *id,const void *bytes,int n,sqlite3_int64 offset){
  (void)id;(void)bytes;(void)n;(void)offset;
  return SQLITE_READONLY;
}

static int kareeroMailWriterNoTruncate(sqlite3_file *id,sqlite3_int64 length){
  (void)id;(void)length;
  return SQLITE_READONLY;
}

static const sqlite3_io_methods kareeroMailWriterMethods={
  .iVersion=1,
  .xClose=kareeroMailWriterClose,
  .xRead=kareeroMailWriterRead,
  .xWrite=kareeroMailWriterNoWrite,
  .xTruncate=kareeroMailWriterNoTruncate,
  .xSync=unixSync,
  .xFileSize=unixFileSize,
  .xLock=kareeroMailWriterLock,
  .xUnlock=kareeroMailWriterUnlock,
  .xCheckReservedLock=kareeroMailWriterCheckReserved,
  .xFileControl=kareeroMailWriterControl,
  .xSectorSize=unixSectorSize,
  .xDeviceCharacteristics=unixDeviceCharacteristics,
};

static int kareeroMailWriterOpen(sqlite3_vfs *vfs,sqlite3_filename path,sqlite3_file *file,int flags,int *outFlags){
  KareeroMailWriter *writer=(KareeroMailWriter*)vfs;
  file->pMethods=0;
  const int required=SQLITE_OPEN_READWRITE|SQLITE_OPEN_MAIN_DB;
  const int allowed=required|SQLITE_OPEN_NOFOLLOW;
  if(!path || writer->opened || strcmp(path,writer->path) || (flags&required)!=required || (flags&~allowed))
    return SQLITE_CANTOPEN;
  int fd;
  int rc=kareeroMailWriterOpenLocked(writer,&fd);
  if(rc!=SQLITE_OK) return rc;
  memset(file,0,sizeof(unixFile));
  rc=fillInUnixFile(vfs,fd,file,path,UNIXFILE_NOLOCK);
  if(rc!=SQLITE_OK) return rc;
  writer->opened=writer->active=1;
  writer->mainFd=fd;
  file->pMethods=&kareeroMailWriterMethods;
  if(outFlags) *outFlags=flags;
  return SQLITE_OK;
}

static int kareeroMailWriterPath(sqlite3_vfs *vfs,const char *path,int n,char *out){
  KareeroMailWriter *writer=(KareeroMailWriter*)vfs;
  if(!path || strcmp(path,writer->path) || strlen(path)>=(size_t)n || !kareeroMailWriterUnchanged(writer))
    return SQLITE_CANTOPEN;
  memcpy(out,path,strlen(path)+1);
  return SQLITE_OK;
}

static int kareeroMailWriterAccess(sqlite3_vfs *vfs,const char *path,int mode,int *exists){
  KareeroMailWriter *writer=(KareeroMailWriter*)vfs;
  (void)mode;
  if(!path || !kareeroMailWriterUnchanged(writer) || !kareeroMailWriterNoSidecars(writer))
    return SQLITE_IOERR_ACCESS;
  if(!strcmp(path,writer->path)){
    *exists=1;
    return SQLITE_OK;
  }
  size_t mainLength=strlen(writer->path);
  if(strncmp(path,writer->path,mainLength)) return SQLITE_IOERR_ACCESS;
  const char *suffix=path+mainLength;
  if(strcmp(suffix,"-journal") && strcmp(suffix,"-wal") && strcmp(suffix,"-shm")) return SQLITE_IOERR_ACCESS;
  *exists=0;
  return SQLITE_OK;
}

static void kareeroMailWriterRelease(KareeroMailWriter *writer){
  if(writer->changes>=0) close(writer->changes);
  if(writer->metadata>=0) close(writer->metadata);
  if(writer->directory>=0) close(writer->directory);
  kareero_sqlite_mail_envelope_release(writer->envelope);
  sqlite3_free(writer->path);
  sqlite3_free(writer->name);
  sqlite3_free(writer);
}

SQLITE_API int kareero_sqlite_mail_writer_register(const char *appDir,const char *name,
    int directory,int history,KareeroMailWriter **out){
  *out=0;
  sqlite3_vfs *base=sqlite3_vfs_find("unix");
  if(!base || base->xOpen!=unixOpen || base->pAppData!=(void*)&posixIoFinder || !appDir || !name ||
     strncmp(name,"kareero-mail-writer-",20) || strlen(name)>90) return SQLITE_CANTOPEN;
  KareeroMailWriter *writer=sqlite3_malloc64(sizeof(*writer));
  if(!writer) return SQLITE_NOMEM;
  memset(writer,0,sizeof(*writer));
  writer->directory=writer->metadata=writer->changes=writer->mainFd=-1;
  int directoryFlags=fcntl(directory,F_GETFL), historyFlags=fcntl(history,F_GETFL);
  if(directoryFlags<0 || !(directoryFlags&O_PATH) || historyFlags<0 || !(historyFlags&O_PATH) ||
     fstat(history,&writer->main)!=0 || !kareeroPrivate(&writer->main,0,0)) goto unavailable;
  writer->name=sqlite3_mprintf("%s",name);
  writer->path=sqlite3_mprintf("%s/%s",appDir,kareeroMailWriterLeaf);
  if(!writer->name || !writer->path) goto unavailable;
  writer->directory=fcntl(directory,F_DUPFD_CLOEXEC,3);
  writer->metadata=fcntl(history,F_DUPFD_CLOEXEC,3);
  writer->changes=inotify_init1(IN_NONBLOCK|IN_CLOEXEC);
  if(writer->directory<0 || writer->metadata<0 || writer->changes<0) goto unavailable;
  char directoryPath[64];
  sqlite3_snprintf(sizeof(directoryPath),directoryPath,"/proc/self/fd/%d",writer->directory);
  writer->directoryWatch=inotify_add_watch(writer->changes,directoryPath,
      IN_ATTRIB|IN_MOVE_SELF|IN_DELETE_SELF|IN_MOVED_FROM|IN_MOVED_TO|IN_CREATE|IN_DELETE);
  if(writer->directoryWatch<0 ||
     kareero_sqlite_mail_envelope_open(appDir,&writer->envelope)!=SQLITE_OK ||
     !kareeroMailWriterUnchanged(writer) || !kareeroMailWriterNoSidecars(writer)) goto unavailable;
  writer->vfs=*base;
  writer->vfs.iVersion=2;
  writer->vfs.zName=writer->name;
  writer->vfs.pNext=0;
  writer->vfs.xOpen=kareeroMailWriterOpen;
  writer->vfs.xFullPathname=kareeroMailWriterPath;
  writer->vfs.xAccess=kareeroMailWriterAccess;
  writer->vfs.xDelete=kareeroPrivateDelete;
  writer->vfs.xSetSystemCall=0;
  writer->vfs.xGetSystemCall=0;
  writer->vfs.xNextSystemCall=0;
  if(sqlite3_vfs_find(name) || sqlite3_vfs_register(&writer->vfs,0)!=SQLITE_OK) goto unavailable;
  *out=writer;
  return SQLITE_OK;
unavailable:
  kareeroMailWriterRelease(writer);
  return SQLITE_CANTOPEN;
}

SQLITE_API int kareero_sqlite_mail_writer_verify(KareeroMailWriter *writer){
  struct stat actual;
  if(!writer || !writer->active || fstat(writer->mainFd,&actual)!=0 ||
     !kareeroSame(&actual,&writer->main) || !kareeroPrivate(&actual,0,0) ||
     !kareeroMailWriterUnchanged(writer) || !kareeroMailWriterNoSidecars(writer)) return SQLITE_IOERR;
  return SQLITE_OK;
}

SQLITE_API int kareero_sqlite_mail_writer_closed(KareeroMailWriter *writer){
  if(!writer || writer->active || !writer->closed || !kareeroMailWriterUnchanged(writer)) return SQLITE_IOERR_CLOSE;
  return SQLITE_OK;
}

SQLITE_API void kareero_sqlite_mail_writer_release(KareeroMailWriter *writer){
  if(writer && !writer->active && sqlite3_vfs_unregister(&writer->vfs)==SQLITE_OK)
    kareeroMailWriterRelease(writer);
}
