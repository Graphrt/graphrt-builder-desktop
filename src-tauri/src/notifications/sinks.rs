//! Producers that sit in front of other event sinks: runs and chat hand-overs. Each passes
//! every event on unchanged and, when one needs a person, publishes a notification. They live
//! here (not in `desktop`) because Graphrt Studio's browsers get them too.

use std::sync::Arc;

use super::{NotificationCenter, NotificationDraft, NotificationKind, NotificationTarget, Severity};
use crate::conversations::channel::TEST_CHANNEL;
use crate::conversations::models::ConversationStatus;
use crate::conversations::{ConversationEventKind, ConversationEventPayload, ConversationEventSink};
use crate::desktop::app_settings::AppSettings;
use crate::desktop::ui_language::UiStrings;
use crate::engine::{RunEventPayload, RunEventSink};
use crate::storage::models::{Run, RunStatus, RunTrigger};
use crate::storage::Database;

/// Forwards every run event to `inner`, and tells people when a run finished, failed or waits
/// for an approval. Test runs (the builder's "Test" button) say nothing: the person is watching.
#[derive(Debug)]
pub struct RunNotifyingSink {
    inner: Arc<dyn RunEventSink>,
    center: Arc<NotificationCenter>,
    db: Arc<Database>,
}

impl RunNotifyingSink {
    pub fn new(inner: Arc<dyn RunEventSink>, center: Arc<NotificationCenter>, db: Arc<Database>) -> Self {
        Self { inner, center, db }
    }

    /// What the run did not finish, from its events; nothing when they cannot be read.
    fn partial_of(&self, run_id: &str) -> Vec<crate::run_summary::PartialFailure> {
        match self.db.list_run_events(run_id) {
            Ok(records) => {
                let events: Vec<serde_json::Value> = records.into_iter().map(|record| record.event).collect();
                crate::run_summary::partial_failures(&events)
            }
            Err(error) => {
                log::warn!("not reading what run {run_id} did not finish: {error}");
                Vec::new()
            }
        }
    }

    fn draft_for(&self, payload: &RunEventPayload) -> Option<NotificationDraft> {
        if !is_outcome_status_change(payload) {
            return None;
        }
        let run = match self.db.get_run(&payload.run_id) {
            Ok(run) => run,
            Err(error) => {
                log::warn!("not notifying about run {}: {error}", payload.run_id);
                return None;
            }
        };
        if run.trigger == RunTrigger::Test {
            return None;
        }
        let strings = AppSettings::load_or_default(&self.db).ui_strings();
        let agent_name = self
            .db
            .get_agent(&payload.agent_id)
            .map(|agent| agent.name)
            .unwrap_or_else(|_| strings.unknown_agent().into());
        // A scheduled run that succeeded with items that failed says so (its status is `succeeded` and says nothing).
        let partial = if payload.status == RunStatus::Succeeded { self.partial_of(&run.id) } else { Vec::new() };
        let mut run = run;
        // The stored sentence of a closed model is English: the failed run page's title and first step are in the
        // person's language.
        if run.error_type.as_deref() == Some(crate::agent_graph::closing_models::CLOSED_MODEL_ERROR_TYPE) {
            if let Ok(report) = crate::problems::failed_run_report(&self.db, &run.id) {
                let next = report.fix_steps.first().map(|step| format!(" {step}.")).unwrap_or_default();
                run.error_message = Some(format!("{}.{next}", report.title));
            }
        }
        Some(describe_run(strings, &agent_name, &run, payload.status, &partial))
    }
}

impl RunEventSink for RunNotifyingSink {
    fn send(&self, payload: RunEventPayload) {
        let draft = self.draft_for(&payload);
        self.inner.send(payload);
        if let Some(draft) = draft {
            self.center.publish(draft);
        }
    }
}

/// True for the one `status_changed` event of a run reaching `Paused`, `Failed` or `Succeeded`.
fn is_outcome_status_change(payload: &RunEventPayload) -> bool {
    let is_status_change = payload.event.get("type").and_then(|kind| kind.as_str()) == Some("status_changed");
    is_status_change && matches!(payload.status, RunStatus::Paused | RunStatus::Failed | RunStatus::Succeeded)
}

