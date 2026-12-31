//! A record that follows a shelf is absent while the shelf is trashed.

mod sight_fixture;
mod support;

use sight_fixture::*;

#[tokio::test]
async fn a_trashed_shelf_hides_what_follows_it() {
    let World {
        gkey,
        h,
        g,
        group,
        shelf,
        ann_id,
        ann,
        ..
    } = world(vec![via(Some("groups"))]).await;
    let w = g.write().unwrap();
    let row = member_row(&group.id.to_string(), &ann_id.to_string(), T0, None);
    h.module_write_create("Membership", &gkey, &row, &w, T0 + 5)
        .await
        .unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 1);
    assert_eq!(seen(&h, "Photo", &g).await, 1);
    h.delete("Shelf", shelf.id, shelf.revision, &w, T0 + 6)
        .await
        .unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0);
    assert_eq!(
        seen(&h, "Photo", &g).await,
        0,
        "a trashed shelf hides its photos, also from the owner"
    );
}
