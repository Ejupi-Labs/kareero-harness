/* Existing native mail stores may have legacy readable modes inside a verified
 * owner-only enclosure. This scope admits exactly the two application leaves. */
typedef struct KareeroMailDirectory {
  char *name;
  int fd, watch;
} KareeroMailDirectory;

typedef struct KareeroMailEnvelope {
  KareeroMailDirectory path[64];
  char *parent;
  int count, changes, disputed;
} KareeroMailEnvelope;

/* A different open-file description may legitimately close in this process
 * during a file pick or first creation. Its close must not end these locks.
 * Read locks on SQLite's rollback lock range remain compatible with ordinary
 * readers and make competing writers fail before changing either store. */
static int kareeroMailLock(sqlite3_vfs *vfs,int fd,int acquire){
  KareeroPrivateStore *p=(KareeroPrivateStore*)vfs;
  if((!p->mailPolicy && p->directory) || (acquire && (p->mailLockFd>=0 || kareeroPrivateWitness(vfs,fd)!=SQLITE_OK)) ||
     (!acquire && p->mailLockFd!=fd)) return SQLITE_IOERR;
#ifdef F_OFD_SETLK
  struct flock lock={0};
  lock.l_type=acquire ? F_RDLCK : F_UNLCK;
  lock.l_whence=SEEK_SET;
  lock.l_start=PENDING_BYTE;
  lock.l_len=2+SHARED_SIZE;
  int rc;
  do{ rc=fcntl(fd,F_OFD_SETLK,&lock); }while(rc<0 && errno==EINTR);
  if(rc==0){
    p->mailLockFd=acquire ? fd : -1;
    return SQLITE_OK;
  }
#endif
  return SQLITE_IOERR_LOCK;
}

SQLITE_API int kareero_sqlite_mail_lock(sqlite3 *db,KareeroPrivateStore *p,int acquire){
  if(!db || !p || !p->opened) return SQLITE_IOERR;
  return sqlite3_file_control(db,"main",acquire ? KAREERO_MAIL_LOCK : KAREERO_MAIL_UNLOCK,p);
}

SQLITE_API int kareero_sqlite_mail_verify(sqlite3 *db,KareeroPrivateStore *p){
  if(!p || p->mailLockFd<0) return SQLITE_IOERR;
  return kareero_sqlite_private_verify(db,p);
}

SQLITE_API int kareero_sqlite_mail_identity(sqlite3 *db,KareeroPrivateStore *p,
                                           uint64_t *device,uint64_t *inode){
  if(kareero_sqlite_mail_verify(db,p)!=SQLITE_OK) return SQLITE_IOERR;
  *device=(uint64_t)p->expected.st_dev;
  *inode=(uint64_t)p->expected.st_ino;
  return SQLITE_OK;
}

SQLITE_API int kareero_sqlite_mail_metadata_handle(sqlite3 *db,KareeroPrivateStore *p){
  if(kareero_sqlite_mail_verify(db,p)!=SQLITE_OK) return -1;
  return fcntl(p->leafMetaFd,F_DUPFD_CLOEXEC,3);
}

SQLITE_API void kareero_sqlite_mail_envelope_release(KareeroMailEnvelope *envelope){
  if(!envelope) return;
  if(envelope->changes>=0) close(envelope->changes);
  for(int i=0;i<envelope->count;i++){
    KareeroMailDirectory *directory=&envelope->path[i];
    if(directory->fd>=0) close(directory->fd);
    sqlite3_free(directory->name);
  }
  sqlite3_free(envelope->parent);
  sqlite3_free(envelope);
}

static int kareeroMailPathsUnchanged(const KareeroMailEnvelope *envelope){
  union { struct inotify_event align; char bytes[4096]; } buffer;
  for(int batches=0;batches<16;batches++){
    ssize_t n=read(envelope->changes,buffer.bytes,sizeof(buffer.bytes));
    if(n<0 && errno==EINTR) continue;
    if(n<0 && (errno==EAGAIN || errno==EWOULDBLOCK)) return 1;
    if(n<=0) return 0;
    for(size_t offset=0;offset<(size_t)n;){
      const struct inotify_event *event=(const struct inotify_event*)(buffer.bytes+offset);
      if(event->mask&(IN_Q_OVERFLOW|IN_IGNORED|IN_UNMOUNT|IN_DELETE_SELF|IN_MOVE_SELF) ||
         !event->len) return 0;
      int watch=0;
      while(watch<envelope->count && envelope->path[watch].watch!=event->wd) watch++;
      if(watch==envelope->count) return 0;
      if(watch+1<envelope->count && !strcmp(event->name,envelope->path[watch+1].name)) return 0;
      offset+=sizeof(*event)+event->len;
    }
  }
  return 0;
}

static int kareeroMailPathProtected(const KareeroMailEnvelope *envelope){
  int enclosure=0;
  const uid_t current=geteuid();
  for(int i=0;i<envelope->count;i++){
    const KareeroMailDirectory *directory=&envelope->path[i];
    struct stat held, entry;
    const int found=i ? fstatat(envelope->path[i-1].fd,directory->name,&entry,AT_SYMLINK_NOFOLLOW)
                      : lstat("/",&entry);
    if(found!=0 || fstat(directory->fd,&held)!=0 || !kareeroSame(&held,&entry) ||
       !S_ISDIR(held.st_mode) || (held.st_mode&0022) ||
       (held.st_uid!=current && (enclosure || held.st_uid!=0)) ||
       !kareeroNoExtendedAcl(directory->fd,1)) return 0;
    if(i+1<envelope->count && held.st_uid==current && !(held.st_mode&0077)) enclosure=1;
  }
  return enclosure;
}

