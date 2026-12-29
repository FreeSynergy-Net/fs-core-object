//! The layered kind (H1): the description is checked once, a generic create makes an `own` entry held by the person, one entry per slot,
//! layer and holder, and the layer columns are never a generic word's to write.
//!
//! Pattern: Test double by hand - a shipped entry is written with the host's own trusted create, as the install path is another head.

#![allow(clippy::many_single_char_names)]

use crate::extra::Extra;
use crate::layer::{LayerSpec, SHIPPED_HOLDER};
use crate::support::{As, me, person};
use crate::{KindData, ObjectHost};
use fs_core_objects_store::spec::Logical::{Enum, Int, Iri, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};

const T0: i64 = 1_794_823_200_000;

macro_rules! entry_table {
    ($name:ident, $table:literal, $indexes:expr) => {
        pub(crate) const $name: Table = Table {
            name: $table,
            cols: &[
                Col::req("id", Ref),
                Col::req("object", Ref),
                Col::req("title", Text),
                Col::req("layer", Enum(&["shipped", "installation", "own"])),
                Col::req("holder", Iri),
                Col::opt("base", Ref),
                Col::opt("base_revision", Int),
                Col::opt("origin", Text),
                Col::opt("origin_version", Text),
            ],
            constraints: &[
                "PRIMARY KEY (id)",
                "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
            ],
            indexes: $indexes,
        };
    };
}

entry_table!(
    ENTRY,
    "lay_entry",
    &["CREATE UNIQUE INDEX lay_entry_unique ON lay_entry (title, layer, holder)"]
);
entry_table!(BARE, "lay_bare", &[]);
const STEP: Table = Table {
    name: "lay_step",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("position", Int),
        Col::req("rank", Text),
        Col::req("label", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &["CREATE UNIQUE INDEX lay_step_rank_unique ON lay_step (object, rank)"],
};
const DOMAIN: Domain = Domain::new(
    "lay",
    "lay",
    &[ENTRY, BARE, STEP],
    &[Step::Create(&[ENTRY, BARE, STEP])],
);

fn spec() -> LayerSpec {
    LayerSpec::new([
        "layer",
        "holder",
        "base",
        "base_revision",
        "origin",
        "origin_version",
    ])
}

pub(crate) fn shelf(table: &'static Table) -> KindData {
    let mut kind = KindData::new("Slot", table, "title")
        .layered(spec())
        .part(crate::PartSpec::new("step", &STEP, 3))
        .secure();
    kind.name_columns = vec!["title".to_owned()];
    kind
}

pub(crate) async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(store, vec![shelf(&ENTRY)]).unwrap()
}

pub(crate) fn title(t: &str) -> Vec<(String, String)> {
    vec![("title".to_owned(), t.to_owned())]
}

