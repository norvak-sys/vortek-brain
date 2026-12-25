//! Provider foundation for ECO, LOCAL, ONLINE and RESEARCH.
//! AI03F implements no network provider. AI03G enables only the hardened FCC ONLINE route.
use crate::{
    grounding::{GroundedContext, MAX_CONTEXT_BYTES, MAX_CONTEXT_TOKENS},
    privacy::{ExternalPayload, PrivacyApproval, PrivacyFilter, ReleasePolicy},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Eco,
    Local,
    Online,
    Research,
}
impl ProviderKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Eco => "ECO",
            Self::Local => "LOCAL",
            Self::Online => "ONLINE",
            Self::Research => "RESEARCH",
        }
    }
    pub fn requires_network(self) -> bool {
        matches!(self, Self::Online | Self::Research)
    }
    pub fn implemented_in_ai03f(self) -> bool {
        matches!(self, Self::Eco | Self::Local)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Offline,
    Eco,
    Local,
    Online,
    Gaming,
}
impl Mode {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "OFFLINE" => Self::Offline,
            "ECO" => Self::Eco,
            "LOCAL" => Self::Local,
            "ONLINE" => Self::Online,
            "GAMING" => Self::Gaming,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Offline => "OFFLINE",
            Self::Eco => "ECO",
            Self::Local => "LOCAL",
            Self::Online => "ONLINE",
            Self::Gaming => "GAMING",
        }
    }
}

