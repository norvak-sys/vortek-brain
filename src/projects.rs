//! Curated, extensible project registry for FERRUM LABS.
//! Separates verified personal/project facts from external homonyms (e.g. Apache Airflow,
//! Sonatype Nexus) and tracks provenance + recency without scraping arbitrary repo text.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomonymNote {
    pub external_name: String,
    pub distinction: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectEntry {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub summary: String,
    pub status: String,
    pub provenance: String,
    pub reviewed: String,
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub homonyms: Vec<HomonymNote>,
}

#[derive(Clone, Debug)]
pub struct ProjectMatch<'a> {
    pub entry: &'a ProjectEntry,
    pub score: u8,
    pub homonym_triggered: bool,
}

#[derive(Clone, Debug)]
pub struct ProjectRegistry {
    entries: Vec<ProjectEntry>,
}

impl Default for ProjectRegistry {
    fn default() -> Self {
        Self::curated_default()
    }
}

impl ProjectRegistry {
    /// Curated baseline covering the verified FERRUM LABS project ecosystem.
    /// Explicitly guards against fabricating corporate facts (no invented founding year,
    /// revenue, headquarters, or employee count).
    pub fn curated_default() -> Self {
        let reviewed = "2026-12-17".to_owned();
        let prov = "Kuratiertes Projektregister (E05)".to_owned();
        let entries = vec![
            ProjectEntry {
                id: "ferrum-labs".into(),
                name: "FERRUM LABS".into(),
                aliases: vec![
                    "ferrum labs".into(),
                    "ferrum-labs".into(),
                    "ferrumlabs".into(),
                    "we are ferrum".into(),
                    "unsere projekte".into(),
                    "projektverbund".into(),
                ],
                summary: "FERRUM LABS ist dein persönlicher, unabhängiger Projektverbund für eigene KI-, System- und Hardware-Softwareprojekte (u. a. FERRUM Evolution, JARVIS, Ferrum Core, FERRUM Airflow, FERRUM Nexus und Voice Engine). Es ist kein externes oder börsennotiertes Unternehmen; Gründungsjahr, Firmensitz oder Mitarbeiterzahlen existieren nicht und werden nicht erfunden.".into(),
                status: "Aktiv (Phase E05 Cognitive Evolution)".into(),
                provenance: prov.clone(),
                reviewed: reviewed.clone(),
                stale: false,
                homonyms: vec![HomonymNote {
                    external_name: "Fremde Firmen/Startups mit Namen Ferrum".into(),
                    distinction: "FERRUM LABS bezeichnet hier ausschließlich dein eigenes persönliches Projektumfeld, keine fremde Firma.".into(),
                }],
            },
            ProjectEntry {
                id: "ferrum-evolution".into(),
                name: "FERRUM Evolution".into(),
                aliases: vec![
                    "ferrum evolution".into(),
                    "evolution".into(),
                    "e05".into(),
                    "e04".into(),
                    "e03a".into(),
                    "e02".into(),
                    "cognitive evolution".into(),
                ],
                summary: "FERRUM Evolution ist die zentrale Anwendungs- und Integrationsplattform für JARVIS: Rust-Gateway (ferrum.integration.v1), Browser-Oberfläche (Industrial, Neural/Tidal Lattice, Command), lokale deutsche Sprachpipeline (Voice Engine) und adaptives Modell-Routing.".into(),
                status: "Phase E05 – Cognitive Evolution (natürliche Persönlichkeit, Kontextbewusstsein, GPU-Beschleunigung)".into(),
                provenance: prov.clone(),
                reviewed: reviewed.clone(),
                stale: false,
                homonyms: vec![],
            },
            ProjectEntry {
                id: "ferrum-jarvis".into(),
                name: "FERRUM JARVIS".into(),
                aliases: vec![
                    "ferrum jarvis".into(),
                    "jarvis".into(),
                    "brain".into(),
                    "ki-assistent".into(),
                ],
                summary: "FERRUM JARVIS ist der Gesprächskern von VORTEK aus dem Projekt NORVAK, kein zweiter Assistent und kein getrenntes Produkt. Er verbindet direkte J04SIG2-Hardwareabfragen, DPAPI-geschütztes persönliches Gedächtnis, das kuratierte Projektregister, lokales LLM-Streaming (GPU mit CPU-Fallback) sowie optionales, bestätigungspflichtiges Online-Routing über FCC.".into(),
                status: "Aktiv (E05 Cognitive Evolution)".into(),
                provenance: prov.clone(),
                reviewed: reviewed.clone(),
                stale: false,
                homonyms: vec![HomonymNote {
                    external_name: "Marvel J.A.R.V.I.S. / OpenJarvis".into(),
                    distinction: "FERRUM JARVIS ist unsere eigene Rust-Implementierung und heute der Kern von VORTEK, kein Marvel-Produkt und kein Fork von OpenJarvis.".into(),
                }],
            },
            ProjectEntry {
                id: "ferrum-core".into(),
                name: "Ferrum Core".into(),
                aliases: vec![
                    "ferrum core".into(),
                    "ferrum-core".into(),
                    "j04sig2".into(),
                    "telemetrie".into(),
                ],
                summary: "Ferrum Core ist der lokale Telemetrie- und Systemdienst, der kryptografisch signierte J04SIG2-Hardware-Snapshots (CPU, GPU, VRAM, RAM, Temperaturen) für JARVIS und die Oberfläche bereitstellt.".into(),
                status: "Produktiv als lokaler Tray-Dienst (J04SIG2)".into(),
                provenance: prov.clone(),
                reviewed: reviewed.clone(),
                stale: false,
                homonyms: vec![],
            },
            ProjectEntry {
                id: "ferrum-airflow".into(),
                name: "FERRUM Airflow".into(),
                aliases: vec![
                    "ferrum airflow".into(),
                    "airflow".into(),
                    "airflow control".into(),
                    "kühlungsprojekt".into(),
                ],
                summary: "FERRUM Airflow ist unser eigenes PC-Kühlungsprojekt: Fan Control regelt die Gehäuselüfter, iCUE betreut die Wasserkühlung, die GPU bleibt getrennt gesteuert.".into(),
                status: "Aktiv (lokales Kühlungskonzept)".into(),
                provenance: prov.clone(),
                reviewed: reviewed.clone(),
                stale: false,
                homonyms: vec![HomonymNote {
                    external_name: "Apache Airflow".into(),
                    distinction: "Apache Airflow ist ein unabhängiges Open-Source-Tool der Apache Software Foundation für Daten- und Workflow-Pipelines und hat technisch nichts mit unserem Kühlungsprojekt FERRUM Airflow zu tun.".into(),
                }],
            },
            ProjectEntry {
                id: "ferrum-nexus".into(),
                name: "FERRUM Nexus".into(),
                aliases: vec![
                    "ferrum nexus".into(),
                    "nexus".into(),
                    "nexus embedded".into(),
                    "esp32-p4".into(),
                ],
                summary: "FERRUM Nexus verbindet als Gesamtkonzept die FERRUM-Projekte (inkl. geplanter Embedded-/Display-Anbindung wie ESP32-P4), wobei JARVIS die persönliche Schnittstelle bildet.".into(),
                status: "Konzept & schrittweise Integration".into(),
                provenance: prov.clone(),
                reviewed: reviewed.clone(),
                stale: false,
                homonyms: vec![HomonymNote {
                    external_name: "Sonatype Nexus / Google Nexus".into(),
                    distinction: "Sonatype Nexus (Repository-Manager) und Google Nexus (Geräteserie) sind externe Produkte und nicht unser FERRUM-Nexus-Konzept.".into(),
                }],
            },
            ProjectEntry {
                id: "ferrum-voice".into(),
                name: "FERRUM Voice Engine".into(),
                aliases: vec![
                    "voice engine".into(),
                    "sprachpipeline".into(),
                    "wake word".into(),
                    "tidal lattice".into(),
                    "v03".into(),
                ],
                summary: "Die lokale deutsche Sprachpipeline (Voice Engine V03/E04) kombiniert sherpa-onnx-STT, Piper-TTS, openWakeWord („Hey Jarvis“) mit STT-Gate, Barge-in-Unterbrechung und Folgefragenfenster vollständig lokal.".into(),
                status: "Integriert seit E04".into(),
                provenance: prov.clone(),
                reviewed: reviewed.clone(),
                stale: false,
                homonyms: vec![],
            },
            ProjectEntry {
                id: "ferrum-navee".into(),
                name: "FERRUM NAVEE".into(),
                aliases: vec!["ferrum navee".into(), "navee".into()],
                summary: "FERRUM NAVEE ist ein zugehöriges Teilprojekt im FERRUM-Ökosystem; eine Live-Anbindung an Evolution steht noch aus.".into(),
                status: "Geplant / offen".into(),
                provenance: prov,
                reviewed,
                stale: false,
                homonyms: vec![HomonymNote {
                    external_name: "Navee E-Scooter".into(),
                    distinction: "FERRUM NAVEE gehört zu deinem Projektumfeld, nicht zum gleichnamigen E-Scooter-Hersteller.".into(),
                }],
            },
        ];
        Self { entries }
    }

