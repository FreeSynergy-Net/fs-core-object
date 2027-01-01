//! The two ports over the file store: people.add through the sink shows in the link's pages, people.save and people.delete change them, and a
//! second start of the store shows the same pages.

use std::path::Path;
use std::sync::Arc;

use fs_core_compositor::description::{CommandName, Name};
use fs_core_compositor::windows::{
    ActionAnswer, ActionParam, ActionRequest, ActionSink, ActionTarget, Actor, ParamValue,
};
use fs_core_compositor_contract::WindowRef;
use fs_core_compositor_sources::{
    Caller, Limits, ModuleLink, ModuleName, Subject, WindowId, Wanted, read_forms,
};
use fs_core_objects_local::Local;
use fs_core_objects_local_ports::{LocalLink, LocalSink};
use fs_core_value::{ObjectId, PartyKind, PersonRef, Reference};

fn dir() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/people"))
}

fn store() -> String {
    let f = format!("{}/ports.db", env!("CARGO_TARGET_TMPDIR"));
    let _ = std::fs::remove_file(&f);
    f
}

fn window_bytes() -> [u8; 16] {
    let mut b = [7_u8; 16];
    b[6] = 0x70;
    b[8] = 0x80;
    b
}

fn request(word: &str, record: Option<&str>, params: &[(&str, &str)]) -> ActionRequest {
    ActionRequest {
        window: WindowRef(ObjectId::from_bytes(window_bytes()).unwrap()),
        target: ActionTarget::Command {
            source: 1,
            command: CommandName::parse(word).unwrap(),
        },
        record: record.map(|r| Reference::parse(r).unwrap()),
        params: params
            .iter()
            .map(|(n, v)| ActionParam {
                name: Name::parse(n).unwrap(),
                value: ParamValue::Text((*v).to_owned()),
            })
            .collect(),
        confirm: false,
    }
}

fn read(link: &LocalLink, form: &str) -> String {
    let window = WindowId(ObjectId::from_bytes(window_bytes()).unwrap());
    let caller = Caller {
        subject: Subject("anna".to_owned()),
        actor: fs_core_compositor_sources::Actor("starter".to_owned()),
    };
    let module = ModuleName::parse("people").unwrap();
    let limits = Limits::new(65536, 16, std::time::Duration::from_secs(60)).unwrap();
    let connection = link.connect(&window, &caller, &module, &limits).unwrap();
    let wanted = Wanted::new(window, caller, vec![Reference::parse(form).unwrap()]);
    let data = read_forms(connection.as_ref(), &wanted).unwrap();
    String::from_utf8(data[0].pages[0].clone()).unwrap()
}

fn subject() -> PersonRef {
    PersonRef {
        id: Reference::parse("urn:uuid:0190a000-0000-7000-8000-0000000a0001").unwrap(),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn add_save_delete_and_a_second_start_show_in_the_pages() {
    let file = store();
    let form = "urn:form:people#ContactProfile";
    let local = Arc::new(Local::open(dir(), &file, 1).await.unwrap());
    let link = LocalLink::new(Arc::clone(&local), "people", 1).unwrap();
    let sink = LocalSink::new(Arc::clone(&local));
    let actor = Actor::starter();
    assert_eq!(
        sink.hand_off(&subject(), &actor, request("people.add", None, &[("name", "Ada"), ("emails", "ada@x.org, ada@y.org")]))
            .unwrap(),
        ActionAnswer::Done
    );
    let page = read(&link, form);
    assert!(page.contains("[[record]]") && page.contains("name = \"Ada\""), "{page}");
    let id = page
        .lines()
        .find_map(|l| l.strip_prefix("id = \"").and_then(|r| r.strip_suffix('"')))
        .unwrap()
        .to_owned();
    assert!(page.contains("emails = \"ada@x.org, ada@y.org\""), "{page}");
    sink.hand_off(
        &subject(),
        &actor,
        request("people.save", Some(&id), &[("name", "Ada Lovelace"), ("emails", "ada@z.org\nada@w.org")]),
    )
    .unwrap();
    let saved = read(&link, form);
    assert!(saved.contains("name = \"Ada Lovelace\"") && saved.contains("emails = \"ada@z.org, ada@w.org\""), "{saved}");
    drop((link, sink, local));
    // a second start of the store
    let again = Arc::new(Local::open(dir(), &file, 1).await.unwrap());
    let link = LocalLink::new(Arc::clone(&again), "people", 1).unwrap();
    assert!(read(&link, form).contains("name = \"Ada Lovelace\""));
    let sink = LocalSink::new(again);
    sink.hand_off(&subject(), &actor, request("people.delete", Some(&id), &[]))
        .unwrap();
    assert!(!read(&link, form).contains("Ada"));
    assert!(sink
        .hand_off(&subject(), &actor, request("people.unknown", None, &[]))
        .is_err());
}
