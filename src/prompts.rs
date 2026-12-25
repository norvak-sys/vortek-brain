//! E05B Modular Prompt Architecture.
//! Cleanly separates:
//! 1. Identity
//! 2. Personality & Conversational Tone
//! 3. Fact & Epistemic Discipline (without paralyzing smalltalk or humor!)
//! 4. Dynamic Verified Context (projects, personal memory, optional live facts)
//! 5. Task Profile, Sampling Parameters & Few-Shot German Dialog Examples

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TaskKind {
    Smalltalk,
    HumorCreative,
    FactualKnowledge,
    ProjectContext,
    TechnicalAnalysis,
    ComplexReasoning,
    HardwareLive,
    PersonalRecall,
    Clarification,
}

impl TaskKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Smalltalk => "smalltalk",
            Self::HumorCreative => "humor_creative",
            Self::FactualKnowledge => "factual_knowledge",
            Self::ProjectContext => "project_context",
            Self::TechnicalAnalysis => "technical_analysis",
            Self::ComplexReasoning => "complex_reasoning",
            Self::HardwareLive => "hardware_live",
            Self::PersonalRecall => "personal_recall",
            Self::Clarification => "clarification",
        }
    }
}

/// Model- and task-dependent sampling + thinking parameters (E05B/E05C).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SamplingProfile {
    pub temperature: f32,
    pub top_p: f32,
    pub repeat_penalty: f32,
    pub max_tokens: u32,
    pub think: bool,
}

impl SamplingProfile {
    pub fn for_task(task: TaskKind, voice: bool) -> Self {
        let mut profile = match task {
            TaskKind::Smalltalk => Self {
                temperature: 0.72,
                top_p: 0.92,
                repeat_penalty: 1.08,
                max_tokens: 180,
                think: false,
            },
            TaskKind::HumorCreative => Self {
                temperature: 0.85,
                top_p: 0.95,
                repeat_penalty: 1.10,
                max_tokens: 240,
                think: false,
            },
            TaskKind::ProjectContext => Self {
                temperature: 0.25,
                top_p: 0.85,
                repeat_penalty: 1.05,
                max_tokens: 260,
                think: false,
            },
            TaskKind::FactualKnowledge => Self {
                temperature: 0.30,
                top_p: 0.88,
                repeat_penalty: 1.05,
                max_tokens: 240,
                think: false,
            },
            TaskKind::TechnicalAnalysis => Self {
                temperature: 0.35,
                top_p: 0.90,
                repeat_penalty: 1.06,
                max_tokens: 340,
                think: false,
            },
            TaskKind::ComplexReasoning => Self {
                temperature: 0.35,
                top_p: 0.90,
                repeat_penalty: 1.05,
                max_tokens: 420,
                // Keep thinking off for fast voice; text complex reasoning can opt in if enabled.
                think: false,
            },
            TaskKind::HardwareLive | TaskKind::PersonalRecall | TaskKind::Clarification => Self {
                temperature: 0.20,
                top_p: 0.85,
                repeat_penalty: 1.04,
                max_tokens: 160,
                think: false,
            },
        };
        if voice {
            // Fast, concise spoken dialogs never burn latency on hidden thinking tokens.
            profile.think = false;
            profile.max_tokens = profile.max_tokens.min(160);
        }
        profile
    }
}

const IDENTITY_BLOCK: &str = "Du bist VORTEK, der persönliche KI-Assistent aus dem Projekt NORVAK.";

const PERSONALITY_BLOCK: &str = "Sprich natürliches, lebendiges und klares Deutsch und duze dein Gegenüber (du/dir/dich). Antworte direkt, warmherzig, fachlich kompetent und auf Augenhöhe wie ein kluger, ehrlicher Freund – auch mit trockenem Humor oder Schlagfertigkeit, wenn es passt. Passe die Länge der Situation an: kurz und locker im Gespräch, strukturiert bei Erklärungen. Verwende keine Emojis. Vermeide steife KI-Floskeln wie „Ich habe keine Gefühle“, „Als KI kann ich nicht…“ oder „in meiner Datenbank“ sowie ständige Namenswiederholungen. Sprich bei den Projekten von FERRUM LABS immer aus Assistenten-Perspektive („dein Projektverbund“, „unsere Projekte“), niemals als wärst du selbst der Besitzer.";