fn field(row: &crate::RecordRow, name: &str) -> String {
    row.values
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_layered_kind_names_its_slot_is_secure_and_has_the_unique_index() {
    let code = |k: KindData| crate::check_kinds(&[k]).unwrap_err().code();
    let mut no_name = shelf(&ENTRY);
    no_name.name_columns.clear();
    assert_eq!(code(no_name), "layered-needs-name");
    let mut insecure = shelf(&ENTRY);
    insecure.secure = false;
    assert_eq!(code(insecure), "layered-needs-secure");
    assert_eq!(code(shelf(&BARE)), "layered-index-missing");
    let wrong = KindData::new("Slot", &ENTRY, "title").layered(LayerSpec::new([
        "title",
        "holder",
        "base",
        "base_revision",
        "origin",
        "origin_version",
    ]));
    assert_eq!(code(wrong), "layer-spec-wrong");
    crate::check_kinds(&[shelf(&ENTRY)]).unwrap();
}

#[tokio::test]
async fn a_generic_create_makes_an_own_entry_held_by_the_person_and_one_per_slot() {
    let h = host().await;
    let first = h
        .create_as("Slot", &title("install-module"), 1, T0)
        .await
        .unwrap();
    let page = h.list_as("Slot", 1, None, 10).await.unwrap();
    assert_eq!(field(&page.records[0], "layer"), "own");
    assert_eq!(field(&page.records[0], "holder"), person(1).canonical());
    assert_eq!(page.records[0].id, first.id);
    let again = h
        .create_as("Slot", &title("install-module"), 1, T0 + 1)
        .await;
    assert_eq!(again.unwrap_err().code(), "copy-exists");
    h.create_as("Slot", &title("install-module"), 2, T0 + 2)
        .await
        .unwrap();
    h.create_as("Slot", &title("other-slot"), 1, T0 + 3)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_layer_columns_are_never_a_generic_words_to_write() {
    let h = host().await;
    for name in [
        "layer",
        "holder",
        "base",
        "base-revision",
        "origin",
        "origin-version",
    ] {
        let mut given = title("x");
        given.push((name.to_owned(), "own".to_owned()));
        let r = h.create_as("Slot", &given, 1, T0).await;
        assert_eq!(r.unwrap_err().code(), "field-read-only", "{name}");
    }
    let made = h.create_as("Slot", &title("x"), 1, T0).await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let given = [("layer".to_owned(), "shipped".to_owned())];
    let r = h.update("Slot", made.id, 1, &given, &g, T0 + 1).await;
    assert_eq!(r.unwrap_err().code(), "field-read-only");
}

#[tokio::test]
async fn a_slot_holds_one_shipped_entry_and_the_layers_do_not_collide() {
    let h = host().await;
    let l = spec();
    let ship = |origin: &'static str| {
        let h = &h;
        let l = l.clone();
        async move {
            let mut given = title("install-module");
            given.push(("layer".to_owned(), "shipped".to_owned()));
            given.push(("holder".to_owned(), SHIPPED_HOLDER.to_owned()));
            given.push(("origin".to_owned(), origin.to_owned()));
            let actor = crate::caller::person(me(1).write().unwrap().call()).unwrap();
            h.create_trusted("Slot", &given, &actor, T0, &l.trusted(), Extra::default())
                .await
                .map_err(|e| crate::layer::copy_exists(e, &shelf(&ENTRY)))
        }
    };
    ship("package-a").await.unwrap();
    assert_eq!(ship("package-b").await.unwrap_err().code(), "copy-exists");
    h.create_as("Slot", &title("install-module"), 1, T0 + 1)
        .await
        .unwrap();
}

#[tokio::test]
async fn only_the_slot_index_makes_a_copy_exists_and_the_index_is_read_by_its_columns() {
    use crate::Refusal;
    use fs_core_objects_store::Problem;
    let other = Refusal::Invalid(vec![Problem {
        field: "store".to_owned(),
        reason: "UNIQUE constraint failed: lay_entry.(origin)".to_owned(),
    }]);
    assert_eq!(
        crate::layer::copy_exists(other.clone(), &shelf(&ENTRY)),
        other
    );
    let slot = Refusal::Invalid(vec![Problem {
        field: "store".to_owned(),
        reason: "UNIQUE constraint failed: lay_entry.(title, layer, holder)".to_owned(),
    }]);
    assert_eq!(
        crate::layer::copy_exists(slot, &shelf(&ENTRY)).code(),
        "copy-exists"
    );
}

#[tokio::test]
async fn an_index_over_other_columns_or_a_longer_list_is_not_the_slot_index() {
    entry_table!(
        SHORT,
        "lay_short",
        &["CREATE UNIQUE INDEX lay_short_unique ON lay_short (title, holder)"]
    );
    entry_table!(
        EXTRA,
        "lay_extra",
        &["CREATE UNIQUE INDEX lay_extra_unique ON lay_extra (title, layer, holder, origin)"]
    );
    entry_table!(
        PLAIN,
        "lay_plain",
        &["CREATE INDEX lay_plain_unique ON lay_plain (title, layer, holder)"]
    );
    entry_table!(
        ORDER,
        "lay_order",
        &["CREATE UNIQUE INDEX lay_order_unique ON lay_order (holder, title, layer)"]
    );
    for table in [&SHORT, &EXTRA, &PLAIN] {
        let code = crate::check_kinds(&[shelf(table)]).unwrap_err().code();
        assert_eq!(code, "layered-index-missing", "{}", table.name);
    }
    crate::check_kinds(&[shelf(&ORDER)]).unwrap();
}