/// "Maps leads to WhatsApp needs your approval" / "... failed" / "... finished".
fn describe_run(
    strings: UiStrings,
    agent_name: &str,
    run: &Run,
    status: RunStatus,
    partial: &[crate::run_summary::PartialFailure],
) -> NotificationDraft {
    let target = NotificationTarget::Run { agent_id: run.agent_id.clone(), run_id: run.id.clone() };
    match status {
        RunStatus::Paused => {
            let waiting_count = run.pause_reasons.as_ref().and_then(|reasons| reasons.as_array()).map_or(1, Vec::len);
            let body = if waiting_count > 1 {
                strings.items_waiting_body(waiting_count)
            } else {
                strings.review_before_sending_body().to_owned()
            };
            NotificationDraft::new(
                NotificationKind::ApprovalNeeded,
                Severity::Warning,
                strings.needs_approval_title(agent_name),
                body,
            )
            .with_target(target)
        }
        RunStatus::Failed => {
            let body = run.error_message.as_deref().map_or_else(
                || strings.see_what_went_wrong_body().to_owned(),
                crate::agent_graph::closing_models::without_bad_request_label,
            );
            NotificationDraft::new(NotificationKind::RunFailed, Severity::Error, strings.failed_title(agent_name), body)
                .with_target(target)
        }
        RunStatus::Succeeded if !partial.is_empty() => {
            let first = partial.first().map(|failure| strings.partial_body(failure)).unwrap_or_default();
            let body = if partial.len() > 1 { format!("{first} (+{})", partial.len() - 1) } else { first };
            NotificationDraft::new(
                NotificationKind::RunFinished,
                Severity::Warning,
                strings.finished_in_part_title(agent_name),
                body,
            )
            .with_target(target)
        }
        _ => NotificationDraft::new(
            NotificationKind::RunFinished,
            Severity::Success,
            strings.finished_title(agent_name),
            strings.see_the_result_body(),
        )
        .with_target(target),
    }
}

/// Forwards conversation events to `inner` and tells people when a chatbot hands a customer over.
/// Chats of the in-app "Try it" panel say nothing.
#[derive(Debug)]
pub struct ChatNotifyingSink {
    inner: Arc<dyn ConversationEventSink>,
    center: Arc<NotificationCenter>,
    db: Arc<Database>,
}

impl ChatNotifyingSink {
    pub fn new(inner: Arc<dyn ConversationEventSink>, center: Arc<NotificationCenter>, db: Arc<Database>) -> Self {
        Self { inner, center, db }
    }

    fn draft_for(&self, payload: &ConversationEventPayload) -> Option<NotificationDraft> {
        let is_handoff =
            payload.kind == ConversationEventKind::StatusChanged && payload.status == ConversationStatus::WaitingForYou;
        if !is_handoff {
            return None;
        }
        let strings = AppSettings::load_or_default(&self.db).ui_strings();
        let conversation = match self.db.get_conversation(&payload.conversation_id) {
            Ok(conversation) => conversation,
            Err(error) => {
                log::warn!("not notifying about conversation {}: {error}", payload.conversation_id);
                return None;
            }
        };
        if conversation.channel == TEST_CHANNEL {
            return None;
        }
        let agent_name = self
            .db
            .get_agent(&payload.agent_id)
            .map(|agent| agent.name)
            .unwrap_or_else(|_| strings.unknown_chatbot().into());
        let body = match conversation.last_message_text.filter(|text| !text.trim().is_empty()) {
            Some(last_message) => format!("{}: {last_message}", conversation.customer_name),
            None => strings.customer_waiting_body(&conversation.customer_name),
        };
        Some(
            NotificationDraft::new(
                NotificationKind::ChatHandoff,
                Severity::Warning,
                strings.chat_needs_you_title(&agent_name),
                body,
            )
            .with_target(NotificationTarget::Inbox),
        )
    }
}

