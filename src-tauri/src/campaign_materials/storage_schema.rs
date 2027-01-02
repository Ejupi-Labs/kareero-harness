//! The exact Materials catalogues accepted by legacy and authored operations.
use super::{APP, Error, SCHEMA, schema_version};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

type Object = (&'static str, &'static str, &'static str, &'static str);
const MATERIAL_REVIEWS: Object = ("table", "material_reviews", "material_reviews", SCHEMA);
const CV_DRAFT_OBJECTS: &[Object] = &[
    (
        "table",
        "cv_drafts",
        "cv_drafts",
        "CREATE TABLE cv_drafts(id TEXT PRIMARY KEY NOT NULL,context_key TEXT NOT NULL,scope_key TEXT NOT NULL UNIQUE,scope TEXT NOT NULL,root TEXT NOT NULL,head TEXT NOT NULL) STRICT",
    ),
    (
        "index",
        "cv_drafts_by_context",
        "cv_drafts",
        "CREATE INDEX cv_drafts_by_context ON cv_drafts(context_key)",
    ),
    (
        "table",
        "cv_draft_revisions",
        "cv_draft_revisions",
        "CREATE TABLE cv_draft_revisions(operation TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,ordinal INTEGER NOT NULL CHECK(ordinal>0),record TEXT NOT NULL,UNIQUE(draft,ordinal)) STRICT",
    ),
    (
        "table",
        "cv_order_saves",
        "cv_order_saves",
        "CREATE TABLE cv_order_saves(admission INTEGER PRIMARY KEY,request TEXT NOT NULL UNIQUE,draft TEXT NOT NULL,payload_digest TEXT NOT NULL,record TEXT NOT NULL,outcome TEXT NOT NULL) STRICT",
    ),
    (
        "index",
        "cv_order_saves_by_draft",
        "cv_order_saves",
        "CREATE INDEX cv_order_saves_by_draft ON cv_order_saves(draft,admission)",
    ),
    (
        "table",
        "cv_draft_file_claims",
        "cv_draft_file_claims",
        "CREATE TABLE cv_draft_file_claims(operation TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,review_digest TEXT NOT NULL) STRICT",
    ),
];
const CV_WORDING_OBJECTS: &[Object] = &[(
    "table",
    "cv_wording_saves",
    "cv_wording_saves",
    "CREATE TABLE cv_wording_saves(request TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,review_digest TEXT NOT NULL,record TEXT NOT NULL,outcome TEXT NOT NULL) STRICT",
)];
const LETTER_DRAFT_OBJECTS: &[Object] = &[
    (
        "table",
        "letter_draft_revisions",
        "letter_draft_revisions",
        "CREATE TABLE letter_draft_revisions(revision TEXT PRIMARY KEY NOT NULL,original TEXT NOT NULL,ordinal INTEGER NOT NULL CHECK(ordinal>0),record TEXT NOT NULL,digest TEXT NOT NULL,UNIQUE(original,ordinal)) STRICT",
    ),
    (
        "table",
        "letter_draft_saves",
        "letter_draft_saves",
        "CREATE TABLE letter_draft_saves(admission INTEGER PRIMARY KEY,request TEXT NOT NULL UNIQUE,original TEXT NOT NULL,intent TEXT NOT NULL,outcome TEXT NOT NULL) STRICT",
    ),
];

const LETTER_FILE_CLAIM: Object = (
    "table",
    "letter_file_claims",
    "letter_file_claims",
    "CREATE TABLE letter_file_claims(request TEXT PRIMARY KEY NOT NULL,original TEXT NOT NULL,revision TEXT NOT NULL,frozen TEXT NOT NULL,binding_digest TEXT NOT NULL,docx BLOB NOT NULL,executor TEXT,receipt TEXT,CHECK(receipt IS NULL OR executor IS NOT NULL)) STRICT",
);

