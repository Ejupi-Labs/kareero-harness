/* Included beside the compiled stock Unix VFS. Each lifetime is one named
 * connection with a borrowed domain guard and one independently held pair. */
static int kareeroPairInactive(KareeroPrivateStore *p,int allowEmpty){
  unsigned char header[28];
  static const unsigned char inactive[28]={0};
  ssize_t n=pread(p->journalFd,header,sizeof(header),0);
  return (n==0 && allowEmpty) ||
      (n==sizeof(header) && memcmp(header,inactive,sizeof(header))==0);
}

/* Check the object SQLite actually opened. A prepared empty main is valid
 * only for the writer; an existing WAL-format main is outside both entries. */
static int kareeroPairMainFormat(KareeroPrivateStore *p,unixFile *main){
  unsigned char header[100];
  ssize_t n=pread(main->h,header,sizeof(header),0);
  if(n==0){
    struct stat journal;
    return p->writable && fstat(p->journalFd,&journal)==0 && journal.st_size==0;
  }
  return n==sizeof(header) && memcmp(header,"SQLite format 3",16)==0
      && header[18]==1 && header[19]==1;
}

static int kareeroOpenPreparedJournal(KareeroPrivateStore *p,const char *path,
                                      sqlite3_file *file,int flags,int *outFlags){
  const int allowed=SQLITE_OPEN_MAIN_JOURNAL|SQLITE_OPEN_READWRITE|SQLITE_OPEN_CREATE
      |SQLITE_OPEN_NOFOLLOW;
  size_t n=strlen(p->fullPath);
  if(!p->writable || !path || strncmp(path,p->fullPath,n) || strcmp(path+n,"-journal")
     || (flags & ~allowed) || !(flags & SQLITE_OPEN_READWRITE)
     || !p->mainFile || p->mainFile->eFileLock!=EXCLUSIVE_LOCK
     || kareeroPrivateWitness(p->mainFile)!=SQLITE_OK) return SQLITE_CANTOPEN;
  int fd=p->pagerJournalFd;
  if(fd<0) return SQLITE_CANTOPEN;
  p->pagerJournalFd=-1; /* Transferred once to the real Unix journal file. */
  memset(file,0,sizeof(unixFile));
  int rc=fillInUnixFile(&p->vfs,fd,file,path,UNIXFILE_NOLOCK);
  if(rc!=SQLITE_OK) return rc;
  p->journalFile=(unixFile*)file;
  if(kareeroPrivateWitness(p->journalFile)!=SQLITE_OK){
    file->pMethods->xClose(file);file->pMethods=0;
    return SQLITE_CANTOPEN;
  }
  if(outFlags) *outFlags=flags & ~SQLITE_OPEN_CREATE;
  return SQLITE_OK;
}

/* Called only by the PERSIST commit branch immediately around zeroJournalHdr.
 * Its selected pinned path writes exactly 28 zero bytes at offset zero and
 * synchronizes this same sqlite3_file with DATAONLY before returning success. */
static int kareeroPreparedFinalization(sqlite3_vfs *vfs,sqlite3_file *main,
                                       sqlite3_file *journal,int afterSync){
  KareeroPrivateStore *p=(KareeroPrivateStore*)vfs;
  static const unsigned char magic[]={0xd9,0xd5,0x05,0xf9,0x20,0xa1,0x63,0xd7};
  unsigned char prior[sizeof(magic)];
  int admitted=p->writable && (void*)p->mainFile==(void*)main
      && (void*)p->journalFile==(void*)journal && kareeroPrivateMayWrite(p->journalFile)
      && p->current(p->custody,afterSync ? 2 : 1);
  if(afterSync){
    /* The actual write and required sync already succeeded. Complete the pager's
     * end transaction even when the caller can no longer receive a candidate. */
    if(admitted && p->crossedCommit && kareeroPairInactive(p,0)) p->durable=1;
    else p->disputed=1;
    return SQLITE_OK;
  }
  if(!admitted || p->crossedCommit || pread(p->journalFd,prior,sizeof(prior),0)!=sizeof(prior)
     || memcmp(prior,magic,sizeof(magic))){
    p->disputed=1;
    return SQLITE_IOERR;
  }
  p->crossedCommit=1;
  return SQLITE_OK;
}
