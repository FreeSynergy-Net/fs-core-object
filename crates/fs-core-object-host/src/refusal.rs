//! Why a word of the host gave no result: a stable code, never a sentence.
//!
//! Pattern: Value Object - a closed list of reasons with stable codes.

use fs_objects::{Error, Problem};

/// A refusal of a word. The code is the same for the same reason; the fields name where it failed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// The host serves no kind of this name.
    UnknownKind,
    /// A field that the kind does not have.
    UnknownField(String),
    /// The stamp acts for another person: not served until the intersection of both rights exists.
    DelegatedNotServed,
    /// The actor is not a person (an AI, a machine, a run): nothing is written or read for it.
    ActorNotPerson,
    /// The record was changed by someone else since the caller saw it (its revision is not the one given).
    Changed,
    /// No such live record of the kind that the caller owns (absent, trashed, another kind and not owned answer the same).
    RecordUnseen,
    /// A column name that has no kebab spelling on the wire (it must be lower-case words of letters and digits joined by `_`).
    ColumnName(String),
    /// A required column that joins after the first version of its kind has no default for the rows that exist.
    ColumnRequiredWithoutDefault(String),
    /// A default that the column's type does not take, or whose text is outside the characters a default may hold.
    ColumnDefaultRefused(String),
    /// A column retired while the kind still needs it (its title, its flag, a rule of a part).
    ColumnDropRefused(String),
    /// The part is written by the module's own words only (`native_only` in the sheet): a generic word may not write it.
    PartNativeOnly(String),
    /// The module is registered already, or the host holds the most modules it may.
    ModuleExists(String),
    /// A kind is added to a module that is not registered.
    ModuleUnknown(String),
    /// The kind has no owned part of this name.
    PartUnknown(String),
    /// The container holds the most parts of this name it may.
    PartFull(String),
    /// No part of this id in this container (absent, another container's and not seen answer the same).
    ItemUnseen,
    /// Two rows of one container hold the same value in a column that is unique there.
    Duplicate(String),
    /// A row of a one-of group does not match the word of its select column.
    SumMismatch(String),
    /// A row names a row this unit removes (a rule `names` restricts, it never cascades).
    StillNamed(String),
    /// A row names a row that does not exist in the container.
    NameUnknown(String),
    /// A refusal of the container values: a cursor, an order key or a page limit.
    Container(fs_object::ContainerError),
    /// The module key is not the key of the module that owns this kind.
    ModuleKeyWrong,
    /// A name of `word_written` is not read-only or is no field of the kind.
    WordWrittenInvalid(String),
    /// The principal of a seat that is not a person is the seat itself.
    PrincipalNotPerson,
    /// A machine seat made too many records of this kind for one person in this hour.
    ModuleCreateCeiling,
    /// Writers kept taking the same place in one container, more often than the retry bound allows.
    OrderRaced,
    /// Two kinds (or a kind and one of its parts) write the same table: their rows would mix.
    TableShared(String),
    /// A kind of this name is already served: a second description of it is refused.
    KindExists(String),
    /// A field only the module's own words write.
    ReadOnly(String),
    /// A reference field points at an object that is absent, trashed or not seen by the caller (one answer for all three).
    ReferenceUnseen(String),
    /// A required field nobody said.
    MissingField(String),
    /// The field has a column type the host does not write yet.
    FieldTypeUnsupported(String),
    /// A value that does not fit its column; one problem per field.
    Invalid(Vec<Problem>),
    /// A `read_only` or `refs` entry of a sheet names no field of its kind, or a reference field has no entry (or an entry is on a field that is
    /// no reference): the sheet protects or points at nothing.
    SheetEntryUnknown(String),
    /// A table name a sheet would make is longer than the host builds or is no table word.
    TableNameInvalid(String),
    /// A module with more tables or fields than the host's limits allow.
    ModuleTooLarge(String),
    /// The host has built (and leaked) as many table sets as it may; a refused sheet counts too.
    BuildSlotsUsedUp,
    /// A reference field points at a kind that is neither in the sheet nor registered.
    ReferenceTargetUnknown(String),
    /// The kind does not offer this generic word (its sheet lists no word set that holds it); the module's own words do the work.
    WordNotOffered(String),
    /// A kind's `run_log` names a state column that is not one or that a generic word could write, states that do not fit, or a part that is not native-only and append-only with the columns of a step.
    RunLogSpecWrong(String),
    /// The state a run was asked to take is not one of its states.
    RunStateUnknown,
    /// The state of a run never goes back.
    RunStateBackward,
    /// Two live records of the kind share the name the asker looks for.
    NameAmbiguous,
    /// The outcome text is over the host's bound or is not the canonical text of an outcome (the codec of `Outcome` is the judge).
    OutcomeInvalid,
    /// The run already holds this step: a step is written once, never changed.
    StepExists,
    /// The run of this step has ended: no outcome is added after the end.
    RunEnded,
    /// The kind is not a kind of members (its description has no `members`).
    NotMembers(String),
    /// A name that does not fit the format of its tree (the code names the rule), or a format word nobody knows.
    NameInvalid(&'static str),
    /// Another node of the same folder has a name with the same compare key.
    NameTaken,
    /// A tree deeper than the bound.
    TreeTooDeep,
    /// A move that would put a folder below itself.
    MoveCycle,
    /// The compare keys were made by another release of the Unicode data than the one this host runs: the member words that write refuse
    /// until `member_rekey` has made every key again.
    KeysStale,
    /// The re-key would give two members of one folder the same key; nothing was changed. The ids name every member of a clashing group; answer with `renames`.
    KeyCollision(Vec<fs_core_value::ObjectId>),
    /// A root stores a format word this host does not know.
    FormatUnknown,
    /// A root has no folder to leave: it cannot be moved.
    RootCannotMove,
    /// The name is held by a member in the trash: restore or purge that one first.
    NameInTrash,
    /// Folders of the tree moved at the same time and the move kept losing; nothing was written.
    TreeMoved,
    /// A move into a tree of another name format (a change of format is a copy into a new tree).
    FormatDiffers,
    /// The kind is not a kind of groups, or its description of one is wrong (a column missing or of the wrong type).
    NotAGroup(String),
    /// A kind of groups asks for a depth outside 1 to the compiled ceiling.
    GroupDepthInvalid(String),
    /// The identity service is the truth of this group: the host writes its people only from the service.
    GroupMirrored,
    /// The person is in the group already.
    AlreadyMember,
    /// The person is not in the group.
    NotMember,
    /// Nobody asked the person (no pending invitation or request of their own): a person enters only by their own act.
    ConsentMissing,
    /// A nest that would put a group below itself (the one bit that a path exists; no id is named).
    NestCycle,
    /// A nest deeper than the kind's `max_depth`.
    NestTooDeep,
    /// A walk of the nests met more groups than the host allows.
    NestTooWide,
    /// Nestings of the same groups raced and the nest kept losing; nothing was written.
    NestRaced,
    /// A nest the asker may not be told the reason of (too deep, too wide or held twice, through a group the asker does not see).
    NestRefused,
    /// The two groups are tied by a nest or a list already (a pair has one relation only).
    GroupHeldTwice,
    /// The two groups are of kinds of different name spaces: they may not be nested.
    GroupSpaceDiffers,
    /// The holder's side has not approved this nest (no stored approval).
    ApprovalMissing,
    /// The group is not nested in the other.
    NotNested,
    /// A layered kind names columns that do not exist or have the wrong type.
    LayerSpecWrong(String),
    /// A layered kind whose title is not of the sheet type `name` (the slot is a name).
    LayeredNeedsName(String),
    /// A layered kind that is not `secure` (its delete must be the trash).
    LayeredNeedsSecure(String),
    /// A kind that is layered AND members or groups (a kind is a shelf, a tree or a group, never two).
    LayeredNotMember(String),
    /// A layered kind whose table has no unique index over (title, layer, holder).
    LayeredIndexMissing(String),
    /// The person has an entry for this slot already (a second own entry per slot per person is refused; change that one).
    CopyExists,
    /// The kind is not a layered kind (it has no shelf).
    NotLayered(String),
    /// The layer of this entry is not the actor's to change (a shipped entry nobody changes; an installation entry only its owner).
    LayerReadOnly,
    /// The person has an own entry for this slot in the trash: restore or purge it first (the id is named).
    CopyInTrash(fs_core_value::ObjectId),
    /// A part is append-only but not `native_only`: a generic word could write it.
    AppendNeedsNative(String),
    /// A group may not be its own managers group unless the owner says so explicitly.
    GroupManagersSelf,
    /// The last owner may not leave, be removed or delete the group while other people are in it: the group is handed over first.
    LastOwner,
    /// A live field of the record could not be read now (the state word of the source): nothing is answered as if complete.
    Live(fs_object::LiveRefusal),
    /// A live source is registered twice for one field, or for a field the kind already holds as a column.
    LiveField(String),
    /// The re-key step does not serve a tree whose format is not portable yet (it would make wrong keys).
    RekeyFormat,
    /// A content field of the kind is not a distinct read-only column.
    ContentField(String),
    /// No content seam is wired, or the content store failed.
    ContentUnavailable,
    /// The bytes passed the size ceiling of the content seam; nothing was stored.
    ContentTooLarge,
    /// No bytes are held under the digest.
    ContentMissing,
    /// The stored bytes do not hash to their digest: they are never served as the content.
    ContentDigestMismatch,
    /// The store cannot do it now.
    Unavailable,
}

