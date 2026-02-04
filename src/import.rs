use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Import {
  pub(crate) optional: bool,
  pub(crate) path: String,
}