impl ConversationEventSink for ChatNotifyingSink {
    fn send(&self, payload: ConversationEventPayload) {
        let draft = self.draft_for(&payload);
        self.inner.send(payload);
        if let Some(draft) = draft {
            self.center.publish(draft);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::conversations::models::NewConversation;
    use crate::host::{BroadcastEvents, EventHandle};
    use crate::notifications::{Notification, NotificationChannel};
    use crate::storage::models::{AgentKind, NewAgent};

    #[derive(Debug, Default)]
    struct Forwarded {
        runs: Mutex<usize>,
        chats: Mutex<usize>,
    }

    impl RunEventSink for Forwarded {
        fn send(&self, _payload: RunEventPayload) {
            *self.runs.lock().unwrap() += 1;
        }
    }

    impl ConversationEventSink for Forwarded {
        fn send(&self, _payload: ConversationEventPayload) {
            *self.chats.lock().unwrap() += 1;
        }
    }

    #[derive(Debug, Default)]
    struct Outside {
        shown: Mutex<Vec<Notification>>,
    }

    impl NotificationChannel for Outside {
        fn name(&self) -> &'static str {
            "outside"
        }

        fn deliver(&self, notification: &Notification) {
            self.shown.lock().unwrap().push(notification.clone());
        }
    }

    struct Fixture {
        db: Arc<Database>,
        center: Arc<NotificationCenter>,
        forwarded: Arc<Forwarded>,
        outside: Arc<Outside>,
        agent_id: String,
    }

    fn fixture(kind: AgentKind) -> Fixture {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let center = Arc::new(NotificationCenter::new(db.clone(), EventHandle::new(Arc::new(BroadcastEvents::new()))));
        let outside = Arc::new(Outside::default());
        center.add_channel(outside.clone());
        let agent = db
            .create_agent(NewAgent {
                name: "Maps leads to WhatsApp".into(),
                kind,
                description: "Find cafes".into(),
                flow_yaml: "nodes: []".into(),
            })
            .unwrap();
        Fixture { db, center, forwarded: Arc::new(Forwarded::default()), outside, agent_id: agent.id }
    }

    impl Fixture {
        fn run_sink(&self) -> RunNotifyingSink {
            RunNotifyingSink::new(self.forwarded.clone(), self.center.clone(), self.db.clone())
        }

        fn run_payload(&self, run: &Run, status: RunStatus, event_type: &str) -> RunEventPayload {
            RunEventPayload {
                run_id: run.id.clone(),
                agent_id: run.agent_id.clone(),
                seq: 1,
                status,
                event: json!({"type": event_type}),
            }
        }

        fn inbox(&self) -> Vec<Notification> {
            self.center.list(false, 50).unwrap()
        }
    }

    #[test]
    fn a_run_waiting_for_approval_reaches_the_bell_and_outside() {
        let fixture = fixture(AgentKind::Task);
        let run = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Schedule).unwrap();
        let reasons = json!([{"node_id": "approve"}, {"node_id": "approve"}, {"node_id": "approve"}]);
        fixture.db.mark_run_paused(&run.id, "{}", &reasons).unwrap();

        fixture.run_sink().send(fixture.run_payload(&run, RunStatus::Paused, "status_changed"));

        let inbox = fixture.inbox();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].kind, NotificationKind::ApprovalNeeded);
        assert_eq!(inbox[0].title, "Maps leads to WhatsApp needs your approval");
        assert!(inbox[0].body.starts_with("3 items"));
        assert_eq!(inbox[0].target, NotificationTarget::Run { agent_id: fixture.agent_id.clone(), run_id: run.id });
        assert_eq!(fixture.outside.shown.lock().unwrap().len(), 1);
        assert_eq!(*fixture.forwarded.runs.lock().unwrap(), 1, "the payload is forwarded");
    }

    #[test]
    fn a_failed_run_says_why() {
        let fixture = fixture(AgentKind::Task);
        let run = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Manual).unwrap();
        fixture.db.finish_run(&run.id, RunStatus::Failed, None, Some("Gmail said no")).unwrap();

        fixture.run_sink().send(fixture.run_payload(&run, RunStatus::Failed, "status_changed"));

        let inbox = fixture.inbox();
        assert_eq!((inbox[0].kind, inbox[0].severity), (NotificationKind::RunFailed, Severity::Error));
        assert_eq!(
            (inbox[0].title.as_str(), inbox[0].body.as_str()),
            ("Maps leads to WhatsApp failed", "Gmail said no")
        );
    }

    #[test]
    fn a_failed_run_on_an_unknown_model_is_no_bad_request() {
        let fixture = fixture(AgentKind::Task);
        let run = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Manual).unwrap();
        let stored = "model_bad_request: bad request: The model `gpt-4o-mni` does not exist";
        fixture.db.finish_run(&run.id, RunStatus::Failed, None, Some(stored)).unwrap();

        fixture.run_sink().send(fixture.run_payload(&run, RunStatus::Failed, "status_changed"));

        assert_eq!(fixture.inbox()[0].body, "The model `gpt-4o-mni` does not exist");
    }

    #[test]
    fn a_finished_run_stays_in_the_bell_by_default() {
        let fixture = fixture(AgentKind::Task);
        let run = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Schedule).unwrap();
        fixture.db.finish_run(&run.id, RunStatus::Succeeded, None, None).unwrap();

        fixture.run_sink().send(fixture.run_payload(&run, RunStatus::Succeeded, "status_changed"));

        assert_eq!(fixture.inbox()[0].kind, NotificationKind::RunFinished);
        assert!(fixture.outside.shown.lock().unwrap().is_empty());
    }

    #[test]
    fn a_scheduled_run_that_succeeded_with_items_that_failed_says_so_and_a_clean_one_does_not() {
        let fixture = fixture(AgentKind::Task);
        let partial = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Schedule).unwrap();
        // Item 378's uc07 (rerun 10): two of five items failed in an iteration that went on.
        for line in include_str!("../../fixtures/run-events/item378-rerun10-uc07-two-of-five.jsonl").lines() {
            fixture.db.append_run_event(&partial.id, &serde_json::from_str(line).unwrap()).unwrap();
        }
        fixture.db.finish_run(&partial.id, RunStatus::Succeeded, None, None).unwrap();
        fixture.run_sink().send(fixture.run_payload(&partial, RunStatus::Succeeded, "status_changed"));

        let clean = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Schedule).unwrap();
        fixture.db.finish_run(&clean.id, RunStatus::Succeeded, None, None).unwrap();
        fixture.run_sink().send(fixture.run_payload(&clean, RunStatus::Succeeded, "status_changed"));

        let inbox = fixture.inbox();
        let (clean_note, partial_note) = (&inbox[0], &inbox[1]);
        assert_eq!(clean_note.title, "Maps leads to WhatsApp finished");
        assert_eq!(clean_note.severity, Severity::Success);
        assert_eq!(partial_note.title, "Maps leads to WhatsApp finished in part");
        assert_eq!(partial_note.severity, Severity::Warning);
        assert!(partial_note.body.starts_with("2 of 5 items failed at "), "{}", partial_note.body);
        assert!(partial_note.body.ends_with("missing output `our_price`"), "{}", partial_note.body);
    }

    #[test]
    fn it_uses_the_stored_language() {
        let fixture = fixture(AgentKind::Task);
        AppSettings { language: Some(crate::desktop::ui_language::UiLanguage::Id), ..AppSettings::default() }
            .save(&fixture.db)
            .unwrap();
        let run = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Manual).unwrap();
        fixture.db.finish_run(&run.id, RunStatus::Failed, None, None).unwrap();

        fixture.run_sink().send(fixture.run_payload(&run, RunStatus::Failed, "status_changed"));

        let inbox = fixture.inbox();
        assert_eq!(inbox[0].title, "Maps leads to WhatsApp gagal");
        assert_eq!(inbox[0].body, "Klik untuk melihat apa yang salah");
    }

    #[test]
    fn other_events_statuses_and_test_runs_are_only_forwarded() {
        let fixture = fixture(AgentKind::Task);
        let run = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Schedule).unwrap();
        let sink = fixture.run_sink();
        sink.send(fixture.run_payload(&run, RunStatus::Running, "status_changed"));
        sink.send(fixture.run_payload(&run, RunStatus::Aborted, "status_changed"));
        // The graphrt `run_failed` event itself is followed by `status_changed`; only that one counts.
        sink.send(fixture.run_payload(&run, RunStatus::Failed, "run_failed"));
        let test_run = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Test).unwrap();
        sink.send(fixture.run_payload(&test_run, RunStatus::Failed, "status_changed"));

        assert!(fixture.inbox().is_empty());
        assert_eq!(*fixture.forwarded.runs.lock().unwrap(), 4);
    }

    #[test]
    fn switching_a_kind_off_silences_only_that_kind() {
        let fixture = fixture(AgentKind::Task);
        crate::notifications::NotificationPreferences::save_choice(
            &fixture.db,
            NotificationKind::ApprovalNeeded,
            crate::notifications::ChannelChoice { inbox: false, system: false },
        )
        .unwrap();
        let run = fixture.db.insert_run(&fixture.agent_id, 1, RunTrigger::Schedule).unwrap();
        let sink = fixture.run_sink();
        sink.send(fixture.run_payload(&run, RunStatus::Paused, "status_changed"));
        sink.send(fixture.run_payload(&run, RunStatus::Failed, "status_changed"));
        let kinds: Vec<_> = fixture.inbox().into_iter().map(|notification| notification.kind).collect();
        assert_eq!(kinds, [NotificationKind::RunFailed]);
    }

    fn chat_payload(fixture: &Fixture, channel: &str, kind: ConversationEventKind) -> ConversationEventPayload {
        let conversation = fixture
            .db
            .insert_conversation(&NewConversation {
                agent_id: fixture.agent_id.clone(),
                channel: channel.into(),
                customer_name: "[CUSTOMER NAME]".into(),
                customer_handle: "[HANDLE]".into(),
                origin: None,
            })
            .unwrap();
        ConversationEventPayload {
            kind,
            conversation_id: conversation.id,
            agent_id: fixture.agent_id.clone(),
            status: ConversationStatus::WaitingForYou,
            message: None,
            draft: None,
        }
    }

    #[test]
    fn a_chat_handoff_lands_in_the_bell_and_opens_the_inbox() {
        let fixture = fixture(AgentKind::Chatbot);
        let sink = ChatNotifyingSink::new(fixture.forwarded.clone(), fixture.center.clone(), fixture.db.clone());
        sink.send(chat_payload(&fixture, "whatsapp", ConversationEventKind::StatusChanged));
        let inbox = fixture.inbox();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].title, "Maps leads to WhatsApp needs you in a chat");
        assert_eq!(inbox[0].body, "[CUSTOMER NAME] is waiting for your reply");
        assert_eq!(inbox[0].target, NotificationTarget::Inbox);
        assert!(fixture.outside.shown.lock().unwrap().is_empty(), "chat hand-overs stay in the bell by default");
        assert_eq!(*fixture.forwarded.chats.lock().unwrap(), 1);
    }

    #[test]
    fn test_chats_and_other_chat_events_say_nothing() {
        let fixture = fixture(AgentKind::Chatbot);
        let sink = ChatNotifyingSink::new(fixture.forwarded.clone(), fixture.center.clone(), fixture.db.clone());
        sink.send(chat_payload(&fixture, TEST_CHANNEL, ConversationEventKind::StatusChanged));
        sink.send(chat_payload(&fixture, "whatsapp", ConversationEventKind::MessageAdded));
        assert!(fixture.inbox().is_empty());
        assert_eq!(*fixture.forwarded.chats.lock().unwrap(), 2);
    }
}