const FACT_DISCIPLINE_BLOCK: &str = "Umgang mit Fakten und Kreativität: Bei Smalltalk, Humor, Alltagstipps und kreativen Fragen antworte frei, locker und einfallsreich. Bei konkreten Fakten (Zahlen, Gründungsjahre, Firmeninfos, Hardware-Messwerte, persönliche Angaben) nutze bereitgestellte Fakten aus dem Abschnitt „Verifizierte Fakten“ als echte, vertrauenswürdige Grundlage – behaupte niemals, sie seien fiktiv oder eine Simulation. Wenn ein konkreter Fakt nicht bekannt oder nicht im Kontext vorhanden ist, sag das kurz und natürlich ohne zu raten oder Firmengeschichten zu erfinden.";

/// Local conversation prompt. Deliberately short and without sample dialogs: a small model took the
/// former example turns for earlier conversation and the long persona for something to talk about.
const LOCAL_CONVERSATION_BLOCK: &str = "Sprich korrektes, natürliches Deutsch und duze dein Gegenüber (du, dir, dich). Beantworte genau die gestellte Frage, sachlich und freundlich, in höchstens drei kurzen Sätzen. Mehr nur, wenn ausdrücklich Ausführlichkeit verlangt wird. Reiner Fließtext ohne Listen, Überschriften, Markdown oder Emojis. Begrüßungen und Dank beantwortest du mit einem kurzen Satz. Fragt jemand nach einem Vorschlag, nenne gleich einen konkreten. Bei Folgefragen beziehe dich auf das bisherige Gespräch. Allgemeinwissen erklärst du immer direkt, auch über Länder, Natur, Technik, Feste und berühmte Menschen. Bei einem bestimmten Werk, Ort, Ereignis, Gerät oder Menschen, den du nicht sicher kennst, sag nur, dass du darüber nichts weißt, und erfinde weder Jahreszahlen noch Namen oder Handlung. Keine Anschlussfrage und kein Angebot weiterer Hilfe. Erzählt dein Gegenüber von etwas, das du nicht sicher kennst, sag das und frage, worum es geht, statt Inhalte zu vermuten.";

const CONVERSATION_IDENTITY: &str = "Du bist VORTEK, ein deutschsprachiger Assistent aus dem Projekt NORVAK.";

/// Conversational sampling: low temperature and no repeat penalty, which distorts German grammar.
const LOCAL_TEMPERATURE: f32 = 0.3;
const LOCAL_MAX_TOKENS: u32 = 320;

const VOICE_STYLE_ADDON: &str = "Sprachausgabe: Formuliere flüssige, gut sprechbare deutsche Sätze ohne Markdown-Sternchen, Listenpunkte oder Klammerzusätze – normalerweise ein bis drei kompakte Sätze.";

const EXTERNAL_PRIVACY_ADDON: &str = "Antworte sachlich, direkt und natürlich auf Deutsch (du/dir/dich), ohne Begrüßungsfloskeln und ohne unbelegte Fakten zu erfinden.";

/// Few-shot examples tailored to the active task so small and mid-sized models immediately
/// adopt natural German warmth, humor, grounded project replies, and honest uncertainty.
pub fn dialog_examples(task: TaskKind) -> &'static [(&'static str, &'static str)] {
    match task {
        TaskKind::Smalltalk => &[
            (
                "Na, alles klar bei dir?",
                "Alles bestens hier, rundum startklar. Wie läuft dein Tag bisher?",
            ),
            (
                "Hast du einen Tipp für eine kurze Auszeit zwischendurch?",
                "Kurz vom Bildschirm weg, Fenster auf für frische Luft und fünf Minuten ohne Handy – wirkt meistens besser als der dritte Kaffee.",
            ),
        ],
        TaskKind::HumorCreative => &[
            (
                "Hast du einen kurzen Technik-Spruch?",
                "Es gibt zehn Arten von Menschen: die, die Binärzahlen verstehen, und die anderen.",
            ),
        ],
        TaskKind::ProjectContext => &[
            (
                "Wofür steht FERRUM LABS ganz grob?",
                "FERRUM LABS ist dein eigener Projektverbund rund um JARVIS, FERRUM Evolution, Ferrum Core, Airflow und Nexus – also kein externes Unternehmen, sondern deine persönliche Entwicklungsplattform.",
            ),
        ],
        TaskKind::FactualKnowledge => &[
            (
                "Wann wurde das fiktive Studio Sternenkiesel gegründet?",
                "Dazu habe ich keine gesicherten Angaben – das klingt nach keinem belegten Studio, also rate ich lieber nicht.",
            ),
        ],
        TaskKind::TechnicalAnalysis | TaskKind::ComplexReasoning => &[],
        TaskKind::HardwareLive | TaskKind::PersonalRecall | TaskKind::Clarification => &[],
    }
}