/// Authentication is never stored in a config value. Future FCC uses an external process token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthMode {
    None,
    ExternalLocalToken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceClass {
    None,
    CpuWorker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostPolicy {
    pub max_requests_per_session: u16,
    pub max_output_tokens_per_request: u16,
    pub max_output_tokens_per_session: u32,
}
impl CostPolicy {
    pub fn local_default() -> Self {
        Self {
            max_requests_per_session: 64,
            max_output_tokens_per_request: 256,
            max_output_tokens_per_session: 4096,
        }
    }
    pub fn online_future_default() -> Self {
        Self {
            max_requests_per_session: 8,
            max_output_tokens_per_request: 256,
            max_output_tokens_per_session: 1024,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub model: Option<String>,
    pub streaming: bool,
    pub timeout_ms: u32,
    pub max_context_tokens: u32,
    pub max_output_tokens: u16,
    pub auth: AuthMode,
    pub resource: ResourceClass,
    pub cost: CostPolicy,
}
impl ProviderConfig {
    pub fn eco() -> Self {
        Self {
            kind: ProviderKind::Eco,
            model: None,
            streaming: false,
            timeout_ms: 2000,
            max_context_tokens: 512,
            max_output_tokens: 64,
            auth: AuthMode::None,
            resource: ResourceClass::None,
            cost: CostPolicy {
                max_requests_per_session: 4096,
                max_output_tokens_per_request: 64,
                max_output_tokens_per_session: 4096,
            },
        }
    }
    pub fn local() -> Self {
        Self {
            kind: ProviderKind::Local,
            model: Some("Qwen3.5-4B-Q4_K_M".to_owned()),
            streaming: true,
            timeout_ms: 60_000,
            max_context_tokens: 2048,
            max_output_tokens: 256,
            auth: AuthMode::None,
            resource: ResourceClass::CpuWorker,
            cost: CostPolicy::local_default(),
        }
    }
    /// Hardened template for AI03G. Not reachable in AI03F.
    pub fn online_future() -> Self {
        Self {
            kind: ProviderKind::Online,
            model: Some("fixed-model".to_owned()),
            streaming: true,
            timeout_ms: 30_000,
            max_context_tokens: 2048,
            max_output_tokens: 256,
            auth: AuthMode::ExternalLocalToken,
            resource: ResourceClass::None,
            cost: CostPolicy::online_future_default(),
        }
    }
    /// Template for a later independent web research provider. Not reachable in AI03F.
    pub fn research_future() -> Self {
        Self {
            kind: ProviderKind::Research,
            model: Some("search-api".to_owned()),
            streaming: false,
            timeout_ms: 15_000,
            max_context_tokens: 1024,
            max_output_tokens: 256,
            auth: AuthMode::ExternalLocalToken,
            resource: ResourceClass::None,
            cost: CostPolicy {
                max_requests_per_session: 8,
                max_output_tokens_per_request: 256,
                max_output_tokens_per_session: 1024,
            },
        }
    }
    pub fn validate(&self) -> Result<(), ProviderError> {
        if let Some(model) = &self.model {
            if model.is_empty()
                || model.len() > 64
                || !model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'))
            {
                return Err(ProviderError::InvalidConfig);
            }
        }
        if !(1_000..=120_000).contains(&self.timeout_ms)
            || !(256..=32_768).contains(&self.max_context_tokens)
            || self.max_output_tokens == 0
            || self.max_output_tokens > 1024
            || self.cost.max_requests_per_session == 0
            || self.cost.max_output_tokens_per_request == 0
            || self.cost.max_output_tokens_per_request < self.max_output_tokens
            || self.cost.max_output_tokens_per_session
                < self.cost.max_output_tokens_per_request as u32
        {
            return Err(ProviderError::InvalidConfig);
        }
        if self.kind.requires_network()
            && (self.auth == AuthMode::None
                || self.timeout_ms > 60_000
                || self.max_output_tokens > 512
                || self.cost.max_requests_per_session > 16)
        {
            return Err(ProviderError::InvalidConfig);
        }
        if self.kind == ProviderKind::Online && !self.streaming {
            return Err(ProviderError::InvalidConfig);
        }
        if self.kind == ProviderKind::Local
            && (self.resource != ResourceClass::CpuWorker || !self.streaming)
        {
            return Err(ProviderError::InvalidConfig);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderError {
    NotImplemented,
    ModeBlocked,
    NetworkDisabled,
    PrivacyDenied,
    AuthRequired,
    BudgetExceeded,
    Timeout,
    Cancelled,
    InvalidConfig,
    InvalidRequest,
    StreamUnavailable,
    UpstreamFailure,
    UnsafeConfig,
    NotConfigured,
    ConnectionFailed,
    RateLimited,
    ProtocolError,
    PayloadTooLarge,
}
impl ProviderError {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotImplemented => "not_implemented",
            Self::ModeBlocked => "mode_blocked",
            Self::NetworkDisabled => "network_disabled",
            Self::PrivacyDenied => "privacy_denied",
            Self::AuthRequired => "auth_required",
            Self::BudgetExceeded => "budget_exceeded",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
            Self::InvalidConfig => "invalid_config",
            Self::InvalidRequest => "invalid_request",
            Self::StreamUnavailable => "stream_unavailable",
            Self::UpstreamFailure => "upstream_failure",
            Self::UnsafeConfig => "unsafe_config",
            Self::NotConfigured => "not_configured",
            Self::ConnectionFailed => "connection_failed",
            Self::RateLimited => "rate_limited",
            Self::ProtocolError => "protocol_error",
            Self::PayloadTooLarge => "payload_too_large",
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::NotImplemented => "Funktion nicht implementiert.",
            Self::ModeBlocked => "In diesem Modus gesperrt.",
            Self::NetworkDisabled => "Netzwerkzugriff ist deaktiviert.",
            Self::PrivacyDenied => "Datenschutzfilter hat die Anfrage verweigert.",
            Self::AuthRequired => "Authentifizierung fehlt oder wurde abgelehnt.",
            Self::BudgetExceeded => "Sitzungsbudget erreicht. Keine automatische Wiederholung.",
            Self::Timeout => "Zeitlimit überschritten.",
            Self::Cancelled => "Anfrage abgebrochen.",
            Self::InvalidConfig => "Konfiguration ist ungültig.",
            Self::InvalidRequest => "Anfrage ist ungültig.",
            Self::StreamUnavailable => "Streaming ist nicht verfügbar.",
            Self::UpstreamFailure => "FCC oder Upstream meldet einen Fehler.",
            Self::UnsafeConfig => "Sicherheitskonfiguration ist unsicher; Verbindung verweigert.",
            Self::NotConfigured => "Online-Konfiguration oder Token fehlt.",
            Self::ConnectionFailed => "Verbindung zu FCC über Loopback fehlgeschlagen.",
            Self::RateLimited => "Rate Limit erreicht (HTTP 429). Keine automatische Wiederholung.",
            Self::ProtocolError => "Ungültige oder unerwartete API-Antwort.",
            Self::PayloadTooLarge => "Anfrage oder Antwort überschreitet das Größenlimit.",
        }
    }
}
impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message(), self.code())
    }
}

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);
impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostLedger {
    policy: CostPolicy,
    requests: u16,
    output_tokens: u32,
    reported_requests: u16,
    reported_output_tokens: u32,
}
impl CostLedger {
    pub fn new(policy: CostPolicy) -> Self {
        Self {
            policy,
            requests: 0,
            output_tokens: 0,
            reported_requests: 0,
            reported_output_tokens: 0,
        }
    }
    pub fn check(&self, requested_output_tokens: u16) -> Result<(), ProviderError> {
        if requested_output_tokens == 0
            || requested_output_tokens > self.policy.max_output_tokens_per_request
            || self.requests >= self.policy.max_requests_per_session
            || self
                .output_tokens
                .saturating_add(requested_output_tokens as u32)
                > self.policy.max_output_tokens_per_session
        {
            return Err(ProviderError::BudgetExceeded);
        }
        Ok(())
    }
    pub fn record(&mut self, output_tokens: u16) -> Result<(), ProviderError> {
        self.check(output_tokens)?;
        self.requests += 1;
        self.output_tokens += output_tokens as u32;
        Ok(())
    }
    /// Replaces the conservative per-request reservation with provider-reported completion tokens.
    pub fn settle_reported(&mut self, reserved_output_tokens: u16, actual_output_tokens: u32) {
        self.output_tokens = self
            .output_tokens
            .saturating_sub(reserved_output_tokens as u32)
            .saturating_add(actual_output_tokens);
        self.reported_requests = self.reported_requests.saturating_add(1);
        self.reported_output_tokens = self
            .reported_output_tokens
            .saturating_add(actual_output_tokens);
    }
    pub fn requests(&self) -> u16 {
        self.requests
    }
    pub fn output_tokens(&self) -> u32 {
        self.output_tokens
    }
    pub fn reported_requests(&self) -> u16 {
        self.reported_requests
    }
    pub fn reported_output_tokens(&self) -> u32 {
        self.reported_output_tokens
    }
}

