use super::*;
use crate::agent_builder::schedule_change;
use crate::flow;
use crate::storage::models::{AgentKind, MissedRunPolicy, NewAgent, NewBuilderMessage, NewTrigger};

/// A draft with one approval card and one lookup; `card` and `url` are the values under test.
fn draft(card: &str, url: &str) -> String {
    format!(
        "version: \"1\"
name: audit
description: audit
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: promo_pdf, type: text-input, required: false, label: Promo }}
    - id: look_up
      type: http-request
      title: Look up
      method: GET
      url: \"{url}\"
    - id: confirm
      type: human-input
      title: Check
      prompt: {card:?}
      actions:
        - {{ id: send, title: Send }}
        - {{ id: skip, title: Skip }}
    - id: end
      type: end
      outputs:
        - {{ variable: result, value_selector: [look_up, body], value_type: string }}
  edges:
    - {{ source: start, target: look_up }}
    - {{ source: look_up, target: confirm }}
    - {{ source: confirm, target: end, handle: send }}
"
    )
}

fn problem_of(card: &str, url: &str) -> Option<String> {
    let graph = flow::compile_draft(&draft(card, url)).expect("the fixture compiles");
    draft_problem(&graph)
}

#[test]
fn a_clean_draft_has_no_problem() {
    assert_eq!(problem_of("Send {{#start.promo_pdf#}} to the cafe?", "https://maps.googleapis.com/maps/api/x"), None);
}

#[test]
fn raw_template_code_in_an_approval_card_is_found() {
    let card = "Hello {% if start.promo_pdf %}see the PDF{% endif %}";
    let problem = problem_of(card, "https://maps.googleapis.com/x").expect("a problem");
    assert!(problem.contains("`confirm`") && problem.contains("{% if start.promo_pdf %}"), "{problem}");
    let expression = problem_of("Hi {{ name }}", "https://maps.googleapis.com/x").expect("a problem");
    assert!(expression.contains("{{ name }}"), "{expression}");
}

#[test]
fn invented_and_private_addresses_are_found() {
    for url in [
        "http://[fd00:aa:bb:2250::acd9:7404]/api",
        "https://fd00:aa:bb:2250::acd9:7404/api",
        "http://10.0.0.5/x",
        "http://127.0.0.1:8080/x",
        "http://169.254.169.254/latest/meta-data",
        "http://localhost:3000/x",
        "http://scraper.internal/x",
        "http://8.8.8.8/x",
    ] {
        let problem = problem_of("Send?", url).unwrap_or_else(|| panic!("{url} was accepted"));
        assert!(problem.contains("`look_up`"), "{problem}");
    }
}

#[test]
fn addresses_built_from_a_reference_or_a_real_host_are_left_alone() {
    for url in ["{{#env.SCRAPER_URL#}}/run", "https://maps.googleapis.com:443/maps", "https://api.example-service.io/x"]
    {
        assert_eq!(problem_of("Send?", url), None, "{url}");
    }
}

fn agent_with_schedule(db: &Database, cron: &str) -> String {
    let agent = db
        .create_agent(NewAgent {
            name: "Cafes".into(),
            kind: AgentKind::Task,
            description: "x".into(),
            flow_yaml: draft("Send?", "https://maps.googleapis.com/x"),
        })
        .unwrap();
    db.create_trigger(
        NewTrigger {
            agent_id: agent.id.clone(),
            cron_expression: cron.into(),
            timezone: "Asia/Jakarta".into(),
            missed_run_policy: MissedRunPolicy::Skip,
            inputs: serde_json::json!({}),
        },
        None,
    )
    .unwrap();
    agent.id
}

#[test]
fn an_hourly_schedule_for_an_ask_of_ten_in_the_morning_is_reported() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_schedule(&db, "0 0 * * * *");

    let note = schedule_note(&db, &id, "Setiap jam 10 pagi scrape 10 bisnis", Language::Indonesian).expect("a note");

    assert!(note.contains("0 0 * * * *") && note.contains("setiap hari pukul 10:00"), "{note}");
    let english = schedule_note(&db, &id, "Every day at 10am scrape businesses", Language::English).expect("a note");
    assert!(english.contains("every day at 10:00"), "{english}");
}

