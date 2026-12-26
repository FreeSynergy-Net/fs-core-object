//! The words that change the tree of members as a whole: `member_move` (a folder or a node into another folder) and `tree_sequence`.
//!
//! A move is PLANNED (the walks, the checks, the rows and the reading of the sequence of every tree it touches) and then WRITTEN under that
//! reading; a write that finds the sequence changed is `Moved`, and the word plans again, up to `Limits::max_retries`.
//!
//! Pattern: Optimistic concurrency - read, decide, write under the value read, retry a bounded number of times.

use fs_core_door_client::{Verified, WriteGrant};
use fs_core_value::{BasicValue, ObjectId, PersonRef};

use crate::extra::Extra;
use crate::host::{Created, kebab};
use crate::member_tables::{bump, name_row};
use crate::{ObjectHost, Refusal, caller};

/// The roots of the trees a move touches and the sequence of each as it was read before the walks that decide.
#[derive(Default)]
pub(crate) struct Seen {
    roots: Vec<ObjectId>,
    seqs: Vec<Option<i64>>,
}

impl ObjectHost {
    /// Moves the member `id` into the folder `parent` under the revision `expect`. A folder cannot move below itself (`move-cycle`; a
    /// root has nowhere to move), and the new folder must be in a tree of the same name format (`format-differs`). The unique name of the
    /// target folder decides at the write (`name-taken`).
    pub async fn member_move(
        &self,
        kind: &str,
        id: ObjectId,
        expect: u64,
        parent: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let actor = &caller::person(grant.call())?;
        self.member_tables(now).await?;
        self.keys_current()?;
        for _ in 0..=self.limits.max_retries {
            let extra = self.move_plan(kind, id, parent, actor).await?;
            match self
                .move_write(kind, id, expect, parent, actor, now, extra)
                .await
            {
                Err(Refusal::TreeMoved) => {}
                Err(e) => {
                    let (spec, m) = self.members_of(kind)?;
                    let key = self.member_key(&spec, &m, id).await?;
                    return Err(self
                        .name_refusal(e, &m.space_of(kind), Some(parent), &key)
                        .await);
                }
                ok => return ok,
            }
        }
        Err(Refusal::TreeMoved)
    }

    /// Reads and decides a move. The sequence of every tree the move touches is read FIRST (`move_read`) and the walks that decide come
    /// AFTER it (`move_decide`): a move that commits between the two is seen by the walks, and one that commits after them makes the
    /// write answer `Moved`, so a plan never rests on a walk older than its reading.
    pub(crate) async fn move_plan(
        &self,
        kind: &str,
        id: ObjectId,
        parent: ObjectId,
        actor: &PersonRef,
    ) -> Result<Extra<'static>, Refusal> {
        let seen = self.move_read(kind, id, parent, actor).await?;
        self.move_decide(kind, id, parent, actor, seen).await
    }

    /// The roots of the trees a move touches (a first walk finds them) and the sequence of each, read now. Only a folder (a kind that can
    /// hold its own kind) takes the sequences.
    pub(crate) async fn move_read(
        &self,
        kind: &str,
        id: ObjectId,
        parent: ObjectId,
        actor: &PersonRef,
    ) -> Result<Seen, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        if !Self::is_container(&spec, &m) {
            return Ok(Seen::default());
        }
        let own = self.walk(&spec, &m, id, false, actor).await?;
        let target = self.walk(&spec, &m, parent, true, actor).await?;
        let mut roots = vec![own.root(), target.root()];
        roots.dedup();
        let mut seqs = Vec::new();
        for root in &roots {
            seqs.push(self.tree_seq(*root).await?);
        }
        Ok(Seen { roots, seqs })
    }

    /// The walks, the checks, the name row and the next sequence of every tree read in `seen`.
    pub(crate) async fn move_decide(
        &self,
        kind: &str,
        id: ObjectId,
        parent: ObjectId,
        actor: &PersonRef,
        seen: Seen,
    ) -> Result<Extra<'static>, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        let own = self.walk(&spec, &m, id, false, actor).await?;
        if own.ids.len() == 1 {
            return Err(Refusal::RootCannotMove);
        }
        let target = self.walk(&spec, &m, parent, true, actor).await?;
        if target.ids.contains(&id) {
            return Err(Refusal::MoveCycle);
        }
        if target.format != own.format {
            return Err(Refusal::FormatDiffers);
        }
        let mut extra = Extra::default();
        let key = self.member_key(&spec, &m, id).await?;
        extra
            .rows
            .push(name_row(id, &m.space_of(kind), parent, &key));
        if Self::is_container(&spec, &m) {
            let mut roots = vec![own.root(), target.root()];
            roots.dedup();
            // A tree that changed under the first walk (a cross-tree move) is planned again.
            if roots != seen.roots {
                return Err(Refusal::TreeMoved);
            }
            for (root, was) in seen.roots.iter().zip(seen.seqs) {
                let (row, reading) = bump(*root, was);
                extra.rows.push(row);
                extra.readings.push(reading);
            }
        }
        Ok(extra)
    }

    /// Writes a planned move under its readings.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn move_write(
        &self,
        kind: &str,
        id: ObjectId,
        expect: u64,
        parent: ObjectId,
        actor: &PersonRef,
        now: i64,
        extra: Extra<'static>,
    ) -> Result<Created, Refusal> {
        let (_, m) = self.members_of(kind)?;
        let given = [(kebab(&m.parent), parent.canonical())];
        self.update_trusted(kind, id, expect, &given, actor, now, &m.trusted(), extra)
            .await
    }

    /// The sequence of the tree whose root is `root` (a root of `kind` the caller owns): how many moves of folders the tree has taken, 0 when
    /// none. Every such move reads it and writes the next under it, which is what keeps two crossing moves from making a cycle.
    pub async fn tree_sequence(
        &self,
        kind: &str,
        root: ObjectId,
        call: &Verified,
    ) -> Result<u64, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        let actor = caller::person(call)?;
        let up = self.walk(&spec, &m, root, false, &actor).await?;
        if up.ids.len() != 1 {
            return Err(Refusal::RecordUnseen);
        }
        Ok(u64::try_from(self.tree_seq(root).await?.unwrap_or(0)).unwrap_or(0))
    }
}
