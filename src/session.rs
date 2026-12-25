use super::local::{self, Local, Options};
use ferrum_jarvis::{
    context::Scenario,
    conversation::{normalize, parse, Intent},
    core::Assistant,
    foundation::{
        estimate_output_tokens, CancelToken, ExternalChatProvider, FinishReason, ProviderError,
        StreamDiagnostic, StreamEvent, TokenUsage, UsageSource,
    },
    grounding::{GroundedContext, GroundingEngine, GROUNDING_RULES},
    online::{
        reasoning_control, ConnectionReport, OnlinePaths, OnlineProvider, OutputGuard,
        ReasoningControl,
    },
    permissions::{chat_permit, ChatPermit},
    privacy::{DataClass, PrivacyFilter, ReleasePolicy},
    providers::Mock,
};
use std::{
    collections::BTreeSet,
    io::{self, BufRead, Read, Write},
    sync::{
        atomic::Ordering,
        mpsc::{sync_channel, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

pub enum Event {
    Input(String),
    End,
    Started(u64, io::Result<Local>),
    Written(u64, io::Result<std::process::ChildStdin>),
    Data(u64, String),
    Online(u64, OnlineEvent),
}
pub enum OnlineEvent {
    Started,
    Text(String),
    Usage(TokenUsage),
    Finished(FinishReason),
    Failed(ProviderError, Option<StreamDiagnostic>),
}
struct OnlineTurn {
    deadline: Instant,
    question: String,
    answer: String,
    printed: bool,
    cancel: CancelToken,
    usage: Option<TokenUsage>,
    reserved_output_tokens: u16,
    output_guard: OutputGuard,
}
const LOCAL_MODEL_HINT: &str = "Qwen3.5-4B (lokal)";
fn personality_system_prompt(style: &str, model_name: &str) -> String {
    format!("{style} {GROUNDING_RULES} Modellangabe nur auf Nachfrage: {model_name}.")
}
fn online_system_prompt(style: &str, provider: &str, model: &str) -> String {
    let model_name = if reasoning_control(provider, model) == ReasoningControl::DisableThinking {
        "Nemotron"
    } else {
        model
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(model)
    };
    personality_system_prompt(style, model_name)
}
fn reasoning_frames_label(frames: u32) -> String {
    if frames == 1 {
        "1 Reasoning-Frame".to_owned()
    } else {
        format!("{frames} Reasoning-Frames")
    }
}
fn format_online_usage(usage: &TokenUsage, reserved_output_tokens: u16) -> String {
    match usage.source {
        UsageSource::Reported => {
            let mut line = format!(
                "[ONLINE-Tokens] Anbieterangabe: {} Ausgabe-Tokens",
                usage.completion_tokens
            );
            if let Some(reasoning) = usage.reasoning_tokens {
                line.push_str(&format!(" (davon {reasoning} Reasoning)"));
            }
            if let Some(prompt) = usage.prompt_tokens {
                line.push_str(&format!(", {prompt} Eingabe-Tokens"));
            }
            if let Some(total) = usage.total_tokens {
                line.push_str(&format!(", {total} gesamt"));
            }
            line.push('.');
            if usage.reasoning_frames > 0 {
                line.push_str(&format!(
                    " {} verworfen (nicht angezeigt).",
                    reasoning_frames_label(usage.reasoning_frames)
                ));
            }
            line
        }
        UsageSource::Estimated => {
            let mut line = format!(
                "[ONLINE-Tokens] Schätzung (keine Anbieterangabe): ca. {} Ausgabe-Tokens aus Zeichenlänge; Budget-Reservierung: {} Ausgabe-Tokens.",
                usage.completion_tokens, reserved_output_tokens
            );
            if usage.reasoning_frames > 0 {
                line.push_str(&format!(
                    " {} verworfen (nicht angezeigt).",
                    reasoning_frames_label(usage.reasoning_frames)
                ));
            }
            line
        }
    }
}
fn online_usage_line(turn: &OnlineTurn) -> String {
    match turn.usage {
        Some(usage) => format_online_usage(&usage, turn.reserved_output_tokens),
        None => {
            let estimate = estimate_output_tokens(turn.answer.chars().count());
            format!(
                "[ONLINE-Tokens] Schätzung (keine Anbieterangabe): ca. {estimate} Ausgabe-Tokens aus Zeichenlänge; Budget-Reservierung: {} Ausgabe-Tokens.",
                turn.reserved_output_tokens
            )
        }
    }
}
fn online_reasoning_seen(turn: &OnlineTurn) -> bool {
    turn.usage
        .is_some_and(|usage| usage.reasoning_frames > 0 || usage.reasoning_tokens.unwrap_or(0) > 0)
}
fn ensure_online_provider(
    slot: &mut Option<OnlineProvider>,
) -> Result<OnlineProvider, ProviderError> {
    if slot.is_none() {
        let paths = OnlinePaths::default_paths()?;
        *slot = Some(OnlineProvider::load(paths)?);
    }
    Ok(slot.as_ref().unwrap().clone())
}
fn release_text(release: &BTreeSet<DataClass>) -> String {
    if release.is_empty() {
        "Standard (nur öffentlich-technisch)".into()
    } else {
        let mut labels: Vec<String> = release
            .iter()
            .map(|class| class.label().to_owned())
            .collect();
        labels.sort();
        labels.join(", ")
    }
}
struct Turn {
    start: Instant,
    question: String,
    context: GroundedContext,
    permit: Option<ChatPermit>,
    answer: String,
    partial: Vec<u8>,
    tokens: u32,
    first: f64,
    last: f64,
}
impl Turn {
    fn prompt(&self, history: &[(String, String)], system: &str) -> String {
        let mut p = format!("<|im_start|>system\n{system}<|im_end|>\n");
        for (q, a) in history {
            p.push_str(&format!(
                "<|im_start|>user\n{q}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n{a}<|im_end|>\n"
            ))
        }
        p + &format!(
            "<|im_start|>user\n{}{}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n",
            self.context.render(),
            self.question
        )
    }
    fn token(&mut self, hex: &str) -> Option<()> {
        if !hex.is_ascii() || !hex.len().is_multiple_of(2) {
            return None;
        }
        for i in (0..hex.len()).step_by(2) {
            self.partial
                .push(u8::from_str_radix(&hex[i..i + 2], 16).ok()?)
        }
        self.tokens += 1;
        self.last = self.start.elapsed().as_secs_f64();
        if self.tokens == 1 {
            self.first = self.last
        }
        let valid = match std::str::from_utf8(&self.partial) {
            Ok(s) => s.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            _ => return None,
        };
        let piece = std::str::from_utf8(&self.partial[..valid]).ok()?;
        if piece.chars().any(|c| {
            (c.is_control() && c != '\n')
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'<'|'>')
        }) || self.answer.len() + valid > 8192
        {
            return None;
        }
        self.answer.push_str(piece);
        print!("{piece}");
        io::stdout().flush().ok()?;
        self.partial.drain(..valid);
        Some(())
    }
}
fn read_lines(tx: std::sync::mpsc::SyncSender<Event>) {
    let mut input = io::stdin().lock();
    loop {
        let mut b = Vec::new();
        match input.by_ref().take(515).read_until(b'\n', &mut b) {
            Ok(0) | Err(_) => break,
            _ => {}
        }
        if b.len() == 515 && !b.ends_with(b"\n") {
            let _ = input.skip_until(b'\n');
            b = vec![0]
        }
        if b.ends_with(b"\n") {
            b.pop();
            if b.ends_with(b"\r") {
                b.pop();
            }
        }
        if b.iter().all(|c| matches!(c, b' ' | b'\t')) {
            continue;
        }
        if tx
            .send(Event::Input(
                String::from_utf8(b).unwrap_or_else(|_| "\0".to_string()),
            ))
            .is_err()
        {
            return;
        }
    }
    let _ = tx.send(Event::End);
}
fn follow(s: &str, last: Intent) -> &str {
    use Intent::*;
    let lower = s.to_lowercase();
    let next = lower.trim_end_matches(['?', '.', '!']).trim();
    match (last, next) {
        (GpuOverview, "wie warm ist sie" | "und die temperatur" | "wie heiß ist sie") => {
            "gpu-temperatur"
        }
        (GpuOverview, "und der vram" | "und der grafikspeicher") => "vram",
        (Gpu, "und die cpu" | "und der prozessor") => "cpu",
        (Cpu, "und die gpu" | "und die grafikkarte") => "gpu",
        (Ram, "und der vram" | "und der grafikspeicher") => "vram",
        (Vram, "und der ram" | "und der arbeitsspeicher") => "ram",
        (GpuTemp, "und cpu" | "und mein prozessor" | "und wie warm ist die cpu") => {
            "cpu-temperatur"
        }
        (CpuTemp, "und gpu" | "und meine grafikkarte" | "ich meinte die grafikkarte") => {
            "gpu-temperatur"
        }
        (GpuTemp, "und die cpu" | "und der prozessor" | "ich meinte den prozessor") => {
            "cpu-temperatur"
        }
        (CpuTemp, "und die gpu" | "und die grafikkarte") => "gpu-temperatur",
        (GpuTemp, "und wie alt ist der wert" | "wie aktuell ist das") => "gpu-temperatur",
        (CpuTemp, "und wie alt ist der wert" | "wie aktuell ist das") => "cpu-temperatur",
        _ => s,
    }
}
pub fn run(s: Scenario) -> io::Result<()> {
    let opts = Options::read().map_err(io::Error::other)?;
    let metrics = std::env::var_os("JARVIS_METRICS").is_some();
    let user_style = std::env::current_exe()?.with_file_name("personality.txt");
    let text = match std::fs::File::open(user_style) {
        Ok(f) => {
            let mut buf = String::new();
            f.take(513).read_to_string(&mut buf)?;
            buf
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            include_str!("../config/personality.txt").into()
        }
        Err(e) => return Err(e),
    };
    let style = text.trim();
    if style.len() > 512
        || style.is_empty()
        || style.contains(['<', '>'])
        || style.chars().any(char::is_control)
    {
        return Err(io::Error::other("Ungültige Persönlichkeit"));
    }
    let local_system = personality_system_prompt(style, LOCAL_MODEL_HINT);
    let bot = Assistant::new(Mock, s);
    let mut memory = crate::personal::Personal::open();
    let mut ground = GroundingEngine::new();
    let mut last_context: Option<GroundedContext> = None;
    let mut mode = "ECO";
    let mut history: Vec<(String, String)> = vec![];
    let mut last = Intent::Unknown;
    let mut worker: Option<Local> = None;
    let mut turn: Option<Turn> = None;
    let mut online_turn: Option<OnlineTurn> = None;
    let mut loading: Option<std::sync::Arc<std::sync::atomic::AtomicBool>> = None;
    let mut pending: Option<String> = None;
    let mut online_provider: Option<OnlineProvider> = None;
    let mut online_connection: Option<Result<ConnectionReport, ProviderError>> = None;
    let mut online_release: BTreeSet<DataClass> = BTreeSet::new();
    let mut online_without_context = false;
    let mut last_target = "LOCAL";
    let mut last_online_approved = false;
    let mut id = 0;
    let mut idle = Instant::now();
    let (tx, rx) = sync_channel(32);
    let input = tx.clone();
    thread::spawn(move || read_lines(input));
    println!("JARVIS · FERRUM LABS | ECO | Testdaten {s:?}, keine Live-Werte | /local /online /online-status /online-check /online-freigabe /online-ohne-kontext /eco /gaming /offline /stopp /neu /gedächtnis /kontext /ende");
    loop {
        io::stdout().flush()?;
        let deadline = turn
            .as_ref()
            .map(|t| t.start + Duration::from_secs(opts.timeout.into()))
            .or_else(|| online_turn.as_ref().map(|t| t.deadline))
            .or_else(|| {
                worker
                    .as_ref()
                    .map(|_| idle + Duration::from_secs(opts.keep.into()))
            });
        // A queued line passes through the same parser and broker as a fresh line.
        let ready = turn.is_none() && online_turn.is_none() && loading.is_none();
        let event = if let Some(input) = ready.then(|| pending.take()).flatten() {
            Ok(Event::Input(input))
        } else if let Some(at) = deadline {
            if at <= Instant::now() {
                Err(RecvTimeoutError::Timeout)
            } else {
                rx.recv_timeout(at.saturating_duration_since(Instant::now()))
            }
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let mut reason = "Workerfehler";
        match event {
            Err(RecvTimeoutError::Disconnected) | Ok(Event::End) => break,
            Err(RecvTimeoutError::Timeout) => {
                reason = if turn.is_some() || online_turn.is_some() {
                    "Zeitlimit"
                } else {
                    "Ruhefrist"
                }
            }
            Ok(Event::Input(raw)) => {
                let Some(line) = normalize(&raw) else {
                    memory.reset();
                    println!("[Gesperrt] Ungültige Eingabe.");
                    continue;
                };
                let lower_line = line.to_lowercase();
                if lower_line == "/online" && mode == "GAMING" {
                    println!("[GAMING] Online bleibt gesperrt. Erst GAMING beenden (/eco oder /local), dann /online.");
                    continue;
                }
                if lower_line == "/online" && mode == "ONLINE" {
                    println!("[ONLINE] Schon aktiv. Mit /neu beginnst du ein neues Gespräch.");
                    continue;
                }
                if matches!(
                    lower_line.as_str(),
                    "/local"
                        | "/online"
                        | "/eco"
                        | "/offline"
                        | "/gaming"
                        | "/neu"
                        | "/stopp"
                        | "/clear"
                ) {
                    memory.reset();
                    ground.reset();
                    last_context = None;
                    last_online_approved = false;
                }
                match lower_line.as_str() {
                    "/ende" => break,
                    "/kontext" => {
                        match &last_context {
                            Some(context) => println!(
                                "{}",
                                context.preview_for(
                                    last_target,
                                    last_target == "ONLINE" && last_online_approved
                                )
                            ),
                            None => {
                                println!("[Kontext] Noch keine Modellanfrage in dieser Sitzung.")
                            }
                        }
                        continue;
                    }
                    "/online-status" => {
                        let active = if mode == "ONLINE" { "aktiv" } else { "inaktiv" };
                        match ensure_online_provider(&mut online_provider) {
                            Ok(provider) => {
                                let cfg = provider.fcc_config();
                                let reasoning =
                                    reasoning_control(&cfg.model_provider, &cfg.model).label();
                                let (requests, output, reported_requests, reported_output) =
                                    provider.budget_breakdown();
                                let estimated_requests = requests.saturating_sub(reported_requests);
                                let estimated_output = output.saturating_sub(reported_output);
                                let usage_detail = if requests == 0 {
                                    "noch keine Nutzung".to_owned()
                                } else if estimated_requests == 0 {
                                    format!(
                                        "tatsächlich laut Anbieter: {reported_output} Ausgabetokens"
                                    )
                                } else if reported_requests == 0 {
                                    format!(
                                        "geschätzt/Reservierung: {estimated_output} Ausgabetokens (keine Anbieterangabe)"
                                    )
                                } else {
                                    format!(
                                        "{reported_output} tatsächlich laut Anbieter, {estimated_output} geschätzt/Reservierung"
                                    )
                                };
                                println!(
                                    "[ONLINE-Status] Modus: {active} · Anbieter: FCC (Loopback 127.0.0.1:{}) · Fester Provider: {} · Modell: {} · Reasoning: {reasoning}",
                                    cfg.port, cfg.model_provider, cfg.model
                                );
                                println!(
                                    "[ONLINE-Status] Budget: {requests}/{} Anfragen, {output}/{} Ausgabetokens ({usage_detail}) · Keine Fallbacks, keine Retries",
                                    cfg.max_requests_per_session, cfg.max_output_tokens_per_session
                                );
                                println!(
                                    "[ONLINE-Status] Kontextfreigabe: {} · Kontextauswahl: {}",
                                    release_text(&online_release),
                                    if online_without_context {
                                        "aus (/online-ohne-kontext)"
                                    } else {
                                        "mit Gedächtnisauswahl"
                                    }
                                );
                                let connection = match &online_connection {
                                    None => "nicht geprüft (/online-check)".to_owned(),
                                    Some(Ok(report)) => {
                                        format!("ok · {} · {}", report.provider, report.model)
                                    }
                                    Some(Err(e)) => {
                                        format!("Fehler: {} ({})", e.message(), e.code())
                                    }
                                };
                                println!(
                                    "[ONLINE-Status] Verbindung: {connection} · Token: nur DPAPI-Referenz (nie ausgegeben)"
                                );
                            }
                            Err(e) => {
                                println!(
                                    "[ONLINE-Status] Modus: {active} · Konfiguration nicht bereit: {} ({})",
                                    e.message(), e.code()
                                );
                                println!(
                                    "[ONLINE-Status] Token: nur DPAPI-Referenz (nie ausgegeben) · Kontextfreigabe: {}",
                                    release_text(&online_release)
                                );
                            }
                        }
                        continue;
                    }
                    "/online-check" => {
                        if mode != "ONLINE" {
                            println!("[ONLINE-Check] Zuerst /online aktivieren. Keine Verbindung aufgebaut.");
                            continue;
                        }
                        if turn.is_some() || online_turn.is_some() || loading.is_some() {
                            println!("[ONLINE-Check] Bitte erst /stopp. Keine parallele Prüfung.");
                            continue;
                        }
                        let result = ensure_online_provider(&mut online_provider)
                            .and_then(|provider| provider.check_connection());
                        match &result {
                            Ok(report) => println!(
                                "[ONLINE-Check] Verbindung ok · Anbieter {} · Modell {} · Authentifizierung bestätigt · keine Generierung, keine Kosten.",
                                report.provider, report.model
                            ),
                                                        Err(e) => println!(
                                "[ONLINE-Check] Fehlgeschlagen: {} ({}) — keine Generierung, keine Kosten.",
                                e.message(),
                                e.code()
                            ),
                        }
                        online_connection = Some(result);
                        continue;
                    }
                    s if s == "/online-freigabe" || s.starts_with("/online-freigabe ") => {
                        let args = line.split_once(' ').map(|(_, a)| a.trim()).unwrap_or("");
                        if args.is_empty() {
                            println!(
                                "[ONLINE-Freigabe] Aktiv: {} · Nutzung: /online-freigabe projekt,persönlich | /online-freigabe aus",
                                release_text(&online_release)
                            );
                            continue;
                        }
                        if online_turn.is_some() || turn.is_some() {
                            println!("[ONLINE-Freigabe] Bitte erst /stopp. Keine Änderung während einer laufenden Anfrage.");
                            continue;
                        }
                        let lower = args.to_lowercase();
                        if matches!(
                            lower.as_str(),
                            "aus" | "keine" | "reset" | "zuruecksetzen" | "zurücksetzen"
                        ) {
                            online_release.clear();
                            let cleared = !history.is_empty();
                            history.clear();
                            last = Intent::Unknown;
                            last_context = None;
                            last_online_approved = false;
                            println!("[ONLINE-Freigabe] Zurückgesetzt: Standard (nur öffentlich-technisch). Vertraulich/Geheimnis bleiben gesperrt.{}", if cleared { " Gesprächsverlauf geleert, damit frühere Freigaben nicht fortwirken." } else { "" });
                            continue;
                        }
                        let mut requested = BTreeSet::new();
                        let mut invalid = false;
                        for part in lower
                            .split(|c: char| c == ',' || c.is_whitespace())
                            .filter(|p| !p.is_empty())
                        {
                            match part {
                                "projekt" => {
                                    requested.insert(DataClass::Project);
                                }
                                "persoenlich" | "persönlich" => {
                                    requested.insert(DataClass::Personal);
                                }
                                "oeffentlich" | "öffentlich" | "public" => {
                                    requested.insert(DataClass::PublicTechnical);
                                }
                                "vertraulich" | "confidential" | "geheim" | "geheimnis"
                                | "secret" => {
                                    println!("[ONLINE-Freigabe] Abgelehnt: Vertrauliches und Geheimnisse werden nie extern übertragen.");
                                    invalid = true;
                                    break;
                                }
                                _ => {
                                    println!("[ONLINE-Freigabe] Unbekannte Klasse. Nutzung: /online-freigabe projekt,persönlich | /online-freigabe aus");
                                    invalid = true;
                                    break;
                                }
                            }
                        }
                        if invalid || requested.is_empty() {
                            continue;
                        }
                        if !requested.contains(&DataClass::PublicTechnical) {
                            requested.insert(DataClass::PublicTechnical);
                        }
                        let changed = requested != online_release;
                        online_release = requested;
                        let mut cleared = false;
                        if changed {
                            cleared = !history.is_empty();
                            history.clear();
                            last = Intent::Unknown;
                            last_context = None;
                            last_online_approved = false;
                        }
                        println!(
                            "[ONLINE-Freigabe] Aktiv für diese Sitzung: {}. Jede Anfrage wird vor dem Senden digestgebunden geprüft; vertraulich/Geheimnis bleiben immer gesperrt.{}",
                            release_text(&online_release),
                            if cleared { " Gesprächsverlauf geleert, damit frühere Freigaben nicht fortwirken." } else { "" }
                        );
                        continue;
                    }
                    s if s == "/online-ohne-kontext" || s.starts_with("/online-ohne-kontext ") => {
                        let args = line
                            .split_once(' ')
                            .map(|(_, a)| a.trim().to_lowercase())
                            .unwrap_or_default();
                        match args.as_str() {
                            "" | "an" | "ein" => online_without_context = true,
                            "aus" | "off" | "nein" => online_without_context = false,
                            _ => {
                                println!("[ONLINE] Nutzung: /online-ohne-kontext [an|aus]");
                                continue;
                            }
                        }
                        println!(
                            "[ONLINE] Kontextauswahl für künftige Online-Anfragen: {}. Fragen und Verlauf werden weiterhin datenschutzgeprüft.",
                            if online_without_context { "aus" } else { "mit Gedächtnisauswahl" }
                        );
                        continue;
                    }
                    "/local" if mode == "LOCAL" => {
                        println!("[LOCAL] Schon aktiv. Mit /neu beginnst du ein neues Gespräch.");
                        continue;
                    }
                    "/clear" if metrics && turn.is_none() && online_turn.is_none() => {
                        history.clear();
                        last = Intent::Unknown;
                        println!("[Kontext leer]");
                        continue;
                    }
                    "/local" | "/online" | "/eco" | "/gaming" | "/offline" | "/stopp" | "/neu" => {
                        let cmd = lower_line.clone();
                        if cmd != "/stopp" {
                            history.clear();
                            last = Intent::Unknown
                        }
                        mode = match cmd.as_str() {
                            "/eco" => "ECO",
                            "/gaming" => "GAMING",
                            "/local" => "LOCAL",
                            "/online" => "ONLINE",
                            "/offline" => "OFFLINE",
                            _ => mode,
                        };
                        reason = "Wechsel/Abbruch";
                    }
                    _ => {
                        if loading.is_some() && turn.is_none() && online_turn.is_none() {
                            println!("[Startabbruch läuft] Bitte kurz warten.");
                            continue;
                        }
                        if turn.is_some() || online_turn.is_some() {
                            if line.starts_with('/') {
                                println!("\n[Unbekannter Befehl]");
                            } else if pending.is_some() {
                                println!("\n[Eine Frage wartet bereits. /stopp verwirft beide.]");
                            } else {
                                pending = Some(line);
                                println!("\n[Anschließend dran]");
                            }
                            continue;
                        }
                        if let Some(reply) = memory.handle(&line) {
                            last = Intent::Unknown;
                            if memory.changed {
                                id += 1;
                                drop(worker.take());
                                history.clear();
                                pending = None;
                                ground.reset();
                                last_context = None;
                                last_online_approved = false;
                            }
                            println!("[Lokal] {reply}");
                            continue;
                        }
                        let q = follow(&line, last);
                        last = parse(q);
                        if last != Intent::Unknown
                            && !(last == Intent::Hello && (mode == "LOCAL" || mode == "ONLINE"))
                        {
                            println!("[Testdaten · {mode}] {}", bot.ask(q).text);
                            continue;
                        }
                        if let Some(profile) = ferrum_jarvis::permissions::profile_answer(q) {
                            println!("[JARVIS · Profil] {profile}");
                            continue;
                        }
                        let Some(permit) = chat_permit(q, mode == "LOCAL" || mode == "ONLINE")
                        else {
                            if mode == "LOCAL" {
                                println!("[Gesperrt · LOCAL] Ich kann hier nur Testdaten anzeigen und keine Systemaktionen ausführen. Mit „Hilfe“ siehst du die verfügbaren Themen.");
                            } else if mode == "ONLINE" {
                                println!("[Gesperrt · ONLINE] Keine Systemaktionen oder Live-Daten. Hardware- und Live-Fragen bleiben lokal; freie Unterhaltung nur über /online.");
                            } else {
                                println!("[Gesperrt · {mode}] Keine Systemaktionen oder Live-Daten. Für freie Unterhaltung /local.");
                            }
                            continue;
                        };
                        let (facts, at) = memory.grounding_snapshot();
                        let context = if mode == "ONLINE" && online_without_context {
                            GroundedContext::default()
                        } else {
                            ground.ground(q, &facts, at)
                        };
                        if metrics {
                            println!(
                                "[CONTEXT bytes={} tokens={} entries={}]",
                                context.bytes,
                                context.estimated_tokens,
                                context.entries.len()
                            );
                        }
                        last_context = Some(context.clone());
                        last_target = if mode == "ONLINE" { "ONLINE" } else { "LOCAL" };
                        last_online_approved = false;
                        if mode == "ONLINE" {
                            let provider = match ensure_online_provider(&mut online_provider) {
                                Ok(provider) => provider,
                                Err(e) => {
                                    println!(
                                        "[ONLINE nicht bereit] {} ({}) — kein automatischer Wechsel zu ECO/LOCAL.",
                                        e.message(), e.code()
                                    );
                                    continue;
                                }
                            };
                            let fcc = provider.fcc_config().clone();
                            let system =
                                online_system_prompt(style, &fcc.model_provider, &fcc.model);
                            let mut request = ferrum_jarvis::foundation::ProviderRequest::new(
                                system,
                                q.to_owned(),
                                context.clone(),
                            );
                            request.history = history.clone();
                            request.policy = if online_release.is_empty() {
                                ReleasePolicy::default_strict()
                            } else {
                                let mut classes: Vec<DataClass> =
                                    online_release.iter().copied().collect();
                                if !classes.contains(&DataClass::PublicTechnical) {
                                    classes.push(DataClass::PublicTechnical);
                                }
                                ReleasePolicy::explicit(classes)
                            };
                            request.metadata = format!(
                                "Anbieter=ONLINE;Transport=FCC-Loopback;Modell={};Strom=an;Ausgabelimit={};Kontext={}",
                                fcc.model,
                                fcc.max_output_tokens,
                                if online_without_context { "aus" } else { "auswahl" }
                            );
                            if let Err(e) = request.validate() {
                                println!(
                                    "[ONLINE] Anfrage ungültig: {} ({})",
                                    e.message(),
                                    e.code()
                                );
                                continue;
                            }
                            let decision =
                                PrivacyFilter::review(&request.external_payload(), &request.policy);
                            if !decision.approved {
                                let blocked: Vec<String> = decision
                                    .items
                                    .iter()
                                    .filter(|item| !item.allowed)
                                    .map(|item| format!("{} ({})", item.label, item.reason))
                                    .collect();
                                println!(
                                    "[ONLINE · Datenschutz] Nicht gesendet. Blockiert: {}. Standard sendet nur öffentlich-technische Angaben; Freigabe: /online-freigabe projekt,persönlich oder /online-ohne-kontext. /kontext zeigt die Auswahl.",
                                    blocked.join(", ")
                                );
                                continue;
                            }
                            let approval = match request.authorize_external() {
                                Ok(approval) => approval,
                                Err(_) => {
                                    println!("[ONLINE · Datenschutz] Nicht gesendet (Freigabe verweigert).");
                                    continue;
                                }
                            };
                            last_online_approved = true;
                            let cancel = CancelToken::new();
                            let turn_deadline = Instant::now()
                                + Duration::from_millis(fcc.total_timeout_ms as u64 + 2000);
                            online_turn = Some(OnlineTurn {
                                deadline: turn_deadline,
                                question: q.to_owned(),
                                answer: String::new(),
                                printed: false,
                                cancel: cancel.clone(),
                                usage: None,
                                reserved_output_tokens: fcc.max_output_tokens,
                                output_guard: OutputGuard::default(),
                            });
                            println!("[ONLINE · {}] Anfrage läuft · /stopp", fcc.model);
                            let tx_online = tx.clone();
                            let turn_id = id;
                            let mut provider_thread = provider;
                            thread::spawn(move || {
                                let result =
                                    provider_thread.stream_external(request, approval, cancel);
                                match result {
                                    Ok(mut stream) => {
                                        let mut terminal = false;
                                        loop {
                                            match stream.next_event() {
                                                Some(StreamEvent::Started) => {
                                                    if tx_online
                                                        .send(Event::Online(
                                                            turn_id,
                                                            OnlineEvent::Started,
                                                        ))
                                                        .is_err()
                                                    {
                                                        break;
                                                    }
                                                }
                                                Some(StreamEvent::Text(text)) => {
                                                    if tx_online
                                                        .send(Event::Online(
                                                            turn_id,
                                                            OnlineEvent::Text(text),
                                                        ))
                                                        .is_err()
                                                    {
                                                        break;
                                                    }
                                                }
                                                Some(StreamEvent::Usage(usage)) => {
                                                    if tx_online
                                                        .send(Event::Online(
                                                            turn_id,
                                                            OnlineEvent::Usage(usage),
                                                        ))
                                                        .is_err()
                                                    {
                                                        break;
                                                    }
                                                }
                                                Some(StreamEvent::Finished(reason)) => {
                                                    let _ = tx_online.send(Event::Online(
                                                        turn_id,
                                                        OnlineEvent::Finished(reason),
                                                    ));
                                                    terminal = true;
                                                    break;
                                                }
                                                Some(StreamEvent::Failed(error)) => {
                                                    let diagnostic = stream.diagnostic();
                                                    let _ = tx_online.send(Event::Online(
                                                        turn_id,
                                                        OnlineEvent::Failed(error, diagnostic),
                                                    ));
                                                    terminal = true;
                                                    break;
                                                }
                                                None => break,
                                            }
                                        }
                                        if !terminal {
                                            let diagnostic = stream.diagnostic();
                                            let _ = tx_online.send(Event::Online(
                                                turn_id,
                                                OnlineEvent::Failed(
                                                    ProviderError::ProtocolError,
                                                    diagnostic,
                                                ),
                                            ));
                                        }
                                    }
                                    Err(error) => {
                                        let diagnostic = provider_thread.last_diagnostic();
                                        let _ = tx_online.send(Event::Online(
                                            turn_id,
                                            OnlineEvent::Failed(error, diagnostic),
                                        ));
                                    }
                                }
                            });
                            continue;
                        }
                        turn = Some(Turn {
                            context,
                            start: Instant::now(),
                            question: q.to_owned(),
                            permit: Some(permit),
                            answer: String::new(),
                            partial: vec![],
                            tokens: 0,
                            first: 0.,
                            last: 0.,
                        });
                        if worker.is_none() {
                            println!("[Lokales Modell wird geprüft und geladen …]");
                        } else {
                            println!("[JARVIS denkt nach · /stopp]");
                        }
                        if worker.is_none() {
                            id += 1;
                            loading = Some(local::launch(opts, id, tx.clone()));
                        }
                        if let Some(w) = worker.as_mut() {
                            let t = turn.as_mut().unwrap();
                            if w.ready() {
                                w.generate(
                                    t.permit.take().unwrap(),
                                    t.prompt(&history, &local_system),
                                    id,
                                    tx.clone(),
                                );
                            }
                        }
                        continue;
                    }
                }
            }
            Ok(Event::Online(i, event)) if i == id => match event {
                OnlineEvent::Started => {
                    continue;
                }
                OnlineEvent::Text(text) => {
                    let mut discard = false;
                    if let Some(t) = online_turn.as_mut() {
                        if t.output_guard.push_str(&text).is_err()
                            || t.answer.len() + text.len() > 8192
                        {
                            discard = true;
                        } else {
                            if !t.printed {
                                print!("[JARVIS · ONLINE] ");
                                t.printed = true;
                            }
                            t.answer.push_str(&text);
                            print!("{text}");
                            let _ = io::stdout().flush();
                        }
                    }
                    if discard {
                        if let Some(t) = online_turn.take() {
                            t.cancel.cancel();
                        }
                        println!("\n[ONLINE] Antwort verworfen: unzulässige Zeichen oder zu lang. Kein automatischer Fallback.");
                        if pending.is_none() {
                            println!("[ONLINE bereit]");
                        }
                        idle = Instant::now();
                    }
                    continue;
                }
                OnlineEvent::Usage(usage) => {
                    if let Some(t) = online_turn.as_mut() {
                        t.usage = Some(usage);
                    }
                    continue;
                }
                OnlineEvent::Finished(finish) => {
                    if let Some(t) = online_turn.take() {
                        if t.printed {
                            println!();
                        }
                        println!("{}", online_usage_line(&t));
                        let reasoning_seen = online_reasoning_seen(&t);
                        if finish == FinishReason::Complete && !t.answer.trim().is_empty() {
                            history.push((t.question, t.answer));
                            if history.len() > 4 {
                                history.remove(0);
                            }
                            println!("[ONLINE bereit]");
                        } else if finish == FinishReason::LengthLimit {
                            if !t.answer.trim().is_empty() {
                                println!(
                                    "[Antwortlimit] Ausgabelimit von {} Tokens erreicht; die Antwort ist unvollständig und wird nicht gespeichert. Kein automatischer Fallback.",
                                    t.reserved_output_tokens
                                );
                            } else if reasoning_seen {
                                println!(
                                    "[Antwortlimit] Ausgabelimit von {} Tokens erreicht; das Modell hat nur Reasoning-Inhalte geliefert, keine sichtbare Antwort. Kein automatischer Fallback.",
                                    t.reserved_output_tokens
                                );
                            } else {
                                println!(
                                    "[Antwortlimit] Ausgabelimit von {} Tokens erreicht; keine sichtbare Antwort erhalten. Kein automatischer Fallback.",
                                    t.reserved_output_tokens
                                );
                            }
                            if pending.is_none() {
                                println!("[ONLINE bereit]");
                            }
                        } else if finish == FinishReason::Complete {
                            if reasoning_seen {
                                println!("[ONLINE-Fehler] Leere Antwort: Das Modell hat nur Reasoning-Inhalte geliefert; nichts wird angezeigt oder gespeichert. Kein automatischer Fallback.");
                            } else {
                                println!("[ONLINE-Fehler] Leere Antwort: Der Anbieter hat keinen sichtbaren Text geliefert. Kein automatischer Fallback.");
                            }
                            if pending.is_none() {
                                println!("[ONLINE bereit]");
                            }
                        } else {
                            println!("[ONLINE-Fehler] Generierung beendet: {:?}. Kein automatischer Fallback.", finish);
                            if pending.is_none() {
                                println!("[ONLINE bereit]");
                            }
                        }
                        idle = Instant::now();
                    }
                    continue;
                }
                OnlineEvent::Failed(error, diagnostic) => {
                    if let Some(t) = online_turn.take() {
                        if t.printed {
                            println!();
                        }
                        if let Some(usage) = t.usage {
                            println!("{}", format_online_usage(&usage, t.reserved_output_tokens));
                        }
                        println!(
                            "[ONLINE-Fehler] {} ({}) — kein automatischer Fallback.",
                            error.message(),
                            error.code()
                        );
                        if let Some(diagnostic) = diagnostic {
                            println!("[ONLINE-Diagnose] {}", diagnostic.summary());
                        }
                        if pending.is_none() {
                            println!("[ONLINE bereit]");
                        }
                        idle = Instant::now();
                    }
                    continue;
                }
            },
            Ok(Event::Started(i, res)) if i == id => {
                loading = None;
                if turn.is_none() {
                    drop(res);
                    println!("[{mode}] Start abgebrochen, Worker aus.");
                    continue;
                }
                match res {
                    Ok(mut w) => {
                        if metrics {
                            println!("\n[PID {}]", w.id())
                        }
                        w.listen(id, tx.clone());
                        worker = Some(w);
                        continue;
                    }
                    Err(e) => {
                        eprintln!(
                            "Lokaler Start fehlgeschlagen ({:?}). Modell und Laufzeit prüfen.",
                            e.kind()
                        );
                    }
                }
            }
            Ok(Event::Written(i, pipe)) if i == id => {
                if let (Some(w), Ok(p)) = (&mut worker, pipe) {
                    w.restore(p);
                    if let Some(t) = turn.as_mut() {
                        if let Some(permit) = t.permit.take() {
                            w.generate(permit, t.prompt(&history, &local_system), id, tx.clone());
                        }
                    }
                    continue;
                }
            }
            Ok(Event::Data(i, data)) if i == id => {
                if let (Some(w), Some(t)) = (&mut worker, &mut turn) {
                    if let Some(us) = data.strip_prefix("L ") {
                        if metrics {
                            println!("[LOAD_US {us}]")
                        }
                        w.generate(
                            t.permit.take().unwrap(),
                            t.prompt(&history, &local_system),
                            id,
                            tx.clone(),
                        );
                        continue;
                    }
                    if let Some(stats) = data.strip_prefix("P ") {
                        if metrics {
                            println!("[PREFIX {stats}]")
                        }
                        continue;
                    }
                    if let Some(hex) = data.strip_prefix('T') {
                        if t.tokens == 0 {
                            print!("[JARVIS · KI-Text] ");
                        }
                        if t.token(hex).is_some() {
                            continue;
                        }
                    } else if data == "C" {
                        if !history.is_empty() {
                            history.remove(0);
                            let permit = chat_permit(&t.question, mode == "LOCAL").unwrap();
                            if w.ready() {
                                w.generate(
                                    permit,
                                    t.prompt(&history, &local_system),
                                    id,
                                    tx.clone(),
                                )
                            } else {
                                t.permit = Some(permit)
                            }
                            continue;
                        }
                        reason = "Kontext zu klein";
                    } else if (data == "DONE" || data == "LIMIT")
                        && !t.answer.trim().is_empty()
                        && (t.partial.is_empty() || data == "LIMIT")
                    {
                        let t = turn.take().unwrap();
                        println!();
                        if metrics {
                            println!(
                                "[METRIC tokens={} first={:.6} last={:.6} total={:.6}]",
                                t.tokens,
                                t.first,
                                t.last,
                                t.start.elapsed().as_secs_f64()
                            )
                        }
                        if data == "DONE" {
                            history.push((t.question, t.answer));
                            if history.len() > 4 {
                                history.remove(0);
                            }
                        } else {
                            println!("[Antwortlimit]")
                        }
                        if pending.is_none() {
                            println!("[{mode} bereit]");
                        }
                        idle = Instant::now();
                        continue;
                    }
                }
            }
            _ => continue,
        }
        let had_online_turn = online_turn.is_some();
        if let Some(t) = online_turn.take() {
            t.cancel.cancel();
        }
        turn = None;
        pending = None;
        if let Some(flag) = &loading {
            flag.store(true, Ordering::Release);
            println!("\n[{mode}] {reason}, Startabbruch läuft.");
            continue;
        }
        id += 1;
        drop(worker.take());
        if reason == "Wechsel/Abbruch" && !metrics {
            if mode == "ONLINE" {
                if had_online_turn {
                    println!("\n[ONLINE] Anfrage abgebrochen. Kein automatischer Fallback.");
                } else {
                    println!("\n[ONLINE] Bereit. Externe Anfragen nur nach Freigabe und Sicherheitsprüfung.");
                }
            } else {
                println!(
                    "\n[{mode}] {}",
                    if mode == "LOCAL" {
                        "Bereit. Das Modell lädt bei Bedarf."
                    } else {
                        "Modell aus."
                    }
                );
            }
        } else {
            println!("\n[{mode}] {reason}, Worker aus.");
        }
    }
    if let Some(flag) = loading {
        flag.store(true, Ordering::Release);
        while let Ok(event) = rx.recv() {
            if let Event::Started(_, res) = event {
                drop(res);
                break;
            }
        }
    }
    drop(worker);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personality_prompts_share_rules_and_keep_model_specific_hint() {
        let local = personality_system_prompt("STIL", LOCAL_MODEL_HINT);
        assert!(local.starts_with("STIL "));
        assert!(local.contains(GROUNDING_RULES));
        assert!(local.ends_with("Modellangabe nur auf Nachfrage: Qwen3.5-4B (lokal)."));
        let mock = online_system_prompt("STIL", "openai", "openai/gpt-ai03g-mock");
        assert!(mock.contains("Modellangabe nur auf Nachfrage: gpt-ai03g-mock."));
        assert!(!mock.contains("Nemotron"));
        let nemotron = online_system_prompt(
            "STIL",
            "nvidia_nim",
            "nvidia_nim/nvidia/nemotron-3.5-lightning-30b-a3b",
        );
        assert!(nemotron.ends_with("Modellangabe nur auf Nachfrage: Nemotron."));
        assert!(nemotron.contains(GROUNDING_RULES));
    }
}
