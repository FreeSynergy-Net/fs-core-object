//! The column types `Local` (a wall clock without a zone) and `Date` (a calendar day): one wire text each, read and shown by `fs-core-time`,
//! stored as the number the store judges, logged with their own value kind so a before-image keeps its type.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::spec::Logical::{Date, Local, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;
const EVENT: Table = Table {
    name: "coltypes_event",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("starts_at", Local),
        Col::opt("day", Date),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    let domain = Domain::new("coltypes", "coltypes", &[EVENT], &[Step::Create(&[EVENT])]);
    store.register_domain(&domain, 0).await.unwrap();
    ObjectHost::new(store, vec![KindData::new("Event", &EVENT, "title")]).unwrap()
}

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn make(
    h: &ObjectHost,
    at: &str,
    day: &str,
) -> Result<fs_core_value::ObjectId, &'static str> {
    h.create_as(
        "Event",
        &fields(&[("title", "x"), ("starts-at", at), ("day", day)]),
        1,
        T0,
    )
    .await
    .map(|c| c.id)
    .map_err(|e| e.code())
}

#[tokio::test]
async fn a_local_and_a_date_round_trip_in_their_one_wire_text() {
    let h = host().await;
    make(&h, "2026-12-27T10:00:00", "2026-12-27").await.unwrap();
    let page = h.list_as("Event", 1, None, 10).await.unwrap();
    let values = &page.records[0].values;
    assert!(values.contains(&("starts-at".to_owned(), "2026-12-27T10:00:00".to_owned())));
    assert!(values.contains(&("day".to_owned(), "2026-12-27".to_owned())));
}

#[tokio::test]
async fn a_zone_a_fraction_a_missing_day_and_another_shape_are_refused() {
    let h = host().await;
    for at in [
        "2026-12-27T10:00:00Z",
        "2026-12-27T10:00:00+01:00",
        "2026-12-27T10:00:00.5",
        "2026-12-27 10:00:00",
        "2026-02-30T10:00:00",
        "2026-12-27T24:00:00",
        "1794823200",
    ] {
        assert_eq!(
            make(&h, at, "2026-12-27").await.unwrap_err(),
            "value-invalid",
            "{at}"
        );
    }
    for day in [
        "2026-02-30",
        "2026-12-27T10:00:00",
        "27.12.2026",
        "20261227",
    ] {
        assert_eq!(
            make(&h, "2026-12-27T10:00:00", day).await.unwrap_err(),
            "value-invalid",
            "{day}"
        );
    }
}

#[tokio::test]
async fn the_before_image_of_a_change_keeps_the_type() {
    let h = host().await;
    let id = make(&h, "2026-12-27T10:00:00", "2026-12-27").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    h.update(
        "Event",
        id,
        1,
        &fields(&[("starts-at", "2026-12-27T11:30:00"), ("day", "2026-12-28")]),
        &g,
        T0 + 1,
    )
    .await
    .unwrap();
    let page = h.feed(id, &v, None, 10).await.unwrap();
    let changes = &page.entries[1].changes;
    let at = changes.iter().find(|c| c.field == "starts-at").unwrap();
    let day = changes.iter().find(|c| c.field == "day").unwrap();
    assert!(
        matches!(at.old, Some(LogValue::Local(_))) && matches!(at.new, Some(LogValue::Local(_)))
    );
    assert!(
        matches!(day.old, Some(LogValue::Date(_))) && matches!(day.new, Some(LogValue::Date(_)))
    );
    assert_ne!(at.old, at.new);
}