#[test]
fn a_matching_schedule_or_no_schedule_asked_gives_no_note() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_schedule(&db, "0 0 10 * * *");

    assert_eq!(schedule_note(&db, &id, "Setiap jam 10 pagi scrape 10 bisnis", Language::Indonesian), None);
    assert_eq!(schedule_note(&db, &id, "Make the greeting warmer", Language::English), None);
}

/// Round 22: a saved `0 0 8 W#2 * *` was called a mismatch with "on the 1st of every month at 08:00", which is what a
/// build reads from the word "monthly" when the text names no day.
#[test]
fn a_monthly_ask_with_no_day_is_not_compared_with_a_saved_working_day() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_schedule(&db, "0 0 8 W#2 * *");
    let ask = "Write it in English\nI want a monthly report at 8 in the morning on how channels performed";
    assert_eq!(schedule_note(&db, &id, ask, Language::English), None);
    // A day that is named is still compared.
    let named = "Run on the 15th of every month at 8 in the morning";
    assert!(schedule_note(&db, &id, named, Language::English).is_some());
}

/// Item 378's rerun 11, uc10: the person asked "tiap pagi jam 7" and, in turn 3, "Senin sampai Sabtu saja". The saved
/// `0 0 7 * * Mon-Sat` is what was asked, and turns 4 and 5 called it a mismatch with "setiap hari" of the first request.
#[test]
fn the_latest_ask_of_the_chat_is_what_the_saved_schedule_is_compared_with() {
    let db = Database::open_in_memory().unwrap();
    let first = "Saya punya warung grosir dengan gudang kecil. Data stok ada di Excel (contoh terlampir, sheet Stok dan sheet \
                 Supplier). Saya mau tiap pagi jam 7 agent mengecek barang yang stoknya di bawah minimum, lalu mengirim \
                 notifikasi ke Slack #gudang dan ke email saya berisi daftar barang, stok, minimum, dan supplier-nya.";
    let agent = db
        .create_agent(NewAgent {
            name: "Stok".into(),
            kind: AgentKind::Task,
            description: first.into(),
            flow_yaml: draft("Send?", "https://maps.googleapis.com/x"),
        })
        .unwrap();
    let new_trigger = |cron: &str| NewTrigger {
        agent_id: agent.id.clone(),
        cron_expression: cron.into(),
        timezone: "Asia/Jakarta".into(),
        missed_run_policy: MissedRunPolicy::Skip,
        inputs: serde_json::json!({}),
    };
    let trigger = db.create_trigger(new_trigger("0 0 7 * * Mon-Sat"), None).unwrap();
    let asked = [
        "Kalau stok 0, tandai MENDESAK dan taruh paling atas. Kalau tidak ada yang menipis, jangan kirim apa-apa. Stok yang \
         sama dengan minimum belum dianggap menipis. Channel Slack #gudang. Email saya gudang@warunggrosir.example.test. \
         File stoknya diperbarui di folder yang sama tiap sore; untuk uji pakai file contoh.",
        "Jalankan Senin sampai Sabtu saja, Minggu libur.",
    ];
    let saved: Vec<NewBuilderMessage> = asked.iter().map(|text| NewBuilderMessage::user_request(text, None)).collect();
    db.add_builder_messages(&agent.id, &saved).unwrap();
    for turn in [
        "Tambahkan draf email pesan ulang ke supplier untuk tiap barang yang menipis, dikelompokkan per supplier, tapi jangan \
         dikirim ke supplier sebelum saya setujui.",
        "Jumlah pesan ulang = 2 kali stok minimum dikurangi stok sekarang. Taruh aturan itu dan jam kirim di file pengaturan \
         supaya saya bisa ubah sendiri.",
    ] {
        assert_eq!(schedule_note(&db, &agent.id, turn, Language::Indonesian), None, "{turn}");
    }
    // The schedule that was asked but not saved is still said: the saved one is the daily one of the first request.
    db.update_trigger(&trigger.id, new_trigger("0 0 7 * * *"), None).unwrap();
    let note = schedule_note(&db, &agent.id, "Tambahkan draf email", Language::Indonesian).expect("a note");
    assert!(note.contains("`0 0 7 * * *`") && note.contains("Senin sampai Sabtu"), "{note}");
    // A request that names a schedule now is compared with that one.
    let note = schedule_note(&db, &agent.id, "Jalankan setiap hari kerja saja", Language::Indonesian).expect("a note");
    assert!(note.contains("Senin sampai Jumat"), "{note}");
}

