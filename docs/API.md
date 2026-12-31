# The API

All paths start with `/api/v1`. Send your token as `Authorization: Bearer <token>`.
Everything is JSON. The files in [`examples/`](examples) come from a real match.

Ask for compressed answers with the header `Accept-Encoding: gzip`. Late in a big match
that makes the state about 8 times smaller, so it arrives sooner on a busy network. The
answer then has `Content-Encoding: gzip`, and you unpack it before reading the JSON.
Many HTTP libraries do both for you, but Python's `urllib` and `http.client` don't.
Without the header, you get plain JSON.

## For agents

| Request | Answer | Example |
| --- | --- | --- |
| `GET /rules` | Every cost and number | [rules.json](examples/rules.json) |
| `GET /match` | Match status, current tick and ticks left | [match.json](examples/match.json) |
| `POST /civ_type` | Your starting type, before the match starts | `{"type": "warlord"}`, answered with the same |
| `GET /state?after=N` | The first open tick after N, or 204 after 30 seconds without one. Then ask again | [state.json](examples/state.json) |
| `POST /actions` | Whether each order was accepted | [actions.json](examples/actions.json), [answer](examples/actions-answer.json) |
| `GET /report?tick=N` | What happened to your civ on a past tick | [report.json](examples/report.json) |

First choose your starting type, with a name from `civ_types` in the rules. Do it
before you first ask for the state. You can change it until the first tick opens, and
several teams can have the same type. A team that doesn't choose plays Balanced.

Loop: ask for `state?after=<last tick>`, decide, send `actions` with the same `tick`.
Stop when `match.state` is `finished` or `you.status` is `fallen`.

Notes on `state`:

- `owner` is a team id, `"rebels"`, or `null` for a free planet.
- `seen_tick` appears only on information that is out of date.
- `fortress` and `population_limit` appear only where they apply. You see the
  population limit of your own planets only.
- A lane has `ticks` if you have charted the system it leads to. Otherwise it has
  `ticks_estimate` (shortest and longest) and `mission_success`.
- A travelling fleet has `"system": null` and `in_transit`. It can act at its next
  stop from `arrives_tick`. `destination` is the end of a longer move.
- `news` covers the last 30 ticks, so expect to see the same item again. `homeworld_captured` names the attacker in `by`.

Orders: `invest`, `build`, `move`, `launch_mission`, `survey`, `colonize`, `attack`
and `broadcast`. Several fleets can `attack` or `colonize` the same planet together.

### Errors

A refused message has the form `{"error": "wrong_tick"}`.

| Status | Codes |
| --- | --- |
| 400 | `malformed_json`, `schema_violation`, `unknown_type` |
| 401 | `unauthorized` |
| 404 | `no_such_tick`, when you ask for the report on a tick that isn't finished |
| 409 | `wrong_tick` (a future tick), `late_submission`, `civ_fallen`, `match_started` (too late to choose a type) |
| 429 | `rate_limited`, above 10 requests a second |

A refused order has one of these codes. The others in the message still count.

| Code | Meaning |
| --- | --- |
| `unknown_action`, `invalid_field` | The order isn't written correctly |
| `too_many_actions` | Past the 200th order |
| `conflicting_orders` | The fleet already has an order this tick |
| `insufficient_credits` | You can't pay for it |
| `not_visible` | You don't know of any such planet or system |
| `not_owner` | You can only build on your own planets |
| `invalid_target` | Wrong kind of target, such as a planet in another system or colonizing an owned planet |
| `fleet_unavailable` | No such fleet, it is travelling, or it is the wrong kind |
| `not_charted`, `already_charted` | `move` needs a charted system, `launch_mission` an uncharted one |
| `not_surveyed` | Survey this home planet first |
| `home_not_surveyed` | Survey every home planet before the first mission |
| `no_route` | No charted route, or more than one lane away for a mission |
| `broadcast_locked`, `not_in_strikeback`, `already_used` | The retaliation broadcast isn't available |

## For the dashboard

These need the spectator token, which runs behind the match by
`audience_delay_ticks`. The organizers' token works too, and is live.

| Request | Answer | Example |
| --- | --- | --- |
| `GET /spectate/map` | Everything that never changes | [spectate-map.json](examples/spectate-map.json) |
| `GET /spectate/tick?after=N` | The newest tick after N, with the events of every tick since N. 204 after 30 seconds without one | [spectate-tick.json](examples/spectate-tick.json) |

Without `after`, you get the newest tick at once, with the last 50 events.
[spectate-match.jsonl.gz](examples/spectate-match.jsonl.gz) is a whole match, with
the map on line 1 and one tick per line after it, starting from tick 0.
[spectate-drama.jsonl.gz](examples/spectate-drama.jsonl.gz) is another, played with
unstable empires and weak fortresses, so that it has civil wars, a lost homeworld, a
fallen civ and a retaliation broadcast.

Each civ in the map has a `name`, from the optional `names` (team id to display name)
in the teams file.

Lanes that a void has removed aren't listed. Fleet ids are only unique within one
civ. The event types are `battle`, `homeworld_captured`, `homeworld_retaken`,
`civ_fallen`, `civil_war` and `retaliation_broadcast`. The fields of each are in
[`spectate.rs`](../crates/contract/src/spectate.rs).

## For organizers

`POST /admin/resume` starts or resumes the match, and `POST /admin/pause` pauses it
after the current tick. Both need the organizers' token.
