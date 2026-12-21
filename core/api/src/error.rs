use thiserror::Error;

/// Errors surfaced to shells.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// The command was invalid for the current state.
    #[error(transparent)]
    State(#[from] pb_state::Error),
    /// A URL could not be parsed.
    #[error(transparent)]
    Privacy(#[from] pb_privacy::Error),
    /// The engine cannot apply content blocking.
    #[error(transparent)]
    Shields(#[from] pb_shields::Error),
    /// The engine adapter failed.
    #[error(transparent)]
    Port(#[from] pb_ports::PortError),
}
