//! OV5-1 of the S-8 batch: `put_and_log`, one unit of write (envelope + typed rows + activity with its field changes) in ONE transaction.
//! Pattern: Conformance kit (a row per way the unit ends; "nothing" is counted in the tables).

mod common;

use common::{NOTE, actor, count, id, store};
use fs_core_value::Revision;
use fs_objects::codec::id_value;
use fs_objects::log::{FieldChange, Kind};
use fs_objects::log_codec::LogValue;
use fs_objects::{Error, Need, Put, RowWrite, Unit, put_and_log};
use turso::Value;

const T0: i64 = 1_794_823_200_000;

fn change(field: &str, new: &str) -> FieldChange {
    FieldChange {
        field: field.into(),
        row_key: None,
        old: None,
        new: Some(LogValue::Text(new.into())),
    }
}

fn note_row<'a>(object: fs_core_value::ObjectId, body: &str) -> RowWrite<'a> {
    RowWrite {
        table: &NOTE,
        key: &["id"],
        values: vec![id_value(object), id_value(object), Value::Text(body.into())],
    }
}

fn unit<'a>(
    object: fs_core_value::ObjectId,
    put: Put<'a>,
    activity: Kind,
    actor: &'a fs_core_value::PersonRef,
    body: &str,
) -> Unit<'a> {
    Unit {
        object,
        put,
        activity,
        actor,
        now: T0,
        rows: vec![note_row(object, body)],
        changes: vec![change("body", body)],
        stamp: fs_objects::Stamp::default(),
        requires: Vec::new(),
        readings: Vec::new(),
        removes: Vec::new(),
    }
}

#[tokio::test]
async fn a_create_writes_the_envelope_the_row_and_the_activity_together() {
    let s = store(&[]).await;
    let (o, a) = (id(T0), actor());
    let put = Put::Create {
        kind: "Note",
        name: "n",
    };
    let rev = put_and_log(&s, &unit(o, put, Kind::Create, &a, "hello"))
        .await
        .unwrap();
    assert_eq!(rev, Revision::from_number(1).unwrap());
    assert_eq!(count(&s, "objects").await, 1);
    assert_eq!(count(&s, "demo_note").await, 1);
    assert_eq!(count(&s, "activity").await, 1);
    assert_eq!(count(&s, "activity_change").await, 1);
}

#[tokio::test]
async fn an_update_under_the_seen_revision_raises_it_and_a_stale_one_changes_nothing() {
    let s = store(&[]).await;
    let (o, a) = (id(T0), actor());
    let create = Put::Create {
        kind: "Note",
        name: "n",
    };
    put_and_log(&s, &unit(o, create, Kind::Create, &a, "one"))
        .await
        .unwrap();
    let fresh = Put::Update {
        expect: Revision::from_number(1).unwrap(),
        name: None,
    };
    let rev = put_and_log(&s, &unit(o, fresh, Kind::Update, &a, "two"))
        .await
        .unwrap();
    assert_eq!(rev, Revision::from_number(2).unwrap());
    let stale = Put::Update {
        expect: Revision::from_number(1).unwrap(),
        name: None,
    };
    let err = put_and_log(&s, &unit(o, stale, Kind::Update, &a, "three"))
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Changed { current } if current == Revision::from_number(2).unwrap()),
        "{err:?}"
    );
    // nothing of the refused unit: two activities (create, update), the body is still "two"
    assert_eq!(count(&s, "activity").await, 2);
    let body = s
        .read()
        .await
        .query("SELECT body FROM demo_note WHERE id = ?", vec![id_value(o)])
        .await
        .unwrap();
    assert_eq!(format!("{:?}", body[0][0]), "Text(\"two\")");
}

#[tokio::test]
async fn a_row_that_does_not_fit_leaves_neither_envelope_nor_activity() {
    let s = store(&[]).await;
    let (o, a) = (id(T0), actor());
    let mut bad = unit(
        o,
        Put::Create {
            kind: "Note",
            name: "n",
        },
        Kind::Create,
        &a,
        "x",
    );
    bad.rows[0].values.pop(); // one value too few for the table
    assert!(put_and_log(&s, &bad).await.is_err());
    let total =
        count(&s, "objects").await + count(&s, "demo_note").await + count(&s, "activity").await;
    assert_eq!(total, 0);
}

