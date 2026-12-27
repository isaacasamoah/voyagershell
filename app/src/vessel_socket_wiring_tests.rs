use super::tests::{answering, services, terminal, workspace};
use super::*;
use crate::spoken::Kind;
use voyager_principles::serves;

fn reply_line(turn: &str, text: &str) -> String {
    serde_json::to_string(&SocketRequest::Reply {
        event: voyager_contract::reply::ReplyEvent::Text {
            turn: turn.into(),
            message: format!("{turn}-message"),
            index: 0,
            last: true,
            text: text.into(),
        },
    })
    .unwrap()
}

fn stop_line(turn: &str, text: &str) -> String {
    serde_json::to_string(&SocketRequest::Reply {
        event: voyager_contract::reply::ReplyEvent::TurnEnd {
            turn: turn.into(),
            text: text.into(),
        },
    })
    .unwrap()
}

fn focus_line(prompt: &str, spoken: bool) -> String {
    if spoken {
        format!(r#"{{"command":"focus","prompt":"{prompt}","text":"[spoken] {prompt}"}}"#)
    } else {
        r#"{"command":"focus"}"#.into()
    }
}

struct Wiring {
    call: Call,
    binding: Binding,
    turns: Mutex<TurnLedger>,
    replies: Replies,
}

impl Wiring {
    fn new() -> Self {
        let binding = Binding::unbound();
        binding.bind(terminal("t8")).unwrap();
        Self {
            call: answering(workspace()),
            binding,
            turns: Mutex::default(),
            replies: Replies::default(),
        }
    }

    fn from(&self, id: &str, vessel: &str, line: &str) -> SocketReply {
        let request: serde_json::Value = serde_json::from_str(line).unwrap();
        if let Some(text) = request["text"].as_str() {
            self.turns
                .lock()
                .unwrap()
                .sent(&VesselId(vessel.into()), text);
        }
        answer(
            &services(&self.call),
            &self.binding,
            &self.turns,
            &self.replies,
            &VesselId(vessel.into()),
            &terminal(id),
            line,
        )
    }

    fn spoken(&self) -> Vec<(String, bool)> {
        self.replies
            .snapshot()
            .turns
            .into_iter()
            .map(|turn| (turn.id, turn.kind == crate::spoken::Kind::Spoken))
            .collect()
    }
}

#[test]
fn two_spoken_prompts_then_two_replies_are_both_spoken_in_order() {
    let wiring = Wiring::new();
    wiring.from("t8", "voyager", &focus_line("p1", true));
    wiring.from("t8", "voyager", &focus_line("p2", true));
    for turn in ["p1", "p2", "p3"] {
        let reply = wiring.from("t8", "voyager", &reply_line(turn, "answer"));
        assert_eq!(reply, SocketReply::Noted);
    }
    assert_eq!(
        wiring.spoken(),
        vec![
            ("p1".into(), true),
            ("p2".into(), true),
            ("p3".into(), false)
        ]
    );
}

#[test]
fn a_spoken_a_typed_and_a_spoken_prompt_before_any_reply_are_spoken_silent_spoken() {
    let wiring = Wiring::new();
    wiring.from("t8", "voyager", &focus_line("p1", true));
    wiring.from("t8", "voyager", &focus_line("p2", false));
    wiring.from("t8", "voyager", &focus_line("p3", true));
    for turn in ["p1", "p2", "p3"] {
        wiring.from("t8", "voyager", &reply_line(turn, "answer"));
    }
    assert_eq!(
        wiring.spoken(),
        vec![
            ("p1".into(), true),
            ("p2".into(), false),
            ("p3".into(), true)
        ]
    );
}

#[test]
fn a_spoken_turn_with_no_stop_or_no_reply_does_not_pass_its_mark_to_a_typed_turn() {
    let wiring = Wiring::new();
    wiring.from("t8", "voyager", &focus_line("p1", true));
    wiring.from("t8", "voyager", &reply_line("p1", "streamed, then no Stop"));
    wiring.from("t8", "voyager", &focus_line("p2", true));
    wiring.from("t8", "voyager", &focus_line("p3", false));
    wiring.from("t8", "voyager", &reply_line("p3", "typed answer"));
    assert_eq!(
        wiring.spoken(),
        vec![("p1".into(), true), ("p3".into(), false)]
    );
    wiring.from("t8", "voyager", &stop_line("p2", "Done."));
    assert_eq!(
        wiring.spoken(),
        vec![
            ("p1".into(), true),
            ("p3".into(), false),
            ("p2".into(), true)
        ]
    );
}

#[test]
fn a_typed_prompt_with_no_id_after_a_folded_spoken_one_is_not_answered_aloud() {
    let wiring = Wiring::new();
    wiring.from("t8", "voyager", &focus_line("p1", true));
    wiring.from("t8", "voyager", &focus_line("p1", true));
    wiring.from("t8", "voyager", &reply_line("p1", "answer"));
    wiring.from("t8", "voyager", &focus_line("typed", false));
    wiring.from("t8", "voyager", &reply_line("typed", "answer"));
    assert_eq!(
        wiring.spoken(),
        vec![("p1".into(), true), ("typed".into(), false)]
    );
}

#[test]
fn a_spoken_focus_request_with_no_prompt_id_marks_nothing() {
    let wiring = Wiring::new();
    wiring.from(
        "t8",
        "voyager",
        r#"{"command":"focus","text":"[spoken] p1"}"#,
    );
    wiring.from("t8", "voyager", &reply_line("p1", "answer"));
    assert_eq!(wiring.spoken(), vec![("p1".into(), false)]);
}

#[test]
fn another_terminals_spoken_turn_is_not_spoken() {
    let wiring = Wiring::new();
    let marked = wiring.from("t9", "crew", &focus_line("c1", true));
    assert!(matches!(marked, SocketReply::Focus { .. }));
    let refused = wiring.from("t9", "crew", &reply_line("c1", "spoken?"));
    assert!(matches!(refused, SocketReply::Refused { .. }));
    assert!(wiring.replies.snapshot().turns.is_empty());
    wiring.from("t8", "voyager", &reply_line("p1", "typed answer"));
    assert_eq!(wiring.spoken(), vec![("p1".into(), false)]);
    assert_eq!(
        wiring
            .turns
            .lock()
            .unwrap()
            .observe(&VesselId("crew".into()), "c1"),
        Kind::Typed
    );
}

#[test]
fn a_reply_is_stored_only_when_it_comes_from_the_bound_terminal() {
    let wiring = Wiring::new();
    let refused = wiring.from("t9", "crew", &reply_line("turn-1", "no"));
    assert!(matches!(refused, SocketReply::Refused { .. }));
    assert!(wiring.replies.snapshot().turns.is_empty());
    let noted = wiring.from("t8", "voyager", &reply_line("turn-1", "yes"));
    assert_eq!(noted, SocketReply::Noted);
    assert_eq!(wiring.replies.snapshot().turns[0].messages[0].text, "yes");
}

#[test]
fn a_reply_is_refused_while_nothing_is_bound() {
    let wiring = Wiring::new();
    wiring.binding.forget();
    let reply = wiring.from("t8", "voyager", &reply_line("turn-1", "x"));
    assert!(matches!(reply, SocketReply::Refused { .. }));
    assert!(wiring.replies.snapshot().turns.is_empty());
}
fn voyager_on(backend: &str) -> crate::workspace::Model {
    let mut model = crate::workspace::Model {
        layout: crate::workspace::Model::prepare(workspace(), "/tmp").unwrap(),
    };
    model
        .ensure_voyager("/tmp", crate::voyager_agent::agent().fresh("session-1"))
        .unwrap();
    voyager_vessel_record(&mut model.layout).backend = Some(terminal(backend));
    model
}

fn voyager_vessel_record(layout: &mut Layout) -> &mut voyager_contract::Vessel {
    layout
        .vessels
        .iter_mut()
        .find(|content| crate::workspace::is_voyager(content))
        .unwrap()
}

fn give_backend(layout: &mut Layout, vessel: &VesselId, backend: &str) {
    let content = layout
        .vessels
        .iter_mut()
        .find(|content| &content.id == vessel)
        .unwrap();
    assert_eq!(content.type_id, "terminal");
    content.backend = Some(terminal(backend));
}

fn first_placement(layout: &Layout) -> voyager_contract::Placement {
    layout.voyages[0].fleets[0].placements[0].clone()
}

fn socket_for(layout: &Layout, backend: &str) -> Option<String> {
    placed_terminals(layout)
        .get(backend)
        .map(|vessel| vessel.0.clone())
}

fn placements(layout: &Layout) -> Vec<voyager_contract::PlacementId> {
    layout
        .containers()
        .flat_map(|voyage| {
            voyage
                .fleets
                .iter()
                .flat_map(|fleet| fleet.placements.iter())
                .chain(voyage.portals.iter())
        })
        .map(|placement| placement.id.clone())
        .collect()
}

#[test]
fn the_bound_voyager_has_a_socket_with_no_placement_at_all() {
    let model = voyager_on("t5");
    let voyager = VesselId(crate::workspace::VOYAGER_VESSEL.into());
    assert!(
        model
            .layout
            .containers()
            .flat_map(|voyage| voyage
                .fleets
                .iter()
                .flat_map(|fleet| fleet.placements.iter())
                .chain(voyage.portals.iter()))
            .all(|placement| placement.vessel != voyager),
        "Voyager has no placement anywhere"
    );
    assert_eq!(socket_for(&model.layout, "t5").as_deref(), Some("voyager"));
}

#[test]
fn removing_any_placement_never_takes_voyagers_socket() {
    let mut model = voyager_on("t5");
    let placement = first_placement(&model.layout);
    give_backend(&mut model.layout, &placement.vessel, "t6");
    model
        .apply(Action::CreateFleet {
            voyage: model.layout.voyages[0].id.clone(),
            name: "Second".into(),
        })
        .unwrap();
    assert!(placements(&model.layout).len() >= 2);
    while let Some(id) = placements(&model.layout).first().cloned() {
        let owner = crate::panels::owner_of(&model.layout, &id).unwrap();
        let arranged = crate::panels::group(&model.layout, &owner)
            .unwrap()
            .placed(&id);
        if arranged {
            model.apply(Action::RemovePlacement { id }).unwrap();
        } else {
            crate::panels::discard(&mut model.layout, &id).unwrap();
        }
        assert_eq!(
            socket_for(&model.layout, "t5").as_deref(),
            Some("voyager"),
            "Voyager keeps its socket after a placement is closed or removed"
        );
    }
    crate::workspace::discard_vessels(&mut model.layout, &[placement.vessel]).unwrap();
    assert_eq!(socket_for(&model.layout, "t5").as_deref(), Some("voyager"));
    assert_eq!(socket_for(&model.layout, "t6"), None);
}

#[test]
fn the_voyager_vessel_removed_from_the_workspace_loses_its_socket() {
    let mut model = voyager_on("t5");
    crate::workspace::discard_vessels(
        &mut model.layout,
        &[VesselId(crate::workspace::VOYAGER_VESSEL.into())],
    )
    .unwrap();
    assert_eq!(socket_for(&model.layout, "t5"), None);
}

#[test]
fn a_closed_fleet_placement_keeps_its_terminal_socket() {
    let mut model = voyager_on("t5");
    let placement = first_placement(&model.layout);
    give_backend(&mut model.layout, &placement.vessel, "t6");
    assert_eq!(
        socket_for(&model.layout, "t6"),
        Some(placement.vessel.0.clone())
    );
    model
        .apply(Action::RemovePlacement { id: placement.id })
        .unwrap();
    assert!(model.layout.voyages[0].fleets[0].root.is_none());
    assert_eq!(socket_for(&model.layout, "t6"), Some(placement.vessel.0));
}

#[test]
fn a_vessel_removed_from_the_workspace_loses_its_socket() {
    let mut model = voyager_on("t5");
    let placement = first_placement(&model.layout);
    give_backend(&mut model.layout, &placement.vessel, "t6");
    model
        .apply(Action::RemovePlacement { id: placement.id })
        .unwrap();
    crate::workspace::discard_vessels(&mut model.layout, &[placement.vessel]).unwrap();
    assert_eq!(socket_for(&model.layout, "t6"), None);
}

#[test]
fn a_stopped_terminal_replaced_by_a_new_shell_loses_its_socket() {
    let mut model = voyager_on("t5");
    let placement = first_placement(&model.layout);
    give_backend(&mut model.layout, &placement.vessel, "t6");
    give_backend(&mut model.layout, &placement.vessel, "t7");
    assert_eq!(socket_for(&model.layout, "t6"), None);
    assert_eq!(socket_for(&model.layout, "t7"), Some(placement.vessel.0));
}

#[test]
fn a_chat_prompt_from_voyagers_hook_makes_a_chat_turn_that_is_never_spoken() {
    let wiring = Wiring::new();
    wiring.from(
        "t8",
        "voyager",
        r#"{"command":"focus","prompt":"p1","text":"[chat] p1"}"#,
    );
    wiring.from("t8", "voyager", &focus_line("p2", false));
    for turn in ["p1", "p2"] {
        wiring.from("t8", "voyager", &reply_line(turn, "answer"));
    }
    let kinds: Vec<(String, crate::spoken::Kind)> = wiring
        .replies
        .snapshot()
        .turns
        .into_iter()
        .map(|turn| (turn.id, turn.kind))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("p1".into(), crate::spoken::Kind::Chat),
            ("p2".into(), crate::spoken::Kind::Typed)
        ]
    );
}

#[test]
fn a_chat_prompt_that_joins_a_running_spoken_turn_draws_that_turn_in_the_chat_and_still_speaks_it()
{
    let wiring = Wiring::new();
    wiring.from("t8", "voyager", &focus_line("p1", true));
    wiring.from("t8", "voyager", &reply_line("p1", "Tidying"));
    wiring.from(
        "t8",
        "voyager",
        r#"{"command":"focus","prompt":"p1","text":"[chat] p1"}"#,
    );
    wiring.from("t8", "voyager", &stop_line("p1", "Tidied and renamed."));
    let turns = wiring.replies.snapshot().turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].kind, crate::spoken::Kind::Spoken);
    assert!(turns[0].in_chat);
}

serves!(
    Principle::VoiceIsThePersons,
    a_chat_prompt_from_voyagers_hook_makes_a_chat_turn_that_is_never_spoken,
    a_chat_prompt_that_joins_a_running_spoken_turn_draws_that_turn_in_the_chat_and_still_speaks_it
);
serves!(
    Principle::AgnosticOfAgentAndWorkflow,
    the_bound_voyager_has_a_socket_with_no_placement_at_all,
    the_voyager_vessel_removed_from_the_workspace_loses_its_socket
);
