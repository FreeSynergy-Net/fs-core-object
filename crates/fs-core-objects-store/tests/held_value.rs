//! A `Reading`: a value the unit read and relies on must still be what it read when the unit writes, else `Moved` and nothing is written.

use fs_core_objects_store::codec::{id_value, int};
use fs_core_objects_store::log::Kind;
use fs_core_objects_store::spec::Logical::{Int, Ref};
use fs_core_objects_store::{
    Col, Domain, Error, Put, Reading, RowWrite, Stamp, Step, Store, Table, Unit, new_id,
    put_and_log,
};
use fs_core_value::{ObjectId, PersonRef};

const T0: i64 = 1_794_823_200_000;
const COUNTER: Table = Table {
    name: "held_counter",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("seq", Int),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new("held", "held", &[COUNTER], &[Step::Create(&[COUNTER])]);

mod common;

/// A unit that makes (or updates) the counter row of `object` to `next` while holding `seen`.
async fn write(
    store: &Store,
    object: ObjectId,
    put: Put<'_>,
    actor: &PersonRef,
    seen: Option<i64>,
    next: i64,
) -> Result<(), Error> {
    let unit = Unit {
        object,
        put,
        activity: Kind::Create,
        actor,
        now: T0,
        rows: vec![RowWrite {
            table: &COUNTER,
            key: &["id"],
            values: vec![id_value(object), id_value(object), int(next)],
        }],
        changes: Vec::new(),
        stamp: Stamp::default(),
        requires: Vec::new(),
        readings: vec![Reading {
            table: &COUNTER,
            id: object,
            column: "seq",
            value: seen,
        }],
        removes: Vec::new(),
    };
    put_and_log(store, &unit).await.map(|_| ())
}

#[tokio::test]
async fn a_unit_holding_a_stale_value_writes_nothing_and_a_current_one_passes() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let actor = common::actor();
    let object = new_id(T0).unwrap();
    let create = Put::Create {
        kind: "Counter",
        name: "c",
    };
    // No row yet: holding `Some(5)` is stale, holding `None` passes.
    let stale = write(&store, object, create, &actor, Some(5), 1).await;
    assert!(matches!(stale, Err(Error::Moved { .. })), "{stale:?}");
    write(&store, object, create, &actor, None, 1)
        .await
        .unwrap();
    // The row says 1: a unit that read 0 (or no row) is refused, one that read 1 passes and the value moves on.
    let rev = fs_core_value::Revision::first();
    let update = Put::Update {
        expect: rev,
        name: None,
    };
    assert!(matches!(
        write(&store, object, update, &actor, None, 2).await,
        Err(Error::Moved { .. })
    ));
    write(&store, object, update, &actor, Some(1), 2)
        .await
        .unwrap();
    let c = store.read().await;
    let rows = c
        .query("SELECT seq FROM held_counter", vec![])
        .await
        .unwrap();
    assert_eq!(
        fs_core_objects_store::codec::get_int(&rows[0], 0).unwrap(),
        2
    );
}

#[tokio::test]
async fn a_reading_names_an_integer_column_of_its_table_or_the_unit_is_refused() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let actor = common::actor();
    let object = new_id(T0).unwrap();
    for column in ["object", "nothing", "seq FROM objects --"] {
        let unit = Unit {
            object,
            put: Put::Create {
                kind: "Counter",
                name: "c",
            },
            activity: Kind::Create,
            actor: &actor,
            now: T0,
            rows: Vec::new(),
            changes: Vec::new(),
            stamp: Stamp::default(),
            requires: Vec::new(),
            readings: vec![Reading {
                table: &COUNTER,
                id: object,
                column,
                value: None,
            }],
            removes: Vec::new(),
        };
        assert!(
            matches!(put_and_log(&store, &unit).await, Err(Error::Invalid(_))),
            "{column}"
        );
    }
}
