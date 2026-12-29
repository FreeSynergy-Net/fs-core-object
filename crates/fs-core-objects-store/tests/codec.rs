//! The typed value codec: ids and persons survive a round trip through the stored form.

use fs_core_objects_store::codec::{id_text, parse_id, person_of, person_values};
use fs_core_value::{ObjectId, PartyKind, PersonRef, Reference};

#[test]
fn ids_and_persons_round_trip() {
    let id = ObjectId::from_bytes([1, 2, 3, 4, 5, 6, 0x77, 8, 0x89, 10, 11, 12, 13, 14, 15, 16])
        .unwrap();
    assert_eq!(parse_id(&id_text(id)), Some(id));
    assert_eq!(parse_id("not-an-id"), None);
    let p = PersonRef {
        id: Reference::parse("urn:uuid:01927f00-0000-7000-8000-000000000001").unwrap(),
        kind: PartyKind::Group,
        frozen_copy: Some(id),
    };
    let v = person_values(&p).unwrap();
    assert_eq!(person_of(&v.to_vec(), 0).unwrap(), p);
}
