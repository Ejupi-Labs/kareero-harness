use super::*;
use rusqlite::{OptionalExtension, params};

const PUBLICATION_LIMIT: usize = 16 * 1024;

#[test]
fn stored_text_blob_null_and_missing_rows_keep_their_distinct_byte_counts() {
    let store = StoreFixture::new();
    let writer = Connection::open(store.path()).unwrap();
    writer
        .execute_batch("CREATE TABLE sample (id INTEGER PRIMARY KEY, payload)")
        .unwrap();
    for (id, payload) in [
        (1, "a".repeat(PUBLICATION_LIMIT - 1)),
        (2, "a".repeat(PUBLICATION_LIMIT)),
        (3, "a".repeat(PUBLICATION_LIMIT + 1)),
        (4, "é".repeat(PUBLICATION_LIMIT / 2 - 1) + "x"),
        (5, "é".repeat(PUBLICATION_LIMIT / 2)),
        (6, "é".repeat(PUBLICATION_LIMIT / 2) + "x"),
    ] {
        writer
            .execute("INSERT INTO sample VALUES (?1,?2)", params![id, payload])
            .unwrap();
    }
    writer
        .execute_batch("INSERT INTO sample VALUES (7,x'00C3A900'),(8,NULL),(9,x''),(10,'')")
        .unwrap();
    drop(writer);
    let bytes = fs::read(store.path()).unwrap();
    read_snapshot(store.store(), || true, |db| -> Result<(), PrivateStoreUnavailable> {
        let mut lengths=db.prepare("SELECT typeof(payload),length(payload),octet_length(payload) FROM sample WHERE id=?1")?;
        let mut row = |id:i64| lengths.query_row([id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<i64>>(1)?,r.get::<_,Option<i64>>(2)?))).optional();
        let limit=PUBLICATION_LIMIT as i64;
        for (id,kind,characters,bytes) in [
            (1,"text",limit-1,limit-1),(2,"text",limit,limit),(3,"text",limit+1,limit+1),
            (4,"text",limit/2,limit-1),(5,"text",limit/2,limit),(6,"text",limit/2+1,limit+1),
            (7,"blob",4,4),(9,"blob",0,0),(10,"text",0,0),
        ] { assert_eq!(row(id)?,Some((kind.to_owned(),Some(characters),Some(bytes)))); }
        assert_eq!(row(8)?, Some(("null".into(),None,None)));
        assert_eq!(row(11)?, None);
        Ok(())
    }).unwrap();
    assert_eq!(fs::read(store.path()).unwrap(), bytes);
    assert_eq!(
        fs::read_dir(store.path().parent().unwrap())
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn an_oversized_multibyte_publication_is_held_before_payload_decoding() {
    let store = StoreFixture::new();
    let writer = Connection::open(store.path()).unwrap();
    writer
        .execute_batch("CREATE TABLE publication (id INTEGER PRIMARY KEY, payload TEXT NOT NULL)")
        .unwrap();
    let exact = "é".repeat(PUBLICATION_LIMIT / 2);
    let over = exact.clone() + "x";
    writer
        .execute(
            "INSERT INTO publication VALUES (1,?1),(2,?2)",
            params![exact, over],
        )
        .unwrap();
    drop(writer);
    let bytes = fs::read(store.path()).unwrap();
    let decodes = Cell::new(0);
    let scan = |id: i64| {
        read_snapshot(
            store.store(),
            || true,
            |db| {
                let size: i64 = db.query_row(
                    "SELECT octet_length(payload) FROM publication WHERE id=?1",
                    [id],
                    |row| row.get(0),
                )?;
                if !(0..=PUBLICATION_LIMIT as i64).contains(&size) {
                    return Err(PrivateStoreUnavailable);
                }
                db.query_row("SELECT payload FROM publication WHERE id=?1", [id], |row| {
                    decodes.set(decodes.get() + 1);
                    row.get::<_, String>(0)
                })
                .map_err(PrivateStoreUnavailable::from)
            },
        )
    };
    assert_eq!(scan(2), Err(PrivateStoreUnavailable));
    assert_eq!(decodes.get(), 0);
    assert_eq!(scan(1), Ok(exact));
    assert_eq!(decodes.get(), 1);
    assert_eq!(fs::read(store.path()).unwrap(), bytes);
    assert_eq!(
        fs::read_dir(store.path().parent().unwrap())
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn a_byte_length_query_preserves_existing_scalars_and_cannot_write_or_change_journal_mode() {
    let store = StoreFixture::new();
    let bytes = fs::read(store.path()).unwrap();
    read_snapshot(store.store(),||true,|db| -> Result<(),PrivateStoreUnavailable> {
        let supported:bool=db.query_row("SELECT count(*)=1 AND min(value)=41 AND max(value)=41 AND sum(value)=41
            AND length('é')=1 AND octet_length('é')=2 AND typeof(value)='integer'
            AND coalesce(NULL,value)=41 AND hex(x'00AA')='00AA' AND instr(substr('abc',2),'c')=2 FROM endpoint",[],|row|row.get(0))?;
        assert!(supported);
        assert!(db.prepare("SELECT upper('unchanged')").is_err());
        assert_eq!(db.execute("UPDATE endpoint SET value=42",[]).unwrap_err().sqlite_error_code(),
            Some(ErrorCode::AuthorizationForStatementDenied));
        assert!(db.pragma_update(None,"journal_mode","WAL").is_err());
        assert_eq!(value(db)?,41);
        Ok(())
    }).unwrap();
    assert_eq!(fs::read(store.path()).unwrap(), bytes);
    assert_eq!(
        fs::read_dir(store.path().parent().unwrap())
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn a_stored_byte_count_cannot_be_released_against_a_replacement_with_identical_values() {
    let store = StoreFixture::new();
    let path = store.path();
    let alternate = store.temporary.path().join("another.sqlite3");
    let original = store.temporary.path().join("original.sqlite3");
    fs::copy(&path, &alternate).unwrap();
    let bytes = fs::read(&path).unwrap();
    let observed = Cell::new(None);
    let result = read_snapshot(
        store.store(),
        || true,
        |db| -> Result<i64, PrivateStoreUnavailable> {
            let length = db.query_row("SELECT octet_length(value) FROM endpoint", [], |r| {
                r.get::<_, i64>(0)
            })?;
            observed.set(Some(length));
            fs::rename(&path, &original).unwrap();
            fs::rename(&alternate, &path).unwrap();
            Ok(length)
        },
    );
    assert_eq!(observed.get(), Some(2));
    assert_eq!(result, Err(PrivateStoreUnavailable));
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(fs::read(original).unwrap(), bytes);
    assert_eq!(
        fs::read_dir(store.path().parent().unwrap())
            .unwrap()
            .count(),
        1
    );
}
