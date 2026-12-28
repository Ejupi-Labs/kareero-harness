/* One ordinary rollback-journal connection. Rust holds the metadata-only
 * descriptors until SQLite closes and this non-default adapter is released. */
typedef struct KareeroOrdinaryBudget {
  sqlite3_vfs vfs;
  char *name;
  char path[96];
  int directory, leaf, opened;
} KareeroOrdinaryBudget;

static const char kareeroBudgetMain[] = "request-budget.sqlite3";
static const char kareeroBudgetJournal[] = "request-budget.sqlite3-journal";

/* Return a fixed leaf only for a path built under this held directory. */
static const char *kareeroBudgetName(const KareeroOrdinaryBudget *p,const char *path){
  if( !path ) return 0;
  size_t n = strlen(p->path);
  if( strncmp(path,p->path,n) ) return 0;
  const char *suffix = path+n;
  if( !*suffix ) return kareeroBudgetMain;
  if( !strcmp(suffix,"-journal") ) return kareeroBudgetJournal;
  if( !strcmp(suffix,"-wal") ) return "request-budget.sqlite3-wal";
  if( !strcmp(suffix,"-shm") ) return "request-budget.sqlite3-shm";
  return 0;
}

/* Negative means uncertain evidence, zero an absent name, one a private file. */
static int kareeroBudgetStat(const KareeroOrdinaryBudget *p,const char *leaf,struct stat *out){
  if( fstatat(p->directory,leaf,out,AT_SYMLINK_NOFOLLOW)!=0 ) return errno==ENOENT ? 0 : -1;
  return kareeroPrivate(out,0,1) ? 1 : -1;
}

static int kareeroBudgetOriginal(const KareeroOrdinaryBudget *p,struct stat *named){
  struct stat intended;
  return fstat(p->leaf,&intended)==0 && kareeroPrivate(&intended,0,1)
      && kareeroBudgetStat(p,kareeroBudgetMain,named)==1 && kareeroSame(&intended,named);
}

static int kareeroBudgetFullPath(sqlite3_vfs *vfs,const char *path,int capacity,char *out){
  const KareeroOrdinaryBudget *p = (KareeroOrdinaryBudget*)vfs;
  if( !path || strcmp(path,p->path) || capacity<=(int)strlen(p->path) ) return SQLITE_CANTOPEN;
  /* Do not resolve the descriptor symlink to a replaceable absolute name. */
  memcpy(out,p->path,strlen(p->path)+1);
  return SQLITE_OK;
}

static int kareeroBudgetOpen(sqlite3_vfs *vfs,const char *path,sqlite3_file *file,int flags,int *out){
  KareeroOrdinaryBudget *p = (KareeroOrdinaryBudget*)vfs;
  const char *leaf = kareeroBudgetName(p,path);
  int main = leaf==kareeroBudgetMain;
  struct stat named, actual;
  if( main ){
    if( p->opened || !(flags&SQLITE_OPEN_MAIN_DB) || (flags&SQLITE_OPEN_CREATE)
     || !(flags&SQLITE_OPEN_READWRITE) || !kareeroBudgetOriginal(p,&named) ) return SQLITE_CANTOPEN;
  }else if( leaf!=kareeroBudgetJournal || !(flags&SQLITE_OPEN_MAIN_JOURNAL)
         || kareeroBudgetStat(p,kareeroBudgetJournal,&named)<0 ){
    return SQLITE_CANTOPEN;
  }

  int opened = 0;
  int rc = unixOpen(vfs,path,file,flags,&opened);
  if( rc!=SQLITE_OK ) return rc;
  /* unixOpen may reuse a pooled fd or fall back to read-only. Check its actual
   * fd before SQLite can inspect or recover either file. */
  int actualFd = ((unixFile*)file)->h;
  int mode = fcntl(actualFd,F_GETFL);
  int writable = (opened&SQLITE_OPEN_READWRITE) && mode>=0 && (mode&O_ACCMODE)==O_RDWR;
  int readOnlyJournal = !main && (flags&SQLITE_OPEN_READONLY) && (opened&SQLITE_OPEN_READONLY)
                     && mode>=0 && (mode&O_ACCMODE)==O_RDONLY;
  if( (!writable && !readOnlyJournal)
   || fstat(actualFd,&actual)!=0 || !kareeroPrivate(&actual,0,1)
   || !(main ? kareeroBudgetOriginal(p,&named) : kareeroBudgetStat(p,leaf,&named)==1)
   || !kareeroSame(&actual,&named) ){
    file->pMethods->xClose(file);
    file->pMethods = 0;
    return SQLITE_CANTOPEN;
  }
  if( main ) p->opened = 1;
  if( out ) *out = opened;
  return SQLITE_OK;
}