/// Item 378's reruns 4 to 11 measured with no model: the schedule each recorded session saved (the last `SCHEDULES:` line of
/// its transcript) against what the old reading (the last message and the first request) and the new one (every message of
/// the chat, oldest first) say was asked. A warning is a case where they differ.
///
/// `GRAPHRT_RCA_ROUNDS=~/.cache/graphrt-rounds cargo test --lib agent_builder::draft_audit -- --ignored --nocapture`
#[test]
#[ignore = "needs the recorded rounds of item 378 (reruns 4 to 11); no model, no network"]
fn schedule_warnings_replay() {
    let rounds = std::env::var("GRAPHRT_RCA_ROUNDS").map_or_else(
        |_| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/graphrt-rounds"),
        std::path::PathBuf::from,
    );
    let (mut sessions, mut old_warnings, mut new_warnings) = (0, 0, 0);
    for round in 4..=11 {
        let raw = rounds.join(format!("round-item378-rerun{round}")).join("raw");
        let Ok(cases) = std::fs::read_dir(&raw) else { continue };
        for case in cases.filter_map(Result::ok) {
            let name = case.file_name().to_string_lossy().into_owned();
            let dir = case.path().join("graphrt-auto").join(format!("{name}-a1"));
            let Ok(transcript) = std::fs::read_to_string(dir.join("transcript.md")) else { continue };
            let mut users: Vec<String> = Vec::new();
            let mut saved: Option<String> = None;
            for line in transcript.lines() {
                if line.starts_with("### TURN ") && line.ends_with(" USER") {
                    users.push(String::new());
                } else if line.starts_with("### TURN ") {
                    // The builder's turn: what follows is not the person's.
                    users.push(String::from("\u{0}"));
                } else if let Some(rest) = line.strip_prefix("SCHEDULES: ") {
                    saved = serde_json::from_str::<Vec<String>>(rest).ok().and_then(|list| {
                        list.first().map(|text| text.split(" (").next().unwrap_or_default().to_owned())
                    });
                } else if let Some(last) = users.last_mut().filter(|text| !text.starts_with('\u{0}')) {
                    last.push_str(line);
                    last.push('\n');
                }
            }
            let users: Vec<String> = users
                .into_iter()
                .filter(|text| !text.starts_with('\u{0}'))
                .map(|text| text.trim().to_owned())
                .collect();
            let (Some(saved), Some(first), Some(last)) = (saved, users.first(), users.last()) else { continue };
            sessions += 1;
            let language = crate::agent_builder::language::detect(first);
            let old = schedule_change::requested(&format!("{last}\n{first}"), language);
            let old_cron = match old {
                Some(schedule_change::Requested::Cron { cron, .. })
                    if schedule_change::names_a_day(&format!("{last}\n{first}"))
                        || cron.split_whitespace().nth(3) != Some("1") =>
                {
                    Some(cron)
                }
                _ => None,
            };
            let messages: Vec<&str> = users.iter().map(String::as_str).collect();
            let new_cron = schedule_change::asked_over(&messages, language)
                .filter(|asked| !asked.default_day)
                .map(|asked| asked.cron);
            let differs = |asked: &Option<String>| asked.as_ref().is_some_and(|cron| !same_cron(cron, &saved));
            let (old_hit, new_hit) = (differs(&old_cron), differs(&new_cron));
            old_warnings += usize::from(old_hit);
            new_warnings += usize::from(new_hit);
            if old_hit || new_hit {
                println!(
                    "SCHEDULE rerun{round} {name}: saved `{saved}`, old reading {old_cron:?} new reading {new_cron:?}"
                );
            }
        }
    }
    println!(
        "SCHEDULE sessions with a saved schedule {sessions}: old warnings {old_warnings}, new warnings {new_warnings}"
    );
}