const GRAPHICAL_CV_OBJECTS: &[Object] = &[
    (
        "table",
        "graphical_cv_reviews",
        "graphical_cv_reviews",
        "CREATE TABLE graphical_cv_reviews(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,review_digest TEXT NOT NULL,record TEXT NOT NULL,docx BLOB NOT NULL,claim TEXT,receipt TEXT) STRICT",
    ),
    (
        "index",
        "graphical_cv_reviews_by_goal",
        "graphical_cv_reviews",
        "CREATE INDEX graphical_cv_reviews_by_goal ON graphical_cv_reviews(goal,operation DESC)",
    ),
];

const PHOTO_OBJECTS: &[Object] = &[
    (
        "table",
        "cv_photo_assets",
        "cv_photo_assets",
        "CREATE TABLE cv_photo_assets(asset TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,rgb BLOB NOT NULL) STRICT",
    ),
    (
        "table",
        "cv_photo_edits",
        "cv_photo_edits",
        "CREATE TABLE cv_photo_edits(request TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,ordinal INTEGER NOT NULL,generation TEXT NOT NULL UNIQUE,digest TEXT NOT NULL,record TEXT NOT NULL,UNIQUE(draft,ordinal)) STRICT",
    ),
    (
        "table",
        "cv_photo_heads",
        "cv_photo_heads",
        "CREATE TABLE cv_photo_heads(draft TEXT PRIMARY KEY NOT NULL,ordinal INTEGER NOT NULL,request TEXT NOT NULL,digest TEXT NOT NULL) STRICT",
    ),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Catalogue {
    Legacy,
    CvDraft,
    CvWording,
    LetterDraft,
    Authored,
    AuthoredFiles,
    GraphicalCvs,
    PhotoChoices,
}

impl Catalogue {
    pub(super) fn has_cv_drafts(self) -> bool {
        self != Self::Legacy
    }

    pub(super) fn has_cv_wording(self) -> bool {
        matches!(self, Self::CvWording | Self::Authored) || self.has_letter_files()
    }

    pub(super) fn has_letter_drafts(self) -> bool {
        matches!(self, Self::LetterDraft | Self::Authored) || self.has_letter_files()
    }

    pub(super) fn has_letter_files(self) -> bool {
        self == Self::AuthoredFiles || self.has_graphical_cvs()
    }

    pub(super) fn has_graphical_cvs(self) -> bool {
        self == Self::GraphicalCvs || self.has_photo_choices()
    }

    pub(super) fn has_photo_choices(self) -> bool {
        self == Self::PhotoChoices
    }
}

pub(super) fn recognize(db: &Connection) -> Result<Catalogue, Error> {
    recognize_with_header(db, schema_version(db)?)
}

pub(super) fn recognize_with_header(
    db: &Connection,
    (app, version, count): (i64, i64, i64),
) -> Result<Catalogue, Error> {
    let catalogue = match (app, version, count) {
        (APP, 1, 1) => Catalogue::Legacy,
        (APP, 2, 7) => Catalogue::CvDraft,
        (APP, 3, 8) => Catalogue::CvWording,
        (APP, 3, 9) => Catalogue::LetterDraft,
        (APP, 4, 10) => Catalogue::Authored,
        (APP, 5, 11) => Catalogue::AuthoredFiles,
        (APP, 6, 13) => Catalogue::GraphicalCvs,
        (APP, 7, 16) => Catalogue::PhotoChoices,
        _ => return Err(Error::StoreUnavailable),
    };
    let sets = [
        (catalogue.has_cv_drafts(), CV_DRAFT_OBJECTS),
        (catalogue.has_cv_wording(), CV_WORDING_OBJECTS),
        (catalogue.has_letter_drafts(), LETTER_DRAFT_OBJECTS),
        (
            catalogue.has_letter_files(),
            std::slice::from_ref(&LETTER_FILE_CLAIM),
        ),
        (catalogue.has_graphical_cvs(), GRAPHICAL_CV_OBJECTS),
        (catalogue.has_photo_choices(), PHOTO_OBJECTS),
    ];
    let objects = std::iter::once(MATERIAL_REVIEWS).chain(
        sets.into_iter()
            .filter(|(present, _)| *present)
            .flat_map(|(_, objects)| objects.iter().copied()),
    );
    for (expected_type, name, expected_table, expected_sql) in objects {
        let actual: Option<(String, String, String)> = db
            .query_row(
                "SELECT type,tbl_name,sql FROM sqlite_schema WHERE name=? AND sql IS NOT NULL",
                [name],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|_| Error::StoreUnavailable)?;
        let matches = actual.as_ref().is_some_and(|(kind, table, sql)| {
            kind == expected_type && table == expected_table && sql == expected_sql
        });
        if !matches {
            return Err(Error::StoreUnavailable);
        }
    }
    Ok(catalogue)
}

fn install(db: &Connection, objects: &[Object]) -> Result<(), Error> {
    for (_, _, _, ddl) in objects {
        db.execute(ddl, []).map_err(|_| Error::StoreUnavailable)?;
        #[cfg(test)]
        super::draft_order::tests::interrupt_after_first_materials_ddl_if_requested(db);
    }
    Ok(())
}

pub(super) fn ensure_cv_drafts(
    db: &Connection,
    before_upgrade: impl FnOnce() -> Result<(), Error>,
) -> Result<bool, Error> {
    if recognize(db)?.has_cv_drafts() {
        return Ok(false);
    }
    before_upgrade()?;
    install(db, CV_DRAFT_OBJECTS)?;
    db.pragma_update(None, "user_version", 2)
        .map_err(|_| Error::StoreUnavailable)?;
    Ok(true)
}

/// The caller has already checked its own new intent in this immediate transaction.
/// Adding the missing tables and setting the version commit with that same admission.
pub(super) fn enable_authored_drafts(db: &Connection) -> Result<(), Error> {
    let catalogue = recognize(db)?;
    if !catalogue.has_cv_drafts() {
        return Err(Error::StoreUnavailable);
    }
    if catalogue == Catalogue::Authored || catalogue.has_letter_files() {
        return Ok(());
    }
    if !catalogue.has_cv_wording() {
        install(db, CV_WORDING_OBJECTS)?;
    }
    if !catalogue.has_letter_drafts() {
        install(db, LETTER_DRAFT_OBJECTS)?;
    }
    db.pragma_update(None, "user_version", 4)
        .map_err(|_| Error::StoreUnavailable)?;
    if recognize(db)? != Catalogue::Authored {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

/// Only admission of a new exact file operation may call this, inside its head-bound transaction.
pub(super) fn enable_letter_file_claims(db: &Connection) -> Result<(), Error> {
    match recognize(db)? {
        Catalogue::AuthoredFiles | Catalogue::GraphicalCvs | Catalogue::PhotoChoices => {
            return Ok(());
        }
        Catalogue::LetterDraft => enable_authored_drafts(db)?,
        Catalogue::Authored => (),
        _ => return Err(Error::ReviewUnavailable),
    }
    install(db, std::slice::from_ref(&LETTER_FILE_CLAIM))?;
    db.pragma_update(None, "user_version", 5)
        .map_err(|_| Error::StoreUnavailable)?;
    if recognize(db)? != Catalogue::AuthoredFiles {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

/// The first deliberate graphical review owns this migration and its rollback.
pub(super) fn enable_graphical_cvs(db: &Connection) -> Result<(), Error> {
    let catalogue = recognize(db)?;
    if catalogue.has_graphical_cvs() {
        return Ok(());
    }
    if db.is_autocommit() || !catalogue.has_cv_drafts() {
        return Err(Error::ReviewUnavailable);
    }
    enable_authored_drafts(db)?;
    enable_letter_file_claims(db)?;
    install(db, GRAPHICAL_CV_OBJECTS)?;
    db.pragma_update(None, "user_version", 6)
        .map_err(|_| Error::StoreUnavailable)?;
    if recognize(db)? != Catalogue::GraphicalCvs {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

/// Called only from the accepted edit transaction, after checking the exact draft.
pub(super) fn enable_photo_choices(db: &Connection) -> Result<(), Error> {
    if db.is_autocommit() {
        return Err(Error::ReviewUnavailable);
    }
    if recognize(db)?.has_photo_choices() {
        return Ok(());
    }
    enable_graphical_cvs(db)?;
    install(db, PHOTO_OBJECTS)?;
    db.pragma_update(None, "user_version", 7)
        .map_err(|_| Error::StoreUnavailable)?;
    if recognize(db)? != Catalogue::PhotoChoices {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

fn require_unused(db: &Connection, query: &str, id: Uuid) -> Result<(), Error> {
    let used: bool = db
        .query_row(query, [id.to_string()], |row| row.get(0))
        .map_err(|_| Error::StoreUnavailable)?;
    if used {
        return Err(Error::RequestConflict);
    }
    Ok(())
}

/// All ordinary readers enter through the checked catalogue. A read of an
/// earlier revision can occur many times while its ancestry is being proved.
pub(super) fn require_no_graphical_review(db: &Connection, id: Uuid) -> Result<(), Error> {
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| Error::StoreUnavailable)?;
    match version {
        1..=5 => Ok(()),
        7 => require_unused(
            db,
            "SELECT EXISTS(SELECT 1 FROM graphical_cv_reviews WHERE operation=?1) OR EXISTS(SELECT 1 FROM cv_photo_edits WHERE request=?1)",
            id,
        ),
        6 => require_unused(
            db,
            "SELECT EXISTS(SELECT 1 FROM graphical_cv_reviews WHERE operation=?1)",
            id,
        ),
        _ => Err(Error::StoreUnavailable),
    }
}

/// A pending edit reserves its identifier even before a material row exists.
/// Run inside the same snapshot as the graphical admission or historical read.
pub(super) fn require_no_other_graphical_owner(db: &Connection, id: Uuid) -> Result<(), Error> {
    let catalogue = recognize(db)?;
    if catalogue.has_photo_choices() {
        require_unused(
            db,
            "SELECT EXISTS(SELECT 1 FROM cv_photo_edits WHERE request=?1)",
            id,
        )?;
    }
    require_unused(
        db,
        "SELECT EXISTS(SELECT 1 FROM material_reviews WHERE operation=?1)",
        id,
    )?;
    if catalogue.has_cv_drafts() {
        require_unused(
            db,
            "SELECT EXISTS(SELECT 1 FROM cv_draft_revisions WHERE operation=?1)
            OR EXISTS(SELECT 1 FROM cv_draft_file_claims WHERE operation=?1)
            OR EXISTS(SELECT 1 FROM cv_order_saves WHERE request=?1)",
            id,
        )?;
    }
    if catalogue.has_cv_wording() {
        require_unused(
            db,
            "SELECT EXISTS(SELECT 1 FROM cv_wording_saves WHERE request=?1)",
            id,
        )?;
    }
    if catalogue.has_letter_drafts() {
        require_unused(
            db,
            "SELECT EXISTS(SELECT 1 FROM letter_draft_revisions WHERE revision=?1)
            OR EXISTS(SELECT 1 FROM letter_draft_saves WHERE request=?1)",
            id,
        )?;
    }
    if catalogue.has_letter_files() {
        require_unused(
            db,
            "SELECT EXISTS(SELECT 1 FROM letter_file_claims WHERE request=?1)",
            id,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_catalogue(catalogue: Catalogue) -> Connection {
        let db = Connection::open_in_memory().unwrap();
        let version = match catalogue {
            Catalogue::Legacy => 1,
            Catalogue::CvDraft => 2,
            Catalogue::CvWording | Catalogue::LetterDraft => 3,
            Catalogue::Authored => 4,
            Catalogue::AuthoredFiles => 5,
            Catalogue::GraphicalCvs => 6,
            Catalogue::PhotoChoices => 7,
        };
        db.pragma_update(None, "application_id", APP).unwrap();
        db.pragma_update(None, "user_version", version).unwrap();
        install(&db, &[MATERIAL_REVIEWS]).unwrap();
        if catalogue.has_cv_drafts() {
            install(&db, CV_DRAFT_OBJECTS).unwrap();
        }
        if catalogue.has_cv_wording() {
            install(&db, CV_WORDING_OBJECTS).unwrap();
        }
        if catalogue.has_letter_drafts() {
            install(&db, LETTER_DRAFT_OBJECTS).unwrap();
        }
        if catalogue.has_letter_files() {
            install(&db, &[LETTER_FILE_CLAIM]).unwrap();
        }
        if catalogue.has_graphical_cvs() {
            install(&db, GRAPHICAL_CV_OBJECTS).unwrap();
        }
        if catalogue.has_photo_choices() {
            install(&db, PHOTO_OBJECTS).unwrap();
        }
        db
    }

    #[test]
    fn a_leftover_is_rolled_back_for_the_version_of_every_catalogue_and_no_other() {
        use Catalogue::*;
        let mut versions: Vec<i64> = [
            Legacy,
            CvDraft,
            CvWording,
            LetterDraft,
            Authored,
            AuthoredFiles,
            GraphicalCvs,
            PhotoChoices,
        ]
        .into_iter()
        .map(|catalogue| schema_version(&empty_catalogue(catalogue)).unwrap().1)
        .collect();
        versions.dedup();
        assert_eq!(versions, super::super::VERSIONS);
    }

    /// One invented row for each table a layout can hold.
    const ROWS: &[(&str, &str)] = &[
        (
            "material_reviews",
            "('a','goal','review','draft','token','record',X'010203','content',1)",
        ),
        ("cv_drafts", "('a','context','scope','scope','root','head')"),
        ("cv_draft_revisions", "('a','d',1,'r')"),
        ("cv_order_saves", "(1,'a','d','p','r','o')"),
        ("cv_draft_file_claims", "('a','d','r')"),
        ("cv_wording_saves", "('a','d','p','r','o')"),
        ("letter_draft_revisions", "('a','l',1,'r','p')"),
        ("letter_draft_saves", "(1,'a','l','i','o')"),
        (
            "letter_file_claims",
            "('a','l','v','f','b',X'00',NULL,NULL)",
        ),
        (
            "graphical_cv_reviews",
            "('a','g','d','r',X'0102',NULL,NULL)",
        ),
    ];

    fn rows(db: &Connection, table: &str) -> Vec<Vec<rusqlite::types::Value>> {
        let mut statement = db
            .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
            .unwrap();
        let columns = statement.column_count();
        statement
            .query_map([], |row| {
                (0..columns).map(|column| row.get(column)).collect()
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn every_earlier_layout_keeps_every_row_when_upgraded() {
        for shape in [
            Catalogue::Legacy,
            Catalogue::CvDraft,
            Catalogue::CvWording,
            Catalogue::LetterDraft,
            Catalogue::Authored,
            Catalogue::AuthoredFiles,
            Catalogue::GraphicalCvs,
        ] {
            let mut db = empty_catalogue(shape);
            let mut earlier = Vec::new();
            for (table, values) in ROWS {
                let present: bool = db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?)",
                        [table],
                        |row| row.get(0),
                    )
                    .unwrap();
                if present {
                    db.execute(&format!("INSERT INTO {table} VALUES{values}"), [])
                        .unwrap();
                    earlier.push((*table, rows(&db, table)));
                }
            }
            // A layout adds tables, and every one of them has a row here.
            let tables: i64 = db
                .query_row(
                    "SELECT count(*) FROM sqlite_schema WHERE type='table'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(usize::try_from(tables).unwrap(), earlier.len());
            let tx = db.transaction().unwrap();
            ensure_cv_drafts(&tx, || Ok(())).unwrap();
            enable_authored_drafts(&tx).unwrap();
            enable_letter_file_claims(&tx).unwrap();
            enable_graphical_cvs(&tx).unwrap();
            enable_photo_choices(&tx).unwrap();
            tx.commit().unwrap();
            assert_eq!(recognize(&db), Ok(Catalogue::PhotoChoices));
            for (table, kept) in earlier {
                assert!(rows(&db, table) == kept, "an upgrade changed {table}");
            }
        }
    }

    #[test]
    fn each_closed_catalogue_requires_exact_type_owner_sql_version_and_object_count() {
        for (shape, count) in [
            (Catalogue::Legacy, 1),
            (Catalogue::CvDraft, 7),
            (Catalogue::CvWording, 8),
            (Catalogue::LetterDraft, 9),
            (Catalogue::Authored, 10),
            (Catalogue::AuthoredFiles, 11),
            (Catalogue::GraphicalCvs, 13),
            (Catalogue::PhotoChoices, 16),
        ] {
            let db = empty_catalogue(shape);
            assert_eq!(recognize(&db), Ok(shape));
            assert_eq!(schema_version(&db).unwrap().2, count);
            db.pragma_update(None, "application_id", APP + 1).unwrap();
            assert_eq!(recognize(&db), Err(Error::StoreUnavailable));
        }
        for (shape, table, column) in [
            (Catalogue::CvWording, CV_WORDING_OBJECTS[0], "outcome TEXT"),
            (
                Catalogue::LetterDraft,
                LETTER_DRAFT_OBJECTS[1],
                "intent TEXT",
            ),
        ] {
            let db = empty_catalogue(shape);
            db.execute(&format!("DROP TABLE {}", table.1), []).unwrap();
            db.execute(&table.3.replace(column, &column.replace("TEXT", "ANY")), [])
                .unwrap();
            assert_eq!(schema_version(&db).unwrap().1, 3);
            assert_eq!(recognize(&db), Err(Error::StoreUnavailable));
        }
        let db = empty_catalogue(Catalogue::Authored);
        db.pragma_update(None, "user_version", 3).unwrap();
        assert_eq!(recognize(&db), Err(Error::StoreUnavailable));
    }

    #[test]
    fn only_a_committed_photo_change_extends_an_existing_draft() {
        for old in [
            Catalogue::CvDraft,
            Catalogue::CvWording,
            Catalogue::LetterDraft,
            Catalogue::Authored,
            Catalogue::AuthoredFiles,
            Catalogue::GraphicalCvs,
        ] {
            let mut db = empty_catalogue(old);
            assert!(enable_photo_choices(&db).is_err());
            {
                let tx = db.transaction().unwrap();
                enable_photo_choices(&tx).unwrap();
                assert_eq!(recognize(&tx), Ok(Catalogue::PhotoChoices));
            }
            assert_eq!(recognize(&db), Ok(old));
            let tx = db.transaction().unwrap();
            enable_photo_choices(&tx).unwrap();
            tx.commit().unwrap();
            assert!(recognize(&db).unwrap().has_photo_choices());
            let id = Uuid::new_v4();
            db.execute(
                "INSERT INTO cv_photo_edits VALUES(?,'a',1,'g','d','r')",
                [id.to_string()],
            )
            .unwrap();
            assert!(matches!(
                require_no_graphical_review(&db, id),
                Err(Error::RequestConflict)
            ));
            assert!(matches!(
                require_no_other_graphical_owner(&db, id),
                Err(Error::RequestConflict)
            ));
            db.execute_batch("ALTER TABLE cv_photo_assets ADD COLUMN path TEXT")
                .unwrap();
            assert_eq!(recognize(&db), Err(Error::StoreUnavailable));
        }
    }

    #[test]
    fn graphical_review_upgrades_only_with_its_transaction_and_preserves_every_earlier_shape() {
        for shape in [
            Catalogue::CvDraft,
            Catalogue::CvWording,
            Catalogue::LetterDraft,
            Catalogue::Authored,
            Catalogue::AuthoredFiles,
        ] {
            let mut db = empty_catalogue(shape);
            let id = uuid::Uuid::new_v4();
            db.execute(
                "INSERT INTO material_reviews VALUES(?1,'goal','review','draft','token','record',X'010203','content',1)",
                [id.to_string()],
            ).unwrap();
            {
                let tx = db.transaction().unwrap();
                enable_graphical_cvs(&tx).unwrap();
                assert_eq!(recognize(&tx), Ok(Catalogue::GraphicalCvs));
                tx.rollback().unwrap();
            }
            assert_eq!(recognize(&db), Ok(shape));
            let tx = db.transaction().unwrap();
            enable_graphical_cvs(&tx).unwrap();
            enable_authored_drafts(&tx).unwrap();
            enable_letter_file_claims(&tx).unwrap();
            enable_graphical_cvs(&tx).unwrap();
            tx.commit().unwrap();
            assert_eq!(recognize(&db), Ok(Catalogue::GraphicalCvs));
            let before: (String, Vec<u8>, i64) = db
                .query_row(
                    "SELECT record,docx,save_attempted FROM material_reviews WHERE operation=?",
                    [id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .unwrap();
            assert_eq!(before, ("record".to_owned(), vec![1, 2, 3], 1));
            assert_eq!(
                require_no_other_graphical_owner(&db, id),
                Err(Error::RequestConflict)
            );
            db.pragma_update(None, "user_version", 7).unwrap();
            assert_eq!(recognize(&db), Err(Error::StoreUnavailable));
        }
    }

    #[test]
    fn a_graphical_operation_cannot_reuse_a_letter_or_cv_request_in_either_direction() {
        let db = empty_catalogue(Catalogue::GraphicalCvs);
        for statement in [
            "INSERT INTO cv_order_saves VALUES(NULL,?1,'d','p','r','o')",
            "INSERT INTO cv_wording_saves VALUES(?1,'d','p','r','o')",
            "INSERT INTO cv_draft_revisions VALUES(?1,'d',1,'r')",
            "INSERT INTO cv_draft_file_claims VALUES(?1,'d','r')",
            "INSERT INTO letter_draft_revisions VALUES(?1,'l',1,'r','p')",
            "INSERT INTO letter_draft_saves VALUES(NULL,?1,'l','r','o')",
            "INSERT INTO letter_file_claims VALUES(?1,'l','v','r','p',X'00',NULL,NULL)",
        ] {
            let id = uuid::Uuid::new_v4();
            require_no_other_graphical_owner(&db, id).unwrap();
            db.execute(statement, [id.to_string()]).unwrap();
            assert_eq!(
                require_no_other_graphical_owner(&db, id),
                Err(Error::RequestConflict)
            );
        }
        let id = uuid::Uuid::new_v4();
        db.execute(
            "INSERT INTO graphical_cv_reviews VALUES(?1,'g','d','r',X'0102',NULL,NULL)",
            [id.to_string()],
        )
        .unwrap();
        assert_eq!(
            require_no_graphical_review(&db, id),
            Err(Error::RequestConflict)
        );
        require_no_graphical_review(&db, uuid::Uuid::new_v4()).unwrap();
        db.execute("DROP INDEX graphical_cv_reviews_by_goal", [])
            .unwrap();
        assert_eq!(recognize(&db), Err(Error::StoreUnavailable));
    }
}
