//! HF02/R2: one case table, judged by the real dialogue planner and the real chat permit.
//! A correct classification is not enough: every row states where the turn has to end up.

use super::{Dialogue, Plan};
use ferrum_jarvis::{awareness, permissions::chat_permit};

const CASES: &str = include_str!("../tests/data/hf02_routing.tsv");

fn turn(d: &mut Dialogue, q: &str) -> Plan {
    d.plan(q, awareness::classify(q))
}

/// Where a turn ends: the plan, and for a chat plan what evolution.rs does with it next.
fn outcome(plan: &Plan, q: &str) -> String {
    match plan {
        Plan::Live(i, _) | Plan::LiveAssess(i) => format!("live:{i:?}"),
        Plan::Recall(canonical) => {
            let part = [
                ("vram", "vram"),
                (" ram ", "ram"),
                ("grafikkarte", "gpu"),
                ("prozessor", "cpu"),
                ("mainboard", "board"),
                ("kühlung", "cooling"),
            ]
            .iter()
            .find(|(word, _)| canonical.contains(word))
            .map_or(*canonical, |(_, part)| part);
            format!("recall:{part}")
        }
        Plan::Clarify(_) => "clarify".into(),
        Plan::Known(key) => format!("known:{key}"),
        Plan::Chat => match awareness::capability(awareness::classify(q)) {
            Some(_) => format!("live:{:?}", awareness::classify(q)),
            None if chat_permit(q, true).is_some() => "chat".into(),
            None => "denied".into(),
        },
    }
}

fn matches_expected(expected: &str, got: &str) -> bool {
    expected == got || expected == "live" && got.starts_with("live:")
}

#[test]
fn every_case_reaches_the_expected_route() {
    let mut failures = vec![];
    let mut count = 0;
    for line in CASES
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let [category, expected, before, q] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("bad row: {line}");
        };
        count += 1;
        let mut d = Dialogue::default();
        if before != "-" {
            turn(&mut d, before);
        }
        let plan = turn(&mut d, q);
        let got = outcome(&plan, q);
        if !matches_expected(expected, &got) {
            failures.push(format!(
                "[{category}] {q} (after: {before}): expected {expected}, got {got}"
            ));
        }
        // What is not conversation must not receive a model permit either, whoever asks for one.
        if before == "-" && expected != "chat" && chat_permit(q, true).is_some() {
            failures.push(format!(
                "[{category}] {q}: chat permit for a {expected} turn"
            ));
        }
    }
    println!("{count} cases, {} failures", failures.len());
    assert!(count >= 100, "{count}");
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Components, sentence shapes, restrictions and punctuation combined, so that the rule is tested
/// and not a list of sentences.
#[test]
fn restrictions_and_word_order_never_turn_a_value_question_into_conversation() {
    let parts = [
        ("gpu", "Gpu"),
        ("grafikkarte", "Gpu"),
        ("cpu", "Cpu"),
        ("prozessor", "Cpu"),
    ];
    let frames = [
        ("wie warm ist meine {}", "Temp"),
        ("meine {} ist wie warm", "Temp"),
        ("wie ist die temperatur meiner {}", "Temp"),
        ("meine {}, wie ist ihre temperatur", "Temp"),
        ("sag mir die temperatur meiner {}", "Temp"),
        ("meine {} temperatur würde mich interessieren", "Temp"),
        ("wie hoch ist die auslastung meiner {}", ""),
        ("meine {} ist wie stark ausgelastet", ""),
    ];
    let tails = [
        "",
        " gerade",
        " auch wenn ich nichts spiele",
        " obwohl ich nichts mache",
        " wenn ich nur surfe",
        " bei einem spiel",
        " weil sie gestern so laut war",
    ];
    let mut failures = vec![];
    let mut count = 0;
    for (word, chip) in parts {
        for (frame, suffix) in frames {
            for tail in tails {
                let base = format!("{}{tail}", frame.replace("{}", word));
                for q in [base.clone(), format!("{base}?"), format!("Jarvis, {base}.")] {
                    count += 1;
                    let got = outcome(&turn(&mut Dialogue::default(), &q), &q);
                    let expected = format!("live:{chip}{suffix}");
                    if got != expected || chat_permit(&q, true).is_some() {
                        failures.push(format!("{q}: expected {expected}, got {got}"));
                    }
                }
            }
        }
    }
    println!("{count} combinations, {} failures", failures.len());
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

mod hf03 {
    include!("../tests/data/hf03_cases.rs");
}

/// HF03: nominal and elliptical forms, units, follow-ups, refusals and hypotheticals.
#[test]
fn generated_variations_never_leave_a_local_question_to_the_model() {
    let mut failures = vec![];
    let cases = hf03::cases();
    for case in &cases {
        let mut d = Dialogue::default();
        if let Some(before) = case.before {
            turn(&mut d, before);
        }
        let got = outcome(&turn(&mut d, &case.text), &case.text);
        let permitted = case.before.is_none() && chat_permit(&case.text, true).is_some();
        let local = !matches!(case.want, hf03::Want::Talk | hf03::Want::Unread);
        if !hf03::holds(case.want, &got, true) || local && permitted {
            failures.push(format!(
                "[{}] {} (after: {:?}): want {:?}, got {got}, permit {permitted}",
                case.group, case.text, case.before, case.want
            ));
        }
    }
    println!("{} generated cases, {} failures", cases.len(), failures.len());
    assert!(cases.len() >= 600, "{}", cases.len());
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
