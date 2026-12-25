use crate::conversation::Intent;
#[derive(Debug, PartialEq, Eq)]
pub struct ProviderError;
/// Only a recognized intent crosses this boundary. No raw prompts or tool handles.
pub trait Provider {
    fn respond(&self, intent: Intent) -> Result<Intent, ProviderError>;
}
pub struct Mock;
impl Provider for Mock {
    fn respond(&self, intent: Intent) -> Result<Intent, ProviderError> {
        Ok(intent)
    }
}