static int kareeroBudgetAccess(sqlite3_vfs *vfs,const char *path,int flags,int *out){
  const KareeroOrdinaryBudget *p = (KareeroOrdinaryBudget*)vfs;
  const char *leaf = kareeroBudgetName(p,path);
  struct stat named;
  if( !leaf ) return SQLITE_IOERR_ACCESS;
  int present = kareeroBudgetStat(p,leaf,&named);
  if( present<0 || (present && leaf!=kareeroBudgetMain && leaf!=kareeroBudgetJournal)
   || (leaf==kareeroBudgetMain && !kareeroBudgetOriginal(p,&named)) ) return SQLITE_IOERR_ACCESS;
  *out = present && (flags==SQLITE_ACCESS_EXISTS ? named.st_size>0
                 : faccessat(p->directory,leaf,R_OK|W_OK,AT_SYMLINK_NOFOLLOW)==0);
  return SQLITE_OK;
}

static int kareeroBudgetDelete(sqlite3_vfs *vfs,const char *path,int sync){
  const KareeroOrdinaryBudget *p = (KareeroOrdinaryBudget*)vfs;
  struct stat journal;
  if( kareeroBudgetName(p,path)!=kareeroBudgetJournal
   || kareeroBudgetStat(p,kareeroBudgetJournal,&journal)<0 ) return SQLITE_IOERR_DELETE;
  return unixDelete(vfs,path,sync);
}

SQLITE_API int kareero_sqlite_ordinary_budget_register(const char *name,int directory,int leaf,
                                                        KareeroOrdinaryBudget **out){
  struct stat provider;
  sqlite3_vfs *stock = sqlite3_vfs_find("unix");
  *out = 0;
  if( !stock || stock->xOpen!=unixOpen || fstat(directory,&provider)!=0
   || !kareeroPrivate(&provider,1,1) ) return SQLITE_CANTOPEN;
  KareeroOrdinaryBudget *p = sqlite3_malloc(sizeof(*p));
  if( !p ) return SQLITE_NOMEM;
  memset(p,0,sizeof(*p));
  p->name = sqlite3_mprintf("%s",name);
  if( !p->name ){
    sqlite3_free(p);
    return SQLITE_NOMEM;
  }
  p->directory = directory;
  p->leaf = leaf;
  sqlite3_snprintf(sizeof(p->path),p->path,"/proc/self/fd/%d/%s",directory,kareeroBudgetMain);
  /* Do not read stock->pNext: SQLite may concurrently update its VFS list.
   * Keep the v2 callbacks and omit the global system-call controls. */
  p->vfs.iVersion = 2;
  p->vfs.szOsFile = stock->szOsFile;
  p->vfs.mxPathname = stock->mxPathname;
  p->vfs.zName = p->name;
  p->vfs.pAppData = stock->pAppData;
  p->vfs.xFullPathname = kareeroBudgetFullPath;
  p->vfs.xOpen = kareeroBudgetOpen;
  p->vfs.xAccess = kareeroBudgetAccess;
  p->vfs.xDelete = kareeroBudgetDelete;
  p->vfs.xDlOpen = stock->xDlOpen;
  p->vfs.xDlError = stock->xDlError;
  p->vfs.xDlSym = stock->xDlSym;
  p->vfs.xDlClose = stock->xDlClose;
  p->vfs.xRandomness = stock->xRandomness;
  p->vfs.xSleep = stock->xSleep;
  p->vfs.xCurrentTime = stock->xCurrentTime;
  p->vfs.xGetLastError = stock->xGetLastError;
  p->vfs.xCurrentTimeInt64 = stock->xCurrentTimeInt64;
  int rc = sqlite3_vfs_register(&p->vfs,0);
  if( rc!=SQLITE_OK ){
    sqlite3_free(p->name);
    sqlite3_free(p);
  }else{
    *out = p;
  }
  return rc;
}

SQLITE_API void kareero_sqlite_ordinary_budget_release(KareeroOrdinaryBudget *p){
  if( p && sqlite3_vfs_unregister(&p->vfs)==SQLITE_OK ){
    sqlite3_free(p->name);
    sqlite3_free(p);
  }
}