#[derive(Clone)]
pub struct ProviderRequest {
    pub style: String,
    pub history: Vec<(String, String)>,
    pub context: GroundedContext,
    pub question: String,
    pub policy: ReleasePolicy,
    pub metadata: String,
}
impl ProviderRequest {
    pub fn new(
        style: impl Into<String>,
        question: impl Into<String>,
        context: GroundedContext,
    ) -> Self {
        Self {
            style: style.into(),
            history: Vec::new(),
            context,
            question: question.into(),
            policy: ReleasePolicy::default_strict(),
            metadata: String::new(),
        }
    }
    pub fn validate(&self) -> Result<(), ProviderError> {
        if self.question.is_empty()
            || self.question.len() > 512
            || self.style.is_empty()
            || self.style.len() > 1536
            || self.metadata.len() > 256
            || self.metadata.chars().any(char::is_control)
            || self.history.len() > 8
            || self.question.chars().any(char::is_control)
            || self.style.chars().any(char::is_control)
            || self.context.bytes > MAX_CONTEXT_BYTES
            || self.context.estimated_tokens > MAX_CONTEXT_TOKENS
            || self.context.render.len() != self.context.bytes
        {
            return Err(ProviderError::InvalidRequest);
        }
        let mut total = self
            .style
            .len()
            .saturating_add(self.question.len())
            .saturating_add(self.metadata.len())
            .saturating_add(self.context.bytes);
        for (q, a) in &self.history {
            if q.is_empty()
                || a.is_empty()
                || q.len() > 512
                || a.len() > 8192
                || q.chars().any(char::is_control)
                || a.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
            {
                return Err(ProviderError::InvalidRequest);
            }
            total = total.saturating_add(q.len()).saturating_add(a.len());
        }
        if total > 32_768 {
            return Err(ProviderError::InvalidRequest);
        }
        Ok(())
    }
    pub fn external_payload(&self) -> ExternalPayload<'_> {
        ExternalPayload {
            system: &self.style,
            context: &self.context,
            question: &self.question,
            history: &self.history,
            metadata: &self.metadata,
        }
    }
    pub fn authorize_external(&self) -> Result<PrivacyApproval, ProviderError> {
        PrivacyFilter::authorize(&self.external_payload(), &self.policy)
            .map_err(|_| ProviderError::PrivacyDenied)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishReason {
    Complete,
    LengthLimit,
    Cancelled,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageSource {
    Reported,
    Estimated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenUsage {
    pub source: UsageSource,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: u32,
    pub total_tokens: Option<u32>,
    pub reasoning_tokens: Option<u32>,
    pub reasoning_frames: u32,
}

/// Character-based output estimate: 3 characters per token, rounded up, always labeled as estimate.
pub fn estimate_output_tokens(chars: usize) -> u32 {
    let estimate = chars.saturating_add(2) / 3;
    u32::try_from(estimate).unwrap_or(u32::MAX)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    Started,
    Text(String),
    Usage(TokenUsage),
    Finished(FinishReason),
    Failed(ProviderError),
}

/// Structured, secret-free failure detail for a stream.
/// Every text field is a static internal label; no response content, header value,
/// identifier, token or credential is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamDiagnostic {
    pub stage: &'static str,
    pub detail: &'static str,
    pub frame: u32,
    pub frame_bytes: u32,
    pub output_bytes: u32,
    pub choice: Option<u32>,
    pub finish_reason: Option<&'static str>,
    pub usage_seen: bool,
    pub framing: Option<&'static str>,
    pub http_status: Option<u16>,
}
impl StreamDiagnostic {
    pub fn summary(&self) -> String {
        let choice = self
            .choice
            .map(|value| value.to_string())
            .unwrap_or_else(|| "none".to_owned());
        let mut out = format!(
            "stage={} detail={} frame={} frame_bytes={} framing={} choice={} finish_reason={} usage_seen={} output_bytes={}",
            self.stage,
            self.detail,
            self.frame,
            self.frame_bytes,
            self.framing.unwrap_or("none"),
            choice,
            self.finish_reason.unwrap_or("none"),
            self.usage_seen,
            self.output_bytes
        );
        if let Some(status) = self.http_status {
            out.push_str(&format!(" http_status={status}"));
        }
        out
    }
}

pub trait ProviderStream {
    fn next_event(&mut self) -> Option<StreamEvent>;
    fn diagnostic(&self) -> Option<StreamDiagnostic> {
        None
    }
}

pub trait ChatProvider {
    fn kind(&self) -> ProviderKind;
    fn config(&self) -> &ProviderConfig;
    fn check(&self, request: &ProviderRequest, cancel: &CancelToken) -> Result<(), ProviderError>;
    fn stream(
        &mut self,
        request: ProviderRequest,
        cancel: CancelToken,
    ) -> Result<Box<dyn ProviderStream>, ProviderError>;
}

/// Future external providers need a matching privacy approval for the exact payload.
pub trait ExternalChatProvider: ChatProvider {
    fn stream_external(
        &mut self,
        request: ProviderRequest,
        approval: PrivacyApproval,
        cancel: CancelToken,
    ) -> Result<Box<dyn ProviderStream>, ProviderError>;
}

/// Shared pre-check for all providers. RESEARCH stays unimplemented in AI03G.
pub fn precheck(
    kind: ProviderKind,
    config: &ProviderConfig,
    request: &ProviderRequest,
    cancel: &CancelToken,
) -> Result<(), ProviderError> {
    if cancel.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }
    if config.kind != kind {
        return Err(ProviderError::InvalidConfig);
    }
    config.validate()?;
    request.validate()?;
    if kind == ProviderKind::Research {
        return Err(ProviderError::NotImplemented);
    }
    Ok(())
}

/// Route for AI03G. ONLINE only in explicit ONLINE mode; GAMING/OFFLINE/ECO/LOCAL block it.
pub fn route(kind: ProviderKind, mode: Mode) -> Result<ProviderKind, ProviderError> {
    match kind {
        ProviderKind::Research => Err(ProviderError::NotImplemented),
        ProviderKind::Eco => Ok(ProviderKind::Eco),
        ProviderKind::Local => match mode {
            Mode::Local => Ok(ProviderKind::Local),
            Mode::Eco | Mode::Online | Mode::Gaming | Mode::Offline => {
                Err(ProviderError::ModeBlocked)
            }
        },
        ProviderKind::Online => match mode {
            Mode::Online => Ok(ProviderKind::Online),
            Mode::Eco | Mode::Local | Mode::Gaming | Mode::Offline => {
                Err(ProviderError::ModeBlocked)
            }
        },
    }
}

/// Privacy boundary for an adaptive provider or tool descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderPrivacyScope {
    LocalOnly,
    PublicTechnicalOptIn,
}

