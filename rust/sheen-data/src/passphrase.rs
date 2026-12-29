//! The passphrase: its rule, and a buffer that is wiped after use (T19).

use std::fmt;
use std::sync::atomic::{compiler_fence, Ordering};

/// Fewest characters.
pub const MIN_LENGTH: usize = 12;

/// Most characters.
pub const MAX_LENGTH: usize = 128;

/// Checks whether a character may be in a passphrase. The shell's keyboard has a key
/// for every one of them, so whatever the setup accepts can be typed on the phone.
///
/// # Arguments
///
/// * `character` - The character.
///
/// # Returns
///
/// `true` for the printable ASCII characters, which include the space.
pub fn is_allowed(character: char) -> bool {
    matches!(character, ' '..='~')
}

/// Why a text can't be a passphrase. Never contains any of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassphraseError {
    /// It has fewer than `MIN_LENGTH` characters.
    TooShort,
    /// It has more than `MAX_LENGTH` characters.
    TooLong,
    /// It has a character that `is_allowed` refuses.
    BadCharacter,
}

impl fmt::Display for PassphraseError {
    /// Writes what is wrong, for the owner.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination formatter.
    ///
    /// # Returns
    ///
    /// The formatter's result.
    ///
    /// # Errors
    ///
    /// Propagates formatter errors.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(f, "the passphrase needs at least {MIN_LENGTH} characters"),
            Self::TooLong => write!(f, "the passphrase may have at most {MAX_LENGTH} characters"),
            Self::BadCharacter => write!(
                f,
                "the passphrase may only have letters, digits, spaces and the signs of a US keyboard"
            ),
        }
    }
}

impl std::error::Error for PassphraseError {}

/// A passphrase, or the part of one that has been typed so far. Its memory is
/// overwritten when it is cleared or dropped, and it can't be printed.
pub struct Passphrase {
    /// The characters, which are all ASCII. Never grows beyond the capacity it starts
    /// with, because moving it would leave a copy behind.
    text: Vec<u8>,
}

impl Passphrase {
    /// Creates an empty one.
    ///
    /// # Returns
    ///
    /// The passphrase, to be filled with `push`.
    pub fn new() -> Self {
        Self {
            text: Vec::with_capacity(MAX_LENGTH),
        }
    }

    /// Adds a character at the end.
    ///
    /// # Arguments
    ///
    /// * `character` - The character.
    ///
    /// # Errors
    ///
    /// If it isn't allowed, or there is no room. The passphrase stays as it is.
    pub fn push(&mut self, character: char) -> Result<(), PassphraseError> {
        if !is_allowed(character) {
            return Err(PassphraseError::BadCharacter);
        }

        if self.text.len() == MAX_LENGTH {
            return Err(PassphraseError::TooLong);
        }

        self.text.push(character as u8);
        Ok(())
    }

    /// Removes the last character, if there is one.
    pub fn pop(&mut self) {
        if let Some(last) = self.text.last_mut() {
            wipe(std::slice::from_mut(last));
            self.text.pop();
        }
    }

    /// Removes and overwrites everything.
    pub fn clear(&mut self) {
        wipe(&mut self.text);
        self.text.clear();
    }

    /// Counts the characters.
    ///
    /// # Returns
    ///
    /// The number of characters.
    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// Checks whether nothing has been typed.
    ///
    /// # Returns
    ///
    /// `true` if there are no characters.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Returns the characters of a passphrase that is long enough to be one.
    ///
    /// # Returns
    ///
    /// The bytes, for `cryptsetup` or the service's socket and nothing else.
    ///
    /// # Errors
    ///
    /// `TooShort` if characters are missing.
    pub fn complete(&self) -> Result<&[u8], PassphraseError> {
        if self.text.len() < MIN_LENGTH {
            Err(PassphraseError::TooShort)
        } else {
            Ok(&self.text)
        }
    }
}

impl Default for Passphrase {
    /// Creates an empty one.
    ///
    /// # Returns
    ///
    /// The same as `new`.
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Passphrase {
    /// Overwrites the memory before it is given back.
    fn drop(&mut self) {
        self.clear();
    }
}

/// Overwrites memory in a way that the compiler doesn't leave out.
///
/// # Arguments
///
/// * `bytes` - The memory.
pub(crate) fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: `byte` is a valid, exclusive reference for the whole call.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }

    compiler_fence(Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types a text.
    ///
    /// # Arguments
    ///
    /// * `text` - The characters.
    ///
    /// # Returns
    ///
    /// The passphrase, or why a character was refused.
    fn typed(text: &str) -> Result<Passphrase, PassphraseError> {
        let mut passphrase = Passphrase::new();
        text.chars().try_for_each(|character| passphrase.push(character))?;
        Ok(passphrase)
    }

    #[test]
    fn fr51_the_length_has_limits() {
        assert_eq!(
            typed(&"a".repeat(11)).unwrap().complete(),
            Err(PassphraseError::TooShort)
        );
        assert_eq!(typed(&"a".repeat(12)).unwrap().complete(), Ok([b'a'; 12].as_slice()));
        assert_eq!(typed(&"a".repeat(128)).unwrap().complete().unwrap().len(), 128);
        assert_eq!(typed(&"a".repeat(129)).err(), Some(PassphraseError::TooLong));
    }

    #[test]
    fn fr51_only_printable_ascii_is_allowed() {
        assert_eq!((0..=127u8).filter(|&byte| is_allowed(byte.into())).count(), 95);

        for bad in ["\n", "\t", "\0", "\x7f", "é", "ı", "😀"] {
            assert_eq!(typed(bad).err(), Some(PassphraseError::BadCharacter), "{bad:?}");
        }
    }

    #[test]
    fn fr51_typing_can_be_corrected() {
        let mut passphrase = typed("twelve charsx").unwrap();
        passphrase.pop();
        assert_eq!(passphrase.complete(), Ok(b"twelve chars".as_slice()));
        passphrase.clear();
        passphrase.pop();
        assert!(passphrase.is_empty());
    }

    /// Reads the memory of a removed text, which is still there because a `Vec` keeps
    /// what it has allocated.
    #[test]
    fn t19_removed_characters_are_overwritten() {
        let mut passphrase = typed("a secret passphrase").unwrap();
        let start = passphrase.text.as_ptr();
        passphrase.pop();
        // SAFETY: byte 18 is inside the allocation of 128 bytes and was written before.
        assert_eq!(unsafe { *start.add(18) }, 0);

        passphrase.clear();
        // SAFETY: the same allocation, whose first 19 bytes have been written.
        let left = unsafe { std::slice::from_raw_parts(start, 19) };
        assert_eq!(left, [0; 19]);
    }

    #[test]
    fn t19_a_full_passphrase_was_never_moved() {
        let mut passphrase = Passphrase::new();
        let start = passphrase.text.as_ptr();

        while passphrase.push('x').is_ok() {}

        assert_eq!(passphrase.text.as_ptr(), start);
    }
}
