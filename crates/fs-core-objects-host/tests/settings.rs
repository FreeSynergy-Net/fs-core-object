//! The pattern of the person's own settings: an owner-only kind whose fields refer to SHARED kinds (a language tag, a theme), proven on the host.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::spec::Logical::{Enum, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use support::As;

const T0: i64 = 1_794_823_200_000;

const SETTINGS: Table = Table {
    name: "me_settings",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("language", Ref),
        Col::opt("theme", Ref),
        Col::opt("week_start", Enum(&["monday", "sunday"])),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const LANGUAGE: Table = Table {
    name: "me_language",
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
const THEME: Table = Table {
    name: "me_theme",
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

fn specs() -> Vec<KindData> {
    vec![
        KindData::new("PersonSettings", &SETTINGS, "title")
            .reference("language", "LanguageTag")
            .reference("theme", "Theme"),
        KindData::new("LanguageTag", &LANGUAGE, "title").shared(),
        KindData::new("Theme", &THEME, "title").shared(),
    ]
}

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    let domain = Domain::new(
        "me",
        "me",
        &[SETTINGS, LANGUAGE, THEME],
        &[Step::Create(&[SETTINGS, LANGUAGE, THEME])],
    );
    store.register_domain(&domain, 0).await.unwrap();
    ObjectHost::new(store, specs()).unwrap()
}

#[tokio::test]
async fn settings_refer_to_shared_language_and_theme_and_only_their_owner_reads_them() {
    let h = host().await;
    // The language and the theme are maintained by person 9 and referred to by everyone.
    let de = h
        .create_as("LanguageTag", &fields(&[("title", "de")]), 9, T0)
        .await
        .unwrap();
    let dark = h
        .create_as("Theme", &fields(&[("title", "dark")]), 9, T0)
        .await
        .unwrap();
    let made = h
        .create_as(
            "PersonSettings",
            &fields(&[
                ("title", "me"),
                ("language", &de.id.to_string()),
                ("theme", &dark.id.to_string()),
                ("week-start", "monday"),
            ]),
            1,
            T0,
        )
        .await;
    assert!(made.is_ok(), "{:?}", made.err());
    // A neighbour reads the shared kinds and none of the settings.
    assert_eq!(
        h.list_as("LanguageTag", 2, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        1
    );
    assert_eq!(
        h.list_as("PersonSettings", 2, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        0
    );
    assert_eq!(
        h.list_as("PersonSettings", 1, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        1
    );
    // A language that does not exist, a theme where a language belongs, an unknown week day: refused, nothing stored.
    let absent = "urn:uuid:01927f00-0000-7000-8000-00000000ffff";
    for (field, value, code) in [
        ("language", absent.to_owned(), "reference-unseen"),
        ("language", dark.id.to_string(), "reference-unseen"),
        ("week-start", "friday".to_owned(), "value-invalid"),
    ] {
        let r = h
            .create_as(
                "PersonSettings",
                &fields(&[("title", "x"), (field, &value)]),
                3,
                T0,
            )
            .await;
        assert_eq!(r.unwrap_err().code(), code, "{field}");
    }
    assert_eq!(
        h.list_as("PersonSettings", 3, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        0
    );
}