    /// Merges reviewed report facts from `E05_KNOWLEDGE` / `E04_KNOWLEDGE` / `E03A_KNOWLEDGE`
    /// and an optional user-extensible JSON registry at `%LOCALAPPDATA%\FERRUM LABS\projects.json`.
    pub fn load_with_overrides(&mut self) {
        if let Ok(raw) = std::env::var("E05_KNOWLEDGE")
            .or_else(|_| std::env::var("E04_KNOWLEDGE"))
            .or_else(|_| std::env::var("E03A_KNOWLEDGE"))
            .or_else(|_| std::env::var("E02_KNOWLEDGE"))
        {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let reviewed = val["reviewed"]
                    .as_str()
                    .unwrap_or("2026-12-17")
                    .to_owned();
                let stale = val["stale"].as_bool().unwrap_or(false);
                if let Some(proj) = val["project"].as_str().filter(|s| s.len() <= 512) {
                    if let Some(e) = self.entries.iter_mut().find(|e| e.id == "ferrum-evolution") {
                        e.summary = proj.to_owned();
                        e.reviewed = reviewed.clone();
                        e.stale = stale;
                        e.provenance = format!("Geprüfter Berichtsstand ({reviewed})");
                    }
                }
                if let Some(air) = val["airflow"].as_str().filter(|s| s.len() <= 512) {
                    if let Some(e) = self.entries.iter_mut().find(|e| e.id == "ferrum-airflow") {
                        e.summary = air.to_owned();
                        e.reviewed = reviewed.clone();
                        e.stale = stale;
                        e.provenance = format!("Geprüfter Berichtsstand ({reviewed})");
                    }
                }
            }
        }
        if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
            let custom = Path::new(&local_app)
                .join("FERRUM LABS")
                .join("projects.json");
            let _ = self.merge_json_file(&custom);
        }
    }

    /// Loads additional user-curated project entries from a bounded local JSON file (max 32 KiB).
    pub fn merge_json_file(&mut self, path: &Path) -> std::io::Result<usize> {
        let meta = std::fs::metadata(path)?;
        if !meta.is_file() || meta.len() > 32 * 1024 {
            return Ok(0);
        }
        let raw = std::fs::read_to_string(path)?;
        let parsed: Vec<ProjectEntry> = serde_json::from_str(&raw)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let mut added = 0usize;
        for entry in parsed.into_iter().take(24) {
            if entry.id.is_empty()
                || entry.summary.is_empty()
                || entry.summary.len() > 512
                || entry.summary.chars().any(char::is_control)
            {
                continue;
            }
            self.upsert(entry);
            added += 1;
        }
        Ok(added)
    }

    pub fn upsert(&mut self, entry: ProjectEntry) {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.id == entry.id) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }

    pub fn entries(&self) -> &[ProjectEntry] {
        &self.entries
    }

    pub fn get(&self, id: &str) -> Option<&ProjectEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Retrieves relevant project entries for a user query, including homonym disambiguation
    /// (e.g. "Unterschied zwischen Ferrum Airflow und Apache Airflow" matches `ferrum-airflow`
    /// with `homonym_triggered = true`!).
    pub fn retrieve(&self, query: &str, max_results: usize) -> Vec<ProjectMatch<'_>> {
        let lower = query.to_lowercase();
        let tokens: Vec<&str> = lower
            .split(|c: char| !c.is_alphanumeric() && c != '-')
            .filter(|w| !w.is_empty())
            .collect();
        let has_word = |w: &str| tokens.contains(&w);
        let broad_project_overview = lower.contains("unsere projekte")
            || lower.contains("welche projekte")
            || lower.contains("alle projekte")
            || lower.contains("projektübersicht")
            || lower.contains("projekte bei ferrum")
            || lower.contains("projekte von ferrum");

        let mut matches: Vec<ProjectMatch<'_>> = Vec::new();
        for entry in &self.entries {
            let mut score: u8 = 0;
            let mut homonym_triggered = false;

            if lower.contains(&entry.name.to_lowercase()) {
                score = score.saturating_add(60);
            }
            for alias in &entry.aliases {
                let a = alias.to_lowercase();
                if a.contains(' ') {
                    if lower.contains(&a) {
                        score = score.saturating_add(50);
                    }
                } else if has_word(&a) {
                    score = score.saturating_add(35);
                }
            }
            for h in &entry.homonyms {
                for part in h.external_name.to_lowercase().split('/') {
                    let p = part.trim();
                    if !p.is_empty() && lower.contains(p) {
                        score = score.saturating_add(45);
                        homonym_triggered = true;
                    }
                }
            }
            if broad_project_overview
                && matches!(
                    entry.id.as_str(),
                    "ferrum-labs"
                        | "ferrum-evolution"
                        | "ferrum-jarvis"
                        | "ferrum-core"
                        | "ferrum-airflow"
                        | "ferrum-nexus"
                )
            {
                score = score.saturating_add(25);
            }
            // If user specifically asks ONLY about "Apache Airflow" without mentioning Ferrum/unser,
            // don't hijack a pure external question, unless both are contrasted.
            if entry.id == "ferrum-airflow"
                && lower.contains("apache airflow")
                && !lower.contains("ferrum")
                && !lower.contains("unser")
                && !lower.contains("unterschied")
            {
                score = 0;
            }
            if entry.id == "ferrum-nexus"
                && (lower.contains("sonatype") || lower.contains("google nexus"))
                && !lower.contains("ferrum")
                && !lower.contains("unser")
                && !lower.contains("unterschied")
            {
                score = 0;
            }

            if score > 0 {
                matches.push(ProjectMatch {
                    entry,
                    score,
                    homonym_triggered,
                });
            }
        }
        matches.sort_by(|a, b| b.score.cmp(&a.score).then(a.entry.id.cmp(&b.entry.id)));
        matches.truncate(max_results);
        matches
    }

    /// Formats matched project facts cleanly as trustworthy verified context for the LLM.
    pub fn render_context(&self, query: &str, max_results: usize) -> String {
        let hits = self.retrieve(query, max_results);
        if hits.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        for hit in hits {
            let e = hit.entry;
            let stale_tag = if e.stale { " · evtl. veraltet" } else { "" };
            out.push_str(&format!(
                "- {} (Status: {}; Quelle: {}, Stand {}{}): {}\n",
                e.name, e.status, e.provenance, e.reviewed, stale_tag, e.summary
            ));
            for h in &e.homonyms {
                if hit.homonym_triggered || query.to_lowercase().contains("unterschied") {
                    out.push_str(&format!(
                        "  Abgrenzung zu {}: {}\n",
                        h.external_name, h.distinction
                    ));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retrieves_ferrum_labs_and_disambiguates_apache_airflow() {
        let reg = ProjectRegistry::curated_default();
        let labs = reg.retrieve("Was ist Ferrum Labs?", 3);
        assert!(!labs.is_empty());
        assert_eq!(labs[0].entry.id, "ferrum-labs");

        let diff = reg.retrieve(
            "Was ist der Unterschied zwischen Ferrum Airflow und Apache Airflow?",
            3,
        );
        assert!(diff.iter().any(|m| m.entry.id == "ferrum-airflow" && m.homonym_triggered));

        // Pure external Apache Airflow question should not be hijacked
        let ext = reg.retrieve("Wie erstelle ich einen DAG in Apache Airflow?", 3);
        assert!(!ext.iter().any(|m| m.entry.id == "ferrum-airflow"));
    }

    #[test]
    fn renders_overview_for_cross_project_questions() {
        let reg = ProjectRegistry::curated_default();
        let ctx = reg.render_context("Erzähl mir kurz etwas über unsere Projekte bei Ferrum Labs.", 5);
        assert!(ctx.contains("FERRUM LABS"));
        assert!(ctx.contains("FERRUM Evolution"));
        assert!(ctx.contains("FERRUM Airflow"));
    }
}
