//! The center: routing to the bell and to outside channels by the person's settings, dedupe, unread.

use std::sync::{Arc, Mutex};

use super::*;
use crate::host::BroadcastEvents;

#[derive(Debug, Default)]
struct RecordingChannel {
    delivered: Mutex<Vec<Notification>>,
}

impl NotificationChannel for RecordingChannel {
    fn name(&self) -> &'static str {
        "recording"
    }

    fn deliver(&self, notification: &Notification) {
        self.delivered.lock().unwrap().push(notification.clone());
    }
}

struct Fixture {
    center: NotificationCenter,
    channel: Arc<RecordingChannel>,
    events: tokio::sync::broadcast::Receiver<crate::host::HostEvent>,
    db: Arc<Database>,
}

fn fixture() -> Fixture {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let broadcast = BroadcastEvents::new();
    let events = broadcast.subscribe();
    let center = NotificationCenter::new(db.clone(), EventHandle::new(Arc::new(broadcast)));
    let channel = Arc::new(RecordingChannel::default());
    center.add_channel(channel.clone());
    Fixture { center, channel, events, db }
}

fn draft(kind: NotificationKind) -> NotificationDraft {
    NotificationDraft::new(kind, Severity::Info, "Title", "Body")
}

fn delivered(fixture: &Fixture) -> usize {
    fixture.channel.delivered.lock().unwrap().len()
}

fn set(fixture: &Fixture, kind: NotificationKind, inbox: bool, system: bool) {
    NotificationPreferences::save_choice(&fixture.db, kind, ChannelChoice { inbox, system }).unwrap();
}

#[test]
fn a_failure_reaches_the_bell_and_the_outside_channel_by_default() {
    let fixture = fixture();
    let published = fixture.center.publish(draft(NotificationKind::RunFailed)).unwrap();
    assert!(!published.is_read);
    assert_eq!(fixture.center.unread_count().unwrap(), 1);
    assert_eq!(delivered(&fixture), 1);
}

#[test]
fn routine_news_stays_in_the_bell() {
    let fixture = fixture();
    fixture.center.publish(draft(NotificationKind::RunFinished)).unwrap();
    assert_eq!(fixture.center.unread_count().unwrap(), 1);
    assert_eq!(delivered(&fixture), 0);
}

#[test]
fn a_kind_switched_off_everywhere_is_dropped() {
    let fixture = fixture();
    set(&fixture, NotificationKind::RunFailed, false, false);
    assert!(fixture.center.publish(draft(NotificationKind::RunFailed)).is_none());
    assert_eq!(fixture.center.unread_count().unwrap(), 0);
    assert_eq!(delivered(&fixture), 0);
}

#[test]
fn outside_only_is_delivered_without_a_row_or_an_event() {
    let mut fixture = fixture();
    set(&fixture, NotificationKind::Credit, false, true);
    fixture.center.publish(draft(NotificationKind::Credit)).unwrap();
    assert_eq!(fixture.center.unread_count().unwrap(), 0);
    assert_eq!(delivered(&fixture), 1);
    assert!(fixture.events.try_recv().is_err());
}

#[test]
fn bell_only_is_stored_and_announced_with_the_unread_number() {
    let mut fixture = fixture();
    set(&fixture, NotificationKind::Credit, true, false);
    fixture.center.publish(draft(NotificationKind::Credit)).unwrap();
    assert_eq!(delivered(&fixture), 0);
    let event = fixture.events.try_recv().unwrap();
    assert_eq!(&*event.name, NOTIFICATION_EVENT);
    let payload: serde_json::Value = serde_json::from_str(&event.data).unwrap();
    assert_eq!(payload["unreadCount"], 1);
    assert_eq!(payload["added"]["kind"], "credit");
}

#[test]
fn a_repeated_thing_keeps_one_unread_row_and_is_delivered_once() {
    let fixture = fixture();
    let first = fixture.center.publish(draft(NotificationKind::Credit).with_dedupe_key("credit:low")).unwrap();
    let again = NotificationDraft::new(NotificationKind::Credit, Severity::Error, "Empty", "No credit left")
        .with_dedupe_key("credit:low");
    let second = fixture.center.publish(again).unwrap();
    assert_eq!(first.id, second.id);
    assert_eq!(second.title, "Empty");
    assert_eq!(fixture.center.unread_count().unwrap(), 1);
    assert_eq!(delivered(&fixture), 1);
    // Once it was read, the same thing is news again.
    fixture.center.mark_all_read().unwrap();
    fixture.center.publish(draft(NotificationKind::Credit).with_dedupe_key("credit:low")).unwrap();
    assert_eq!(fixture.center.unread_count().unwrap(), 1);
    assert_eq!(delivered(&fixture), 2);
}

#[test]
fn reading_updates_the_unread_number_and_tells_the_windows() {
    let mut fixture = fixture();
    let first = fixture.center.publish(draft(NotificationKind::RunFinished)).unwrap();
    fixture.center.publish(draft(NotificationKind::RunFinished)).unwrap();
    while fixture.events.try_recv().is_ok() {}
    assert_eq!(fixture.center.mark_read(&[first.id]).unwrap(), 1);
    let event = fixture.events.try_recv().unwrap();
    let payload: serde_json::Value = serde_json::from_str(&event.data).unwrap();
    assert_eq!((payload["unreadCount"].as_u64(), payload["added"].is_null()), (Some(1), true));
    assert_eq!(fixture.center.mark_all_read().unwrap(), 0);
    assert_eq!(fixture.center.clear_read().unwrap(), 0);
    assert!(fixture.center.list(false, 10).unwrap().is_empty());
}

#[test]
fn the_test_notification_goes_to_the_channels_whatever_the_settings() {
    let fixture = fixture();
    for kind in NotificationKind::ALL {
        set(&fixture, kind, false, false);
    }
    assert_eq!(fixture.center.send_test("Hello", "It works"), 1);
    assert_eq!(delivered(&fixture), 1);
    assert_eq!(fixture.center.unread_count().unwrap(), 0);
}
