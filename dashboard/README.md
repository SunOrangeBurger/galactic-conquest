# Live dashboard

The big-screen page the audience watches during a match. It is plain HTML, CSS
and JavaScript with no build step and no dependencies, and it loads nothing from
the internet. Any web server can serve this folder.

## Try it without a match

```
python3 -m http.server 8000 --directory dashboard
```

Then open <http://localhost:8000/?demo>. The demo invents a match in the browser.
It is only for rehearsing the screen: it is not the game engine and its results
mean nothing for balance.

| Address option | Effect |
| --- | --- |
| `?demo` | Made-up match |
| `&teams=20` | Number of teams, up to 20 |
| `&seed=3` | A different match |
| `&start=900` | Begin at this tick |
| `&speed=10` | Ten times faster |
| `&length=5760` | Total ticks |
| `&hold=paused` | Freeze in a state: `waiting` or `paused` |
| `?replay=match.jsonl` | Play a recording. `speed` and `start` work here too |
| `?title=Finals` | Change the heading |
| `?live` | Say that this is the undelayed organizers' view |

## In a real match

The match server serves this page itself, at `/`. With no `demo` or `replay`, the
page follows `/api/v1/spectate` on the server it came from. Use `?server=http://host:port/api/v1/spectate` for another one, which
must then allow cross-origin requests. Put the spectator token after a `#`, so
that it stays out of server logs: `/?title=Finals#token=SECRET`.
With the organizers' token the feed has no delay, so add `?live` as well.

The page reconnects by itself, and can be reloaded at any time. Click a team on
the scoreboard to pick it out on the map, and click again to let go.

## Reading the map

- Every team keeps one number and one colour for the whole match. The number is
  always shown, because 20 colours can't all be told apart by everyone.
- Ground takes the colour of whoever holds the most value in that system, and is
  brighter the more of it they hold. Dots are planets, larger when richer.
- A square is a homeworld with its original owner's number. It turns hollow when
  someone else holds it. During strikeback it also gets a ring and a countdown.
- Distances from the centre are stretched so that crowded systems can be told
  apart. Lanes are exact.
- A thin ring is a battle and a wide ring is major news.

## Feed

The page reads the spectator feed in `docs/API.md`. `js/model.js` (`readMap` and
`readTick`) is the only place that knows the field names, and `js/demo.js`
produces the same format. The feed has no team names, so `team_07` is shown as
"Team 07" unless a civ on the map has a `name`.

To record a real match, turn its log into a recording:
`galactic replay record match-log.jsonl match.jsonl`. Recordings ending in `.gz`
also work.

| File | Job |
| --- | --- |
| `js/feed.js` | Server, recording and demo sources |
| `js/model.js` | Reads messages, decides what is news |
| `js/geometry.js` | Territory shapes |
| `js/galaxy.js` | Draws the map |
| `js/palette.js` | Team colours |
| `js/main.js` | Clock, scoreboard, news |
| `js/demo.js` | The made-up match |

Tests need Node 22 or later: `node --test 'dashboard/test/*.test.mjs'`

The typeface is Archivo, under the SIL Open Font License in `fonts/LICENSE`.
