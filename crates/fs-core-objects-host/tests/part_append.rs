//! The append-only part: rows go on at the end by `part_append` only, the rows that are there are never touched, no generic word reaches
//! the part, and the ceiling still holds.

mod support;

use fs_core_objects_host::{KindData, ObjectHost, PartSpec};
use fs_core_objects_store::spec::Logical::{Int, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

const RUN: Table = Table {
    name: "runs_run",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const LOG: Table = Table {
    name: "runs_log",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("position", Int),
        Col::req("rank", Text),
        Col::req("line", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &["CREATE UNIQUE INDEX runs_log_rank_unique ON runs_log (object, rank)"],
};
const DOMAIN: Domain = Domain::new("runs", "runs", &[RUN, LOG], &[Step::Create(&[RUN, LOG])]);

fn kind(append: bool) -> KindData {
    KindData::new("Run", &RUN, "title").part(
        PartSpec::new("log", &LOG, 3)
            .native_only(true)
            .append_only(append),
    )
}

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(store, vec![kind(true)]).unwrap()
}

fn row(line: &str) -> Vec<(String, String)> {
    vec![("line".to_owned(), line.to_owned())]
}

async fn lines(h: &ObjectHost) -> Vec<String> {
    let page = h.list_as("Run", 1, None, 10).await.unwrap();
    page.records[0]
        .values
        .iter()
        .filter(|(n, _)| n.starts_with("log-"))
        .map(|(n, v)| format!("{n}={v}"))
        .collect()
}

#[tokio::test]
async fn rows_go_on_at_the_end_and_the_old_rows_stay_as_they_are() {
    let h = host().await;
    let run = h
        .create_as("Run", &[("title".to_owned(), "r".to_owned())], 1, T0)
        .await
        .unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let first = h
        .part_append("Run", run.id, "log", &[row("a"), row("b")], &g, T0 + 1)
        .await
        .unwrap();
    assert_eq!(first.revision, 2);
    let before = lines(&h).await;
    assert_eq!(before, ["log-1-line=a", "log-2-line=b"]);
    h.part_append("Run", run.id, "log", &[row("c")], &g, T0 + 2)
        .await
        .unwrap();
    let after = lines(&h).await;
    assert_eq!(after[..2], before[..]);
    assert_eq!(after[2], "log-3-line=c");
    let full = h
        .part_append("Run", run.id, "log", &[row("d")], &g, T0 + 3)
        .await;
    assert_eq!(full.unwrap_err().code(), "part-full");
}

#[tokio::test]
async fn no_generic_word_reaches_the_part_and_a_stranger_appends_nothing() {
    let h = host().await;
    let run = h
        .create_as("Run", &[("title".to_owned(), "r".to_owned())], 1, T0)
        .await
        .unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    h.part_append("Run", run.id, "log", &[row("a")], &g, T0 + 1)
        .await
        .unwrap();
    let r = h
        .update(
            "Run",
            run.id,
            2,
            &[("log-1-line".to_owned(), "x".to_owned())],
            &g,
            T0 + 2,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "part-native-only");
    let r = h
        .update(
            "Run",
            run.id,
            2,
            &[("log-1-remove".to_owned(), "true".to_owned())],
            &g,
            T0 + 2,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "part-native-only");
    let v2 = me(2);
    let g2 = v2.write().unwrap();
    let r = h
        .part_append("Run", run.id, "log", &[row("z")], &g2, T0 + 3)
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
    assert_eq!(lines(&h).await, ["log-1-line=a"]);
}

#[tokio::test]
async fn a_part_that_is_not_append_only_is_not_offered_and_append_needs_native() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let h = ObjectHost::new(store, vec![kind(false)]).unwrap();
    let run = h
        .create_as("Run", &[("title".to_owned(), "r".to_owned())], 1, T0)
        .await
        .unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let r = h
        .part_append("Run", run.id, "log", &[row("a")], &g, T0)
        .await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
    let loose =
        KindData::new("Run", &RUN, "title").part(PartSpec::new("log", &LOG, 3).append_only(true));
    assert_eq!(
        fs_core_objects_host::check_kinds(&[loose])
            .unwrap_err()
            .code(),
        "append-needs-native"
    );
}
