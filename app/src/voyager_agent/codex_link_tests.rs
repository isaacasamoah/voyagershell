use super::*;

#[test]
fn a_masked_frame_unmasks_to_the_payload() {
    let payload = vec![7u8; 70000];
    let framed = frame(&payload, [1, 2, 3, 4]);
    assert_eq!(framed[1], 0x80 | 127);
    let body = &framed[14..];
    let unmasked: Vec<u8> = body
        .iter()
        .enumerate()
        .map(|(index, byte)| byte ^ [1, 2, 3, 4][index % 4])
        .collect();
    assert_eq!(unmasked, payload);
}

#[test]
fn a_fragmented_message_reads_whole_and_a_close_ends_it() {
    let mut bytes = vec![0x01, 3];
    bytes.extend(b"{\"a");
    bytes.extend([0x89, 0]);
    bytes.extend([0x80, 4]);
    bytes.extend(b"\":1}");
    bytes.extend([0x88, 0]);
    let mut stream = bytes.as_slice();
    assert_eq!(
        next_message(&mut stream).unwrap(),
        Some(b"{\"a\":1}".to_vec())
    );
    assert_eq!(next_message(&mut stream).unwrap(), None);
}

#[test]
fn server_messages_become_events() {
    let user = json!({"method":"item/completed","params":{"turnId":"t1","item":{"type":"userMessage","id":"u","clientId":"app-1","content":[{"type":"text","text":"[spoken] open it"}]}}});
    assert_eq!(
        event_of(&user),
        Some(Event::UserMessage {
            turn: "t1".into(),
            client: Some("app-1".into()),
            text: "[spoken] open it".into()
        })
    );
    let typed = json!({"method":"item/completed","params":{"turnId":"t2","item":{"type":"userMessage","id":"u","clientId":null,"content":[{"type":"text","text":"hi"}]}}});
    assert!(matches!(
        event_of(&typed),
        Some(Event::UserMessage { client: None, .. })
    ));
    let message = json!({"method":"item/completed","params":{"turnId":"t1","item":{"type":"agentMessage","id":"m","text":"Done."}}});
    assert_eq!(
        event_of(&message),
        Some(Event::AgentMessage {
            turn: "t1".into(),
            item: "m".into(),
            text: "Done.".into()
        })
    );
    let delta = json!({"method":"item/agentMessage/delta","params":{"turnId":"t1","itemId":"m","delta":"Do"}});
    assert_eq!(
        event_of(&delta),
        Some(Event::AgentDelta {
            turn: "t1".into(),
            item: "m".into(),
            text: "Do".into()
        })
    );
    let done = json!({"method":"turn/completed","params":{"threadId":"x","turn":{"id":"t1","status":"interrupted"}}});
    assert_eq!(
        event_of(&done),
        Some(Event::TurnCompleted {
            turn: "t1".into(),
            failure: None
        })
    );
    let failed = json!({"method":"turn/completed","params":{"turn":{"id":"t3","status":"failed","error":{"message":"quota"}}}});
    assert_eq!(
        event_of(&failed),
        Some(Event::TurnCompleted {
            turn: "t3".into(),
            failure: Some("quota".into())
        })
    );
    let asked = json!({"id":0,"method":"item/fileChange/requestApproval","params":{}});
    assert_eq!(
        event_of(&asked),
        Some(Event::ApprovalAsked {
            request: "0".into()
        })
    );
    let settled = json!({"method":"serverRequest/resolved","params":{"requestId":0}});
    assert_eq!(
        event_of(&settled),
        Some(Event::ApprovalSettled {
            request: "0".into()
        })
    );
    assert_eq!(event_of(&json!({"method":"thread/started"})), None);
}
