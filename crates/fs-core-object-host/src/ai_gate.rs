//! The one place that holds an AI to the ceiling of a kind: `ai_access` of the kind's sheet, read from the stamp's ORIGIN (a run an AI
//! started is an AI, whatever the run says of itself).
//!
//! Pattern: Guard - every DATA word asks [`KindData::actor`] instead of [`caller::person_or_run`], so there is no word that forgets the ceiling.

use fs_core_door_client::Verified;
use fs_core_value::{PartyKind, PersonRef};
use fs_format_fsp::AiAccess;

use crate::{KindData, Refusal, caller};

/// What the word does to the kind: a read leaves it as it is, a write changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    Read,
    Write,
}

impl KindData {
    /// The person a data word of this kind acts as. A person or a run of a person: as [`caller::person_or_run`]. A call whose seat or origin
    /// is an AI: the principal person it works for, and only inside the ceiling `ai_access` of the kind: `No` answers every word, `Read`
    /// answers the reads and refuses every write, `Write` answers both; a ceiling this host does not know is `No`. A read the ceiling
    /// refuses answers like a record that is absent (`record-unseen`), a write like any actor that is no person (`actor-not-a-person`):
    /// one answer per direction, whatever the reason. An AI never gets a word that destroys or changes rights (those ask
    /// [`caller::person`]), a delegated stamp is refused first (as for everyone), and a write still needs the door's write grant.
    pub(crate) fn actor(&self, call: &Verified, need: Need) -> Result<PersonRef, Refusal> {
        let stamp = call.stamp();
        let ai_chain = stamp.acting() == fs_core_contract::Acting::Ai
            || stamp.origin_acting() == fs_core_contract::Acting::Ai;
        if !ai_chain {
            return caller::person_or_run(call);
        }
        if stamp.delegated().is_some() {
            return Err(Refusal::DelegatedNotServed);
        }
        let allowed = matches!(
            (self.ai_access, need),
            (AiAccess::Write, _) | (AiAccess::Read, Need::Read)
        );
        if !allowed {
            return Err(match need {
                Need::Read => Refusal::RecordUnseen,
                Need::Write => Refusal::ActorNotPerson,
            });
        }
        if stamp.principal() == stamp.caller() {
            return Err(Refusal::PrincipalNotPerson);
        }
        Ok(PersonRef {
            id: stamp.principal().clone(),
            kind: PartyKind::Person,
            frozen_copy: None,
        })
    }

    /// The actor of a read word of this kind (see [`Self::actor`]).
    pub(crate) fn reader(&self, call: &Verified) -> Result<PersonRef, Refusal> {
        self.actor(call, Need::Read)
    }

    /// The actor of a write word of this kind (see [`Self::actor`]).
    pub(crate) fn writer(&self, call: &Verified) -> Result<PersonRef, Refusal> {
        self.actor(call, Need::Write)
    }
}
