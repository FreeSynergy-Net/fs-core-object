//! The batch import of names into one folder: the way a disk's names enter a person's tree. The answer says per name what happened, so a
//! disk that holds two spellings of one name (a composed and a decomposed one) is REPORTED as a collision, never merged and never dropped.
//!
//! Pattern: Batch of independent words (each name goes through `member_create`; the answer is one line per name, in the order given).

use fs_core_objects_store::codec::{get_text, id_value, text};
use fs_core_value::ObjectId;
use fs_door_client::WriteGrant;

use crate::host::Created;
use crate::item_batch_ops::MAX_BATCH;
use crate::{ObjectHost, Refusal, caller};

/// What happened to one name of an import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportOutcome {
    /// The member was made.
    Created(Created),
    /// A member of this very name (as written) is in the folder already: nothing changed.
    Unchanged(ObjectId),
    /// A member whose name has the same compare key but another spelling is in the folder: it is named, and nothing was made or changed.
    Collision(ObjectId),
    /// A member of that name is in the trash of this folder: restore or purge it first.
    InTrash,
    /// The format of the tree refuses the name: the stable code of the rule.
    Refused(&'static str),
}

impl ObjectHost {
    /// Imports `names` into the folder `parent` as members of `kind` (each with the `extra` fields), as the person of `grant`, and answers one
    /// outcome per name, in the order given. A name that fails alone does not stop the others. The tree must be of the person.
    ///
    /// # Errors
    /// The refusals of `member_create` that are not about one name (an unseen folder, a wrong kind, a stale key table), and `value-invalid` for
    /// more than [`MAX_BATCH`] names.
    pub async fn member_import(
        &self,
        kind: &str,
        parent: ObjectId,
        names: &[String],
        extra: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Vec<(String, ImportOutcome)>, Refusal> {
        if names.len() > MAX_BATCH {
            return Err(Refusal::Invalid(vec![fs_core_objects_store::Problem {
                field: "names".to_owned(),
                reason: "batch-invalid".to_owned(),
            }]));
        }
        let (spec, m) = self.members_of(kind)?;
        let actor = caller::person(grant.call())?;
        let up = self.walk(&spec, &m, parent, true, &actor).await?;
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            let outcome = match self
                .member_create(kind, Some(parent), name, None, extra, grant, now)
                .await
            {
                Ok(made) => ImportOutcome::Created(made),
                Err(Refusal::NameInvalid(code)) => ImportOutcome::Refused(code),
                Err(Refusal::NameInTrash) => ImportOutcome::InTrash,
                Err(Refusal::NameTaken) => {
                    let (written, compare) = crate::member_format::stored(up.format, name)?;
                    let held = self
                        .holder_of(&spec, &m, kind, parent, &compare)
                        .await?
                        .ok_or(Refusal::NameTaken)?;
                    if held.1 == written {
                        ImportOutcome::Unchanged(held.0)
                    } else {
                        ImportOutcome::Collision(held.0)
                    }
                }
                Err(other) => return Err(other),
            };
            out.push((name.clone(), outcome));
        }
        Ok(out)
    }

    /// The live member of `parent` that holds the compare key `compare`: its id and the name as it is stored.
    async fn holder_of(
        &self,
        spec: &crate::KindData,
        m: &crate::members::MemberSpec,
        kind: &str,
        parent: ObjectId,
        compare: &str,
    ) -> Result<Option<(ObjectId, String)>, Refusal> {
        let c = self.store.read().await;
        let sql = format!(
            "SELECT t.object, t.{title} FROM fs_member_name n JOIN {table} t ON t.object = n.object \
             JOIN objects o ON o.id = n.object \
             WHERE n.space = ? AND n.parent = ? AND n.name_key = ? AND o.deleted IS NULL",
            title = spec.title,
            table = spec.table.name,
        );
        let params = vec![text(&m.space_of(kind)), id_value(parent), text(compare)];
        let rows = c.query(&sql, params).await?;
        let Some(row) = rows.first() else {
            return Ok(None);
        };
        let id = fs_core_objects_store::codec::get_id(row, 0)?;
        Ok(Some((id, get_text(row, 1)?)))
    }
}
