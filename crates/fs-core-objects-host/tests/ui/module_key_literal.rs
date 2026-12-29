fn main() {
    // A key cannot be written out: its field is private and there is no public constructor.
    let _key = fs_core_objects_host::ModuleKey { prefix: String::from("notes") };
}
