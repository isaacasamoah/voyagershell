use super::*;
use std::{
    future::Future,
    task::{Context as TaskContext, Poll, Waker},
};
use voyager_contract::content::{Request as ContentRequest, Version};

pub(super) fn detached(sender: async_channel::Sender<Message>, identity: &str) -> Client {
    Client {
        sender,
        sequence: Arc::new(AtomicU64::new(0)),
        identity: identity.into(),
        activity: Arc::default(),
        placement_notice: Arc::default(),
        workspace_words: Arc::default(),
        replies: crate::replies::Replies::default(),
        served: Arc::default(),
        package_revision: Arc::new(AtomicU64::new(0)),
        readiness: Arc::new(super::ready::Readiness::open()),
        settings: crate::settings::Store::unbound(),
        orchestration: crate::orchestration::Store::unbound(),
        binding: crate::voyager_binding::Binding::unbound(),
        restart: Restart::default(),
    }
}

fn fill(client: &Client) {
    for _ in 0..8 {
        let (reply, _) = mpsc::sync_channel(1);
        assert!(
            client
                .sender
                .try_send(Message::Workspace {
                    request: Request {
                        request_id: "filler".into(),
                        expected_version: 0,
                        action: Action::Inspect
                    },
                    scope: None,
                    program: None,
                    reply,
                    queued_at: std::time::Instant::now(),
                    claim: Claim::default(),
                })
                .is_ok()
        );
    }
}

fn next(receive: &async_channel::Receiver<Message>) -> Message {
    loop {
        let message = receive.try_recv().unwrap();
        if !matches!(message, Message::Workspace { .. }) {
            return message;
        }
    }
}

#[test]
fn a_binding_waits_for_queue_space_and_a_content_call_refuses_a_full_queue() {
    let (sender, receive) = async_channel::bounded(8);
    let client = detached(sender, "mailbox-test");
    let id = VesselId("vessel-1".into());
    let mut cx = TaskContext::from_waker(Waker::noop());
    fill(&client);
    let mut cancelled = Box::pin(client.bind_content(id.clone()));
    assert!(cancelled.as_mut().poll(&mut cx).is_pending());
    drop(cancelled);
    for _ in 0..8 {
        receive.try_recv().unwrap();
    }
    assert!(receive.is_empty());
    fill(&client);
    let mut binding = Box::pin(client.bind_content(id.clone()));
    assert!(binding.as_mut().poll(&mut cx).is_pending());
    receive.try_recv().unwrap();
    assert!(binding.as_mut().poll(&mut cx).is_pending());
    let Message::BindContent { id: asked, reply } = next(&receive) else {
        panic!("Expected binding");
    };
    assert_eq!(asked, id);
    reply
        .try_send(Err("Content owner unavailable".into()))
        .unwrap();
    assert!(matches!(
        binding.as_mut().poll(&mut cx),
        Poll::Ready(Err(message)) if message == "Content owner unavailable"
    ));
    assert!(receive.is_empty());
    fill(&client);
    let invoke = ContentRequest::Invoke {
        version: Version::V1,
        request_id: "invoke".into(),
        vessel_id: id,
        expected_revision: "0".into(),
        action: "flip".into(),
        args: serde_json::json!({}),
    };
    assert!(matches!(
        client.content(
            crate::content::Access::Agent {
                scope: Context::Workspace,
                expected_version: 0,
            },
            invoke
        ),
        Err(CallError::Rejected(_))
    ));
    assert_eq!(receive.len(), 8);
}

#[test]
fn a_restart_change_asks_the_settings_dialog_to_redraw_once() {
    let (sender, _queue) = async_channel::bounded(8);
    let client = detached(sender, "restart-redraw");
    assert!(!client.reload_settings());
    client.restart.press().unwrap();
    assert!(client.reload_settings());
    assert!(!client.reload_settings());
    assert_eq!(
        client.settings_view().restart,
        voyager_contract::settings::Restart::waiting()
    );
}

#[test]
fn settings_shows_the_file_of_the_words_in_force_until_they_are_reloaded() {
    let profile = std::env::temp_dir().join(format!("voyager-shown-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&profile);
    std::fs::create_dir_all(&profile).unwrap();
    let list = |word: &str| format!("[[states]]\nword = \"{word}\"\nmeans = \"m\"\nwhen = \"w\"\n");
    std::fs::write(profile.join("a.toml"), list("build")).unwrap();
    std::fs::write(profile.join("b.toml"), list("ship")).unwrap();
    std::fs::write(
        profile.join("settings.json"),
        r#"{"orchestrationFile":"a.toml"}"#,
    )
    .unwrap();
    let (sender, _queue) = async_channel::bounded(8);
    let mut client = detached(sender, "shown-file");
    client.settings = crate::settings::Store::load(&profile);
    client.orchestration = crate::orchestration::Store::load(
        &profile,
        client.settings.orchestration_file().as_deref(),
    );
    let words = |client: &Client| {
        client
            .fleet_states()
            .unwrap_or_default()
            .iter()
            .map(|state| state.word.as_str().to_owned())
            .collect::<Vec<_>>()
    };

    let revision = client.settings_view().revision;
    std::fs::write(
        profile.join("settings.json"),
        r#"{"orchestrationFile":"b.toml"}"#,
    )
    .unwrap();
    assert!(
        client
            .settings_change(&revision, "voyager.agent", "claude")
            .is_err()
    );
    let shown = client.settings_view().orchestration;
    assert!(shown.path.ends_with("a.toml"), "{shown:?}");
    assert_eq!(shown.error, None);
    assert_eq!(words(&client), ["build"]);

    assert!(client.reload_settings());
    let shown = client.settings_view().orchestration;
    assert!(shown.path.ends_with("b.toml"), "{shown:?}");
    assert_eq!(words(&client), ["ship"]);
    std::fs::remove_dir_all(profile).unwrap();
}

#[test]
fn a_relisted_request_keeps_its_program_so_a_retry_gets_its_first_answer() {
    let client = Client::open("not-a-voyager-session".into(), "/tmp".into());
    let program = VesselId("vessel-relisted".into());
    let request = Request {
        request_id: "relisted-1".into(),
        expected_version: 0,
        action: Action::SelectFleet {
            id: voyager_contract::FleetId("fleet-relisted".into()),
        },
    };
    let (reply, receive) = mpsc::sync_channel(1);
    client
        .sender
        .send_blocking(Message::Relisted {
            request: request.clone(),
            scope: None,
            program: Some(program.clone()),
            reply,
            terminals: Ok(Vec::new()),
        })
        .unwrap();
    let first = receive.recv().unwrap();
    let retried = client.program_call(program, None, request).unwrap();
    assert_eq!(retried.status, first.status);
    assert_eq!(retried.message, first.message, "{retried:?}");
}
