use fs_core_objects_host::ModuleKey;

fn copy(key: &ModuleKey) -> ModuleKey {
    <ModuleKey as Clone>::clone(key)
}

fn main() {}
