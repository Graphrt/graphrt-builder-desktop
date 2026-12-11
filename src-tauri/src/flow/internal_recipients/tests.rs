use serde_json::json;

use super::*;

fn team() -> InternalRecipients {
    InternalRecipients::parse(["acme.test", "owner@gmail.com", "#finance", "+62 812-3456-7890", "-100200300"])
        .expect("valid entries")
}

fn inside(kind: &str, config: serde_json::Value) -> bool {
    team().stays_inside(kind, config.as_object().expect("a step's config"))
}

#[test]
fn entries_are_normalized_and_each_one_is_kept_once() {
    let list = InternalRecipients::parse([" @ACME.test ", "acme.test", "Ana@Acme.test", "", "#Finance"]).unwrap();
    assert_eq!(list.entries(), ["@acme.test", "ana@acme.test", "#finance"]);
    assert_eq!(team().entries(), ["@acme.test", "owner@gmail.com", "#finance", "+6281234567890", "-100200300"]);
}

#[test]
fn an_entry_that_could_cover_strangers_or_is_not_a_recipient_is_refused() {
    for entry in ["gmail.com", "@yahoo.co.id", "outlook.com", "*", "@", "acme", "a@b@c.test", "finance", "123"] {
        assert!(InternalRecipients::parse([entry]).is_err(), "{entry}");
    }
}

#[test]
fn an_email_whose_every_recipient_is_internal_stays_inside() {
    for kind in [
        "gmail-api.send_message",
        "email.send_email",
        "microsoft-graph.send_mail",
        "resend.send_email",
        "sendgrid.send_mail",
    ] {
        assert!(inside(kind, json!({ "to": "ana@acme.test", "subject": "{{#start.title#}}" })), "{kind}");
        assert!(
            inside(kind, json!({ "to": ["ana@ACME.test", "owner@gmail.com"], "cc": "budi@acme.test, ana@acme.test" })),
            "{kind}"
        );
    }
}

#[test]
fn one_outside_or_unknown_recipient_is_not_inside() {
    for config in [
        json!({ "to": "client@customer.test" }),
        json!({ "to": "ana@acme.test, client@customer.test" }),
        json!({ "to": "ana@acme.test", "cc": "client@customer.test" }),
        json!({ "to": "ana@acme.test", "bcc": ["client@customer.test"] }),
        json!({ "to": "ana@acme.test.evil.test" }),
        json!({ "to": "ana@sub.acme.test" }),
        json!({ "to": "other@gmail.com" }),
        json!({ "to": "{{#start.email#}}" }),
        json!({ "to": "ana@acme.test,{{#lead.email#}}" }),
        json!({ "to": "{{#env.TEAM_EMAIL#}}" }),
        json!({ "to": "Ana <ana@acme.test>" }),
        json!({ "to": ["start", "emails"] }),
        json!({ "to": [{ "email": "ana@acme.test" }] }),
        json!({ "to": "ana@acme.test", "cc": 3 }),
        json!({ "to": "" }),
        json!({ "cc": "ana@acme.test" }),
        json!({}),
    ] {
        assert!(!inside("email.send_email", config.clone()), "{config}");
    }
}

#[test]
fn a_chat_message_stays_inside_when_its_channel_or_number_is_listed() {
    assert!(inside("slack.post_message", json!({ "channel": "#Finance", "text": "done" })));
    assert!(inside("whatsapp-api.send_text", json!({ "to": "+62 812 3456 7890", "body": "done" })));
    assert!(inside("telegram-bot.send_message", json!({ "chat_id": -100200300, "text": "done" })));
    assert!(!inside("slack.post_message", json!({ "channel": "#general" })));
    assert!(!inside("whatsapp-api.send_text", json!({ "to": "+628999999999" })));
    // A domain of the team says nothing about a channel, and other kinds are never inside.
    assert!(!inside("slack.post_message", json!({ "channel": "@acme.test" })));
    assert!(!inside("telegram-bot.forward_message", json!({ "chat_id": -100200300 })));
    assert!(!inside("resend.api_request", json!({ "path": "/emails", "to": "ana@acme.test" })));
    assert!(!inside("http-request", json!({ "to": "ana@acme.test" })));
}

#[test]
fn an_empty_list_has_nothing_inside() {
    let nobody = InternalRecipients::default();
    let step = json!({ "to": "ana@acme.test" });
    assert!(!nobody.stays_inside("email.send_email", step.as_object().unwrap()));
}
