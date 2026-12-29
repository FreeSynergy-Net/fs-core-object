//! The two tables the member words own, registered with the store the first time a member word writes: the NAMES of a folder (one row per
//! member that has a parent, unique by (name space, parent, compare key), so a folder, a file and a link of one folder share one namespace
//! when their kinds name the same space) and the SEQUENCE of a tree (one counter per root, which every move of a folder reads and bumps, so
//! two crossing moves cannot both pass the cycle check).
//!
//! Pattern: a host-owned domain, registered lazily (`OnceCell`); Unit rows and readings built here, never by the words themselves.

use fs_core_objects_store::codec::{id_value, int, text};
use fs_core_objects_store::spec::Logical::{Int, Ref, Text};
use fs_core_objects_store::{Col, Domain, Reading, RowWrite, Step, Table};
use fs_core_value::ObjectId;

use crate::{ObjectHost, Refusal};

const CONSTRAINTS: &[&str] = &[
    "PRIMARY KEY (id)",
    "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
];

/// The names of the members: `id` and `object` are the member's own id.
pub(crate) const NAME: Table = Table {
    name: "fs_member_name",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("space", Text),
        Col::req("parent", Ref),
        Col::req("name_key", Text),
    ],
    constraints: CONSTRAINTS,
    indexes: &[
        "CREATE UNIQUE INDEX fs_member_name_unique ON fs_member_name (space, parent, name_key)",
    ],
};

/// The sequence of a tree: `id` and `object` are the root's id.
pub(crate) const ROOT: Table = Table {
    name: "fs_member_root",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("seq", Int),
    ],
    constraints: CONSTRAINTS,
    indexes: &[],
};

/// What the host knows about its member keys, by name: `icu4x` is the release of the Unicode data the stored compare keys were made with.
pub(crate) const META: Table = Table {
    name: "fs_member_meta",
    cols: &[Col::req("name", Text), Col::req("value", Text)],
    constraints: &["PRIMARY KEY (name)"],
    indexes: &[],
};

static DOMAIN: Domain = Domain::new(
    "fs_member",
    "the names, the sequences and the key release of the trees of members",
    &[NAME, ROOT, META],
    &[Step::Create(&[NAME, ROOT, META])],
);

/// The row of a member's name in its folder.
pub(crate) fn name_row<'a>(
    member: ObjectId,
    space: &str,
    parent: ObjectId,
    key: &str,
) -> RowWrite<'a> {
    RowWrite {
        table: &NAME,
        key: &["id"],
        values: vec![
            id_value(member),
            id_value(member),
            text(space),
            id_value(parent),
            text(key),
        ],
    }
}

/// The write of the next sequence of a tree, and the reading the write relies on.
pub(crate) fn bump<'a>(root: ObjectId, seen: Option<i64>) -> (RowWrite<'a>, Reading<'a>) {
    let row = RowWrite {
        table: &ROOT,
        key: &["id"],
        values: vec![id_value(root), id_value(root), int(seen.unwrap_or(0) + 1)],
    };
    let reading = Reading {
        table: &ROOT,
        id: root,
        column: "seq",
        value: seen,
    };
    (row, reading)
}

impl ObjectHost {
    /// Registers the two tables once per host.
    pub(crate) async fn member_tables(&self, now: i64) -> Result<(), Refusal> {
        self.member_tables
            .get_or_try_init(|| async {
                self.store
                    .register_module_domain(&DOMAIN, now)
                    .await
                    .map_err(|_| Refusal::Unavailable)?;
                self.check_key_release().await
            })
            .await?;
        Ok(())
    }

    /// A refusal as the member words answer it: a taken name says whether the one that holds it is in the trash (`name-in-trash`, so the
    /// person can restore or purge it), any other refusal stays what it is.
    pub(crate) async fn name_refusal(
        &self,
        e: Refusal,
        space: &str,
        parent: Option<ObjectId>,
        key: &str,
    ) -> Refusal {
        let e = crate::members::name_taken(e);
        let (Refusal::NameTaken, Some(parent)) = (&e, parent) else {
            return e;
        };
        let c = self.store.read().await;
        let sql = "SELECT 1 FROM fs_member_name n JOIN objects o ON o.id = n.object \
                   WHERE n.space = ? AND n.parent = ? AND n.name_key = ? AND o.deleted IS NOT NULL";
        let params = vec![text(space), id_value(parent), text(key)];
        match c.query(sql, params).await {
            Ok(rows) if !rows.is_empty() => Refusal::NameInTrash,
            _ => e,
        }
    }

    /// The sequence of the tree of `root` as it is now (`None` = no move has been made in it yet).
    pub(crate) async fn tree_seq(&self, root: ObjectId) -> Result<Option<i64>, Refusal> {
        let c = self.store.read().await;
        let rows = c
            .query(
                "SELECT seq FROM fs_member_root WHERE id = ?",
                vec![id_value(root)],
            )
            .await?;
        rows.first()
            .map(|r| fs_core_objects_store::codec::get_int(r, 0).map_err(Refusal::from))
            .transpose()
    }
}
