//! The legacy online provider is not part of this build.
//!
//! There is no network client, no token handling and no way to construct a provider:
//! `OnlineProvider` wraps an empty type. What remains are the pure output checks that
//! the local model path also uses.
use crate::{
    foundation::{
        CancelToken, ChatProvider, ExternalChatProvider, ProviderConfig, ProviderError,
        ProviderKind, ProviderRequest, ProviderStream,
    },
    privacy::PrivacyApproval,
};
use std::path::{Path, PathBuf};

pub const MAX_OUTPUT_BYTES: usize = 8192;

#[derive(Clone, Debug)]
pub struct OnlinePaths {
    pub config: PathBuf,
}
impl OnlinePaths {
    pub fn default_paths() -> Result<Self, ProviderError> {
        Err(ProviderError::NotImplemented)
    }
    pub fn for_roots(local_app_data: &Path, _user_profile: &Path) -> Self {
        Self {
            config: local_app_data.to_path_buf(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FccConfig {
    pub port: u16,
    pub model_provider: String,
    pub model: String,
    pub max_output_tokens: u16,
    pub max_requests_per_session: u16,
    pub max_output_tokens_per_session: u32,
    pub total_timeout_ms: u32,
}
impl FccConfig {
    pub fn load(_paths: &OnlinePaths) -> Result<Self, ProviderError> {
        Err(ProviderError::NotImplemented)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionReport {
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasoningControl {
    ProviderDefault,
    DisableThinking,
}
impl ReasoningControl {
    pub fn label(self) -> &'static str {
        match self {
            Self::ProviderDefault => "Provider-Standard",
            Self::DisableThinking => "enable_thinking=false (Nemotron Lightning)",
        }
    }
}

fn is_nemotron_lightning_model(model: &str) -> bool {
    let name = model.strip_prefix("nvidia_nim/").unwrap_or(model);
    let model_id = name.strip_prefix("nvidia/").unwrap_or(name);
    let lower = model_id.to_ascii_lowercase();
    lower == "nemotron-3.5-lightning" || lower.starts_with("nemotron-3.5-lightning-")
}

/// Provider- and model-dependent reasoning policy. Only NVIDIA NIM models of the
/// explicit Nemotron 3.5 Lightning family disable thinking by default; all other models
/// keep the provider default.
pub fn reasoning_control(provider: &str, model: &str) -> ReasoningControl {
    if provider == "nvidia_nim" && is_nemotron_lightning_model(model) {
        ReasoningControl::DisableThinking
    } else {
        ReasoningControl::ProviderDefault
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputIssue {
    ControlCharacter,
    InvisibleCharacter,
    AngleBracketOutsideCode,
}
impl OutputIssue {
    pub fn detail(self) -> &'static str {
        match self {
            Self::ControlCharacter => "control_character",
            Self::InvisibleCharacter => "invisible_or_bidi_character",
            Self::AngleBracketOutsideCode => "angle_bracket_outside_code",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Fence {
    marker: char,
    len: usize,
}

/// Streaming validator for visible online text. It rejects control and
/// bidi/invisible characters everywhere, and `<`/`>` outside Markdown code
/// (fenced blocks or 4-space/tab-indented code lines). Code context survives
/// chunk boundaries. Malformed or unmatched backticks grant no allowance.
#[derive(Clone, Debug, Default)]
pub struct OutputGuard {
    in_fence: Option<Fence>,
    line: String,
}
impl OutputGuard {
    pub fn push_str(&mut self, text: &str) -> Result<(), OutputIssue> {
        for c in text.chars() {
            if c == '\n' {
                self.finish_line();
                self.line.clear();
                continue;
            }
            let code = self.in_code_context();
            if c == '\t' {
                // A tab at line start may indent an indented code block; elsewhere
                // tabs are accepted only inside code context.
                if !code && !self.line.is_empty() {
                    return Err(OutputIssue::ControlCharacter);
                }
                self.line.push(c);
                continue;
            }
            if c.is_control() {
                return Err(OutputIssue::ControlCharacter);
            }
            if matches!(
                c,
                '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{feff}'
            ) {
                return Err(OutputIssue::InvisibleCharacter);
            }
            if matches!(c, '<' | '>') && !code {
                return Err(OutputIssue::AngleBracketOutsideCode);
            }
            self.line.push(c);
        }
        Ok(())
    }
    fn in_code_context(&self) -> bool {
        self.in_fence.is_some() || self.line.starts_with("    ") || self.line.starts_with('\t')
    }
    fn finish_line(&mut self) {
        if let Some(fence) = self.in_fence {
            if is_closing_fence(&self.line, fence) {
                self.in_fence = None;
            }
        } else if let Some(fence) = fence_opener(&self.line) {
            self.in_fence = Some(fence);
        }
    }
}

fn fence_opener(line: &str) -> Option<Fence> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && i < 3 && bytes[i] == b' ' {
        i += 1;
    }
    if i >= bytes.len() || bytes[i] == b' ' {
        return None;
    }
    let marker = bytes[i] as char;
    if marker != '`' && marker != '~' {
        return None;
    }
    let start = i;
    while i < bytes.len() && bytes[i] == marker as u8 {
        i += 1;
    }
    let len = i - start;
    if len < 3 {
        return None;
    }
    let info = &line[i..];
    if marker == '`' && info.contains('`') {
        return None;
    }
    Some(Fence { marker, len })
}

fn is_closing_fence(line: &str, fence: Fence) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && i < 3 && bytes[i] == b' ' {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b' ' {
        return false;
    }
    let start = i;
    while i < bytes.len() && bytes[i] == fence.marker as u8 {
        i += 1;
    }
    if i - start < fence.len {
        return false;
    }
    line[i..].chars().all(|c| c == ' ' || c == '\t')
}


/// Uninhabited: no value of this type can exist.
#[derive(Clone)]
enum Never {}

#[derive(Clone)]
pub struct OnlineProvider(Never);
impl OnlineProvider {
    pub fn new(_config: FccConfig, _paths: OnlinePaths) -> Result<Self, ProviderError> {
        Err(ProviderError::NotImplemented)
    }
    pub fn load(_paths: OnlinePaths) -> Result<Self, ProviderError> {
        Err(ProviderError::NotImplemented)
    }
    pub fn fcc_config(&self) -> &FccConfig {
        match self.0 {}
    }
    pub fn budget_usage(&self) -> (u16, u32) {
        match self.0 {}
    }
    pub fn budget_breakdown(&self) -> (u16, u32, u16, u32) {
        match self.0 {}
    }
    pub fn last_diagnostic(&self) -> Option<crate::foundation::StreamDiagnostic> {
        match self.0 {}
    }
    pub fn check_connection(&self) -> Result<ConnectionReport, ProviderError> {
        match self.0 {}
    }
}

impl ChatProvider for OnlineProvider {
    fn kind(&self) -> ProviderKind {
        match self.0 {}
    }
    fn config(&self) -> &ProviderConfig {
        match self.0 {}
    }
    fn check(&self, _request: &ProviderRequest, _cancel: &CancelToken) -> Result<(), ProviderError> {
        match self.0 {}
    }
    fn stream(
        &mut self,
        _request: ProviderRequest,
        _cancel: CancelToken,
    ) -> Result<Box<dyn ProviderStream>, ProviderError> {
        match self.0 {}
    }
}

impl ExternalChatProvider for OnlineProvider {
    fn stream_external(
        &mut self,
        _request: ProviderRequest,
        _approval: PrivacyApproval,
        _cancel: CancelToken,
    ) -> Result<Box<dyn ProviderStream>, ProviderError> {
        match self.0 {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_control_only_disables_thinking_for_nemotron_lightning() {
        assert_eq!(
            reasoning_control(
                "nvidia_nim",
                "nvidia_nim/nvidia/nemotron-3.5-lightning-30b-a3b"
            ),
            ReasoningControl::DisableThinking
        );
        assert_eq!(
            reasoning_control(
                "nvidia_nim",
                "nvidia_nim/nvidia/nemotron-3.5-lightning-custom"
            ),
            ReasoningControl::DisableThinking
        );
        assert_eq!(
            reasoning_control("nvidia_nim", "nvidia_nim/nvidia/nemotron-3-ultra-550b-a55b"),
            ReasoningControl::ProviderDefault
        );
        assert_eq!(
            reasoning_control("nvidia_nim", "nvidia_nim/nvidia/nemotron-lightning-30b"),
            ReasoningControl::ProviderDefault
        );
        assert_eq!(
            reasoning_control(
                "nvidia_nim",
                "nvidia_nim/nvidia/nemotron-3.5-ultra-lightning"
            ),
            ReasoningControl::ProviderDefault
        );
        assert_eq!(
            reasoning_control("openai", "openai/nemotron-3.5-lightning"),
            ReasoningControl::ProviderDefault
        );
    }

    #[test]
    fn output_guard_allows_angles_only_inside_markdown_code() {
        let mut guard = OutputGuard::default();
        assert_eq!(
            guard.push_str("Hallo <script>"),
            Err(OutputIssue::AngleBracketOutsideCode)
        );

        let mut guard = OutputGuard::default();
        guard
            .push_str("```csharp\n\tif (a < b) { return a => b; }\n```\n")
            .expect("fenced C# code");
        assert_eq!(
            guard.push_str("<script>"),
            Err(OutputIssue::AngleBracketOutsideCode)
        );
        // Malformed or unmatched backticks must not open a code allowance.
        assert_eq!(
            guard.push_str("a `b`` c <script>"),
            Err(OutputIssue::AngleBracketOutsideCode)
        );
        assert_eq!(
            guard.push_str("`List<string>`"),
            Err(OutputIssue::AngleBracketOutsideCode)
        );
        assert_eq!(
            guard.push_str("Hallo\tWelt"),
            Err(OutputIssue::ControlCharacter)
        );

        let mut guard = OutputGuard::default();
        guard
            .push_str("    List<string> x => x;\n")
            .expect("4-space indented code");
        assert_eq!(
            guard.push_str("<script>"),
            Err(OutputIssue::AngleBracketOutsideCode)
        );

        let mut guard = OutputGuard::default();
        guard
            .push_str("\tList<string> x => x;\n")
            .expect("tab-indented code");
        assert_eq!(
            guard.push_str("<script>"),
            Err(OutputIssue::AngleBracketOutsideCode)
        );

        let mut guard = OutputGuard::default();
        guard
            .push_str("~~~csharp\nList<string> x;\n~~~\n")
            .expect("tilde fence");
        assert_eq!(
            guard.push_str("x < y"),
            Err(OutputIssue::AngleBracketOutsideCode)
        );

        let mut guard = OutputGuard::default();
        assert_eq!(
            guard.push_str("Steuer\u{7}"),
            Err(OutputIssue::ControlCharacter)
        );
        let mut guard = OutputGuard::default();
        assert_eq!(
            guard.push_str("Bidi\u{202e}"),
            Err(OutputIssue::InvisibleCharacter)
        );
    }
}
