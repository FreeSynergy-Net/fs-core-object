//! The AI ceiling on the part words and the content words: items, the item words, the item batch, `create_with_content` and `replace_content`, per
//! ceiling (`No`, `Read`, `Write`), as the principal person of the AI seat.

mod content_fixture;
mod items_fixture;
mod support;

use std::io::Cursor;
use std::sync::Arc;

use content_fixture::{Memory, PngOnly, Wrapper, png_bytes};
use fs_core_contract::Acting;
use fs_core_object_host::{CEILING_FLOOR, ItemOp, KindData, ObjectHost};
use fs_format_fsp::AiAccess;
use fs_object::{PageLimit, Place};
use fs_objects::spec::Logical::{Int, Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};
use items_fixture::{document, given};
use support::{As, call, me};

const T0: i64 = 1_794_823_200_000;

async fn host(ceiling: AiAccess) -> ObjectHost {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut kind = document(5);
    kind.ai_access = ceiling;
    h.register_module("writing", &[kind], &[], &[], 0)
        .await
        .unwrap();
    h
}

/// The AI seat of person 3; the person accountable for it is person 8.
fn ai() -> fs_core_door_client::Verified {
    call(3, Acting::Ai, None, true)
}

async fn document_of_eight(h: &ObjectHost) -> fs_core_value::ObjectId {
    h.create_as("Document", &given(&[("title", "d")]), 8, T0)
        .await
        .unwrap()
        .id
}

fn a_put() -> ItemOp {
    ItemOp::Put {
        part: "paragraph".into(),
        item: None,
        place: Place::Last,
        given: given(&[("text", "by an ai")]),
    }
}

#[tokio::test]
async fn the_part_words_answer_an_ai_by_the_ceiling_of_the_kind() {
    let limit = PageLimit::cut(10, 10).unwrap();
    for (ceiling, reads, writes) in [
        (AiAccess::No, false, false),
        (AiAccess::Read, true, false),
        (AiAccess::Write, true, true),
    ] {
        let h = host(ceiling).await;
        let d = document_of_eight(&h).await;
        let ai = ai();
        let grant = ai.write().unwrap();
        let read = h.items("Document", d, "paragraph", &ai, None, limit).await;
        if reads {
            assert!(read.is_ok(), "{ceiling:?} reads");
        } else {
            assert_eq!(read.unwrap_err().code(), "record-unseen", "{ceiling:?}");
        }
        let put = h
            .item_put(
                "Document",
                d,
                "paragraph",
                None,
                Place::Last,
                &given(&[("text", "x")]),
                &grant,
                T0 + 1,
            )
            .await;
        let batch = h
            .items_apply("Document", d, &[a_put()], &grant, T0 + 2)
            .await;
        if writes {
            assert!(put.is_ok(), "{ceiling:?} puts");
            assert!(batch.is_ok(), "{ceiling:?} batches");
        } else {
            assert_eq!(put.unwrap_err().code(), "actor-not-a-person", "{ceiling:?}");
            assert_eq!(
                batch.unwrap_err().code(),
                "actor-not-a-person",
                "{ceiling:?}"
            );
        }
        // Whatever the ceiling, the principal's own view is unchanged by the refusals.
        let mine = h
            .items("Document", d, "paragraph", &me(8), None, limit)
            .await
            .unwrap();
        assert_eq!(mine.items.len(), if writes { 2 } else { 0 }, "{ceiling:?}");
    }
}

const FILE: Table = Table {
    name: "ai_words_file",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("size", Int),
        Col::opt("digest", Text),
        Col::opt("media_type", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new("ai_words", "ai_words", &[FILE], &[Step::Create(&[FILE])]);

async fn file_host(ceiling: AiAccess) -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let mut kind =
        KindData::new("File", &FILE, "title").content_fields("size", "digest", "media-type");
    kind.ai_access = ceiling;
    ObjectHost::new(store, vec![kind]).unwrap().with_content(
        Arc::new(Wrapper(Arc::new(Memory::default()))),
        Arc::new(PngOnly),
        CEILING_FLOOR,
    )
}

#[tokio::test]
async fn create_with_content_and_replace_content_answer_an_ai_by_the_ceiling_of_the_kind() {
    for (ceiling, writes) in [
        (AiAccess::No, false),
        (AiAccess::Read, false),
        (AiAccess::Write, true),
    ] {
        let h = file_host(ceiling).await;
        let owner = me(8);
        let grant = owner.write().unwrap();
        // The AI cannot store bytes (store_content is a person's own hand): it can only use what a person measured.
        let measured = h
            .store_content(&grant, Cursor::new(png_bytes()))
            .await
            .unwrap();
        let first = h
            .create_with_content("File", &given(&[("title", "p")]), &measured, &grant, T0)
            .await
            .unwrap();
        let ai = ai();
        let ai_grant = ai.write().unwrap();
        assert_eq!(
            h.store_content(&ai_grant, Cursor::new(png_bytes()))
                .await
                .unwrap_err()
                .code(),
            "actor-not-a-person",
            "{ceiling:?}: an AI never stores bytes"
        );
        let made = h
            .create_with_content(
                "File",
                &given(&[("title", "q")]),
                &measured,
                &ai_grant,
                T0 + 1,
            )
            .await;
        let mut bigger = png_bytes();
        bigger.extend_from_slice(b"more");
        let replaced = h
            .replace_content(
                "File",
                first.id,
                first.revision,
                measured.digest(),
                Cursor::new(bigger),
                &ai_grant,
                T0 + 2,
            )
            .await;
        if writes {
            assert!(made.is_ok(), "{ceiling:?} creates");
            assert!(replaced.is_ok(), "{ceiling:?} replaces");
        } else {
            assert_eq!(
                made.unwrap_err().code(),
                "actor-not-a-person",
                "{ceiling:?}"
            );
            assert_eq!(
                replaced.unwrap_err().code(),
                "actor-not-a-person",
                "{ceiling:?}"
            );
        }
    }
}