SQLITE_API int kareero_sqlite_mail_envelope_verify(KareeroMailEnvelope *envelope){
  if(envelope && !envelope->disputed && kareeroMailPathsUnchanged(envelope) &&
     kareeroMailPathProtected(envelope) && kareeroMailPathsUnchanged(envelope)) return SQLITE_OK;
  if(envelope) envelope->disputed=1;
  return SQLITE_IOERR;
}

SQLITE_API int kareero_sqlite_mail_directory_handle(KareeroMailEnvelope *envelope){
  if(kareero_sqlite_mail_envelope_verify(envelope)!=SQLITE_OK) return -1;
  return fcntl(envelope->path[envelope->count-1].fd,F_DUPFD_CLOEXEC,3);
}

SQLITE_API int kareero_sqlite_mail_directory_matches(KareeroMailEnvelope *envelope,int original){
  struct stat expected, current;
  if(kareero_sqlite_mail_envelope_verify(envelope)!=SQLITE_OK ||
     fstat(original,&expected)!=0 || !S_ISDIR(expected.st_mode) ||
     fstat(envelope->path[envelope->count-1].fd,&current)!=0 || !kareeroSame(&current,&expected))
    return SQLITE_IOERR;
  return kareero_sqlite_mail_envelope_verify(envelope);
}

SQLITE_API int kareero_sqlite_mail_envelope_open(const char *appDir,KareeroMailEnvelope **out){
  *out=0;
  if(!appDir || *appDir!='/' || geteuid()==0) return SQLITE_CANTOPEN;
  const char *last=strrchr(appDir,'/');
  if(last==appDir || !last[1]) return SQLITE_CANTOPEN;
  KareeroMailEnvelope *envelope=sqlite3_malloc64(sizeof(*envelope));
  if(!envelope) return SQLITE_NOMEM;
  memset(envelope,0,sizeof(*envelope));
  envelope->changes=inotify_init1(IN_NONBLOCK|IN_CLOEXEC);
  envelope->parent=sqlite3_mprintf("%.*s",(int)(last-appDir),appDir);
  if(envelope->changes<0 || !envelope->parent) goto unavailable;
  const int flags=O_PATH|O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC;
  const uint32_t events=IN_ATTRIB|IN_MOVE_SELF|IN_DELETE_SELF|IN_MOVED_FROM|IN_MOVED_TO|IN_CREATE|IN_DELETE;
  const char *segment=appDir;
  for(;;){
    int i=envelope->count;
    if(i==(int)(sizeof(envelope->path)/sizeof(envelope->path[0]))) goto unavailable;
    const char *end=i ? strchr(segment,'/') : segment;
    KareeroMailDirectory *directory=&envelope->path[envelope->count++];
    directory->fd=-1;
    if(i){
      directory->name=end ? sqlite3_mprintf("%.*s",(int)(end-segment),segment)
                          : sqlite3_mprintf("%s",segment);
      if(!kareeroSafeName(directory->name)) goto unavailable;
      directory->fd=openat(envelope->path[i-1].fd,directory->name,flags);
    }else{
      directory->fd=open("/",flags);
    }
    if(directory->fd<0) goto unavailable;
    char fdPath[64];
    sqlite3_snprintf(sizeof(fdPath),fdPath,"/proc/self/fd/%d",directory->fd);
    directory->watch=inotify_add_watch(envelope->changes,fdPath,events);
    if(directory->watch<0) goto unavailable;
    for(int prior=0;prior<i;prior++){
      if(directory->watch==envelope->path[prior].watch) goto unavailable;
    }
    if(!end) break;
    segment=end+1;
  }
  if(kareero_sqlite_mail_envelope_verify(envelope)!=SQLITE_OK) goto unavailable;
  *out=envelope;
  return SQLITE_OK;
unavailable:
  kareero_sqlite_mail_envelope_release(envelope);
  return SQLITE_CANTOPEN;
}

SQLITE_API int kareero_sqlite_mail_register(KareeroMailEnvelope *envelope,const char *leaf,
                                           const char *vfsName,KareeroPrivateStore **out){
  *out=0;
  if(!leaf || (strcmp(leaf,"goal-agent.sqlite3") && strcmp(leaf,"provider-connections.sqlite3")) ||
     kareero_sqlite_mail_envelope_verify(envelope)!=SQLITE_OK) return SQLITE_CANTOPEN;
  KareeroMailDirectory *directory=&envelope->path[envelope->count-1];
  int leafFd=openat(directory->fd,leaf,O_PATH|O_NOFOLLOW|O_CLOEXEC);
  if(leafFd<0) return SQLITE_CANTOPEN;
  int rc=kareeroRegister(envelope->parent,directory->name,leaf,vfsName,
                         envelope->path[envelope->count-2].fd,directory->fd,leafFd,1,out);
  close(leafFd); /* A metadata descriptor cannot release SQLite's POSIX locks. */
  return rc;
}
