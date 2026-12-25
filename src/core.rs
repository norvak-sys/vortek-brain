use crate::{
    context::{Context, Scenario, Trust},
    conversation::{self, Intent},
    permissions::{self, Level, Request},
    providers::Provider,
    tools,
};
use std::{cell::RefCell, collections::VecDeque, time::Instant};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Answer,
    Denied,
    ProviderFailure,
}
#[derive(Debug)]
pub struct Reply {
    pub decision: Decision,
    pub text: String,
    pub trust: Option<Trust>,
}
/// Session-only audit. No free text, inputs, sensor values or persistent storage.
#[derive(Clone, Copy, Debug)]
pub struct Audit {
    pub at: Instant,
    pub intent: Intent,
    pub level: Option<Level>,
    pub outcome: Decision,
}
pub struct Assistant<P> {
    audit: RefCell<VecDeque<Audit>>,
    provider: P,
    context: Context,
}
impl<P: Provider> Assistant<P> {
    pub fn new(provider: P, scenario: Scenario) -> Self {
        Self {
            provider,
            audit: RefCell::new(VecDeque::with_capacity(32)),
            context: scenario.snapshot(),
        }
    }
    pub fn ask(&self, line: &str) -> Reply {
        let intent = conversation::parse(line);
        let reply = self.resolve(intent);
        let level = match intent {
            Intent::Unknown => None,
            Intent::Hello | Intent::Help => Some(Level::Chat),
            _ => Some(Level::Read),
        };
        let mut history = self.audit.borrow_mut();
        if history.len() == 32 {
            history.pop_front();
        }
        history.push_back(Audit {
            at: Instant::now(),
            intent,
            level,
            outcome: reply.decision,
        });
        reply
    }
    pub fn audit(&self) -> Vec<Audit> {
        self.audit.borrow().iter().copied().collect()
    }
    fn resolve(&self, intent: Intent) -> Reply {
        let (level, operation) = match intent {
            Intent::Hello | Intent::Help => (Level::Chat, "chat"),
            _ => (Level::Read, "synthetic.status"),
        };
        let Some(permit) = permissions::authorize(
            intent,
            Request {
                operation,
                level,
                version: 1,
                extra_fields: 0,
            },
        ) else {
            return Reply{
decision:Decision::Denied,
text:"Abgelehnt. Nur bekannte Fragen zu Testdaten sind erlaubt. Hilfe zeigt die Themen.".into(),
trust:None
};
        };
        if self.provider.respond(intent) != Ok(intent) {
            return Reply {
                decision: Decision::ProviderFailure,
                text: "Simulation fehlgeschlagen. Keine Daten ausgegeben.".into(),
                trust: None,
            };
        }
        Reply {
            decision: Decision::Answer,
            text: tools::answer(permit, &self.context),
            trust: (level == Level::Read).then_some(self.context.trust()),
        }
    }
}
