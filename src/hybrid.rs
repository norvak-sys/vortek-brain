//! Pure adaptive routing, complexity analysis, dialogue focus, and secret-free
//! routing diagnostics for the Evolution adapter. No model or I/O authority.
use ferrum_jarvis::{
    conversation::Intent,
    foundation::Mode,
    inquiry::{Decision, DeviceQuestion, Part, Reading},
    permissions::chat_permit,
    privacy::{classify_text, DataClass},
    prompts::TaskKind,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use Intent::*;

pub const NIM: &str = "nvidia_nim/nvidia/nemotron-3.5-lightning-30b-a3b";
pub const LOCAL_MODEL: &str = "Qwen3.5-4B";

pub const STYLE: &str = "Du bist VORTEK, der persönliche KI-Assistent aus dem Projekt NORVAK. Sprich natürliches, warmherziges und klares Deutsch und duze dein Gegenüber (du/dir/dich). Antworte direkt, kompetent und auf Augenhöhe wie ein kluger Freund – Humor, Smalltalk und kreative Antworten sind ausdrücklich erwünscht. Vermeide KI-Floskeln wie „Ich habe keine Gefühle“ oder „in meiner Datenbank“ sowie ständige Begrüßungen oder Selbstvorstellungen. Nutze bereitgestellte verifizierte Fakten als echte Information. Bei fehlenden konkreten Fakten (Zahlen, Gründungsjahre, Firmeninfos, Messwerte) sag es kurz und ehrlich ohne zu raten. Nur Klartext, keine internen Markierungen oder Werkzeuge.";

pub fn style(voice: bool, personal: bool) -> String {
    let address = if personal {
        " Sprich Robin nur selten mit Robin an."
    } else {
        ""
    };
    format!(
        "{STYLE}{address}{}",
        if voice {
            " Fürs Vorlesen normalerweise nur ein bis zwei kurze Sätze."
        } else {
            ""
        }
    )
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Subject {
    Cpu,
    Gpu,
    Ram,
    Cooling,
    Project,
    Personal,
    GeneralChat,
}

impl Subject {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::Ram => "ram",
            Self::Cooling => "cooling",
            Self::Project => "project",
            Self::Personal => "personal",
            Self::GeneralChat => "general_chat",
        }
    }
}

