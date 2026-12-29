// A proof is spent by value: it cannot be cloned.
use fs_core_objects::DoorProof;

fn main() {
    let proof = DoorProof::mint();
    let _again = proof.clone();
}
