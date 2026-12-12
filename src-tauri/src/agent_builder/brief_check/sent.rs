//! What the check has already sent to the builder, kept with the agent, so a check after a chat change sends only what
//! is new (item 374, round 3).
//!
//! Round 3's good agent kept September's concept tables, its raw ratios and two other brands from the build on. Each
//! check after a chat change sent all of them to the builder again, three or four Sonnet repairs each time (Rp 15,597
//! and Rp 14,015), and none of them was fixed. A failure the check has reported (and sent) before, with the same
//! reason, that has not passed since, is now held after a change: it is in the chat's note and not sent again. A
//! failure that is new, or that comes back after it passed once, is sent.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::program::Verdict;
use crate::storage::Database;

/// Agent setting of the failures sent to the builder, by item id.
pub(crate) const SETTING_KEY: &str = "check_sent_failures";

/// One failure the check sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Sent {
    /// The reason the check gave, as written.
    reason: String,
    /// The item passed in a later check (a failure after that is sent again).
    fixed: bool,
}

fn load(db: &Database, agent_id: &str) -> BTreeMap<String, Sent> {
    db.get_agent_setting(agent_id, SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

fn same_reason(left: &str, right: &str) -> bool {
    left.split_whitespace().eq(right.split_whitespace())
}

/// `verdicts` without the failures sent before with the same reason and not fixed since, and those failures.
pub(crate) fn hold_known(db: &Database, agent_id: &str, verdicts: Vec<Verdict>) -> (Vec<Verdict>, Vec<Verdict>) {
    let sent = load(db, agent_id);
    verdicts.into_iter().partition(|verdict| {
        verdict.pass
            || sent.get(&verdict.id).is_none_or(|before| before.fixed || !same_reason(&before.reason, &verdict.reason))
    })
}

/// Keeps what a check ended with: its failures as sent (a failure held as known stays as it was), and the items that
/// passed as fixed.
pub(crate) fn record(db: &Database, agent_id: &str, verdicts: &[Verdict]) {
    let mut sent = load(db, agent_id);
    for verdict in verdicts {
        if verdict.pass {
            if let Some(before) = sent.get_mut(&verdict.id) {
                before.fixed = true;
            }
        } else {
            sent.insert(verdict.id.clone(), Sent { reason: verdict.reason.clone(), fixed: false });
        }
    }
    match serde_json::to_value(&sent) {
        Ok(value) => {
            if let Err(error) = db.set_agent_setting(agent_id, SETTING_KEY, &value) {
                log::warn!("could not keep what the check sent for agent {agent_id}: {error}");
            }
        }
        Err(error) => log::warn!("could not write what the check sent for agent {agent_id}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::{AgentKind, NewAgent};

    fn verdict(id: &str, pass: bool, reason: &str) -> Verdict {
        Verdict { id: id.into(), pass, reason: reason.into() }
    }

    /// Round 3's good agent: the build's check sent the stale tables, the raw ratios and the other brands. After turn
    /// 2 the same three are held; a failure new in turn 2 is sent; the ratios pass in turn 3 and come back in turn 4:
    /// sent again.
    #[test]
    fn a_failure_sent_before_is_held_after_a_change_and_a_new_or_returning_one_is_sent() {
        let db = Database::open_in_memory().unwrap();
        let agent = db
            .create_agent(NewAgent {
                name: "CRM".into(),
                kind: AgentKind::Task,
                description: "report".into(),
                flow_yaml: "graph: {}".into(),
            })
            .unwrap();
        let tables = "the tables of slides 2, 5, 8, 11, 14 still show last period's figures";
        let ratios = "a rate is written as a raw ratio, not as a percentage: \"rate: 0.295\" on slide 4";
        let brands = "the result names items of other brands than Aurora Run: Pinewood (\"Pinewood\")";
        record(
            &db,
            &agent.id,
            &[
                verdict("app_fresh_figures", false, tables),
                verdict("app_rate_format", false, ratios),
                verdict("app_one_scope", false, brands),
                verdict("run", true, ""),
            ],
        );

        let turn2 = vec![
            verdict("app_fresh_figures", false, tables),
            verdict("app_rate_format", false, ratios),
            verdict("app_one_scope", false, brands),
            verdict("app_money_currency", false, "\"USD 720,695,525.30\" on slide 2"),
            verdict("run", true, ""),
        ];
        let (send, known) = hold_known(&db, &agent.id, turn2);
        let ids = |verdicts: &[Verdict]| verdicts.iter().map(|verdict| verdict.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&known), ["app_fresh_figures", "app_rate_format", "app_one_scope"]);
        assert_eq!(ids(&send), ["app_money_currency", "run"]);

        // A failure with another reason is a new one: sent.
        let other = vec![verdict("app_fresh_figures", false, "slide 1 still names last period (\"September 2026\")")];
        assert_eq!(ids(&hold_known(&db, &agent.id, other).0), ["app_fresh_figures"]);

        // Turn 3: the ratios pass. Turn 4: they fail again with the same reason, and are sent again.
        record(&db, &agent.id, &[verdict("app_rate_format", true, "")]);
        let (send, known) = hold_known(&db, &agent.id, vec![verdict("app_rate_format", false, ratios)]);
        assert_eq!(ids(&send), ["app_rate_format"]);
        assert!(known.is_empty());
    }
}
