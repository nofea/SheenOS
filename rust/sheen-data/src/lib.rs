//! What the `data` service, the shell and the setup agree on: which passphrases are
//! possible, and how one is sent and answered (decision 44).

mod passphrase;
mod protocol;

pub use passphrase::{is_allowed, Passphrase, PassphraseError, MAX_LENGTH, MIN_LENGTH};
pub use protocol::{ask, read_passphrase, Answer, State, SOCKET_PATH, STATE_PATH};
