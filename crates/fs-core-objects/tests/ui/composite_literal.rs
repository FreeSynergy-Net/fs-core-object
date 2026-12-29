// A composite cannot be built around `make_from_slots`: its fields are private.
use fs_core_objects::{
    CheckToken, Composite, CompositeKind, Declared, Revision, SlotSpec, Slots,
};

struct C;
impl Declared for C {
    const NAME: &'static str = "c";
    const VERSION: u32 = 1;
}
impl CompositeKind for C {
    const SLOTS: &'static [SlotSpec] = &[];
    type Value = String;
    type Problem = String;
    fn check_slots(_token: &CheckToken, _slots: &Slots<Self>) -> Result<String, String> {
        Ok(String::new())
    }
    fn text(value: &String) -> String {
        value.clone()
    }
}

fn main() {
    let _ = Composite::<C> {
        id: fs_core_objects::ObjectId::from_bytes([1, 2, 3, 4, 5, 6, 0x70, 8, 0x80, 1, 2, 3, 4, 5, 6, 7]).unwrap(),
        revision: Revision::first(),
        deleted: false,
        value: String::new(),
        slots: Slots::new(),
    };
}