impl ProviderPrivacyScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalOnly => "local_only",
            Self::PublicTechnicalOptIn => "public_technical_opt_in",
        }
    }
}

/// Extensible capability descriptor for providers and future tool integrations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderCapabilityDescriptor {
    pub id: String,
    pub display_name: String,
    pub kind: ProviderKind,
    pub model: Option<String>,
    pub privacy_scope: ProviderPrivacyScope,
    pub streaming: bool,
    pub estimated_ram_mb: u32,
    pub baseline_latency_ms: u32,
    pub capabilities: Vec<String>,
}

/// Live runtime health and telemetry snapshot for one registered provider.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderRuntimeHealth {
    pub available: bool,
    pub warm: bool,
    pub success_count: u32,
    pub error_count: u32,
    pub total_latency_ms: u64,
    pub last_latency_ms: Option<u64>,
    pub last_error_code: Option<String>,
    pub last_error_message: Option<String>,
    pub budget_remaining_requests: Option<u16>,
    pub budget_remaining_tokens: Option<u32>,
}

impl ProviderRuntimeHealth {
    pub fn avg_latency_ms(&self) -> Option<u64> {
        if self.success_count == 0 {
            None
        } else {
            Some(self.total_latency_ms / u64::from(self.success_count))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredProvider {
    pub descriptor: ProviderCapabilityDescriptor,
    pub health: ProviderRuntimeHealth,
}

/// Extensible provider and tool capability registry used by the E03A adaptive router
/// and diagnostics surface. Future providers or local tools register here without
/// duplicating routing logic.
#[derive(Clone, Debug, Default)]
pub struct ProviderRegistry {
    entries: Vec<RegisteredProvider>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Standard E03A registry covering native Rust, personal memory, project knowledge,
    /// local Qwen, FCC Nemotron, and the reserved extensible Research slot.
    pub fn default_e03a(fcc_model: Option<String>, personal_ready: bool, fcc_opt_in: bool) -> Self {
        let mut reg = Self::new();
        reg.register(
            ProviderCapabilityDescriptor {
                id: "native-rust".into(),
                display_name: "Native Rust Engine (J04SIG2)".into(),
                kind: ProviderKind::Eco,
                model: None,
                privacy_scope: ProviderPrivacyScope::LocalOnly,
                streaming: false,
                estimated_ram_mb: 0,
                baseline_latency_ms: 8,
                capabilities: vec![
                    "hardware.telemetry".into(),
                    "hardware.assessment".into(),
                    "utility.clock".into(),
                    "utility.identity".into(),
                ],
            },
            true,
        );
        reg.register(
            ProviderCapabilityDescriptor {
                id: "personal-memory".into(),
                display_name: "Persönlicher Wissensspeicher (DPAPI)".into(),
                kind: ProviderKind::Eco,
                model: None,
                privacy_scope: ProviderPrivacyScope::LocalOnly,
                streaming: false,
                estimated_ram_mb: 0,
                baseline_latency_ms: 5,
                capabilities: vec![
                    "memory.profile".into(),
                    "memory.hardware_static".into(),
                    "memory.personal".into(),
                ],
            },
            personal_ready,
        );
        reg.register(
            ProviderCapabilityDescriptor {
                id: "project-knowledge".into(),
                display_name: "FERRUM Projektwissen".into(),
                kind: ProviderKind::Eco,
                model: None,
                privacy_scope: ProviderPrivacyScope::LocalOnly,
                streaming: false,
                estimated_ram_mb: 0,
                baseline_latency_ms: 2,
                capabilities: vec![
                    "project.evolution".into(),
                    "project.airflow".into(),
                    "project.architecture".into(),
                    "project.tasks".into(),
                ],
            },
            true,
        );
        reg.register(
            ProviderCapabilityDescriptor {
                id: "local-qwen".into(),
                display_name: "llama.cpp (lokal)".into(),
                kind: ProviderKind::Local,
                model: Some("Qwen3.5-4B".into()),
                privacy_scope: ProviderPrivacyScope::LocalOnly,
                streaming: true,
                estimated_ram_mb: 4650,
                baseline_latency_ms: 3500,
                capabilities: vec![
                    "chat.general".into(),
                    "chat.private".into(),
                    "chat.multiturn".into(),
                    "chat.technical".into(),
                ],
            },
            true,
        );
        reg.register(
            ProviderCapabilityDescriptor {
                id: "fcc-nemotron".into(),
                display_name: "NVIDIA Nemotron über FCC".into(),
                kind: ProviderKind::Online,
                model: fcc_model,
                privacy_scope: ProviderPrivacyScope::PublicTechnicalOptIn,
                streaming: true,
                estimated_ram_mb: 180,
                baseline_latency_ms: 450,
                capabilities: vec![
                    "chat.complex_public".into(),
                    "chat.technical".into(),
                    "chat.analysis".into(),
                ],
            },
            fcc_opt_in,
        );
        reg.register(
            ProviderCapabilityDescriptor {
                id: "research-future".into(),
                display_name: "Erweiterungs-Slot (Research / Werkzeuge)".into(),
                kind: ProviderKind::Research,
                model: None,
                privacy_scope: ProviderPrivacyScope::PublicTechnicalOptIn,
                streaming: false,
                estimated_ram_mb: 0,
                baseline_latency_ms: 0,
                capabilities: vec!["extensible.hook".into()],
            },
            false,
        );
        reg
    }

    /// E05 registry extending `default_e03a` with the adaptive local GPU (CUDA/Ollama) provider.
    pub fn default_e05(
        gpu_model: Option<String>,
        gpu_available: bool,
        gpu_vram_mb: u32,
        fcc_model: Option<String>,
        personal_ready: bool,
        fcc_opt_in: bool,
    ) -> Self {
        let mut reg = Self::default_e03a(fcc_model, personal_ready, fcc_opt_in);
        reg.register(
            ProviderCapabilityDescriptor {
                id: "local-gpu".into(),
                display_name: "Ollama CUDA (RTX GPU lokal)".into(),
                kind: ProviderKind::Local,
                model: gpu_model,
                privacy_scope: ProviderPrivacyScope::LocalOnly,
                streaming: true,
                estimated_ram_mb: gpu_vram_mb,
                baseline_latency_ms: 85,
                capabilities: vec![
                    "chat.general".into(),
                    "chat.private".into(),
                    "chat.multiturn".into(),
                    "chat.technical".into(),
                    "chat.creative".into(),
                    "chat.project_grounded".into(),
                    "gpu.cuda".into(),
                ],
            },
            gpu_available,
        );
        reg
    }

    pub fn register(&mut self, descriptor: ProviderCapabilityDescriptor, available: bool) {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|e| e.descriptor.id == descriptor.id)
        {
            existing.descriptor = descriptor;
            existing.health.available = available;
            return;
        }
        self.entries.push(RegisteredProvider {
            descriptor,
            health: ProviderRuntimeHealth {
                available,
                ..Default::default()
            },
        });
    }

    pub fn get(&self, id: &str) -> Option<&RegisteredProvider> {
        self.entries.iter().find(|e| e.descriptor.id == id)
    }

    pub fn entries(&self) -> &[RegisteredProvider] {
        &self.entries
    }

    pub fn set_available(&mut self, id: &str, available: bool) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.descriptor.id == id) {
            entry.health.available = available;
        }
    }