impl Refusal {
    /// The stable code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownKind => "kind-unknown",
            Self::UnknownField(_) => "field-unknown",
            Self::Live(state) => state.word(),
            Self::LiveField(_) => "live-field-invalid",
            Self::RekeyFormat => "member-rekey-format-not-served",
            Self::ContentField(_) => "content-field-invalid",
            Self::ContentUnavailable => "content-unavailable",
            Self::ContentTooLarge => "content-too-large",
            Self::ContentMissing => "content-missing",
            Self::ContentDigestMismatch => "content-digest-mismatch",
            Self::DelegatedNotServed => "delegated-not-served",
            Self::ActorNotPerson => "actor-not-a-person",
            Self::Changed => "changed",
            Self::RecordUnseen => "record-unseen",
            Self::ColumnName(_) => "column-name-invalid",
            Self::ColumnRequiredWithoutDefault(_) => "column-required-without-default",
            Self::ColumnDefaultRefused(_) => "column-default-refused",
            Self::ColumnDropRefused(_) => "column-drop-refused",
            Self::PartNativeOnly(_) => "part-native-only",
            Self::ModuleExists(_) => "module-exists",
            Self::ModuleUnknown(_) => "module-unknown",
            Self::PartUnknown(_) => "part-unknown",
            Self::PartFull(_) => "part-full",
            Self::ItemUnseen => "item-unseen",
            Self::Duplicate(_) => "duplicate",
            Self::SumMismatch(_) => "sum-mismatch",
            Self::StillNamed(_) => "still-named",
            Self::NameUnknown(_) => "name-unknown",
            Self::Container(e) => e.code(),
            Self::OrderRaced => "order-raced",
            Self::ModuleKeyWrong => "module-key-wrong",
            Self::ModuleCreateCeiling => "module-create-ceiling",
            Self::PrincipalNotPerson => "principal-not-person",
            Self::WordWrittenInvalid(_) => "word-written-invalid",
            Self::TableShared(_) => "table-shared",
            Self::KindExists(_) => "kind-exists",
            Self::ReadOnly(_) => "field-read-only",
            Self::ReferenceUnseen(_) => "reference-unseen",
            Self::MissingField(_) => "field-missing",
            Self::FieldTypeUnsupported(_) => "field-type-unsupported",
            Self::Invalid(_) => "value-invalid",
            Self::SheetEntryUnknown(_) => "sheet-entry-unknown",
            Self::TableNameInvalid(_) => "table-name-invalid",
            Self::ModuleTooLarge(_) => "module-too-large",
            Self::BuildSlotsUsedUp => "build-slots-used-up",
            Self::ReferenceTargetUnknown(_) => "reference-target-unknown",
            Self::WordNotOffered(_) => "word-not-offered",
            Self::RunLogSpecWrong(_) => "run-log-spec-wrong",
            Self::RunStateUnknown => "run-state-unknown",
            Self::RunStateBackward => "run-state-backward",
            Self::NameAmbiguous => "name-ambiguous",
            Self::OutcomeInvalid => "outcome-invalid",
            Self::StepExists => "step-exists",
            Self::RunEnded => "run-ended",
            Self::NotMembers(_) => "kind-not-members",
            Self::NameInvalid(code) => code,
            Self::NameTaken => "name-taken",
            Self::TreeTooDeep => "tree-too-deep",
            Self::TreeMoved => "tree-moved",
            Self::RootCannotMove => "root-cannot-move",
            Self::KeysStale => "member-keys-stale",
            Self::KeyCollision(_) => "key-collision",
            Self::FormatUnknown => "format-unknown",
            Self::NameInTrash => "name-in-trash",
            Self::MoveCycle => "move-cycle",
            Self::FormatDiffers => "format-differs",
            Self::NotAGroup(_) => "not-a-group",
            Self::GroupDepthInvalid(_) => "group-depth-invalid",
            Self::GroupMirrored => "group-mirrored",
            Self::AlreadyMember => "already-member",
            Self::NotMember => "not-member",
            Self::ConsentMissing => "consent-missing",
            Self::NestCycle => "nest-cycle",
            Self::NestTooDeep => "nest-too-deep",
            Self::NestTooWide => "nest-too-wide",
            Self::NestRaced => "nest-raced",
            Self::NestRefused => "nest-refused",
            Self::GroupHeldTwice => "group-held-twice",
            Self::GroupSpaceDiffers => "group-space-differs",
            Self::ApprovalMissing => "approval-missing",
            Self::NotNested => "not-nested",
            Self::LayerSpecWrong(_) => "layer-spec-wrong",
            Self::LayeredNeedsName(_) => "layered-needs-name",
            Self::LayeredNeedsSecure(_) => "layered-needs-secure",
            Self::LayeredNotMember(_) => "layered-not-member",
            Self::LayeredIndexMissing(_) => "layered-index-missing",
            Self::CopyExists => "copy-exists",
            Self::NotLayered(_) => "not-layered",
            Self::LayerReadOnly => "layer-read-only",
            Self::CopyInTrash(_) => "copy-in-trash",
            Self::AppendNeedsNative(_) => "append-needs-native",
            Self::GroupManagersSelf => "group-managers-self",
            Self::LastOwner => "last-owner",
            Self::Unavailable => "store-unavailable",
        }
    }
}

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        match e {
            Error::Invalid(problems) => Self::Invalid(problems),
            Error::Changed { .. } => Self::Changed,
            Error::Moved { .. } => Self::TreeMoved,
            _ => Self::Unavailable,
        }
    }
}