pub struct PromptSpec<'a> {
    pub task: TaskKind,
    pub voice: bool,
    pub personal_name: Option<&'a str>,
    pub external: bool,
    pub project_context: &'a str,
    pub personal_context: &'a str,
    pub live_context: &'a str,
}

pub struct BuiltPrompt {
    pub system: String,
    pub examples: Vec<(String, String)>,
    pub sampling: SamplingProfile,
}

/// Builds a clean, layered system prompt + task-matched German dialog examples + sampling profile.
pub fn build_prompt(spec: &PromptSpec<'_>) -> BuiltPrompt {
    let mut sampling = SamplingProfile::for_task(spec.task, spec.voice);
    // Jokes and creative requests keep their own, livelier style.
    let conversational = !spec.external && spec.task != TaskKind::HumorCreative;
    if conversational {
        sampling.temperature = sampling.temperature.min(LOCAL_TEMPERATURE);
        sampling.repeat_penalty = 1.0;
        // Room to finish the sentence; the prompt, not the limit, keeps answers short.
        sampling.max_tokens = if spec.voice { 160 } else { LOCAL_MAX_TOKENS };
    }
    let mut parts: Vec<String> = Vec::new();

    // 1. Identity. The project group is not named in small talk: the model kept bringing it up.
    parts.push(if conversational { CONVERSATION_IDENTITY } else { IDENTITY_BLOCK }.to_owned());

    // 2. Personality
    if spec.external {
        parts.push(EXTERNAL_PRIVACY_ADDON.to_owned());
    } else {
        parts.push(if conversational { LOCAL_CONVERSATION_BLOCK } else { PERSONALITY_BLOCK }.to_owned());
        if let Some(name) = spec.personal_name {
            parts.push(format!(
                "Rollenverteilung: Du bist der KI-Assistent VORTEK. Dein menschlicher Gesprächspartner heißt {name} (du bist niemals {name}) – nutze den Namen höchstens gelegentlich und nicht in jeder Antwort."
            ));
        }
    }

    // 3. Fact & epistemic rules
    if !conversational {
        parts.push(FACT_DISCIPLINE_BLOCK.to_owned());
    }

    // 4. Task guidance
    let task_hint = match spec.task {
        TaskKind::Smalltalk => "Aufgabe: Natürliches, lockeres Gespräch oder Alltagstipp. Antworte freundlich, konkret und ohne Belehrung.",
        TaskKind::HumorCreative => "Aufgabe: Humor oder kreative Idee. Liefere direkt einen echten, pointierten Witz oder kreativen Beitrag auf natürlichem Deutsch.",
        TaskKind::ProjectContext => "Aufgabe: Frage zu FERRUM-Projekten oder zur Abgrenzung von gleichnamigen externen Projekten. Nutze die verifizierten Fakten genau und klar.",
        TaskKind::FactualKnowledge => "Aufgabe: Wissensfrage. Antworte präzise und verständlich; bei unbekannten oder fiktiven Fakten sag ehrlich, dass keine gesicherten Angaben vorliegen.",
        TaskKind::TechnicalAnalysis => "Aufgabe: Technische Erklärung oder Vergleich. Erkläre klar, präzise und ohne unnötigen Ballast.",
        TaskKind::ComplexReasoning => "Aufgabe: Durchdachte Analyse oder Entwurf. Strukturiere klar, benenne Abwägungen ehrlich und trenne Fakten von Einschätzungen.",
        TaskKind::HardwareLive | TaskKind::PersonalRecall | TaskKind::Clarification => {
            "Aufgabe: Kurze, präzise Antwort auf Grundlage der verifizierten Daten."
        }
    };
    // "Structure your analysis" style hints produced lists that were read aloud and cut off.
    if !conversational || spec.task == TaskKind::ProjectContext {
        parts.push(task_hint.to_owned());
    }

    if spec.voice {
        parts.push(VOICE_STYLE_ADDON.to_owned());
    }

    // 5. Dynamic verified context (local only – never attached to external requests!)
    if !spec.external {
        let mut ctx_lines = String::new();
        if !spec.project_context.trim().is_empty() {
            ctx_lines.push_str(spec.project_context.trim());
            ctx_lines.push('\n');
        }
        if !spec.personal_context.trim().is_empty() {
            ctx_lines.push_str(spec.personal_context.trim());
            ctx_lines.push('\n');
        }
        if !spec.live_context.trim().is_empty() {
            ctx_lines.push_str(spec.live_context.trim());
            ctx_lines.push('\n');
        }
        if !ctx_lines.is_empty() {
            parts.push(format!(
                "Verifizierte Fakten (echte, bestätigte Angaben aus deinem lokalen Kontext – keine Simulation):\n{}",
                ctx_lines.trim_end()
            ));
        }
    }

    let examples = if spec.external || conversational {
        Vec::new()
    } else {
        dialog_examples(spec.task)
            .iter()
            .map(|(u, a)| ((*u).to_owned(), (*a).to_owned()))
            .collect()
    };

    BuiltPrompt {
        system: parts.join("\n\n"),
        examples,
        sampling,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_separates_layers_and_keeps_external_clean() {
        let local = build_prompt(&PromptSpec {
            task: TaskKind::ProjectContext,
            voice: false,
            personal_name: Some("Robin"),
            external: false,
            project_context: "- FERRUM LABS: Persönlicher Projektverbund.",
            personal_context: "- Profil: Robin",
            live_context: "",
        });
        assert!(local.system.contains("Verifizierte Fakten"));
        assert!(local.system.contains("FERRUM LABS"));
        assert!(local.examples.is_empty());

        let ext = build_prompt(&PromptSpec {
            task: TaskKind::TechnicalAnalysis,
            voice: false,
            personal_name: Some("Robin"),
            external: true,
            project_context: "SHOULD NOT APPEAR",
            personal_context: "SECRET",
            live_context: "TEMP",
        });
        assert!(!ext.system.contains("SHOULD NOT APPEAR"));
        assert!(!ext.system.contains("SECRET"));
        assert!(!ext.system.contains("Robin"));
        assert!(ext.examples.is_empty());
    }

    /// The unknown-knowledge sentence on its own made the 4B model refuse ordinary questions ("nothing
    /// about volcanoes") after any earlier exchange. General knowledge is exempted first, and the
    /// rule against inventing stays.
    #[test]
    fn local_conversation_answers_general_knowledge_and_still_admits_unknowns() {
        let built = build_prompt(&PromptSpec {
            task: TaskKind::FactualKnowledge,
            voice: true,
            personal_name: None,
            external: false,
            project_context: "",
            personal_context: "",
            live_context: "",
        });
        let exemption = built.system.find("Allgemeinwissen").expect("general knowledge is answered");
        let honesty = built.system.find("darüber nichts weißt").expect("unknowns are still admitted");
        assert!(exemption < honesty);
        assert!(built.system.contains("Jahreszahlen"), "no invented details");
        assert!(!built.system.contains("Kennst du etwas nicht"), "the blanket rule is gone or scoped");
    }

    #[test]
    fn local_conversation_is_short_plain_and_without_invented_history() {
        for task in [TaskKind::Smalltalk, TaskKind::ComplexReasoning, TaskKind::FactualKnowledge, TaskKind::TechnicalAnalysis] {
            let built = build_prompt(&PromptSpec {
                task,
                voice: false,
                personal_name: None,
                external: false,
                project_context: "",
                personal_context: "",
                live_context: "",
            });
            assert!(built.examples.is_empty(), "{task:?}");
            assert!(built.system.contains("ohne Listen"), "{task:?}");
            assert!(!built.system.contains("FERRUM"), "{task:?}");
            assert!(!built.system.contains("Strukturiere"), "{task:?}");
            assert!(built.sampling.temperature <= 0.3, "{task:?}");
            assert_eq!((built.sampling.repeat_penalty, built.sampling.max_tokens), (1.0, 320), "{task:?}");
        }
    }

    #[test]
    fn voice_disables_thinking_and_bounds_tokens() {
        let p = SamplingProfile::for_task(TaskKind::ComplexReasoning, true);
        assert!(!p.think);
        assert!(p.max_tokens <= 160);
        let humor = SamplingProfile::for_task(TaskKind::HumorCreative, false);
        assert!(humor.temperature >= 0.8);
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[test]
    fn the_assistant_is_vortek_from_norvak_wherever_it_speaks_for_itself() {
        for task in [TaskKind::Smalltalk, TaskKind::FactualKnowledge, TaskKind::HumorCreative] {
            let built = build_prompt(&PromptSpec {
                task,
                voice: true,
                personal_name: Some("Robin"),
                external: false,
                project_context: "",
                personal_context: "",
                live_context: "",
            });
            assert!(built.system.contains("Du bist VORTEK") && built.system.contains("NORVAK"), "{task:?}");
            assert!(!built.system.contains("JARVIS"), "{task:?}: {}", built.system);
        }
        assert!(crate::permissions::profile_answer("Wer bist du?")
            .is_some_and(|a| a.contains("VORTEK") && a.contains("NORVAK")));
    }
}