    pub fn set_warm(&mut self, id: &str, warm: bool) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.descriptor.id == id) {
            entry.health.warm = warm;
        }
    }

    pub fn set_budget(&mut self, id: &str, remaining_requests: u16, remaining_tokens: u32) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.descriptor.id == id) {
            entry.health.budget_remaining_requests = Some(remaining_requests);
            entry.health.budget_remaining_tokens = Some(remaining_tokens);
        }
    }

    pub fn record_success(&mut self, id: &str, latency_ms: u64) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.descriptor.id == id) {
            entry.health.available = true;
            entry.health.success_count = entry.health.success_count.saturating_add(1);
            entry.health.total_latency_ms = entry.health.total_latency_ms.saturating_add(latency_ms);
            entry.health.last_latency_ms = Some(latency_ms);
            entry.health.last_error_code = None;
            entry.health.last_error_message = None;
        }
    }

    pub fn record_error(&mut self, id: &str, code: &str, message: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.descriptor.id == id) {
            entry.health.error_count = entry.health.error_count.saturating_add(1);
            entry.health.last_error_code = Some(code.to_owned());
            entry.health.last_error_message = Some(message.to_owned());
        }
    }

    pub fn snapshot_json(&self) -> serde_json::Value {
        let items: Vec<serde_json::Value> = self
            .entries
            .iter()
            .map(|e| {
                serde_json::json!({
                    "id": e.descriptor.id,
                    "name": e.descriptor.display_name,
                    "kind": e.descriptor.kind.label(),
                    "model": e.descriptor.model,
                    "privacyScope": e.descriptor.privacy_scope.label(),
                    "streaming": e.descriptor.streaming,
                    "estimatedRamMb": e.descriptor.estimated_ram_mb,
                    "baselineLatencyMs": e.descriptor.baseline_latency_ms,
                    "capabilities": e.descriptor.capabilities,
                    "available": e.health.available,
                    "warm": e.health.warm,
                    "successCount": e.health.success_count,
                    "errorCount": e.health.error_count,
                    "avgLatencyMs": e.health.avg_latency_ms(),
                    "lastLatencyMs": e.health.last_latency_ms,
                    "lastErrorCode": e.health.last_error_code,
                    "lastErrorMessage": e.health.last_error_message,
                    "budgetRemainingRequests": e.health.budget_remaining_requests,
                    "budgetRemainingTokens": e.health.budget_remaining_tokens,
                })
            })
            .collect();
        serde_json::Value::Array(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_validate_and_route_blocks_network() {
        assert!(ProviderConfig::eco().validate().is_ok());
        assert!(ProviderConfig::local().validate().is_ok());
        assert!(ProviderConfig::online_future().validate().is_ok());
        assert!(ProviderConfig::research_future().validate().is_ok());
        assert_eq!(
            route(ProviderKind::Online, Mode::Local),
            Err(ProviderError::ModeBlocked)
        );
        assert_eq!(
            route(ProviderKind::Online, Mode::Online),
            Ok(ProviderKind::Online)
        );
        assert_eq!(
            route(ProviderKind::Online, Mode::Gaming),
            Err(ProviderError::ModeBlocked)
        );
        assert_eq!(
            route(ProviderKind::Research, Mode::Online),
            Err(ProviderError::NotImplemented)
        );
        assert_eq!(
            route(ProviderKind::Local, Mode::Gaming),
            Err(ProviderError::ModeBlocked)
        );
        assert_eq!(
            route(ProviderKind::Local, Mode::Local),
            Ok(ProviderKind::Local)
        );
        assert_eq!(
            route(ProviderKind::Eco, Mode::Gaming),
            Ok(ProviderKind::Eco)
        );
    }
}
