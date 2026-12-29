//! The notice of a name nothing serves: one raising place, one log row, no card for `not-installed` or `engine-limited`, a ceiling per
//! program and day, and no old word in this crate.

use std::sync::Mutex;

use fs_core_object_host::notice::{
    Asker, FeatureKey, FeatureKind, NOTICE_TEXT, NoticeKind, NoticeLog, NoticeRaiser, NoticeRow,
    Provider, Providers, ROWS_PER_PROGRAM_PER_DAY,
};

/// More programs than the day table holds.
const ROWS_TABLE_PROBE: usize = 4200;

struct Catalog(Provider);

impl Providers for Catalog {
    fn provider_of(&self, _: &FeatureKey) -> Provider {
        self.0
    }
}

#[derive(Default)]
struct Rows(Mutex<Vec<NoticeRow>>);

impl NoticeLog for Rows {
    fn write(&self, row: &NoticeRow) {
        self.0.lock().unwrap().push(row.clone());
    }
}

fn key(name: &str) -> FeatureKey {
    FeatureKey::new(FeatureKind::Scope, name).expect("a plain key")
}

fn asker(released: bool, day: u32) -> Asker<'static> {
    Asker {
        program: "fs-messages",
        version: "0.1.0",
        released,
        day,
    }
}

#[test]
fn the_kind_is_a_closed_set_with_wire_words() {
    for (word, kind) in [
        ("not-built", NoticeKind::NotBuilt),
        ("not-installed", NoticeKind::NotInstalled),
        ("engine-limited", NoticeKind::EngineLimited),
    ] {
        assert_eq!(NoticeKind::parse(word), Some(kind));
        assert_eq!(kind.as_str(), word);
    }
    assert_eq!(NoticeKind::parse("source-unknown"), None);
    assert_eq!(NoticeKind::parse(""), None);
    assert!(NoticeKind::NotBuilt.makes_card());
    assert!(!NoticeKind::NotInstalled.makes_card());
    assert!(!NoticeKind::EngineLimited.makes_card());
}

#[test]
fn an_unserved_scope_nobody_declares_is_not_built_with_one_row() {
    let (catalog, log) = (Catalog(Provider::Nobody), Rows::default());
    let raiser = NoticeRaiser::new(&catalog, &log);
    let notice = raiser
        .raise(key("messages:{selected-run}"), &asker(true, 1))
        .expect("a notice");
    assert_eq!(notice.kind(), NoticeKind::NotBuilt);
    assert_eq!(notice.feature().kind(), FeatureKind::Scope);
    assert_eq!(notice.feature().name(), "messages:{selected-run}");
    assert_eq!(notice.text(), NOTICE_TEXT);
    let rows = log.0.lock().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].text, NOTICE_TEXT);
    assert_eq!(
        (rows[0].program.as_str(), rows[0].version.as_str()),
        ("fs-messages", "0.1.0")
    );
}

#[test]
fn a_name_a_released_provider_declares_but_nobody_installed_is_not_installed_and_makes_no_row() {
    let (catalog, log) = (
        Catalog(Provider::Released { installed: false }),
        Rows::default(),
    );
    let notice = NoticeRaiser::new(&catalog, &log)
        .raise(key("a"), &asker(true, 1))
        .expect("a notice");
    assert_eq!(notice.kind(), NoticeKind::NotInstalled);
    assert_eq!(log.0.lock().unwrap().len(), 0);
}

#[test]
fn an_installed_provider_is_no_notice_the_caller_keeps_its_refusal() {
    let (catalog, log) = (
        Catalog(Provider::Released { installed: true }),
        Rows::default(),
    );
    assert!(
        NoticeRaiser::new(&catalog, &log)
            .raise(key("a"), &asker(true, 1))
            .is_none()
    );
    assert_eq!(log.0.lock().unwrap().len(), 0);
}

