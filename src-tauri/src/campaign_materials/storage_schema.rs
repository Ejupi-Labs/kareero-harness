//! The exact Materials catalogues accepted by legacy and authored operations.
use super::{APP, Error, SCHEMA, schema_version};
use rusqlite::{Connection, OptionalExtension};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Catalogue {
    Legacy,
    CvDraft,
    CvWording,
    LetterDraft,
    Authored,
    AuthoredFiles,
}

impl Catalogue {
    pub(super) fn has_cv_drafts(self) -> bool {
        self != Self::Legacy
    }

    pub(super) fn has_cv_wording(self) -> bool {
        matches!(self, Self::CvWording | Self::Authored | Self::AuthoredFiles)
    }

    pub(super) fn has_letter_drafts(self) -> bool {
        matches!(
            self,
            Self::LetterDraft | Self::Authored | Self::AuthoredFiles
        )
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
        _ => return Err(Error::StoreUnavailable),
    };
    let sets = [
        (catalogue.has_cv_drafts(), CV_DRAFT_OBJECTS),
        (catalogue.has_cv_wording(), CV_WORDING_OBJECTS),
        (catalogue.has_letter_drafts(), LETTER_DRAFT_OBJECTS),
        (
            catalogue == Catalogue::AuthoredFiles,
            std::slice::from_ref(&LETTER_FILE_CLAIM),
        ),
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
    if matches!(catalogue, Catalogue::Authored | Catalogue::AuthoredFiles) {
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
        Catalogue::AuthoredFiles => return Ok(()),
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
        if catalogue == Catalogue::AuthoredFiles {
            install(&db, &[LETTER_FILE_CLAIM]).unwrap();
        }
        db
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
}
