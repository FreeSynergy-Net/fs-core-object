//! Which words a kind offers: the generic words of a person (by the word sets of the kind) and the words of a module (by its key; only a
//! function the sheet declared absent stays closed).
//!
//! Pattern: Specification over the word sets of a kind.

use fs_format_fsp::WordSet;

use crate::kind_data::KindData;

impl KindData {
    /// The word `word` of a MODULE: the key is the capability, so the word sets of the kind do not matter, but a function the sheet declared
    /// ABSENT stays absent for everyone.
    pub(crate) fn offers_to_module(&self, word: &'static str) -> Result<(), crate::Refusal> {
        if self.absent.contains(&crate::absent::function_of(word)) {
            return Err(crate::Refusal::WordNotOffered(format!(
                "{}.{word}",
                self.kind
            )));
        }
        Ok(())
    }

    /// The generic word `word` is offered when a word set of the kind holds it: the table is the format crate's `SET_WORDS` (`create` and
    /// `update` need `Records`, `delete` and `restore` need `Trash`, `list` needs `Records` or `Read`, `versions` needs `Versions`), the
    /// read word of the parts (`items`) needs `Records` or `Read`, and a word in no table is not offered.
    pub(crate) fn offers(&self, word: &'static str) -> Result<(), crate::Refusal> {
        let held = |set: &WordSet| self.sets.contains(set);
        let ok = if self.absent.contains(&crate::absent::function_of(word)) {
            false
        } else if fs_format_fsp::PART_READ_WORDS.contains(&word) {
            held(&WordSet::Records) || held(&WordSet::Read)
        } else {
            fs_format_fsp::SET_WORDS
                .iter()
                .any(|(set, words)| held(set) && words.contains(&word))
        };
        if ok {
            Ok(())
        } else {
            Err(crate::Refusal::WordNotOffered(format!(
                "{}.{word}",
                self.kind
            )))
        }
    }
}
