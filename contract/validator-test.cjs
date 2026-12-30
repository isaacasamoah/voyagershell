const assert = require("node:assert/strict");
const { test } = require("node:test");

test("new-shell intent names its current content and backend without a saved launch", async () => {
  const { request, terminalResponse } = await import("./generated/validate.js");
  const intent = {
    requestId: "new-shell",
    expectedVersion: "4",
    action: {
      operation: "start-new-shell",
      vesselId: "content",
      expectedBackend: "t1",
    },
  };
  assert.equal(request(intent), true);
  assert.equal(
    request({
      ...intent,
      action: { ...intent.action, launch: { kind: "codex" } },
    }),
    false,
  );
  assert.equal(
    request({ ...intent, action: { ...intent.action, expectedBackend: 1 } }),
    false,
  );
  const outcome = {
    requestId: "open",
    vesselId: "content",
    status: "rejected",
    reason: "ended",
    message: "Finished",
  };
  assert.equal(terminalResponse(outcome), true);
  assert.equal(terminalResponse({ ...outcome, reason: "lost" }), false);
});

test("a Vessel request from the voyager command carries an action and revision but no actor authority", async () => {
  const { socketRequest } = await import("./generated/validate.js");
  const request = {
    requestId: "one",
    expectedVersion: "7",
    action: {
      operation: "invoke",
      vesselId: "dashboard-a",
      expectedRevision: "base",
      action: "refresh",
      args: {},
    },
  };
  const line = { command: "vessel", request };
  assert.equal(socketRequest(line), true);
  for (const key of [
    "role",
    "path",
    "scope",
    "generation",
    "threadId",
    "turnId",
  ])
    assert.equal(
      socketRequest({ ...line, request: { ...request, [key]: "forged" } }),
      false,
    );
  assert.equal(
    socketRequest({
      ...line,
      request: { ...request, action: { ...request.action, vesselId: 4 } },
    }),
    false,
  );
});

test("an entry from the voyager command names its kind and proof and no sender", async () => {
  const { socketReply, socketRequest } =
    await import("./generated/validate.js");
  const step = {
    kind: "step",
    plan: "git-graph",
    item: "proofs",
    now: { is: "done", proof: [{ kind: "ran", command: "test", exit: 0 }] },
  };
  const send = (say) => ({
    command: "send",
    request: { requestId: "one", say },
  });
  assert.equal(socketRequest(send(step)), true);
  assert.equal(socketRequest(send({ ...step, from: "voyager" })), false);
  assert.equal(socketRequest(send({ ...step, kind: undefined })), false);
  assert.equal(socketRequest(send({ ...step, now: { is: "done" } })), false);
  assert.equal(socketRequest({ command: "agents" }), true);
  assert.equal(socketRequest({ command: "agents", named: 4 }), false);
  const graph = { vessel: "vessel-1", session: "voyager-a", name: "graph" };
  const item = { id: "proofs", text: "Two proofs" };
  const tick = { is: "done", proof: step.now.proof, of: item };
  const agents = (owner, unread, was, moreFinished = ["older"]) => ({
    kind: "agents",
    listing: {
      plans: [
        {
          id: "git-graph",
          title: "Git graph",
          firstTitle: "Graph",
          owner,
          takenFrom: ["voyager"],
          placed: true,
          submittedMs: 1798761600000,
          changedMs: 1798761600000,
          finished: { atMs: 1798761600000, by: graph },
          items: [
            {
              item,
              first: item,
              state: { is: "started" },
              by: graph,
              earlier: [{ was, by: graph }],
            },
          ],
        },
      ],
      moreFinished,
      unread,
    },
  });
  assert.equal(socketReply(agents(graph, "1 line", tick)), true);
  assert.equal(socketReply(agents(graph, "1 line", tick, 1)), false);
  assert.equal(socketReply(agents(graph, 1, tick)), false);
  assert.equal(socketReply(agents(graph, "1 line", { is: "started" })), false);
  const nowhere = { vessel: "vessel-1", name: "graph" };
  assert.equal(socketReply(agents(nowhere, "1 line", tick)), false);
  assert.equal(
    socketReply({ kind: "sent", entry: "00000000000000ff-1" }),
    true,
  );
});

test("generated wire validator rejects a forged caller and malformed split", async () => {
  const { request } = await import("./generated/validate.js");
  const valid = {
    requestId: "one",
    expectedVersion: "0",
    action: { operation: "inspect" },
  };
  assert.equal(request(valid), true);
  assert.equal(request({ ...valid, role: "owner" }), false);
  assert.equal(
    request({ ...valid, action: { operation: "reveal-placement", id: "p1" } }),
    true,
  );
  assert.equal(
    request({ ...valid, action: { operation: "reveal-vessel", id: "p1" } }),
    false,
  );
  assert.equal(
    request({ ...valid, action: { operation: "reveal-placement", id: 12 } }),
    false,
  );
  assert.equal(
    request({
      ...valid,
      action: { operation: "reveal-placement", id: "p1", fleet: "other" },
    }),
    false,
  );
  assert.equal(
    request({
      ...valid,
      action: {
        operation: "move-voyage",
        id: "v1",
        target: "v2",
        before: true,
      },
    }),
    true,
  );
  assert.equal(
    request({
      ...valid,
      action: {
        operation: "move-fleet",
        id: "f1",
        target: "f2",
        before: "yes",
      },
    }),
    false,
  );
  assert.equal(
    request({
      ...valid,
      action: {
        operation: "move-placement",
        id: "p1",
        target: "p2",
        side: "diagonal",
      },
    }),
    false,
  );
  const creation = {
    operation: "create-vessel",
    typeId: "dashboard",
    destination: {
      kind: "placement",
      owner: { kind: "fleet", id: "fleet-1" },
      insertion: { kind: "beside", id: "placement-1", side: "right" },
    },
  };
  assert.equal(request({ ...valid, action: creation }), true);
  assert.equal(
    request({
      ...valid,
      action: {
        ...creation,
        destination: {
          ...creation.destination,
          insertion: { ...creation.destination.insertion, side: "diagonal" },
        },
      },
    }),
    false,
  );
  assert.equal(
    request({
      ...valid,
      action: {
        operation: "split",
        fleet: "fleet-1",
        after: "placement-1",
        axis: "horizontal",
      },
    }),
    false,
  );
});

