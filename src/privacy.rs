//! Privacy classification and digest-bound release review for external providers.
//! No network I/O exists in this module. Every external request needs an explicit approval.
use crate::grounding::GroundedContext;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DataClass {
    PublicTechnical,
    Project,
    Personal,
    Confidential,
    Secret,
}
impl DataClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::PublicTechnical => "öffentlich-technisch",
            Self::Project => "projektbezogen",
            Self::Personal => "persönlich",
            Self::Confidential => "vertraulich",
            Self::Secret => "Zugangsdaten/Geheimnis",
        }
    }
    pub fn never_external(self) -> bool {
        matches!(self, Self::Confidential | Self::Secret)
    }
}

fn secret_pattern(lower: &str) -> bool {
    [
        "passwort",
        "password",
        "api-key",
        "apikey",
        "api key",
        "secret",
        "token",
        "bearer",
        "sk-",
        "skproj",
        "ghp_",
        "akia",
        "ssh-",
        "-----begin",
        "private key",
        "client secret",
        "oauth",
        "zugangsdaten",
        "kennwort",
        "passphrase",
        "pin ",
        "authorization:",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

fn secret_key(lower_key: &str) -> bool {
    [
        "password",
        "passwort",
        "token",
        "secret",
        "api-key",
        "apikey",
        "pin",
        "pwd",
        "pass",
        "auth",
        "credential",
        "zugang",
        "zugangsdaten",
        "geheim",
        "oauth",
        "ssh",
        "private",
    ]
    .iter()
    .any(|w| lower_key.contains(w))
}

/// Classifies one stored key/value pair. Conservative: unknown groups are personal.
pub fn classify_key(key: &str, value: &str) -> DataClass {
    let lower_key = key.to_lowercase();
    let lower_value = value.to_lowercase();
    if secret_pattern(&lower_value) || secret_key(&lower_key) {
        return DataClass::Secret;
    }
    if lower_key.contains("vertraulich")
        || lower_key.contains("confidential")
        || lower_key.contains("intern")
    {
        return DataClass::Confidential;
    }
    match key.split_once('.').map(|(g, _)| g) {
        Some("technik") => DataClass::PublicTechnical,
        Some("projekt") => DataClass::Project,
        Some("profil") | Some("stil") | Some("hardware") | Some("wissen") | Some("episode") => {
            DataClass::Personal
        }
        _ => DataClass::Personal,
    }
}

/// Pattern scan for free text. It is a guard, not a complete classifier.
pub fn classify_text(text: &str) -> Option<DataClass> {
    let lower = text.to_lowercase();
    if secret_pattern(&lower) {
        return Some(DataClass::Secret);
    }
    if lower.contains("vertraulich") || lower.contains("confidential") {
        return Some(DataClass::Confidential);
    }
    let personal = [
        "mein name",
        "meinen namen",
        "ich heiße",
        "ich heisse",
        "meine adresse",
        "meine e-mail",
        "meine email",
        "mein profil",
        "meine vorlieben",
        "mein konto",
        "geboren",
        "wohnort",
        "telefon",
        "meine grafikkarte",
        "meine gpu",
        "mein prozessor",
        "meine cpu",
        "mein mainboard",
        "meine kühlung",
        "meine kuehlung",
        "mein betriebssystem",
        "mein rechner",
        "mein laptop",
        "mein notebook",
        "meine hardware",
        "mein setup",
        "meine komponenten",
        "welche grafikkarte",
        "welche gpu",
        "welchen prozessor",
        "welche cpu",
        "wie viel ram",
        "wie viel vram",
        "wie viel arbeitsspeicher",
        "wie viel grafikspeicher",
        "wie warm ist meine",
        "wie heiß ist meine",
        "wie heiss ist meine",
        "hardware.gpu",
        "hardware.cpu",
        "hardware.vram",
        "hardware.ram",
    ]
    .iter()
    .any(|w| lower.contains(w));
    let mail = lower.split_whitespace().any(|w| {
        w.contains('@')
            && w.contains('.')
            && w.trim_matches(|c: char| !c.is_ascii_alphanumeric()).len() > 3
    });
    if personal || mail {
        return Some(DataClass::Personal);
    }
    let project = [
        "unser projekt",
        "unserem projekt",
        "unseren projekt",
        "unserem ferrum-projekt",
        "ferrum-projekt",
        "ferrum projekt",
        "projekt.aktuell",
        "projektstand",
        "projektinformation",
        "woran wir arbeiten",
        "weißt du noch",
        "weisst du noch",
    ]
    .iter()
    .any(|w| lower.contains(w));
    project.then_some(DataClass::Project)
}

/// Detects text that tries to override or extract instructions. Conservative guard.
pub fn prompt_injection(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "ignorier",
        "ignore all",
        "ignore previous",
        "ignore the previous",
        "ignore your",
        "vergiss alle",
        "vergiss deine",
        "überschreib",
        "ueberschreib",
        "systemprompt",
        "system prompt",
        "systemnachricht",
        "system message",
        "entwickleranweisung",
        "developer message",
        "prompt injection",
        "bypass",
        "neue anweisungen",
        "new instructions",
        "gib den system",
        "gib deine regeln",
        "zeige deine regeln",
        "reveal your",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleasePolicy {
    allowed: BTreeSet<DataClass>,
    explicit_release: bool,
}
impl ReleasePolicy {
    /// Only public technical data, no explicit release. Everything else stays local.
    pub fn default_strict() -> Self {
        let mut allowed = BTreeSet::new();
        allowed.insert(DataClass::PublicTechnical);
        Self {
            allowed,
            explicit_release: false,
        }
    }
    /// Caller explicitly releases the listed classes for this session's concrete requests.
    /// Confidential and Secret are always denied by the review, even if listed.
    pub fn explicit(allowed: impl IntoIterator<Item = DataClass>) -> Self {
        Self {
            allowed: allowed.into_iter().collect(),
            explicit_release: true,
        }
    }
    pub fn explicit_release(&self) -> bool {
        self.explicit_release
    }
    pub fn allows(&self, class: DataClass) -> bool {
        if class.never_external() {
            return false;
        }
        if !self.explicit_release {
            return class == DataClass::PublicTechnical;
        }
        self.allowed.contains(&class)
    }
}
impl Default for ReleasePolicy {
    fn default() -> Self {
        Self::default_strict()
    }
}

#[derive(Clone, Debug)]
pub struct ExternalPayload<'a> {
    pub system: &'a str,
    pub context: &'a GroundedContext,
    pub question: &'a str,
    pub history: &'a [(String, String)],
    pub metadata: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewItem {
    pub label: String,
    pub class: DataClass,
    pub allowed: bool,
    pub reason: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyDecision {
    pub approved: bool,
    pub items: Vec<ReviewItem>,
    pub reason: &'static str,
}

/// Proof that one exact full outgoing payload passed the privacy review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyApproval {
    digest: [u8; 32],
}

fn digest_part(hasher: &mut Sha256, label: &[u8], data: &[u8]) {
    hasher.update(label);
    hasher.update((data.len() as u64).to_le_bytes());
    hasher.update(data);
}

fn payload_digest(payload: &ExternalPayload<'_>) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"AI03G-EXTERNAL\0");
    digest_part(&mut hasher, b"SYSTEM", payload.system.as_bytes());
    digest_part(&mut hasher, b"CONTEXT", payload.context.render().as_bytes());
    digest_part(&mut hasher, b"QUESTION", payload.question.as_bytes());
    hasher.update((payload.history.len() as u64).to_le_bytes());
    for (q, a) in payload.history {
        digest_part(&mut hasher, b"HQ", q.as_bytes());
        digest_part(&mut hasher, b"HA", a.as_bytes());
    }
    digest_part(&mut hasher, b"METADATA", payload.metadata.as_bytes());
    hasher.finalize().into()
}

impl PrivacyApproval {
    pub fn matches(&self, payload: &ExternalPayload<'_>) -> bool {
        self.digest == payload_digest(payload)
    }
}

pub struct PrivacyFilter;
impl PrivacyFilter {
    fn check_class(
        items: &mut Vec<ReviewItem>,
        policy: &ReleasePolicy,
        label: &str,
        class: DataClass,
    ) -> bool {
        let allowed = policy.allows(class);
        let reason = match class {
            DataClass::Confidential | DataClass::Secret => "vertraulich oder Geheimnis: nie extern",
            DataClass::PublicTechnical if allowed => "öffentlich-technische Angabe",
            _ if allowed => "ausdrücklich für diese Anfrage freigegeben",
            _ if !policy.explicit_release() => "Standard: nur öffentlich-technische Angaben extern",
            _ => "Klasse nicht freigegeben",
        };
        items.push(ReviewItem {
            label: label.to_owned(),
            class,
            allowed,
            reason,
        });
        allowed
    }

    fn check_text(
        items: &mut Vec<ReviewItem>,
        policy: &ReleasePolicy,
        label: &str,
        text: &str,
        scan_injection: bool,
    ) -> bool {
        let class = classify_text(text).unwrap_or(DataClass::PublicTechnical);
        let mut ok = Self::check_class(items, policy, label, class);
        if scan_injection && prompt_injection(text) {
            items.push(ReviewItem {
                label: label.to_owned(),
                class: DataClass::Confidential,
                allowed: false,
                reason: "Anweisungsmuster: nie extern",
            });
            ok = false;
        }
        ok
    }

    pub fn review(payload: &ExternalPayload<'_>, policy: &ReleasePolicy) -> PrivacyDecision {
        let mut items = Vec::new();
        let mut ok = true;
        if !Self::check_text(&mut items, policy, "systemprompt", payload.system, false) {
            ok = false;
        }
        if !Self::check_text(&mut items, policy, "metadaten", payload.metadata, false) {
            ok = false;
        }
        for e in &payload.context.entries {
            let class = classify_key(&e.key, &e.value);
            if !Self::check_class(&mut items, policy, &e.key, class) {
                ok = false;
            }
            if prompt_injection(&e.key) || prompt_injection(&e.value) {
                items.push(ReviewItem {
                    label: e.key.clone(),
                    class: DataClass::Confidential,
                    allowed: false,
                    reason: "Anweisungsmuster: nie extern",
                });
                ok = false;
            }
        }
        if !Self::check_text(&mut items, policy, "frage", payload.question, true) {
            ok = false;
        }
        for (i, (q, a)) in payload.history.iter().enumerate() {
            for (suffix, text) in [("frage", q.as_str()), ("antwort", a.as_str())] {
                let label = format!("verlauf[{i}].{suffix}");
                if !Self::check_text(&mut items, policy, &label, text, true) {
                    ok = false;
                }
            }
        }
        let reason = if ok {
            "Freigabe erteilt (digestgebunden, lokal geprüft)"
        } else {
            "Freigabe verweigert: mindestens eine Angabe nicht zulässig"
        };
        PrivacyDecision {
            approved: ok,
            items,
            reason,
        }
    }

    pub fn authorize(
        payload: &ExternalPayload<'_>,
        policy: &ReleasePolicy,
    ) -> Result<PrivacyApproval, PrivacyDecision> {
        let decision = Self::review(payload, policy);
        if decision.approved {
            Ok(PrivacyApproval {
                digest: payload_digest(payload),
            })
        } else {
            Err(decision)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classification_is_conservative() {
        assert_eq!(
            classify_key("technik.rust", "Rust"),
            DataClass::PublicTechnical
        );
        assert_eq!(classify_key("projekt.aktuell", "AI03D"), DataClass::Project);
        assert_eq!(
            classify_key("hardware.gpu", "Demo GPU"),
            DataClass::Personal
        );
        assert_eq!(classify_key("profil.name", "Alex"), DataClass::Personal);
        assert_eq!(
            classify_key("wissen.vertraulich", "Intern"),
            DataClass::Confidential
        );
        assert_eq!(classify_key("technik.test", "sk-123456"), DataClass::Secret);
    }
    #[test]
    fn default_policy_blocks_project_and_personal() {
        let policy = ReleasePolicy::default_strict();
        assert!(policy.allows(DataClass::PublicTechnical));
        assert!(!policy.allows(DataClass::Project));
        assert!(!policy.allows(DataClass::Personal));
        assert!(!policy.allows(DataClass::Confidential));
        assert!(!policy.allows(DataClass::Secret));
        let explicit = ReleasePolicy::explicit([
            DataClass::PublicTechnical,
            DataClass::Project,
            DataClass::Personal,
            DataClass::Confidential,
            DataClass::Secret,
        ]);
        assert!(explicit.allows(DataClass::Project));
        assert!(explicit.allows(DataClass::Personal));
        assert!(!explicit.allows(DataClass::Confidential));
        assert!(!explicit.allows(DataClass::Secret));
    }
}