#[tokio::test]
async fn a_change_without_a_value_leaves_nothing_of_the_unit() {
    let s = store(&[]).await;
    let (o, a) = (id(T0), actor());
    let mut bad = unit(
        o,
        Put::Create {
            kind: "Note",
            name: "n",
        },
        Kind::Create,
        &a,
        "x",
    );
    bad.changes[0].new = None; // a change with neither old nor new
    assert!(put_and_log(&s, &bad).await.is_err());
    let total =
        count(&s, "objects").await + count(&s, "demo_note").await + count(&s, "activity").await;
    assert_eq!(total, 0);
}

/// Two writers at once: the ids of the activities rise strictly in the order of the commits (the cursor of the change feed, OV5-6, relies on it).
#[tokio::test]
async fn activity_ids_rise_in_commit_order_with_two_writers() {
    let s = std::sync::Arc::new(store(&[]).await);
    let mut tasks = Vec::new();
    for w in 0..2 {
        let s = s.clone();
        tasks.push(tokio::spawn(async move {
            let a = actor();
            for n in 0..20 {
                let o = id(T0);
                let put = Put::Create {
                    kind: "Note",
                    name: "n",
                };
                put_and_log(&s, &unit(o, put, Kind::Create, &a, &format!("{w}-{n}")))
                    .await
                    .unwrap();
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    // commit order = the order of the rows in the table (rowid); the ids must not go back along it
    let rows = s
        .read()
        .await
        .query("SELECT id FROM activity ORDER BY rowid", Vec::new())
        .await
        .unwrap();
    let ids: Vec<String> = rows.iter().map(|r| id_text_of(r[0].clone())).collect();
    assert_eq!(ids.len(), 40);
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "{ids:?}");
}

fn id_text_of(v: Value) -> String {
    match v {
        Value::Text(t) => t,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_requirement_that_does_not_hold_stops_the_whole_unit() {
    use fs_core_value::{PersonRef, Reference};
    use fs_objects::Require;
    let s = store(&[]).await;
    let (target, a) = (id(T0), actor());
    let create = Put::Create {
        kind: "Note",
        name: "n",
    };
    put_and_log(&s, &unit(target, create, Kind::Create, &a, "t"))
        .await
        .unwrap();
    let other = PersonRef {
        id: Reference::parse("urn:uuid:01927f00-0000-7000-8000-0000000000b2").unwrap(),
        ..a.clone()
    };
    let cases = [
        (
            Require {
                field: "link".into(),
                need: Need::Live,
                object: target,
                kind: "Note",
                owner: Some(&a),
                any_of: Vec::new(),
            },
            true,
        ),
        (
            Require {
                field: "link".into(),
                need: Need::Live,
                object: target,
                kind: "Note",
                owner: None,
                any_of: Vec::new(),
            },
            true,
        ),
        (
            Require {
                field: "link".into(),
                need: Need::Live,
                object: target,
                kind: "Note",
                owner: Some(&other),
                any_of: Vec::new(),
            },
            false,
        ),
        (
            Require {
                field: "link".into(),
                need: Need::Live,
                object: target,
                kind: "Other",
                owner: None,
                any_of: Vec::new(),
            },
            false,
        ),
        (
            Require {
                field: "link".into(),
                need: Need::Live,
                object: id(T0 + 9),
                kind: "Note",
                owner: None,
                any_of: Vec::new(),
            },
            false,
        ),
    ];
    let mut written = 1;
    for (n, (need, holds)) in cases.into_iter().enumerate() {
        let make = Put::Create {
            kind: "Note",
            name: "x",
        };
        let mut u = unit(
            id(T0 + 100 + i64::try_from(n).unwrap()),
            make,
            Kind::Create,
            &a,
            "x",
        );
        u.requires = vec![need];
        let r = put_and_log(&s, &u).await;
        if holds {
            r.unwrap();
            written += 1;
        } else {
            assert_eq!(
                r.unwrap_err(),
                Error::Required {
                    field: "link".into()
                },
                "case {n}"
            );
        }
        assert_eq!(count(&s, "objects").await, written, "case {n}");
    }
}