test("process schema keeps integer bounds and excludes caller authority", async () => {
  const { processTool } = await import("./generated/validate.js");
  const request = {
    expectedVersion: "1",
    action: {
      operation: "send",
      vesselId: "content-1",
      terminalId: "t1",
      pid: 10,
      text: "hello",
    },
  };
  assert.equal(processTool(request), true);
  const { text, ...target } = request.action;
  assert.equal(
    processTool({ ...request, action: { ...target, operation: "stop" } }),
    true,
  );
  for (const pid of [-1, 0.5, 4294967296])
    assert.equal(
      processTool({ ...request, action: { ...request.action, pid } }),
      false,
    );
  assert.equal(
    processTool({ ...request, scope: { kind: "workspace" } }),
    false,
  );
  assert.equal(
    processTool({
      expectedVersion: "1",
      action: {
        operation: "read",
        vesselId: "content-1",
        terminalId: "t1",
        lines: 160,
      },
    }),
    true,
  );
  assert.equal(
    processTool({
      expectedVersion: "1",
      action: {
        operation: "read",
        vesselId: "content-1",
        terminalId: "t1",
        lines: 161,
      },
    }),
    false,
  );
});

test("a workspace reply says applied, refused or uncertain, with or without the owner's answer", async () => {
  const { response } = await import("./generated/validate.js");
  const examples = require("./tests/replies.json");
  assert.deepEqual(Object.keys(examples), [
    "applied",
    "refused",
    "uncertain",
    "unansweredRefused",
    "unansweredUncertain",
  ]);
  for (const [name, reply] of Object.entries(examples))
    assert.equal(response(reply), true, name);
  assert.equal(response({ ...examples.refused, status: "rejected" }), false);
  const { layout: _layout, ...withoutLayout } = examples.applied;
  assert.equal(response(withoutLayout), false);
  const unanswered = examples.unansweredRefused;
  assert.equal(response({ ...unanswered, status: "applied" }), false);
  assert.equal(response({ ...unanswered, status: "rejected" }), false);
  assert.equal(response({ ...unanswered, kind: "busy" }), false);
  const { message: _message, ...withoutReason } = unanswered;
  assert.equal(response(withoutReason), false);
  const { requestId: _requestId, ...withoutRequest } = unanswered;
  assert.equal(response(withoutRequest), false);
});

test("the status reply keeps its shape and the overview reply and request are added beside it", async () => {
  const { socketReply, socketRequest } =
    await import("./generated/validate.js");
  const status = {
    vessel: "vessel-1",
    terminal: "t1",
    version: "412",
    placements: [
      {
        placement: "placement-1",
        voyage: "voyage-1",
        owner: { kind: "fleet", id: "fleet-1" },
        name: "voyager",
      },
    ],
  };
  assert.equal(socketReply({ kind: "status", status }), true);
  assert.equal(
    socketReply({ kind: "status", status: { ...status, voyages: [] } }),
    false,
  );
  assert.equal(
    socketReply({
      kind: "status",
      status: { ...status, placements: undefined },
    }),
    false,
  );
  assert.equal(socketReply({ kind: "noted" }), true);
  assert.equal(socketReply({ kind: "refused", message: "no" }), true);
  const piece = {
    placement: "placement-1",
    name: "voyager",
    typeId: "terminal",
    onScreen: true,
    you: true,
    terminal: "t1",
    activity: "working",
  };
  const overview = {
    status,
    voyages: [
      {
        id: "voyage-1",
        name: "Voyager",
        selected: true,
        fleets: [
          { id: "fleet-1", name: "Voyager", onScreen: true, pieces: [piece] },
        ],
        portals: { visible: false, pieces: [] },
      },
    ],
  };
  assert.equal(socketReply({ kind: "overview", overview }), true);
  assert.equal(
    socketReply({ kind: "overview", overview: { ...overview, extra: 1 } }),
    false,
  );
  assert.equal(
    socketReply({
      kind: "overview",
      overview: { ...overview, status: { ...status, version: 412 } },
    }),
    false,
  );
  assert.equal(socketRequest({ command: "status" }), true);
  assert.equal(socketRequest({ command: "overview" }), true);
  assert.equal(socketRequest({ command: "overview", extra: true }), false);
});