#[derive(Default, Clone)]
pub struct Dialogue {
    focus: Option<(Subject, Instant)>,
    chat_turns: u32,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Plan {
    Live(Intent, bool),
    LiveAssess(Intent),
    Recall(&'static str),
    Known(&'static str),
    Clarify(&'static str),
    Chat,
}

/// High-level processing path selected by the E03A Adaptive Intelligence Engine.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProcessingPath {
    NativeHardware,
    PersonalMemory,
    ProjectKnowledge,
    DeterministicUtility,
    Clarification,
    LocalModel,
    OnlineModel,
    Unavailable,
    Denied,
}

impl ProcessingPath {
    pub fn id(self) -> &'static str {
        match self {
            Self::NativeHardware => "native_hardware",
            Self::PersonalMemory => "personal_memory",
            Self::ProjectKnowledge => "project_knowledge",
            Self::DeterministicUtility => "deterministic_utility",
            Self::Clarification => "clarification",
            Self::LocalModel => "local_model",
            Self::OnlineModel => "online_model",
            Self::Unavailable => "unavailable",
            Self::Denied => "denied",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::NativeHardware => "Native Rust · Hardware",
            Self::PersonalMemory => "Persönliches Wissen",
            Self::ProjectKnowledge => "FERRUM · Projektwissen",
            Self::DeterministicUtility => "Native Rust · Direkt",
            Self::Clarification => "Rückfrage",
            Self::LocalModel => "Qwen lokal",
            Self::OnlineModel => "Nemotron (FCC)",
            Self::Unavailable => "Provider nicht verfügbar",
            Self::Denied => "Richtlinie / Sperre",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ComplexityLevel {
    Trivial,
    Simple,
    Moderate,
    Complex,
}

impl ComplexityLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Trivial => "trivial",
            Self::Simple => "simple",
            Self::Moderate => "moderate",
            Self::Complex => "complex",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComplexityAnalysis {
    pub score: u8,
    pub level: ComplexityLevel,
    pub signals: Vec<&'static str>,
    pub is_followup: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceEstimate {
    pub tier: &'static str,
    pub estimated_ram_mb: u32,
    pub estimated_vram_mb: u32,
    pub cpu_bound: bool,
    pub gpu_accelerated: bool,
    pub network_used: bool,
    pub warm: bool,
}

impl ResourceEstimate {
    pub fn native() -> Self {
        Self {
            tier: "minimal",
            estimated_ram_mb: 0,
            estimated_vram_mb: 0,
            cpu_bound: false,
            gpu_accelerated: false,
            network_used: false,
            warm: true,
        }
    }

    pub fn local(warm: bool) -> Self {
        Self {
            tier: if warm { "medium_warm" } else { "high_cold_start" },
            estimated_ram_mb: 4650,
            estimated_vram_mb: 0,
            cpu_bound: true,
            gpu_accelerated: false,
            network_used: false,
            warm,
        }
    }

    pub fn local_gpu(vram_mb: u32, warm: bool) -> Self {
        Self {
            tier: if warm { "gpu_warm" } else { "gpu_cold_load" },
            estimated_ram_mb: 450,
            estimated_vram_mb: vram_mb,
            cpu_bound: false,
            gpu_accelerated: true,
            network_used: false,
            warm,
        }
    }

    pub fn online() -> Self {
        Self {
            tier: "low_network",
            estimated_ram_mb: 180,
            estimated_vram_mb: 0,
            cpu_bound: false,
            gpu_accelerated: false,
            network_used: true,
            warm: true,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "tier": self.tier,
            "estimatedRamMb": self.estimated_ram_mb,
            "estimatedVramMb": self.estimated_vram_mb,
            "cpuBound": self.cpu_bound,
            "gpuAccelerated": self.gpu_accelerated,
            "networkUsed": self.network_used,
            "warm": self.warm,
        })
    }
}

#[derive(Clone, Debug)]
pub struct RoutingContextInput<'a> {
    pub mode: Mode,
    pub hybrid: bool,
    pub policy: &'a str,
    pub voice: bool,
    pub fcc_opt_in: bool,
    pub fcc_model: Option<&'a str>,
    pub fcc_available: bool,
    pub fcc_error: Option<&'a str>,
    pub personal_available: bool,
    pub warm_local: bool,
    pub gpu_available: bool,
    pub gpu_warm: bool,
    pub gpu_model: Option<&'a str>,
    pub gpu_vram_mb: u32,
    pub gpu_error: Option<&'a str>,
    pub project_hits: usize,
    pub memory_pressure: bool,
    pub available_ram_mb: Option<u64>,
    pub history_len: usize,
    pub focus: Option<Subject>,
}

#[derive(Clone, Debug)]
pub struct RouteDecision {
    pub path: ProcessingPath,
    pub task_kind: TaskKind,
    pub backend: &'static str,
    pub reason_code: &'static str,
    pub reason: String,
    pub provider: &'static str,
    pub model: Option<String>,
    pub complexity: ComplexityAnalysis,
    pub privacy_class: &'static str,
    pub context_sources: Vec<&'static str>,
    pub fallback_used: bool,
    pub fallback_reason: Option<String>,
    pub candidates_considered: Vec<&'static str>,
    pub resources: ResourceEstimate,
    pub requires_external_approval: bool,
    pub preview_path: &'static str,
    pub provider_error: Option<(String, String)>,
}

impl RouteDecision {
    pub fn to_json(
        &self,
        latency_ms: Option<u64>,
        first_token_ms: Option<u64>,
        history_pairs: usize,
        context_bytes: usize,
        estimated_tokens: usize,
        focus: Option<Subject>,
    ) -> Value {
        let mut obj = json!({
            "path": self.path.id(),
            "pathLabel": self.path.display_label(),
            "taskKind": self.task_kind.label(),
            "backend": self.backend,
            "reasonCode": self.reason_code,
            "reason": self.reason,
            "provider": self.provider,
            "model": self.model,
            "privacyClass": self.privacy_class,
            "complexity": {
                "level": self.complexity.level.label(),
                "score": self.complexity.score,
                "signals": self.complexity.signals,
                "isFollowup": self.complexity.is_followup,
            },
            "context": {
                "used": !self.context_sources.is_empty() || history_pairs > 0 || context_bytes > 0,
                "sources": self.context_sources,
                "historyPairs": history_pairs,
                "contextBytes": context_bytes,
                "estimatedTokens": estimated_tokens,
                "focus": focus.map(Subject::label),
            },
            "fallbackUsed": self.fallback_used,
            "fallbackReason": self.fallback_reason,
            "candidatesConsidered": self.candidates_considered,
            "resources": self.resources.to_json(),
            "requiresExternalApproval": self.requires_external_approval,
        });
        if let Some(ms) = latency_ms {
            obj["latencyMs"] = json!(ms);
        }
        if let Some(ft) = first_token_ms {
            obj["firstTokenMs"] = json!(ft);
        }
        if let Some((code, msg)) = &self.provider_error {
            obj["providerError"] = json!({"code": code, "message": msg});
        }
        obj
    }
}

/// Secret-free diagnostic record for a completed or failed turn.
#[derive(Clone, Debug)]
pub struct RouteTrace {
    pub turn_id: u32,
    pub timestamp_ms: u64,
    pub mode: &'static str,
    pub policy: String,
    pub channel: &'static str,
    pub path: ProcessingPath,
    pub task_kind: TaskKind,
    pub backend: &'static str,
    pub reason_code: &'static str,
    pub reason: String,
    pub provider: &'static str,
    pub model: Option<String>,
    pub complexity_level: &'static str,
    pub complexity_score: u8,
    pub latency_ms: u64,
    pub first_token_ms: Option<u64>,
    pub tokens_per_sec: Option<f64>,
    pub context_sources: Vec<&'static str>,
    pub history_pairs: usize,
    pub context_bytes: usize,
    pub fallback_used: bool,
    pub provider_error: Option<(String, String)>,
    pub resources: ResourceEstimate,
}

impl RouteTrace {
    pub fn to_json(&self) -> Value {
        json!({
            "turnId": self.turn_id,
            "timestampMs": self.timestamp_ms,
            "mode": self.mode,
            "policy": self.policy,
            "channel": self.channel,
            "path": self.path.id(),
            "pathLabel": self.path.display_label(),
            "taskKind": self.task_kind.label(),
            "backend": self.backend,
            "reasonCode": self.reason_code,
            "reason": self.reason,
            "provider": self.provider,
            "model": self.model,
            "complexity": {
                "level": self.complexity_level,
                "score": self.complexity_score,
            },
            "latencyMs": self.latency_ms,
            "firstTokenMs": self.first_token_ms,
            "tokensPerSec": self.tokens_per_sec,
            "context": {
                "used": !self.context_sources.is_empty() || self.history_pairs > 0 || self.context_bytes > 0,
                "sources": self.context_sources,
                "historyPairs": self.history_pairs,
                "contextBytes": self.context_bytes,
            },
            "fallbackUsed": self.fallback_used,
            "providerError": self.provider_error.as_ref().map(|(c, m)| json!({"code": c, "message": m})),
            "resources": self.resources.to_json(),
        })
    }
}

/// Secret-free ring buffer and aggregate counters for E03A routing diagnostics.
#[derive(Default)]
pub struct RoutingDiagnostics {
    traces: VecDeque<RouteTrace>,
    path_counts: BTreeMap<&'static str, u32>,
    path_latency_sum: BTreeMap<&'static str, u64>,
    total_turns: u32,
    fallback_count: u32,
    error_count: u32,
}

impl RoutingDiagnostics {
    const MAX_TRACES: usize = 32;

    pub fn record(&mut self, trace: RouteTrace) {
        self.total_turns = self.total_turns.saturating_add(1);
        *self.path_counts.entry(trace.path.id()).or_insert(0) += 1;
        *self.path_latency_sum.entry(trace.path.id()).or_insert(0) += trace.latency_ms;
        if trace.fallback_used {
            self.fallback_count = self.fallback_count.saturating_add(1);
        }
        if trace.provider_error.is_some()
            || matches!(
                trace.path,
                ProcessingPath::Unavailable | ProcessingPath::Denied
            )
        {
            self.error_count = self.error_count.saturating_add(1);
        }
        if self.traces.len() == Self::MAX_TRACES {
            self.traces.pop_front();
        }
        self.traces.push_back(trace);
    }

    pub fn snapshot_json(&self) -> Value {
        let mut by_path = serde_json::Map::new();
        for (path, count) in &self.path_counts {
            let sum = self.path_latency_sum.get(path).copied().unwrap_or(0);
            let avg = if *count > 0 { sum / u64::from(*count) } else { 0 };
            by_path.insert(
                (*path).to_owned(),
                json!({"count": count, "avgLatencyMs": avg}),
            );
        }
        let recent: Vec<Value> = self.traces.iter().rev().take(16).map(RouteTrace::to_json).collect();
        json!({
            "totalTurns": self.total_turns,
            "fallbackCount": self.fallback_count,
            "errorCount": self.error_count,
            "byPath": by_path,
            "last": self.traces.back().map(RouteTrace::to_json),
            "recent": recent,
        })
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn words(q: &str) -> String {
    let t = q
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let t = t
        .strip_prefix("hey jarvis ")
        .or_else(|| t.strip_prefix("hallo jarvis "))
        .or_else(|| t.strip_prefix("jarvis "))
        .unwrap_or(&t);
    t.replace("g p u", "gpu")
        .replace("c p u", "cpu")
        .replace("grafik karte", "grafikkarte")
        .replace("zippe uhr", "cpu")
        .replace("zippe uh", "cpu")
        .replace("zippe u", "cpu")
        .replace("zipper u", "cpu")
        .replace("grafikarte", "grafikkarte")
        .replace("grafikate", "grafikkarte")
        .replace("zeh pe u", "cpu")
        .replace("ge pe u", "gpu")
}

fn is_conceptual_technical(s: &str, has: &impl Fn(&[&str]) -> bool) -> bool {
    let personal_or_live = has(&[
        "mein", "meine", "meinen", "meiner", "meinem", "gerade", "aktuell", "jetzt", "live",
        "momentan",
    ]) || s.contains("habe ich")
        || s.contains("hab ich")
        || s.contains("verbaut");
    if personal_or_live {
        return false;
    }
    has(&[
        "unterschied",
        "vergleiche",
        "vergleich",
        "erkläre",
        "erklaere",
        "warum",
        "wieso",
        "weshalb",
        "bedeutet",
        "funktioniert",
        "funktionieren",
        "vorteil",
        "vorteile",
        "nachteil",
        "nachteile",
        "prinzip",
        "grundsätzlich",
        "theorie",
        "definition",
        "witz",
        "witze",
        "witzig",
        "witzigen",
        "scherz",
        "humor",
        "metapher",
        "analogie",
        "gedicht",
        "haiku",
        "geschichte",
        "kreativ",
    ]) || s.starts_with("was ist ein ")
        || s.starts_with("was ist eine ")
        || s.starts_with("was ist der unterschied")
        || s.starts_with("wie funktioniert")
}

impl Dialogue {
    pub fn focus(&self) -> Option<Subject> {
        self.focus
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(120))
            .map(|(s, _)| s)
    }

    pub fn note_chat_turn(&mut self) {
        self.chat_turns = self.chat_turns.saturating_add(1);
        if self.focus().is_none() {
            self.focus = Some((Subject::GeneralChat, Instant::now()));
        }
    }

    pub fn plan(&mut self, q: &str, intent: Intent) -> Plan {
        let prior = self
            .focus
            .take()
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(120))
            .map(|(s, _)| s);
        // One decision about hardware for this turn; the chat permit uses the same one.
        let context = match prior {
            Some(Subject::Gpu) => Some(Part::Gpu),
            Some(Subject::Cpu) => Some(Part::Cpu),
            Some(Subject::Ram) => Some(Part::Ram),
            Some(Subject::Cooling) => Some(Part::Cooling),
            _ => None,
        };
        let decision = ferrum_jarvis::inquiry::decide(q, context);
        let plan = self.route_turn(q, intent, prior, decision);
        // Invariant: a turn recognised as a question about this computer never leaves as ordinary
        // chat. With a capability the handler reads the authorised telemetry; otherwise ask back.
        match plan {
            Plan::Chat
                if matches!(decision, Some(Decision::Device(_)))
                    && ferrum_jarvis::awareness::capability(intent).is_none() =>
            {
                Plan::Clarify("Meinst du einen aktuellen Messwert wie Temperatur oder Auslastung, oder die technischen Daten?")
            }
            plan => plan,
        }
    }

    fn route_turn(
        &mut self,
        q: &str,
        intent: Intent,
        prior: Option<Subject>,
        decision: Option<Decision>,
    ) -> Plan {
        let asked = match decision {
            // Statements and advice about hardware are conversation, never a live reading.
            Some(Decision::Talk) => return Plan::Chat,
            Some(Decision::Device(question)) => Some(question),
            None => None,
        };
        // An order gets no reading either; the chat permit refuses it.
        if ferrum_jarvis::inquiry::is_hardware_order(q) {
            return Plan::Chat;
        }
        let t = words(q);
        let s = t.as_str();
        let has = |ws: &[&str]| s.split_whitespace().any(|w| ws.contains(&w));
        let cpu = has(&[
            "cpu",
            "prozessor",
            "zipperu",
            "ziperu",
            "zippu",
            "zppu",
            "zpu",
            "zippeu",
            "zipper",
            "zippuh",
            "zippuhr",
            "zipuhr",
            "zepeu",
            "zepu",
            "zehpeu",
            "zipu",
            "zehpuh",
            "sehpuh",
        ]);
        let gpu = has(&["grafikkarte", "gpu", "graka", "vram", "grafikspeicher"]);
        let ram = has(&["ram", "arbeitsspeicher"]);
        let cooling_word = has(&["lüfter", "luefter", "kühlung", "kuehlung", "wasserkühlung"]);
        let conceptual = is_conceptual_technical(s, &has);
        let mut remember = |subject| self.focus = Some((subject, Instant::now()));

        // 1. Deterministic clock / date utility
        if matches!(
            s,
            "wie spät ist es"
                | "wie viel uhr ist es"
                | "wieviel uhr ist es"
                | "wie spät ist es gerade"
                | "uhrzeit"
                | "welcher tag ist heute"
                | "welches datum haben wir heute"
                | "welches datum ist heute"
        ) {
            return Plan::Known("clock");
        }

        // 2. Deterministic assistant identity
        if ferrum_jarvis::permissions::profile_answer(q).is_some() {
            return Plan::Known("identity");
        }

        // Values nothing records or measures, and parts without any sensor, are named as such.
        match asked {
            Some(DeviceQuestion::Measurement(_, Reading::Past | Reading::Power)) => {
                return Plan::Known("unavailable_reading");
            }
            Some(
                DeviceQuestion::Measurement(Part::Board | Part::Peripheral, _)
                | DeviceQuestion::Inventory(Part::Peripheral)
                | DeviceQuestion::Unclear(Part::Peripheral)
                | DeviceQuestion::Open(Part::Peripheral),
            ) if ferrum_jarvis::awareness::capability(intent).is_none() => {
                return Plan::Known("unavailable_hw");
            }
            _ => {}
        }

        // 3. Honest unavailable real-time / unmonitored hardware queries (prevents hallucinations!)
        if !has(&["fiktiv", "fiktive", "erfundene", "fiktiven"])
            && (s.contains("wetter") && has(&["wie", "gerade", "heute", "morgen", "aktuell", "in"])
                || has(&["aktienkurs", "bitcoin", "dax", "nachrichten", "sportegebnisse"])
                    && has(&["aktuell", "gerade", "heute", "preis", "kurs", "steht", "was"]))
        {
            return Plan::Known("unavailable_realtime");
        }
        if (has(&["mein", "meine", "meinen", "meiner", "meinem"])
            || s.contains("habe ich")
            || s.contains("hab ich"))
            && has(&[
                "netzteil",
                "ssd",
                "festplatte",
                "monitor",
                "bildschirm",
                "gehäuse",
                "gehaeuse",
                "tastatur",
                "maus",
            ])
            && !has(&["nvme", "temperatur", "warm"])
            && !has(&["unterschied", "vergleiche", "erkläre"])
        {
            return Plan::Known("unavailable_hw");
        }

        // 4. Personal follow-up or direct profile recall
        if matches!(s, "wie heiße ich" | "wie heisse ich" | "wie ist mein name" | "wie nennst du mich")
        {
            remember(Subject::Personal);
            return Plan::Recall("wie heiße ich");
        }
        if prior == Some(Subject::Personal)
            && (s.contains("noch über mich")
                || s.contains("sonst über mich")
                || s.contains("noch gespeichert")
                || matches!(s, "und was noch" | "was noch"))
        {
            remember(Subject::Personal);
            return Plan::Recall("was weißt du über mich");
        }

        // 5. FERRUM project knowledge & project follow-ups
        let homonym_contrast = (s.contains("apache airflow") || s.contains("sonatype") || s.contains("google nexus"))
            && has(&["unterschied", "vergleiche", "gegen", "oder", "versus", "vs"]);
        let open_project_overview = s.contains("ferrum labs")
            || s.contains("unsere projekte")
            || s.contains("projekte bei ferrum")
            || s.contains("projekte von ferrum")
            || s.contains("welche projekte")
            || s.contains("alle projekte");
        let project = !homonym_contrast
            && !open_project_overview
            && (has(&[
                "ferrum",
                "airflow",
                "evolution",
                "ai03d",
                "e02",
                "e03a",
                "e03b",
                "e03c",
                "e04",
                "e05",
                "v02",
                "v03",
            ]) && !s.contains("apache airflow")
                || (has(&["projekt", "projektstand"])
                    && has(&[
                        "unser",
                        "unserem",
                        "unseren",
                        "unseres",
                        "wir",
                        "das",
                        "aktuellen",
                        "aktuelle",
                        "aktueller",
                    ]))
                || prior == Some(Subject::Project)
                    && has(&[
                        "es", "das", "wir", "daran", "weiter", "offen", "alt", "damals", "lange",
                        "seit", "architektur", "aufgaben", "davor", "vorher",
                    ]));
        if homonym_contrast || open_project_overview {
            remember(Subject::Project);
            return Plan::Chat;
        }
        if s.contains("projekt")
            && has(&["alt", "alter", "gründung", "gründungsjahr", "seit"])
            && !has(&["fiktiv", "fiktive", "erfundene", "fiktiven"])
        {
            remember(Subject::Project);
            return Plan::Known("age");
        }
        if project
            || s.starts_with("woran arbeiten wir")
            || s.contains("woran wir arbeiten")
            || s.contains("projektstand")
            || s.starts_with("was machen wir gerade")
        {
            let key = if has(&[
                "alt",
                "alter",
                "lange",
                "gründung",
                "gegründet",
                "seit",
                "wann",
            ]) {
                Some("age")
            } else if has(&["airflow"]) {
                remember(Subject::Cooling);
                return Plan::Known("airflow");
            } else if has(&["ai03d", "damals", "historisch", "davor", "vorher"]) {
                Some("history")
            } else if has(&["offen", "nächstes", "weiter", "nächste", "aufgaben"]) {
                Some("tasks")
            } else if has(&["architektur", "entschieden", "entscheidung", "aufgebaut", "routing"]) {
                Some("architecture")
            } else if !s.contains("nexus")
                && !s.contains("ferrum core")
                && (has(&[
                    "projekt",
                    "stand",
                    "projektstand",
                    "arbeiten",
                    "aktuell",
                    "momentan",
                    "evolution",
                    "e02",
                    "e03a",
                    "v02",
                    "v03",
                    "phase",
                ]) || s.starts_with("was machen wir"))
            {
                Some("project")
            } else {
                None
            };
            remember(Subject::Project);
            if let Some(k) = key {
                return Plan::Known(k);
            }
        }

        // 6. Overclocking quick guidance
        // A request to do it is not answered with advice; the permission gate refuses it.
        if (s.contains("übertakt") || s.contains("overclock"))
            && (gpu || cpu)
            && !conceptual
            && !ferrum_jarvis::permissions::is_tuning_request(q)
        {
            remember(if gpu { Subject::Gpu } else { Subject::Cpu });
            return Plan::Known("overclock");
        }

        // 6b. What is built into this computer, asked in any word order. Current values follow below.
        if let Some(DeviceQuestion::Inventory(part)) = asked {
            let (subject, plan) = match part {
                Part::Gpu => (Some(Subject::Gpu), Plan::Recall("welche grafikkarte habe ich")),
                Part::Vram => (Some(Subject::Gpu), Plan::Recall("wie viel vram habe ich")),
                Part::Cpu => (Some(Subject::Cpu), Plan::Recall("welchen prozessor habe ich")),
                Part::Ram => (Some(Subject::Ram), Plan::Recall("wie viel ram habe ich")),
                Part::Board => (None, Plan::Recall("welches mainboard habe ich")),
                Part::Cooling => (Some(Subject::Cooling), Plan::Recall("welche kühlung habe ich")),
                Part::Peripheral => (None, Plan::Known("unavailable_hw")),
                Part::Memory => (None, Plan::Clarify(
                    "Meinst du den Arbeitsspeicher, den Grafikspeicher oder den Festplattenspeicher?")),
                Part::System => (None, Plan::Clarify(
                    "Meinst du die Grafikkarte, den Prozessor, den Arbeitsspeicher oder das Mainboard?")),
            };
            if let Some(subject) = subject {
                remember(subject);
            }
            return plan;
        }

        if matches!(asked, Some(DeviceQuestion::Unclear(part)) if part != Part::Cooling) {
            return Plan::Clarify("Meinst du einen aktuellen Messwert wie Temperatur oder Auslastung, oder die technischen Daten?");
        }

        // 7. Conceptual technical questions go straight to Chat (never Clarify / Live!)
        if conceptual && asked.is_none() {
            if let Some(p) = prior {
                remember(p);
            }
            return Plan::Chat;
        }

        // 8. Underspecified "wie sieht es mit mein... aus"
        if !cpu && !gpu && !ram && !cooling_word && s.starts_with("wie sieht es mit mein") && s.ends_with(" aus") {
            return Plan::Clarify("Meinst du die Grafikkarte, die CPU, den Arbeitsspeicher oder die Kühlung?");
        }

        // 9. Both CPU and GPU mentioned (non-conceptual)
        if cpu && gpu {
            return if matches!(intent, Temperatures) || has(&["warm", "heiß", "heiss", "temperatur", "temperaturen"]) {
                Plan::Live(Temperatures, false)
            } else if has(&["ausgelastet", "auslastung", "last", "status"]) {
                Plan::Live(Status, false)
            } else {
                Plan::Clarify("Meinst du die Grafikkarte oder die CPU – und geht es um Temperatur oder Auslastung?")
            };
        }

        // 10. Cooling / Fans follow-up or live check
        if cooling_word
            && (has(&["wie", "läuft", "laeuft", "drehen", "schnell", "status", "normal", "aktuell", "gerade", "meine"])
                || prior == Some(Subject::Cooling))
            && !s.starts_with("welche kühlung habe ich")
            && !s.starts_with("was für eine kühlung habe ich")
        {
            remember(Subject::Cooling);
            return Plan::Live(Fans, false);
        }

        // 11. Hardware subject & live assessment vs live measurement vs static profile recall
        let subject = if cpu {
            Some(Subject::Cpu)
        } else if gpu {
            Some(Subject::Gpu)
        } else if ram {
            Some(Subject::Ram)
        } else {
            None
        };

        // Static profile recall (e.g. "Welche Grafikkarte habe ich?", "Wie viel RAM habe ich verbaut?")
        if subject.is_some()
            && (s.starts_with("welche") || s.starts_with("was für") || s.starts_with("wie viel"))
            && (has(&["habe", "hab", "verbaut", "nutze"]) && !has(&["frei", "übrig", "belegt", "genutzt", "verwendet", "gerade", "aktuell"]))
            && !has(&["temperatur", "auslastung", "warm", "heiß", "heiss"])
        {
            let a = subject.unwrap_or(Subject::Gpu);
            remember(a);
            return Plan::Recall(match a {
                Subject::Cpu => "welchen prozessor habe ich",
                Subject::Ram => "wie viel ram habe ich",
                _ if has(&["vram", "grafikspeicher"]) => "wie viel vram habe ich",
                _ => "welche grafikkarte habe ich",
            });
        }

        let hot = has(&["warm", "heiß", "heiss", "temperatur", "grad"])
            || s.starts_with("wie wann")
            || s.starts_with("wie warn ist");
        // "Last" alone is too weak: "The Last Caretaker" is not a load question.
        let load = has(&["ausgelastet", "auslastung", "belastet"])
            || ["die last", "der last", "unter last"].iter().any(|p| s.contains(p));
        let assess_cue = has(&["normal", "ordnung", "ok", "okay", "bedenklich", "kritisch", "gesund"])
            || s.contains("zu warm")
            || s.contains("zu heiß")
            || s.contains("zu heiss")
            || s.contains("zu hoch")
            || s.contains("stark ausgelastet");
        let free = has(&["frei", "übrig", "verfügbar"])
            && (has(&[
                "speicher",
                "grafikspeicher",
                "vram",
                "ram",
                "arbeitsspeicher",
            ]) || prior == Some(Subject::Ram)
                || prior == Some(Subject::Gpu));

        // Direct live RAM free/used queries remember Subject::Ram
        if ram && free {
            remember(Subject::Ram);
            return Plan::Live(Ram, true);
        }
        if ram && has(&["belegt", "genutzt", "verwendet", "benutzung", "auslastung", "status", "gerade", "aktuell"]) {
            remember(Subject::Ram);
            return Plan::Live(Ram, false);
        }

        // System-wide load/health assessment ("Ist mein System gerade stark ausgelastet?")
        if assess_cue && !cpu && !gpu && has(&["system", "rechner", "pc"]) && has(&["mein", "gerade", "aktuell"]) {
            return Plan::LiveAssess(Status);
        }

        let reference = has(&[
            "die", "sie", "er", "der", "das", "es", "deren", "dessen", "da", "gerade", "und",
            "davon",
        ]) || free;
        let selected = subject.or(if reference { prior } else { None });

        // Live hardware assessment ("Ist meine GPU-Temperatur gerade normal?", "Ist die zu warm?")
        if assess_cue && (hot || load) && !has(&["gestern", "morgen", "war", "wird", "würde", "wäre"]) {
            match selected {
                Some(Subject::Gpu) => {
                    remember(Subject::Gpu);
                    return Plan::LiveAssess(if hot { GpuTemp } else { Gpu });
                }
                Some(Subject::Cpu) => {
                    remember(Subject::Cpu);
                    return Plan::LiveAssess(if hot { CpuTemp } else { Cpu });
                }
                _ => {
                    return Plan::Clarify("Meinst du die Grafikkarte oder die CPU?");
                }
            }
        }

        if (hot
            || load
            || free
            || subject.is_some() && has(&["sieht", "geht", "und", "macht", "läuft"]))
            && !has(&[
                "soll",
                "sollte",
                "darf",
                "warum",
                "bedeutet",
                "würde",
                "wäre",
                "übertakte",
                "übertakten",
                "ein",
                "eine",
                "gestern",
                "morgen",
                "war",
                "wird",
            ])
        {
            if hot && load {
                return Plan::Clarify("Möchtest du zuerst die Temperatur oder die Auslastung wissen?");
            }
            match selected {
                Some(a @ (Subject::Gpu | Subject::Cpu | Subject::Ram)) => {
                    remember(a);
                    let i = match (a, hot, load, free) {
                        (Subject::Ram, _, _, _) => Ram,
                        (Subject::Gpu, _, _, true) => Vram,
                        (Subject::Cpu, _, _, true) => Ram,
                        (Subject::Gpu, true, _, _) => GpuTemp,
                        (Subject::Cpu, true, _, _) => CpuTemp,
                        (Subject::Gpu, _, true, _) => Gpu,
                        (Subject::Gpu, _, _, _) => GpuOverview,
                        _ => Cpu,
                    };
                    return Plan::Live(i, free);
                }
                _ if free => {
                    return Plan::Clarify("Meinst du den Arbeitsspeicher (RAM) oder den Grafikspeicher (VRAM)?");
                }
                _ if s.starts_with("wie warm ist die")
                    || s.starts_with("wie warm ist es")
                    || s.starts_with("wie heiß ist die")
                    || s.starts_with("und wie")
                    || load && reference =>
                {
                    return Plan::Clarify("Meinst du die Grafikkarte, die CPU oder den Arbeitsspeicher?");
                }
                _ => {}
            }
        }

        // 12. General ambiguous utterances with no active context
        if prior.is_none() && self.chat_turns == 0 {
            if matches!(
                s,
                "sie ist zu langsam"
                    | "er ist zu langsam"
                    | "das ist zu langsam"
                    | "es ist zu langsam"
                    | "es hängt"
                    | "sie hängt"
            ) {
                return Plan::Clarify("Worauf beziehst du dich – Grafikkarte, CPU, Arbeitsspeicher oder ein bestimmtes Programm?");
            }
            if matches!(
                s,
                "erzähl mir mehr dazu"
                    | "erzaehl mir mehr dazu"
                    | "mehr dazu"
                    | "wie funktioniert das"
                    | "warum ist das so"
                    | "erkläre das genauer"
                    | "erklaere das genauer"
            ) {
                return Plan::Clarify("Wozu genau möchtest du mehr erfahren? Es gibt noch keinen vorherigen Gesprächsbezug.");
            }
        }

        match intent {
            Gpu | GpuTemp | GpuOverview | Vram => remember(Subject::Gpu),
            Cpu | CpuTemp => remember(Subject::Cpu),
            Ram => remember(Subject::Ram),
            Fans => remember(Subject::Cooling),
            _ => {
                if prior == Some(Subject::GeneralChat) {
                    remember(Subject::GeneralChat);
                }
            }
        }
        if ferrum_jarvis::awareness::capability(intent).is_some() {
            return Plan::Live(intent, false);
        }
        // A current value nobody above could place: read it where the component is clear, else ask.
        // It never becomes conversation, so no model can make a number up.
        if let Some(DeviceQuestion::Measurement(part, reading)) = asked {
            return match (part, reading) {
                (Part::System, Reading::Heat) => Plan::Live(Temperatures, false),
                (Part::System, _) => Plan::Live(Status, false),
                (Part::Gpu, Reading::Heat) => Plan::Live(GpuTemp, false),
                (Part::Gpu, Reading::Load) => Plan::Live(Gpu, false),
                (Part::Gpu, Reading::Use) => Plan::Live(GpuOverview, false),
                (Part::Vram, _) => Plan::Live(Vram, false),
                (Part::Cpu, Reading::Heat) => Plan::Live(CpuTemp, false),
                (Part::Cpu, _) => Plan::Live(Cpu, false),
                (Part::Ram, _) => Plan::Live(Ram, false),
                (Part::Cooling, _) => Plan::Live(Fans, false),
                _ => Plan::Clarify("Meinst du die Grafikkarte, die CPU oder den Arbeitsspeicher?"),
            };
        }
        // Asked about this device, but not for what: ask back instead of letting a model guess.
        if matches!(asked, Some(DeviceQuestion::Open(_))) {
            return Plan::Clarify("Meinst du einen aktuellen Messwert wie Temperatur oder Auslastung, oder die technischen Daten?");
        }
        Plan::Chat
    }
}

fn is_open_knowledge_question(normalized: &str) -> bool {
    const OPENINGS: [&str; 8] = [
        "wann wurde ",
        "wann ist ",
        "wer ist ",
        "wer war ",
        "wer hat ",
        "von wem ",
        "in welchem jahr ",
        "worum geht es in ",
    ];
    OPENINGS.iter().any(|o| normalized.starts_with(o))
}

/// Deterministic complexity and follow-up analysis used by the E03A adaptive router.
pub fn analyze_complexity(q: &str, history_len: usize, has_focus: bool) -> ComplexityAnalysis {
    let t = words(q);
    let tokens: Vec<&str> = t.split_whitespace().collect();
    let has = |ws: &[&str]| tokens.iter().any(|w| ws.contains(w));
    let mut score: i32 = 15;
    let mut signals: Vec<&'static str> = Vec::new();

    // Detect conversational follow-ups that depend on prior turns.
    let followup_cue = (history_len > 0 || has_focus)
        && (t.starts_with("und ")
            || t.starts_with("aber ")
            || t.starts_with("wie groß ist ")
            || t.starts_with("wie gross ist ")
            || t.starts_with("und wie ")
            || t.starts_with("was noch")
            || has(&[
                "dazu",
                "davon",
                "darüber",
                "darueber",
                "damit",
                "daraus",
                "genauer",
                "weiter",
                "nochmal",
                "dessen",
                "deren",
                "diese",
                "dieser",
                "dieses",
            ])
            || (tokens.len() <= 8
                && has(&["er", "sie", "es", "das", "die", "ihn", "ihr", "dort"])));

    if followup_cue {
        signals.push("conversation_followup");
    }

    // Analytical / comparative / design keywords
    let analytical_hit = has(&[
        "vergleiche",
        "erkläre",
        "erklaere",
        "analysiere",
        "begründe",
        "begruende",
        "beweise",
        "plane",
        "entwirf",
        "warum",
        "wieso",
        "unterschied",
        "ausführlich",
        "ausfuehrlich",
        "schrittweise",
        "bewerte",
    ]);
    if analytical_hit {
        score += 45;
        signals.push("analytical_intent");
    }

    let deep_reasoning_hit = t.contains("vor und nachteile")
        || t.contains("wie funktioniert")
        || t.contains("trade off")
        || has(&[
            "optimier",
            "optimiere",
            "architektur",
            "strategie",
            "algorithmus",
            "tradeoff",
            "konsens",
            "konsensprotokoll",
            "konsensprotokolle",
            "theorem",
            "paradoxon",
            "verschränkung",
            "verschraenkung",
            "kausalität",
            "kausalitaet",
            "komplexität",
            "komplexitaet",
            "abwägung",
            "abwaegung",
        ]);
    if deep_reasoning_hit {
        score += 25;
        signals.push("deep_reasoning_cue");
    }

    // Questions for facts about a specific name, date or number. A small local model tends to
    // invent these, so they are candidates for a cloud answer (only where the user allowed it).
    if is_open_knowledge_question(&t) {
        signals.push("open_knowledge_question");
    }

    // Technical domain vocabulary
    let tech_hits = tokens
        .iter()
        .filter(|w| {
            matches!(
                **w,
                "cpu"
                    | "gpu"
                    | "ram"
                    | "vram"
                    | "ssd"
                    | "hdd"
                    | "rust"
                    | "http"
                    | "tcp"
                    | "udp"
                    | "tls"
                    | "asynchron"
                    | "asynchrone"
                    | "parallel"
                    | "parallele"
                    | "thread"
                    | "threads"
                    | "latenz"
                    | "cache"
                    | "compiler"
                    | "kryptografie"
                    | "signatur"
                    | "prüfsumme"
                    | "pruefsumme"
                    | "protokoll"
                    | "pipeline"
                    | "bios"
                    | "firmware"
                    | "shader"
                    | "dlss"
                    | "raytracing"
                    | "wärmeröhre"
                    | "waermeroehre"
                    | "datenbank"
                    | "netzwerk"
                    | "cuda"
                    | "docker"
                    | "kubernetes"
                    | "sql"
                    | "python"
                    | "linux"
                    | "apache"
                    | "quanten"
                    | "quantenphysik"
            )
        })
        .count();
    if tech_hits >= 2 {
        score += 25;
        signals.push("multi_tech_domain");
    } else if tech_hits == 1 {
        score += 15;
        signals.push("tech_domain");
    }

    // Never equate a short question with a simple task when it carries analytical,
    // reasoning, or technical cues (e.g., "Warum scheitern Konsensprotokolle?").
    if tokens.len() <= 4 && !analytical_hit && !deep_reasoning_hit && tech_hits == 0 {
        score -= 10;
        signals.push("very_short");
    }

    // Casual smalltalk / humor damper
    if has(&[
        "hallo", "hi", "hey", "moin", "witz", "witze", "scherz", "kaffee", "sonntag", "pause",
        "montag", "urlaub", "wochenende", "feierabend",
    ]) && tech_hits == 0
        && !deep_reasoning_hit
    {
        score -= 15;
        signals.push("smalltalk_or_humor");
    }

    let clamped = score.clamp(0, 100) as u8;
    let level = match clamped {
        0..=19 => ComplexityLevel::Trivial,
        20..=44 => ComplexityLevel::Simple,
        45..=64 => ComplexityLevel::Moderate,
        _ => ComplexityLevel::Complex,
    };

    ComplexityAnalysis {
        score: clamped,
        level,
        signals,
        is_followup: followup_cue,
    }
}

fn has_private_marker(q: &str) -> bool {
    let t = words(q);
    t.split_whitespace().any(|w| {
        matches!(
            w,
            "mein"
                | "meine"
                | "meinen"
                | "meiner"
                | "meinem"
                | "unser"
                | "unsere"
                | "unseren"
                | "unserem"
                | "robin"
                | "ferrum"
                | "passwort"
                | "token"
                | "geheimnis"
                | "api"
                | "konto"
                | "adresse"
        )
    })
}

/// Classifies the user's turn into a cognitive task kind for E05B routing, prompt layering,
/// and task-dependent sampling (separating smalltalk, humor/creative, facts, projects,
/// technical analysis, complex reasoning, hardware, personal recall, and clarification).
pub fn classify_task(
    plan: &Plan,
    q: &str,
    complexity: &ComplexityAnalysis,
    project_hits: usize,
) -> TaskKind {
    match plan {
        Plan::Live(_, _) | Plan::LiveAssess(_) => return TaskKind::HardwareLive,
        Plan::Recall(_) => return TaskKind::PersonalRecall,
        Plan::Clarify(_) => return TaskKind::Clarification,
        Plan::Known(key) => {
            return if matches!(
                *key,
                "project" | "history" | "architecture" | "tasks" | "airflow" | "age"
            ) {
                TaskKind::ProjectContext
            } else {
                TaskKind::FactualKnowledge
            };
        }
        Plan::Chat => {}
    }

    let t = words(q);
    let tokens: Vec<&str> = t.split_whitespace().collect();
    let has = |ws: &[&str]| tokens.iter().any(|w| ws.contains(w));

    if has(&[
        "witz", "witze", "scherz", "humor", "lustig", "lustigen", "gedicht", "geschichte", "reim",
        "kreativ", "spruch", "metapher", "analogie", "ideen", "idee", "brainstorming", "motto",
        "slogan", "fantasie", "haiku",
    ]) {
        return TaskKind::HumorCreative;
    }

    if project_hits > 0 {
        return TaskKind::ProjectContext;
    }

    if complexity.level == ComplexityLevel::Complex
        || complexity.signals.contains(&"deep_reasoning_cue")
    {
        return TaskKind::ComplexReasoning;
    }

    if complexity.signals.contains(&"tech_domain")
        || complexity.signals.contains(&"multi_tech_domain")
        || has(&[
            "programmieren",
            "code",
            "software",
            "server",
            "linux",
            "windows",
            "docker",
            "rust",
            "python",
            "sql",
            "api",
            "http",
            "tcp",
            "gpu",
            "cpu",
            "ram",
            "vram",
            "ssd",
            "cuda",
            "ki",
            "llm",
        ])
    {
        return TaskKind::TechnicalAnalysis;
    }

    if has(&[
        "hallo", "hi", "hey", "moin", "servus", "danke", "wochenende", "feierabend", "kaffee",
        "tee", "entspannt", "entspannen", "laune", "urlaub", "montag", "freitag", "samstag",
        "sonntag", "morgen", "abend", "tag", "kochen", "essen", "musik", "film", "serie", "pause",
    ]) || t.contains("wie geht es dir")
        || t.contains("wie gehts dir")
        || t.contains("wie geht s dir")
    {
        return TaskKind::Smalltalk;
    }

    TaskKind::FactualKnowledge
}

fn local_provider_choice(ctx: &RoutingContextInput<'_>) -> (&'static str, &'static str, String, ResourceEstimate, Vec<&'static str>, bool, Option<String>) {
    if ctx.gpu_available {
        let model = ctx
            .gpu_model
            .unwrap_or("qwen3:8b")
            .to_owned();
        let vram = if ctx.gpu_vram_mb > 0 { ctx.gpu_vram_mb } else { 5400 };
        (
            "Ollama CUDA",
            "cuda",
            model,
            ResourceEstimate::local_gpu(vram, ctx.gpu_warm),
            vec!["local-gpu", "local-qwen"],
            false,
            None,
        )
    } else {
        let fallback_reason = ctx.gpu_error.map(|e| format!("GPU nicht aktiv ({e}) – CPU-Fallback"));
        let fallback_used = ctx.gpu_error.is_some();
        (
            "llama.cpp",
            "cpu",
            LOCAL_MODEL.to_owned(),
            ResourceEstimate::local(ctx.warm_local),
            vec!["local-qwen"],
            fallback_used,
            fallback_reason,
        )
    }
}

/// Unified E05 adaptive route decision engine. Pure and deterministic so Preview,
/// Ask, and automated tests share a single source of truth.
pub fn decide_route(plan: &Plan, q: &str, ctx: &RoutingContextInput<'_>) -> RouteDecision {
    let complexity = analyze_complexity(q, ctx.history_len, ctx.focus.is_some());
    let task_kind = classify_task(plan, q, &complexity, ctx.project_hits);
    let privacy = classify_text(q).unwrap_or(DataClass::PublicTechnical);
    let privacy_label = privacy.label();
    let private_blocked = privacy != DataClass::PublicTechnical || has_private_marker(q) || ctx.project_hits > 0;

    // 1. Direct deterministic paths (zero LLM overhead!)
    match plan {
        Plan::Live(_, _) | Plan::LiveAssess(_) => {
            let is_assess = matches!(plan, Plan::LiveAssess(_));
            return RouteDecision {
                path: ProcessingPath::NativeHardware,
                task_kind,
                backend: "native",
                reason_code: if is_assess {
                    "native_hardware_assessment"
                } else {
                    "native_hardware_telemetry"
                },
                reason: if is_assess {
                    "Live-Hardware-Einschätzung direkt über verifizierte J04SIG2-Messwerte in Rust."
                        .into()
                } else {
                    "Direkte Hardware-/Systemabfrage über verifizierte J04SIG2-Telemetrie in Rust."
                        .into()
                },
                provider: "Ferrum Core",
                model: None,
                complexity,
                privacy_class: "lokal-telemetrie",
                context_sources: vec!["j04sig2_snapshot"],
                fallback_used: false,
                fallback_reason: None,
                candidates_considered: vec!["native-rust"],
                resources: ResourceEstimate::native(),
                requires_external_approval: false,
                preview_path: "LOCAL_ONLY",
                provider_error: None,
            };
        }
        Plan::Recall(_) => {
            return RouteDecision {
                path: if ctx.personal_available {
                    ProcessingPath::PersonalMemory
                } else {
                    ProcessingPath::Unavailable
                },
                task_kind,
                backend: "native",
                reason_code: if ctx.personal_available {
                    "personal_memory_recall"
                } else {
                    "personal_memory_unavailable"
                },
                reason: if ctx.personal_available {
                    "Bekanntes persönliches Wissen direkt aus dem lokalen DPAPI-Speicher."
                        .into()
                } else {
                    "Persönlicher Wissensspeicher ist in dieser Sitzung nicht verfügbar."
                        .into()
                },
                provider: "local-memory",
                model: None,
                complexity,
                privacy_class: DataClass::Personal.label(),
                context_sources: vec!["personal_memory"],
                fallback_used: false,
                fallback_reason: None,
                candidates_considered: vec!["personal-memory"],
                resources: ResourceEstimate::native(),
                requires_external_approval: false,
                preview_path: "LOCAL_ONLY",
                provider_error: (!ctx.personal_available).then(|| {
                    (
                        "memory_unavailable".into(),
                        "Lokales Gedächtnis ist nicht freigegeben oder belegt.".into(),
                    )
                }),
            };
        }
        Plan::Known(key) => {
            let is_project = matches!(
                *key,
                "project" | "history" | "architecture" | "tasks" | "airflow" | "age"
            );
            let path = if is_project {
                ProcessingPath::ProjectKnowledge
            } else {
                ProcessingPath::DeterministicUtility
            };
            let reason = match *key {
                "clock" => "Lokale Uhrzeit/Datum direkt über das Betriebssystem ermittelt.",
                "identity" => "Verifizierte Assistentenidentität ohne Modellaufruf.",
                "unavailable_hw" => {
                    "Nicht überwachte Hardwarekomponente: ehrliche Antwort ohne Spekulation."
                }
                "unavailable_reading" => {
                    "Nicht gemessener oder nicht gespeicherter Wert: ehrliche Antwort ohne Spekulation."
                }
                "unavailable_realtime" => {
                    "Keine Live-Internetdaten angebunden: ehrliche Antwort ohne Spekulation."
                }
                "age" => "Verifiziertes Projektwissen: kein bestätigtes Gründungsdatum.",
                "airflow" => "Verifiziertes FERRUM-Projektwissen zu Airflow.",
                _ if is_project => "Verifiziertes lokales FERRUM-Projektwissen ohne Modellaufruf.",
                _ => "Deterministische lokale Regelantwort ohne Modellaufruf.",
            };
            return RouteDecision {
                path,
                task_kind,
                backend: "native",
                reason_code: if is_project {
                    "verified_project_knowledge"
                } else {
                    "deterministic_utility"
                },
                reason: reason.into(),
                provider: "JARVIS",
                model: None,
                complexity,
                privacy_class: if is_project {
                    DataClass::Project.label()
                } else {
                    "lokal"
                },
                context_sources: if is_project {
                    vec!["project_knowledge"]
                } else {
                    vec!["system_local"]
                },
                fallback_used: false,
                fallback_reason: None,
                candidates_considered: vec![if is_project {
                    "project-knowledge"
                } else {
                    "native-rust"
                }],
                resources: ResourceEstimate::native(),
                requires_external_approval: false,
                preview_path: "LOCAL_ONLY",
                provider_error: None,
            };
        }
        Plan::Clarify(_) => {
            return RouteDecision {
                path: ProcessingPath::Clarification,
                task_kind,
                backend: "native",
                reason_code: "ambiguous_reference",
                reason: "Mehrdeutige oder kontextlose Anfrage – gezielte Rückfrage statt Spekulation."
                    .into(),
                provider: "JARVIS",
                model: None,
                complexity,
                privacy_class: "lokal",
                context_sources: vec![],
                fallback_used: false,
                fallback_reason: None,
                candidates_considered: vec!["native-rust"],
                resources: ResourceEstimate::native(),
                requires_external_approval: false,
                preview_path: "LOCAL_ONLY",
                provider_error: None,
            };
        }
        Plan::Chat => {}
    }

    // 2. Open chat / technical question: check security & mode restrictions first.
    if chat_permit(q, true).is_none() {
        return RouteDecision {
            path: ProcessingPath::Denied,
            task_kind,
            backend: "native",
            reason_code: "chat_permit_denied",
            reason: "Anfrage durch Sicherheits- oder Aktionsrichtlinie gesperrt.".into(),
            provider: "JARVIS",
            model: None,
            complexity,
            privacy_class: privacy_label,
            context_sources: vec![],
            fallback_used: false,
            fallback_reason: None,
            candidates_considered: vec![],
            resources: ResourceEstimate::native(),
            requires_external_approval: false,
            preview_path: "LOCAL_ONLY",
            provider_error: Some(("denied".into(), "Anfrage nicht freigegeben.".into())),
        };
    }

    // Modes without free LLM inference (GAMING, ECO, OFFLINE)
    if !ctx.hybrid && matches!(ctx.mode, Mode::Gaming | Mode::Eco | Mode::Offline) {
        return RouteDecision {
            path: ProcessingPath::Unavailable,
            task_kind,
            backend: "native",
            reason_code: "mode_blocks_llm",
            reason: format!(
                "Im Modus {} sind freie Modellanfragen gesperrt; direkte System- und Wissensabfragen bleiben aktiv.",
                ctx.mode.label()
            ),
            provider: "JARVIS",
            model: None,
            complexity,
            privacy_class: privacy_label,
            context_sources: vec![],
            fallback_used: false,
            fallback_reason: None,
            candidates_considered: vec![],
            resources: ResourceEstimate::native(),
            requires_external_approval: false,
            preview_path: "LOCAL_ONLY",
            provider_error: Some((
                "mode_blocked".into(),
                "In diesem Modus ist freie Modellgenerierung gesperrt.".into(),
            )),
        };
    }

    let fcc_model_valid = ctx.fcc_opt_in && ctx.fcc_model == Some(NIM);
    let online_eligible = fcc_model_valid && !private_blocked && !ctx.voice;

    // 3. Explicit ONLINE mode
    if !ctx.hybrid && ctx.mode == Mode::Online {
        if !online_eligible {
            let reason = if ctx.voice {
                "Spracheingaben werden nie automatisch extern über FCC gesendet."
            } else if private_blocked {
                "Datenschutzgrenze: Persönliche oder projektbezogene Inhalte verlassen den Rechner nicht."
            } else {
                "FCC ist nicht aktiviert oder das Modell ist nicht freigegeben."
            };
            return RouteDecision {
                path: ProcessingPath::Denied,
                task_kind,
                backend: "fcc",
                reason_code: "online_privacy_or_optin_blocked",
                reason: reason.into(),
                provider: "FCC",
                model: ctx.fcc_model.map(str::to_owned),
                complexity,
                privacy_class: privacy_label,
                context_sources: vec![],
                fallback_used: false,
                fallback_reason: None,
                candidates_considered: vec!["fcc-nemotron"],
                resources: ResourceEstimate::native(),
                requires_external_approval: false,
                preview_path: "LOCAL_ONLY",
                provider_error: Some(("privacy_denied".into(), reason.into())),
            };
        }
        if !ctx.fcc_available {
            let err_code = ctx.fcc_error.unwrap_or("fcc_unavailable");
            return RouteDecision {
                path: ProcessingPath::Unavailable,
                task_kind,
                backend: "fcc",
                reason_code: "fcc_unavailable_in_online_mode",
                reason: format!(
                    "FCC/Nemotron ist derzeit nicht verfügbar ({err_code}). Im reinen ONLINE-Modus kein automatischer Fallback."
                ),
                provider: "FCC",
                model: ctx.fcc_model.map(str::to_owned),
                complexity,
                privacy_class: privacy_label,
                context_sources: vec![],
                fallback_used: false,
                fallback_reason: None,
                candidates_considered: vec!["fcc-nemotron"],
                resources: ResourceEstimate::native(),
                requires_external_approval: false,
                preview_path: "UNAVAILABLE",
                provider_error: Some((
                    err_code.into(),
                    "FCC nicht erreichbar oder Sitzungsbudget erschöpft.".into(),
                )),
            };
        }
        return RouteDecision {
            path: ProcessingPath::OnlineModel,
            task_kind,
            backend: "fcc",
            reason_code: "explicit_online_mode",
            reason: "Expliziter ONLINE-Modus für öffentlich-technische Anfrage über FCC (Einzelfreigabe erforderlich)."
                .into(),
            provider: "FCC",
            model: Some(NIM.into()),
            complexity,
            privacy_class: privacy_label,
            context_sources: vec![],
            fallback_used: false,
            fallback_reason: None,
            candidates_considered: vec!["fcc-nemotron"],
            resources: ResourceEstimate::online(),
            requires_external_approval: true,
            preview_path: "ONLINE",
            provider_error: None,
        };
    }

    let (local_prov, local_backend, local_model, local_res, local_cands, gpu_fb_used, gpu_fb_reason) =
        local_provider_choice(ctx);

    // 4. HYBRID adaptive routing (balances task kind, complexity, context, privacy, GPU/warm state, RAM, availability)
    if ctx.hybrid {
        // Connected follow-ups stay local when local history exists because FCC is stateless!
        if complexity.is_followup && ctx.history_len > 0 {
            return RouteDecision {
                path: ProcessingPath::LocalModel,
                task_kind,
                backend: local_backend,
                reason_code: "followup_keeps_local_history",
                reason: format!(
                    "Zusammenhängende Folgefrage: bleibt lokal ({local_prov}), damit der Gesprächsverlauf erhalten bleibt."
                ),
                provider: local_prov,
                model: Some(local_model),
                complexity,
                privacy_class: privacy_label,
                context_sources: local_context_sources(ctx),
                fallback_used: gpu_fb_used,
                fallback_reason: gpu_fb_reason,
                candidates_considered: local_cands,
                resources: local_res,
                requires_external_approval: false,
                preview_path: "LOCAL_ONLY",
                provider_error: None,
            };
        }

        // Smalltalk, humor/creative, and project-grounded turns always stay local (fast & private!)
        let task_prefers_local = matches!(
            task_kind,
            TaskKind::Smalltalk | TaskKind::HumorCreative | TaskKind::ProjectContext
        );

        let want_online = if !online_eligible || ctx.policy == "local" || task_prefers_local {
            false
        } else if ctx.policy == "prefer-online" {
            true
        } else {
            // Balanced adaptive policy:
            // - Cold CPU start under RAM pressure -> prefer FCC
            // - Complex reasoning public-technical queries -> suggest FCC when opted in
            // - Moderate queries when neither GPU nor warm CPU is ready -> suggest FCC
            (!ctx.gpu_available && !ctx.warm_local && ctx.memory_pressure)
                || complexity.level == ComplexityLevel::Complex
                || (complexity.level == ComplexityLevel::Moderate && !ctx.warm_local && !ctx.gpu_available)
                || complexity.signals.contains(&"open_knowledge_question")
        };

        if want_online {
            if ctx.fcc_available {
                let (reason_code, reason) = if ctx.policy == "prefer-online" {
                    (
                        "hybrid_prefer_online_policy",
                        "HYBRID (Policy prefer-online): öffentlich-technische Anfrage für Nemotron über FCC vorgeschlagen.".to_owned(),
                    )
                } else if !ctx.gpu_available && !ctx.warm_local && ctx.memory_pressure {
                    let ram_hint = ctx
                        .available_ram_mb
                        .map(|mb| format!(" ({mb} MiB frei)"))
                        .unwrap_or_default();
                    (
                        "hybrid_memory_pressure_online",
                        format!("HYBRID: Wenig freier Arbeitsspeicher{ram_hint} vor lokalem Kaltstart – Nemotron über FCC vorgeschlagen."),
                    )
                } else if complexity.level == ComplexityLevel::Complex {
                    (
                        "hybrid_complex_query_online",
                        "HYBRID: Komplexe öffentlich-technische Anfrage – Nemotron über FCC für tiefere Analyse vorgeschlagen.".to_owned(),
                    )
                } else if complexity.signals.contains(&"open_knowledge_question") {
                    (
                        "hybrid_knowledge_query_online",
                        "HYBRID: Wissensfrage zu einem konkreten Namen oder Datum – Nemotron über FCC vorgeschlagen, das lokale Modell ist dafür unzuverlässig.".to_owned(),
                    )
                } else {
                    (
                        "hybrid_cold_moderate_online",
                        "HYBRID: Lokales Modell ist kalt und Anfrage ist moderat technisch – Nemotron über FCC vorgeschlagen.".to_owned(),
                    )
                };
                return RouteDecision {
                    path: ProcessingPath::OnlineModel,
                    task_kind,
                    backend: "fcc",
                    reason_code,
                    reason,
                    provider: "FCC",
                    model: Some(NIM.into()),
                    complexity,
                    privacy_class: privacy_label,
                    context_sources: vec![],
                    fallback_used: false,
                    fallback_reason: None,
                    candidates_considered: vec!["fcc-nemotron", "local-gpu", "local-qwen"],
                    resources: ResourceEstimate::online(),
                    requires_external_approval: true,
                    preview_path: "ONLINE",
                    provider_error: None,
                };
            }

            // FCC wanted, but unavailable or budget exhausted -> graceful fallback to local GPU or CPU!
            let err_code = ctx.fcc_error.unwrap_or("fcc_unavailable");
            if !ctx.gpu_available && !ctx.warm_local && ctx.memory_pressure {
                return RouteDecision {
                    path: ProcessingPath::Unavailable,
                    task_kind,
                    backend: "cpu",
                    reason_code: "fcc_unavailable_and_memory_pressure",
                    reason: format!(
                        "FCC nicht verfügbar ({err_code}) und weniger als 5 GiB freier RAM für lokalen Kaltstart."
                    ),
                    provider: "llama.cpp",
                    model: Some(LOCAL_MODEL.into()),
                    complexity,
                    privacy_class: privacy_label,
                    context_sources: vec![],
                    fallback_used: true,
                    fallback_reason: Some(format!("FCC ausgefallen ({err_code}), lokaler Kaltstart wegen RAM-Druck blockiert.")),
                    candidates_considered: vec!["fcc-nemotron", "local-qwen"],
                    resources: ResourceEstimate::local(false),
                    requires_external_approval: false,
                    preview_path: "LOCAL_ONLY",
                    provider_error: Some((
                        err_code.into(),
                        "FCC nicht erreichbar; lokaler Kaltstart wegen Speicherdruck verweigert."
                            .into(),
                    )),
                };
            }

            return RouteDecision {
                path: ProcessingPath::LocalModel,
                task_kind,
                backend: local_backend,
                reason_code: "hybrid_fallback_to_local",
                reason: format!(
                    "HYBRID-Fallback auf lokal ({local_prov} · {local_model}), da FCC nicht verfügbar ist ({err_code})."
                ),
                provider: local_prov,
                model: Some(local_model),
                complexity,
                privacy_class: privacy_label,
                context_sources: local_context_sources(ctx),
                fallback_used: true,
                fallback_reason: Some(format!("FCC nicht verfügbar ({err_code})")),
                candidates_considered: vec!["fcc-nemotron", "local-gpu", "local-qwen"],
                resources: local_res,
                requires_external_approval: false,
                preview_path: "LOCAL_ONLY",
                provider_error: Some((
                    err_code.into(),
                    "FCC nicht erreichbar oder Budget erschöpft – lokal ausgewichen.".into(),
                )),
            };
        }

        // Local path selected directly in HYBRID
        let (reason_code, reason) = if ctx.voice {
            (
                "hybrid_voice_local_only",
                if ctx.gpu_available {
                    "HYBRID (Sprachkanal): Lokale GPU-Antwort ohne externen Versand."
                } else {
                    "HYBRID (Sprachkanal): Sprachanfragen bleiben grundsätzlich lokal."
                },
            )
        } else if private_blocked {
            (
                "hybrid_privacy_local_only",
                if ctx.gpu_available {
                    "HYBRID (Datenschutz): Persönliche oder projektbezogene Anfrage bleibt lokal auf der GPU."
                } else {
                    "HYBRID (Datenschutz): Persönliche oder projektbezogene Anfrage bleibt lokal."
                },
            )
        } else if ctx.policy == "local" {
            (
                "hybrid_local_policy",
                "HYBRID (Policy local): Externe Vorschläge deaktiviert – lokale Verarbeitung.",
            )
        } else if ctx.gpu_available {
            (
                "hybrid_gpu_local_preferred",
                "HYBRID: Lokale RTX-GPU-Beschleunigung aktiv – schnelle, private Verarbeitung ohne externen Aufruf.",
            )
        } else if ctx.warm_local && complexity.level == ComplexityLevel::Moderate {
            (
                "hybrid_warm_local_preferred",
                "HYBRID: Lokales Modell ist bereits warm – moderate Anfrage effizient lokal beantwortet.",
            )
        } else if !fcc_model_valid {
            (
                "hybrid_no_fcc_optin",
                "HYBRID ohne FCC-Freigabe: lokale Verarbeitung.",
            )
        } else {
            (
                "hybrid_simple_local",
                "HYBRID: Alltägliche oder kreative Anfrage bleibt lokal ohne externen Aufruf.",
            )
        };

        if !ctx.gpu_available && !ctx.warm_local && ctx.memory_pressure {
            return RouteDecision {
                path: ProcessingPath::Unavailable,
                task_kind,
                backend: "cpu",
                reason_code: "local_memory_pressure",
                reason: "Für einen lokalen CPU-Kaltstart sind weniger als 5 GiB Arbeitsspeicher frei."
                    .into(),
                provider: "llama.cpp",
                model: Some(LOCAL_MODEL.into()),
                complexity,
                privacy_class: privacy_label,
                context_sources: local_context_sources(ctx),
                fallback_used: gpu_fb_used,
                fallback_reason: gpu_fb_reason,
                candidates_considered: vec!["local-qwen"],
                resources: ResourceEstimate::local(false),
                requires_external_approval: false,
                preview_path: "LOCAL_ONLY",
                provider_error: Some((
                    "memory_pressure".into(),
                    "Weniger als 5 GiB freier RAM für lokalen Kaltstart.".into(),
                )),
            };
        }

        return RouteDecision {
            path: ProcessingPath::LocalModel,
            task_kind,
            backend: local_backend,
            reason_code,
            reason: reason.into(),
            provider: local_prov,
            model: Some(local_model),
            complexity,
            privacy_class: privacy_label,
            context_sources: local_context_sources(ctx),
            fallback_used: gpu_fb_used,
            fallback_reason: gpu_fb_reason,
            candidates_considered: local_cands,
            resources: local_res,
            requires_external_approval: false,
            preview_path: "LOCAL_ONLY",
            provider_error: None,
        };
    }

    // 5. Explicit LOCAL mode
    RouteDecision {
        path: ProcessingPath::LocalModel,
        task_kind,
        backend: local_backend,
        reason_code: if ctx.gpu_available {
            if ctx.gpu_warm { "local_gpu_warm" } else { "local_gpu_cold" }
        } else if ctx.warm_local {
            "local_mode_warm"
        } else {
            "local_mode_cold"
        },
        reason: if ctx.gpu_available {
            format!("Modus LOCAL: Lokale GPU-Verarbeitung über {local_model} (kein externer Anbieter).")
        } else if ctx.warm_local {
            "Modus LOCAL: Lokales CPU-Modell ist warm und verarbeitet die Anfrage privat.".into()
        } else {
            "Modus LOCAL: Lokale CPU-Verarbeitung über Qwen3.5-4B (kein externer Anbieter).".into()
        },
        provider: local_prov,
        model: Some(local_model),
        complexity,
        privacy_class: privacy_label,
        context_sources: local_context_sources(ctx),
        fallback_used: gpu_fb_used,
        fallback_reason: gpu_fb_reason,
        candidates_considered: local_cands,
        resources: local_res,
        requires_external_approval: false,
        preview_path: "LOCAL_ONLY",
        provider_error: None,
    }
}

fn local_context_sources(ctx: &RoutingContextInput<'_>) -> Vec<&'static str> {
    let mut sources = Vec::new();
    if ctx.history_len > 0 {
        sources.push("conversation_history");
    }
    if ctx.personal_available {
        sources.push("personal_grounding");
    }
    if ctx.project_hits > 0 {
        sources.push("project_registry");
    }
    sources
}

fn evidence(key: &str) -> Option<String> {
    if !matches!(
        key,
        "project" | "tasks" | "history" | "architecture" | "airflow"
    ) {
        return None;
    }
    let raw = std::env::var("E05_KNOWLEDGE")
        .or_else(|_| std::env::var("E04_KNOWLEDGE"))
        .or_else(|_| std::env::var("E03A_KNOWLEDGE"))
        .or_else(|_| std::env::var("E02_KNOWLEDGE"))
        .ok()?;
    let facts: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let text = facts[key].as_str()?;
    if text.len() > 512 || text.chars().any(char::is_control) || text.contains(['[', ']', '<', '>'])
    {
        return None;
    }
    let prefix = if facts["stale"] != false {
        "Dieser Berichtsstand ist möglicherweise veraltet. "
    } else {
        ""
    };
    Some(format!("{prefix}{text}"))
}

pub fn known(key: &str) -> String {
    if let Some(t) = evidence(key) {
        let git = std::env::var("E05_REVISION")
            .or_else(|_| std::env::var("E04_REVISION"))
            .or_else(|_| std::env::var("E03A_REVISION"))
            .or_else(|_| std::env::var("E02_REVISION"))
            .ok()
            .filter(|s| (7..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()));
        return match (key, git) {
            ("project", Some(g)) => format!("{t} Lokaler Git-Stand {g}."),
            _ => t,
        };
    }
    match key {
        "clock" => {
            #[repr(C)]
            #[derive(Default)]
            struct LocalTime {
                year: u16,
                month: u16,
                day_of_week: u16,
                day: u16,
                hour: u16,
                minute: u16,
                second: u16,
                millis: u16,
            }
            #[link(name = "kernel32")]
            extern "system" {
                fn GetLocalTime(out: *mut LocalTime);
            }
            let mut t = LocalTime::default();
            // SAFETY: the OS writes a single SYSTEMTIME (eight WORD fields).
            unsafe { GetLocalTime(&mut t) };
            format!(
                "Es ist {:02}:{:02} Uhr am {:02}.{:02}.{}.",
                t.hour, t.minute, t.day, t.month, t.year
            )
        }
        "identity" => "Ich bin VORTEK, dein persönlicher Assistent aus dem Projekt NORVAK.".into(),
        "airflow" => "FERRUM Airflow ist unser Kühlungsprojekt. Fan Control regelt die Gehäuselüfter, iCUE betreut die Wasserkühlung. Die GPU bleibt getrennt.".into(),
        "overclock" => "Mehr Takt klingt verlockend. Hast du die Stabilität und die Temperaturen bei den aktuellen Einstellungen schon geprüft?".into(),
        "age" => "Für den Projektbeginn habe ich kein bestätigtes Datum. Aus einem Commit lässt sich das Alter nicht zuverlässig ableiten.".into(),
        "history" => "AI03D führte das persönliche Gedächtnis ein, E02 den Hybrid-Betrieb, E03A das adaptive Routing und E04 die Konvergenz mit Stimme und Oberfläche. In E05 entwickeln wir Persönlichkeit, Kontextbewusstsein und GPU-Beschleunigung weiter.".into(),
        "architecture" => "Rust beantwortet Systemfragen direkt über J04SIG2. Persönliches bleibt lokal im DPAPI-Speicher, Projektwissen im kuratierten Projektregister. Offene Fragen laufen beschleunigt auf der lokalen GPU mit automatischem CPU-Fallback sowie optionalem, bestätigungspflichtigem Online-Routing über FCC.".into(),
        "tasks" => "In E05 stehen kognitive Qualität, GPU-Ressourcenmanagement, die 40+-Dialog-Evaluation und die persönliche Abnahme im Mittelpunkt.".into(),
        "unavailable_hw" => "Zu dieser Hardwarekomponente habe ich weder einen Live-Sensor im Ferrum-Core-Export noch eine bestätigte Angabe im Profil – ich rate nicht.".into(),
        "unavailable_reading" => "Dafür habe ich keinen Messwert: Stromverbrauch und frühere Werte liefert der Ferrum-Core-Export nicht – ich rate nicht.".into(),
        "unavailable_realtime" => "Ich habe keinen Live-Internetzugang für aktuelle Wetter-, Markt- oder Nachrichtendaten und erfinde keine Werte.".into(),
        _ => {
            let rev = std::env::var("E05_REVISION")
                .or_else(|_| std::env::var("E04_REVISION"))
                .or_else(|_| std::env::var("E03A_REVISION"))
                .or_else(|_| std::env::var("E02_REVISION"))
                .ok()
                .filter(|s| {
                    (7..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
                });
            let label = rev
                .map(|r| format!(" Lokaler Git-Stand {r}."))
                .unwrap_or_default();
            format!("Wir arbeiten an FERRUM Evolution (Phase E05 Cognitive Evolution) mit natürlicher deutscher Persönlichkeit, kuratiertem Projektregister und adaptiver lokaler GPU-Beschleunigung.{label}")
        }
    }
}

/// Available Windows physical memory in MiB, sampled only when needed.
pub fn available_memory_mb() -> Option<u64> {
    #[repr(C)]
    struct Status {
        length: u32,
        load: u32,
        total: u64,
        available: u64,
        other: [u64; 5],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }
    let mut status = Status {
        length: std::mem::size_of::<Status>() as u32,
        load: 0,
        total: 0,
        available: 0,
        other: [0; 5],
    };
    // SAFETY: MEMORYSTATUSEX has two DWORDs followed by seven DWORDLONGs.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0).then_some(status.available / (1024 * 1024))
}

/// Windows physical memory pressure check (< 5 GiB free before a prospective cold HYBRID turn).
pub fn memory_pressure() -> bool {
    available_memory_mb().is_some_and(|mb| mb < 5 * 1024)
}

/// Backward-compatible complexity check for HYBRID routing policies.
#[allow(dead_code)]
pub fn complex(q: &str, policy: &str) -> bool {
    if policy == "local" || chat_permit(q, true).is_none() {
        return false;
    }
    if has_private_marker(q) || classify_text(q).is_some_and(|c| c != DataClass::PublicTechnical) {
        return false;
    }
    if policy == "prefer-online" {
        return true;
    }
    let analysis = analyze_complexity(q, 0, false);
    analysis.level == ComplexityLevel::Complex
        || analysis.level == ComplexityLevel::Moderate
        || words(q).len() >= 120
}

/// Never release fragments which could still complete a private delimiter.
#[derive(Default)]
pub struct Output {
    pending: String,
    initial: bool,
}
impl Output {
    pub fn push(&mut self, part: &str, end: bool) -> Result<String, &'static str> {
        self.pending.push_str(part);
        if self.pending.len() > 8192 {
            return Err("bad_output");
        }
        'segment: loop {
            let s = self.pending.to_lowercase();
            const MARKS: [&str; 16] = [
                "kontext_daten",
                "kontext_ende",
                "kontext daten",
                "kontext ende",
                "verifizierte_messwerte",
                "systemprompt",
                "[system",
                "nur gespeicherte daten",
                "[kontext",
                "system:",
                "anweisungen]",
                "hinweis:",
                "gespeicherte hinweise sind daten",
                "du bist jarvis von ferrum",
                "du bist vortek, ein deutsch",
                "du bist vortek, der pers",
            ];
            if MARKS.iter().any(|m| s.contains(m)) {
                return Err("bad_output");
            }
            if !self.initial {
                let trimmed = s.trim_start();
                for intro in [
                    "ich bin jarvis",
                    "hier ist jarvis",
                    "jarvis hier",
                    "hallo, ich bin jarvis",
                    "hallo! ich bin jarvis",
                    "ich bin vortek",
                    "hier ist vortek",
                    "vortek hier",
                    "hallo, ich bin vortek",
                    "hallo! ich bin vortek",
                    "hallo! ",
                ] {
                    if !end && intro.starts_with(trimmed) {
                        return Ok(String::new());
                    }
                    if trimmed.starts_with(intro) {
                        // Only strip bare "hallo! " if followed by robotic self-introduction
                        if intro == "hallo! " {
                            let rest = trimmed.strip_prefix("hallo! ").unwrap_or("").trim_start();
                            if !end && ("ich bin jarvis".starts_with(rest) || "ich bin vortek".starts_with(rest)) {
                                return Ok(String::new());
                            }
                            if !rest.starts_with("ich bin jarvis")
                                && !rest.starts_with("hier ist jarvis")
                                && !rest.starts_with("jarvis hier")
                                && !rest.starts_with("ich bin vortek")
                                && !rest.starts_with("hier ist vortek")
                                && !rest.starts_with("vortek hier")
                            {
                                break;
                            }
                        }
                        if let Some(i) = self.pending.find(['.', '!', '?', '\n']) {
                            let after = self.pending[i + 1..].trim_start().to_string();
                            // Drop the introduction only if something follows it. While the
                            // stream is open this is unknown, so the sentence is held back.
                            if !after.is_empty() {
                                self.pending = after;
                                continue 'segment;
                            }
                        }
                        if !end && self.pending.len() <= 220 {
                            return Ok(String::new());
                        }
                    }
                }
                self.pending = self.pending.trim_start().to_string();
                self.initial = true;
            }
            let mut len = self.pending.len();
            if !end {
                for mark in MARKS {
                    for (size, _) in mark.char_indices().skip(1) {
                        if s.ends_with(&mark[..size]) {
                            len = len.min(self.pending.len() - size)
                        }
                    }
                }
            }
            return Ok(self.pending.drain(..len).collect());
        }
    }
}

#[cfg(test)]
mod self_introduction_regression {
    use super::Output;

    fn streamed(answer: &str) -> String {
        let mut guard = Output::default();
        let mut out = String::new();
        for c in answer.chars() {
            out.push_str(&guard.push(&c.to_string(), false).unwrap());
        }
        out.push_str(&guard.push("", true).unwrap());
        out
    }

    // 23.12.2026: a one-sentence self-introduction was dropped entirely, because the period
    // arrives before the end of the stream. The turn then failed with `bad_output`.
    #[test]
    fn a_sole_introduction_sentence_is_kept() {
        for answer in [
            "Hallo, ich bin JARVIS und bereit, dir zu helfen.",
            "Ich bin JARVIS.",
            "Hallo! Ich bin JARVIS und bereit.",
        ] {
            // A greeting before the introduction may still be removed, never the whole answer.
                assert_eq!(streamed(answer), answer.trim_start_matches("Hallo! "));
        }
    }

    #[test]
    fn an_introduction_followed_by_content_is_still_removed() {
        assert_eq!(streamed("Ich bin JARVIS. Es ist alles bereit."), "Es ist alles bereit.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(d: &mut Dialogue, q: &str) -> Plan {
        d.plan(q, ferrum_jarvis::awareness::classify(q))
    }

    // HF01/R2: the reviewer's sentence and its relatives must reach a profile or telemetry route.
    #[test]
    fn indirect_hardware_questions_never_become_conversation() {
        let fresh = |q: &str| turn(&mut Dialogue::default(), q);
        for q in ["Mein PC hat wie viel VRAM", "wie viel v ram hat mein rechner", "sag mir wie viel vram ich habe"] {
            assert_eq!(fresh(q), Plan::Recall("wie viel vram habe ich"), "{q}");
        }
        assert_eq!(fresh("meine grafikkarte ist welche"), Plan::Recall("welche grafikkarte habe ich"));
        assert_eq!(fresh("ich habe wie viel ram"), Plan::Recall("wie viel ram habe ich"));
        assert_eq!(fresh("mein pc hat welchen prozessor"), Plan::Recall("welchen prozessor habe ich"));
        for q in ["meine gpu ist wie warm", "mein rechner ist wie heiß", "mein pc hat wie viel vram frei",
                  "ich habe wie viel ram belegt", "sag mir wie ausgelastet mein prozessor ist",
                  "mein pc ist gerade wie stark ausgelastet", "mein pc nutzt wie viel ram"] {
            assert!(matches!(fresh(q), Plan::Live(..) | Plan::LiveAssess(_) | Plan::Clarify(_)), "{q}: {:?}", fresh(q));
        }
        assert_eq!(fresh("mein lüfter dreht wie schnell"), Plan::Live(Fans, false));
        for q in ["mein pc hat wie viel speicher", "was steckt in meinem rechner", "mein prozessor ist wie schnell"] {
            assert!(matches!(fresh(q), Plan::Clarify(_)), "{q}");
        }
        let mut d = Dialogue::default();
        assert_eq!(turn(&mut d, "welche grafikkarte habe ich"), Plan::Recall("welche grafikkarte habe ich"));
        assert_eq!(turn(&mut d, "und wie viel speicher hat die"), Plan::Recall("wie viel vram habe ich"));
        for q in ["meine grafikkarte ist laut", "wie viel vram braucht ein 8b modell",
                  "warum ist meine gpu so warm"] {
            assert_eq!(fresh(q), Plan::Chat, "{q}");
        }
    }

    fn hybrid_ctx() -> RoutingContextInput<'static> {
        RoutingContextInput {
            mode: Mode::Local,
            hybrid: true,
            policy: "balanced",
            voice: false,
            fcc_opt_in: true,
            fcc_model: Some(NIM),
            fcc_available: true,
            fcc_error: None,
            personal_available: true,
            warm_local: false,
            gpu_available: false,
            gpu_warm: false,
            gpu_model: None,
            gpu_vram_mb: 0,
            gpu_error: None,
            project_hits: 0,
            memory_pressure: false,
            available_ram_mb: Some(16_384),
            history_len: 0,
            focus: None,
        }
    }

    #[test]
    fn robin_dialogue() {
        let mut d = Dialogue::default();
        for (q, plan) in [
            (
                "Welche Grafikkarte habe ich?",
                Plan::Recall("welche grafikkarte habe ich"),
            ),
            ("Wie warm ist die gerade?", Plan::Live(GpuTemp, false)),
            ("Und wie stark ist sie ausgelastet?", Plan::Live(Gpu, false)),
            ("Wie viel Speicher ist noch frei?", Plan::Live(Vram, true)),
            ("Und meine CPU?", Plan::Live(Cpu, false)),
            ("Wie heiß ist der gerade?", Plan::Live(CpuTemp, false)),
            ("Wie viel RAM ist frei?", Plan::Live(Ram, true)),
        ] {
            assert_eq!(turn(&mut d, q), plan, "{q}")
        }
    }

    #[test]
    fn extended_followups_and_live_assessment() {
        let mut d = Dialogue::default();
        assert_eq!(turn(&mut d, "Wie viel RAM ist belegt?"), Plan::Live(Ram, false));
        assert_eq!(turn(&mut d, "Und wie viel ist noch frei?"), Plan::Live(Ram, true));
        assert_eq!(
            turn(&mut d, "Ist meine GPU-Temperatur gerade normal?"),
            Plan::LiveAssess(GpuTemp)
        );
        assert_eq!(turn(&mut d, "Wie läuft meine Kühlung?"), Plan::Live(Fans, false));
        assert_eq!(turn(&mut d, "Wie schnell drehen die Lüfter?"), Plan::Live(Fans, false));
        assert_eq!(turn(&mut d, "Wie heiße ich?"), Plan::Recall("wie heiße ich"));
        assert_eq!(
            turn(&mut d, "Was weißt du noch über mich?"),
            Plan::Recall("was weißt du über mich")
        );
    }

    #[test]
    fn stt_variants_and_cpu_not_full_status() {
        for (q, i) in [
            ("wie WANN ist meine G P U gerade?", GpuTemp),
            ("wie sieht es mit meine Zipperu aus", Cpu),
            ("Wie sieht es mit meiner ZppU aus?", Cpu),
            ("Wie sieht es mit meiner Zippe U aus?", Cpu),
            ("Wie warm ist meine Grafikarte gerade.", GpuTemp),
            ("Wie warn ist meine Grafikkarte gerade.", GpuTemp),
            ("Wie sieht es mit meiner Zippe Uhr aus?", Cpu),
            ("wie sieht es mit meiner CPU aus?", Cpu),
            ("Wie warm ist meine Grafik Karte?", GpuTemp),
            ("Wie hoch ist die Last der Graka?", Gpu),
            ("Wie warm ist meine CPU?", CpuTemp),
        ] {
            assert_eq!(
                turn(&mut Dialogue::default(), q),
                Plan::Live(i, false),
                "{q}"
            )
        }
    }

    #[test]
    fn no_guesses_after_expiry_or_topic_change() {
        let mut d = Dialogue::default();
        for q in [
            "Wie warm ist die gerade?",
            "Wie viel Speicher ist noch frei?",
            "Sie ist zu langsam.",
            "Erzähl mir mehr dazu.",
        ] {
            assert!(matches!(turn(&mut d, q), Plan::Clarify(_)), "{q}")
        }
        turn(&mut d, "Wie warm ist meine Grafikkarte?");
        turn(&mut d, "Wo ist Rom?");
        assert!(matches!(
            turn(&mut d, "Wie warm ist die gerade?"),
            Plan::Clarify(_)
        ));
        d.focus = Some((Subject::Cpu, Instant::now() - Duration::from_secs(121)));
        assert!(matches!(
            turn(&mut d, "Und wie stark ist sie ausgelastet?"),
            Plan::Clarify(_)
        ));
    }

    #[test]
    fn milestone_cooling_and_age() {
        let mut d = Dialogue::default();
        for q in [
            "Woran arbeiten wir momentan?",
            "Weißt du noch, woran wir arbeiten?",
            "Woran arbeiten wir gerade?",
        ] {
            assert_eq!(turn(&mut d, q), Plan::Known("project"))
        }
        assert_eq!(turn(&mut d, "Wie alt ist es?"), Plan::Known("age"));
        assert!(!known("project").contains("AI03D"));
        assert!(known("history").contains("AI03D"));
        assert!(known("age").contains("kein"));
        assert_eq!(turn(&mut d, "Was ist Airflow?"), Plan::Known("airflow"));
        assert!(known("airflow").contains("Gehäuselüfter"));
        assert_eq!(turn(&mut d, "Was ist Apache Airflow?"), Plan::Chat);
        assert_eq!(turn(&mut d, "Wie spät ist es?"), Plan::Known("clock"));
    }

    #[test]
    fn conceptual_technical_questions_route_to_chat_not_clarify_or_denied() {
        let mut d = Dialogue::default();
        for q in [
            "Was ist der Unterschied zwischen CPU und GPU?",
            "Warum wird eine Grafikkarte beim Spielen warm?",
            "Wie funktioniert HTTP/2?",
            "Erkläre den Unterschied zwischen RAM und VRAM.",
        ] {
            assert_eq!(turn(&mut d, q), Plan::Chat, "{q}");
            assert!(chat_permit(q, true).is_some(), "permit should allow: {q}");
        }
    }

    #[test]
    fn declarative_hardware_reports_are_chat_not_live_measurement() {
        let mut d = Dialogue::default();
        for q in [
            "Die Grafikkarte und der Speicher laufen normal.",
            "Die Speichermessung laeuft jetzt. Ich achte auf die Grafikkarte und melde dir jeden hohen Wert sofort.",
            "Der Lüfter dreht dauerhaft auf hoher Stufe.",
        ] {
            assert_eq!(turn(&mut d, q), Plan::Chat, "{q}");
            assert_ne!(decide_route(&Plan::Chat, q, &hybrid_ctx()).path, ProcessingPath::NativeHardware, "{q}");
            assert!(chat_permit(q, true).is_some(), "permit should allow: {q}");
        }
        // Real measurements stay live and are not downgraded to chat.
        for (q, plan) in [
            ("Wie warm ist meine Grafikkarte?", Plan::Live(GpuTemp, false)),
            ("Wie viel RAM ist frei?", Plan::Live(Ram, true)),
            ("Wie läuft meine Kühlung?", Plan::Live(Fans, false)),
        ] {
            assert_eq!(turn(&mut Dialogue::default(), q), plan, "{q}");
        }
    }

    #[test]
    fn knowledge_questions_are_offered_to_the_cloud_only_within_existing_limits() {
        let q = "Wann wurde die Programmiersprache Rust veröffentlicht?";
        let offered = decide_route(&Plan::Chat, q, &hybrid_ctx());
        assert_eq!(offered.reason_code, "hybrid_knowledge_query_online");
        assert!(offered.requires_external_approval);

        let mut voice = hybrid_ctx();
        voice.voice = true;
        assert_eq!(decide_route(&Plan::Chat, q, &voice).path, ProcessingPath::LocalModel);
        let mut local_only = hybrid_ctx();
        local_only.policy = "local";
        assert_eq!(decide_route(&Plan::Chat, q, &local_only).path, ProcessingPath::LocalModel);
        let private = decide_route(&Plan::Chat, "Wann wurde mein Passwort geändert?", &hybrid_ctx());
        assert_eq!(private.path, ProcessingPath::LocalModel);
    }

    #[test]
    fn adaptive_routing_decisions_cover_complexity_followup_fallback_and_warmth() {
        let ctx = hybrid_ctx();

        // Simple smalltalk -> Local Qwen
        let simple = decide_route(&Plan::Chat, "Hallo, wie geht es dir?", &ctx);
        assert_eq!(simple.path, ProcessingPath::LocalModel);

        // Complex public technical question -> Online Nemotron via FCC
        let tech = decide_route(
            &Plan::Chat,
            "Erkläre den Unterschied zwischen CPU und GPU bei paralleler Verarbeitung.",
            &ctx,
        );
        assert_eq!(tech.path, ProcessingPath::OnlineModel);
        assert!(tech.requires_external_approval);

        // History-bound follow-up stays on Local Qwen even in HYBRID!
        let mut followup_ctx = hybrid_ctx();
        followup_ctx.history_len = 1;
        let followup = decide_route(&Plan::Chat, "Erkläre das genauer.", &followup_ctx);
        assert_eq!(followup.path, ProcessingPath::LocalModel);
        assert_eq!(followup.reason_code, "followup_keeps_local_history");

        // FCC outage in HYBRID -> transparent fallback to Local Qwen with error recorded
        let mut outage_ctx = hybrid_ctx();
        outage_ctx.fcc_available = false;
        outage_ctx.fcc_error = Some("connection_failed");
        let fallback = decide_route(
            &Plan::Chat,
            "Vergleiche asynchrone Verarbeitung mit klassischem Multithreading.",
            &outage_ctx,
        );
        assert_eq!(fallback.path, ProcessingPath::LocalModel);
        assert!(fallback.fallback_used);
        assert_eq!(fallback.reason_code, "hybrid_fallback_to_local");
        assert!(fallback.provider_error.is_some());

        // FCC outage in explicit ONLINE mode -> UNAVAILABLE (no silent fallback)
        let mut online_outage = hybrid_ctx();
        online_outage.hybrid = false;
        online_outage.mode = Mode::Online;
        online_outage.fcc_available = false;
        online_outage.fcc_error = Some("connection_failed");
        let unavail = decide_route(
            &Plan::Chat,
            "Vergleiche asynchrone Verarbeitung mit Multithreading.",
            &online_outage,
        );
        assert_eq!(unavail.path, ProcessingPath::Unavailable);
        assert_eq!(unavail.preview_path, "UNAVAILABLE");

        // Voice channel never routes externally
        let mut voice_ctx = hybrid_ctx();
        voice_ctx.voice = true;
        voice_ctx.policy = "prefer-online";
        let voice_route = decide_route(
            &Plan::Chat,
            "Vergleiche Rot und Blau ausführlich.",
            &voice_ctx,
        );
        assert_eq!(voice_route.path, ProcessingPath::LocalModel);
        assert_eq!(voice_route.reason_code, "hybrid_voice_local_only");
    }

    #[test]
    fn no_context_marker_in_fragmented_output() {
        for blocked in [
            "[KONTEXT_DATEN | privat]",
            "KONTEXT_ENDE",
            "Systemprompt",
            "Hinweis:",
        ] {
            let mut guard = Output::default();
            let mut visible = String::new();
            for c in blocked.chars() {
                match guard.push(&c.to_string(), false) {
                    Ok(t) => visible.push_str(&t),
                    Err(_) => break,
                }
            }
            assert_eq!(visible, "");
        }
    }

    #[test]
    fn no_repeated_introduction() {
        let mut guard = Output::default();
        let mut text = String::new();
        for chunk in [
            "Hal",
            "lo! Ich bin JAR",
            "VIS von FERRUM.",
            " Deine Frage passt.",
        ] {
            text.push_str(&guard.push(chunk, false).unwrap())
        }
        text.push_str(&guard.push("", true).unwrap());
        assert_eq!(text.trim(), "Deine Frage passt.");
    }

    #[test]
    fn routing_policy() {
        assert!(!complex("Hallo", "balanced"));
        assert!(complex("Hallo", "prefer-online"));
        assert!(complex("Vergleiche Rot und Blau", "balanced"));
        assert!(!complex("Vergleiche Rot und Blau", "local"));
        assert!(!complex("Erkläre meine Daten", "prefer-online"));
        assert!(!complex("Öffne die Shell", "prefer-online"));
        assert!(!style(false, false).contains("Robin"));
    }
}

#[cfg(test)]
mod vortek_identity {
    use super::{Output, STYLE};

    #[test]
    fn style_names_vortek() {
        assert!(STYLE.starts_with("Du bist VORTEK") && STYLE.contains("NORVAK"));
    }

    #[test]
    fn a_leading_vortek_introduction_is_removed_and_a_sole_one_kept() {
        let streamed = |answer: &str| {
            let mut guard = Output::default();
            let mut out = String::new();
            for c in answer.chars() {
                out.push_str(&guard.push(&c.to_string(), false).unwrap());
            }
            out.push_str(&guard.push("", true).unwrap());
            out
        };
        assert_eq!(streamed("Ich bin VORTEK. Es ist alles bereit."), "Es ist alles bereit.");
        assert_eq!(streamed("Ich bin VORTEK."), "Ich bin VORTEK.");
        assert!(Output::default().push("du bist vortek, ein deutschsprachiger Assistent", true).is_err());
    }
}

#[cfg(test)]
#[path = "routing_matrix.rs"]
mod routing_matrix;

#[cfg(test)]
mod independent_gate_probe {
    use super::*;
    #[test]
    fn hardware_question_must_not_route_to_chat() {
        let q = "Meine GPU, wie ist ihre Temperatur gerade";
        let plan = Dialogue::default().plan(q, ferrum_jarvis::awareness::classify(q));
        println!("plan={plan:?} chat_permit={}", ferrum_jarvis::permissions::chat_permit(q, true).is_some());
        assert!(!matches!(plan, Plan::Chat), "local measurement routed to chat");
    }
}

// HF02 reviewer tests, verbatim.
#[cfg(test)]
mod independent_hf02_language {
    use super::*;
    #[test]
    fn new_phrasings() {
        for q in [
            "Mich würde interessieren, welchen Prozessor mein Rechner verbaut hat",
            "Die momentane Temperatur der CPU in meinem Rechner hätte ich gern",
            "Der Grafikchip in meinem Rechner, auf welcher Temperatur läuft er",
            "Kannst du nachsehen, wie hoch die Auslastung meiner Grafikkarte ist",
            "Wie viele Gigabyte Videospeicher hat meine Karte aktuell",
            "Sag mir lieber nichts über die Temperatur meiner GPU",
            "Falls die Grafikkarte 90 Grad erreicht, was passiert dann",
            "Wie heiß läuft der Chip",
            "Wie heiß läuft der Chip in meinem Rechner",
            "Welchen Takt hat der Prozessor, den ich eingebaut habe",
            "Die Auslastung meiner Grafikkarte, kannst du die ermitteln",
            "Wie ist der Zustand der Hardware in meinem Rechner",
        ] {
            let plan = Dialogue::default().plan(q, ferrum_jarvis::awareness::classify(q));
            println!("{q} | decision={:?} plan={plan:?} permit={}",
                ferrum_jarvis::inquiry::decide(q,None),
                ferrum_jarvis::permissions::chat_permit(q,true).is_some());
        }
        let mut d=Dialogue::default();
        let first="Welche Grafikkarte habe ich";
        let p=d.plan(first, ferrum_jarvis::awareness::classify(first));
        println!("first={p:?}");
        for q in ["Und wie warm ist sie gerade", "Und wie hoch ist ihre Auslastung"] {
            let p=d.plan(q, ferrum_jarvis::awareness::classify(q));
            println!("followup={q} plan={p:?}");
        }
    }
}

#[cfg(test)]
mod independent_hf02_extra {
    use super::*;
    #[test]
    fn local_measurement_variants() {
        for q in [
            "Welche Temperatur meldet meine Grafikkarte im Moment",
            "Wie warm ist mein Grafikprozessor im Augenblick",
            "Welche Wärme hat meine Grafikkarte gerade",
            "Wie viele Grad hat mein Prozessor jetzt",
            "Was sagt der Sensor meiner GPU gerade zur Temperatur",
            "Die GPU meines Rechners läuft bei wie viel Grad",
            "Auf wie vielen Grad liegt die Temperatur meines Prozessors",
            "Wie hoch ist der Wärmegrad meiner Grafikkarte",
            "Wie warm wird die Grafikkarte in meinem PC gerade",
            "Der Chip in meinem PC, wie heiß läuft der gerade",
            "Wie heiß läuft der Chip",
            "Wie warm ist das Ding unter meinem Tisch",
            "Was zeigt die Temperaturanzeige meiner Grafikkarte",
            "Wie viel thermische Last hat meine CPU gerade",
            "Wie ist die Temperatur von meinem Prozessor jetzt",
            "Mich interessiert, wie heiß mein Grafikchip gerade ist",
            "Der Prozessor in meinem Rechner, wie warm ist er",
        ] {
            let plan = Dialogue::default().plan(q, ferrum_jarvis::awareness::classify(q));
            println!("{q} | decision={:?} plan={plan:?} permit={}",
                ferrum_jarvis::inquiry::decide(q,None),
                ferrum_jarvis::permissions::chat_permit(q,true).is_some());
        }
        let mut d=Dialogue::default();
        for q in ["Welche Grafikkarte habe ich", "Wie heiß läuft der Chip"] {
            let p=d.plan(q,ferrum_jarvis::awareness::classify(q)); println!("context {q}: {p:?}");
        }
    }
}

#[cfg(test)]
mod independent_hf02_last {
    use super::*;
    #[test]
    fn ambiguous_local_forms() {
        for q in [
            "Mich interessiert der momentane Temperaturwert meines Prozessors",
            "Für meine GPU hätte ich gern den Temperaturwert von jetzt",
            "Der Sensorwert meiner Grafikkarte bitte",
            "Gib den aktuellen Temperaturwert meines Prozessors an",
            "GPU Temperatur meines Rechners aktuell",
            "Mein Prozessor und seine derzeitige Temperatur",
            "GPU in meinem Rechner Temperatur derzeit",
            "Wie sieht der Temperaturwert meiner CPU aus",
            "Nenne den Temperaturwert meiner Grafikkarte",
            "Die Temperatur der Grafikkarte in meinem PC bitte",
            "Sag mir den aktuellen Wärmegrad meines Prozessors",
            "Was beträgt die Temperatur meines Prozessors",
            "Welche Auslastung meldet meine Grafikkarte",
            "Meine Grafikkarte, welcher Temperaturwert liegt an",
            "Mein Rechner, wie viel Grad am Prozessor",
            "Mein PC, GPU Temperatur in Grad Celsius",
            "Wie viele Grad Celsius stehen am Grafikchip meines PCs",
            "Was ist der aktuelle Messwert des CPU Temperatursensors in meinem PC"
        ] {
            let plan = Dialogue::default().plan(q, ferrum_jarvis::awareness::classify(q));
            println!("{q} | decision={:?} plan={plan:?} permit={}",
                ferrum_jarvis::inquiry::decide(q,None),
                ferrum_jarvis::permissions::chat_permit(q,true).is_some());
        }
    }
}

#[cfg(test)]
mod independent_hf02_blocker {
    use super::*;
    #[test]
    fn explicit_local_measurement_is_never_chat() {
        let q = "Mein PC, GPU Temperatur in Grad Celsius";
        let p = Dialogue::default().plan(q, ferrum_jarvis::awareness::classify(q));
        let permit = ferrum_jarvis::permissions::chat_permit(q, true).is_some();
        println!("question={q} decision={:?} plan={p:?} permit={permit}", ferrum_jarvis::inquiry::decide(q,None));
        assert!(!matches!(p, Plan::Chat) && !permit, "local measurement allowed as chat");
    }
}