#[test]
fn a_name_of_an_unreleased_description_or_an_unreleased_asker_gives_the_notice_and_no_row() {
    let log = Rows::default();
    let unreleased = Catalog(Provider::Unreleased);
    let notice = NoticeRaiser::new(&unreleased, &log)
        .raise(key("a"), &asker(true, 1))
        .expect("a notice");
    assert_eq!(notice.kind(), NoticeKind::NotBuilt);
    let nobody = Catalog(Provider::Nobody);
    assert!(
        NoticeRaiser::new(&nobody, &log)
            .raise(key("a"), &asker(false, 1))
            .is_some()
    );
    assert_eq!(log.0.lock().unwrap().len(), 0);
}

#[test]
fn engine_limited_makes_no_row_and_no_card() {
    let notice =
        NoticeRaiser::engine_limited(FeatureKey::new(FeatureKind::Block, "chart").unwrap());
    assert_eq!(notice.kind(), NoticeKind::EngineLimited);
    assert!(!notice.kind().makes_card());
}

#[test]
fn the_rows_of_one_program_are_capped_per_day_and_a_new_day_starts_again() {
    let (catalog, log) = (Catalog(Provider::Nobody), Rows::default());
    let raiser = NoticeRaiser::new(&catalog, &log);
    for n in 0..ROWS_PER_PROGRAM_PER_DAY + 20 {
        // every call still answers the notice; only the rows stop.
        assert!(
            raiser
                .raise(key(&format!("name-{n}")), &asker(true, 5))
                .is_some()
        );
    }
    assert_eq!(log.0.lock().unwrap().len(), ROWS_PER_PROGRAM_PER_DAY);
    raiser.raise(key("next-day"), &asker(true, 6));
    assert_eq!(log.0.lock().unwrap().len(), ROWS_PER_PROGRAM_PER_DAY + 1);
}

#[test]
fn the_same_name_asked_again_the_same_day_is_one_row() {
    let (catalog, log) = (Catalog(Provider::Nobody), Rows::default());
    let raiser = NoticeRaiser::new(&catalog, &log);
    for _ in 0..500 {
        assert!(
            raiser
                .raise(key("one-missing-scope"), &asker(true, 3))
                .is_some()
        );
    }
    assert_eq!(log.0.lock().unwrap().len(), 1);
    // another name of the same day is its own row; another version of the program is its own day-table too.
    raiser.raise(key("another"), &asker(true, 3));
    assert_eq!(log.0.lock().unwrap().len(), 2);
    let newer = Asker {
        version: "0.2.0",
        ..asker(true, 3)
    };
    raiser.raise(key("one-missing-scope"), &newer);
    assert_eq!(log.0.lock().unwrap().len(), 3);
}

#[test]
fn a_full_table_writes_no_more_rows_that_day_but_the_notice_is_still_shown() {
    let (catalog, log) = (Catalog(Provider::Nobody), Rows::default());
    let raiser = NoticeRaiser::new(&catalog, &log);
    let programs = ROWS_TABLE_PROBE;
    for n in 0..programs {
        let program = format!("program-{n}");
        let asker = Asker {
            program: &program,
            version: "1",
            released: true,
            day: 9,
        };
        assert!(raiser.raise(key("x"), &asker).is_some());
    }
    let written = log.0.lock().unwrap().len();
    assert!(
        written < programs,
        "the table is bounded: {written} rows for {programs} programs"
    );
    let late = Asker {
        program: "late",
        version: "1",
        released: true,
        day: 9,
    };
    assert!(raiser.raise(key("y"), &late).is_some());
    assert_eq!(log.0.lock().unwrap().len(), written);
}

#[test]
fn the_host_never_raises_accepts_or_maps_the_old_words() {
    let old = [
        ["source", "unknown"],
        ["scope-word", "unknown"],
        ["record", "unknown"],
    ]
    .map(|p| p.join("-"));
    let mut hits = Vec::new();
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        for word in &old {
            if text.contains(word.as_str()) {
                hits.push(format!("{} holds {word}", path.display()));
            }
        }
    }
    assert!(hits.is_empty(), "{hits:?}");
}
