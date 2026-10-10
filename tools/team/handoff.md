# Supervisor handoff

Read this at the start of a run, act on it, then trim what no longer applies. State that is
already in `issues/` and `tools/team/status.sh` is not repeated here.

## Last updated: 2026-10-10, migration from tools/dispatch

### In flight
- #59 CHANGES REQUESTED by James (tabs under header like Nautilus; Open in New Tab on sidebar library items), in-progress with dev-2. Old: (claim `approved`, owner -, worktree `.worktrees/59`): pre-reviewed and accepted after one
  rejection. Waiting on James's approval (packet `.review/59/review.md`, `wide-tabs.png`,
  `narrow-tabs.png`; `tools/try.sh 59`) and his decision on the tab-bar position: the bar sits ABOVE
  the per-page header bars; "under the header" needs one window-level header (bigger rework). Gaps
  he should know: no clean multi-tab frame-time figure, no context-menu screenshot. On OK:
  `tools/team/merge.sh 59 --james-approved`. #61 depends on it.
- #58 ANSWERED (look exactly like the Apple Music album page, in issue Questions); state stays blocked until usage allows a second dev (tight now; #58 is high priority, start it when dev-1 finishes #11). Old: (claim `blocked`, owner -, worktree `.worktrees/58`, no commits yet): waiting on
  James's A/B/C for the missing-track look (`.review/58/look-options.md`; A = dimmed rows + [+]
  add-to-library, recommended by worker and supervisor; B = normal rows, "Not in library" subtitle
  + [+]; C = dimmed only). Record his answer under the issue's `## Questions`, then a fresh dev
  continues on `issue/58`.

### Run 2026-10-10 (afternoon)
- #11 WAITING FOR A SLOT (tight: dev-2 runs #59 first). James reproduced on real session: no animation; frame log shows a 250 ms main-loop stall at the push (issue Questions has it), so send dev-1 (or fresh dev) this: cut the work done at push time (build rows lazily/idle, fewer widgets) so no stall > ~50 ms. Earlier: James requested changes (no push animation on Show All; back still slides; recorded in issue). State in-progress, dev-1 working, task #3 reopened. Then re-review, resend to James. His real daemon still runs #11's code: offer `tools/dev-daemon.sh` (with display env vars) to return to master after testing.
- #62 filed (Show All on the local artist page), depends on #11; owns library_split.rs (overlaps #7/#56).
- dev-1 idle; usage tight (hook .claude/hooks/usage-watch.sh reports mode changes). #56 and #14 deferred behind #58 (song_row/album_view overlap). Free: #60 (player bar), #37.
- Tooling fixes on master: app id gets `i` prefix; TEAM_CWD leak fixed.

### Waiting on James (ask again, don't decide)
- #11 approval (above).
- #59 approval and tab-bar position (above).
- #58 A/B/C (above).
- #15 (wontfix): stray branch `issue/15` still exists. Ask James: delete or keep?
- #24 Use our own developer token and #34 Move issues and reviews to GitHub are `needs-human`
  (James's own work); never create tasks for them.
- Playback: no standing permission. Ask James before every run that would start a `playback`
  issue (#51, #52, #57); it plays real audio on his account.
- Licensing of recovered Cider sources: no written rule yet beyond "keep them in `.re/`, never
  commit". Ask James how findings derived from them may be used before the first RE task.
- The old supervisor asked James to restart his daemon after #2's pins review (journal,
  2026-10-10); not on the action list any more, so probably done: confirm once.

### Queued
Old dispatcher order: #11 (branch `issue/11` kept, 1 commit, 214 behind master: the dev must rebase
first; it also edits its issue file and `docs/apple-music-api.md`, both in its owns), #7, #14,
#51, #52 (both `playback`). Then by priority: #56 (high), #57 (playback), #60, #37, #18 (rea),
#21. #61 waits for #59.

### Run notes
- Teammates have no task tools: the supervisor marks tasks completed, which runs check.sh through the hook.
- Worktrees moved from `.claude/worktrees/issue-N` to `.worktrees/N` (claims in `.team/claims/`);
  the old `.git/am-dispatch/` state is kept on disk but nothing reads it.
- REA results are trimmed by `.claude/hooks/slim-rea.py`.

### James away (from 2026-10-10 17:25): do not ask him anything
Queue questions here and keep working on unblocked issues. Usage log: tools/team/usage-log.sh (see supervisor.md Token budget); log every spawn/assign/review/merge.
Queued for James: #59 re-review after round 2 (tabs under header); #11 re-review; #58 start (answered); #56/#14 after #58; playback OK for #51/#52/#57; Cider licensing rule; issue/15 delete?

### Next audit (James asked 2026-10-10 to do it soon, without causing rebase pain)
James waived the 1-day rule (2026-10-10): audit as soon as usage is not tight (session resets 19:10; a one-shot cron fires 19:13). Last audit: .review/audit/2026-10-10-f2aedae.md (01:32). Since then 3.4k lines changed, so the size rule is met; the one-day rule opens at ~01:32 on 2026-10-11. Usage must not be tight/stop (tight now: session 78%, resets 19:10). Start it at the first normal-mode moment after 01:32 and not while #59 (window.rs/context.rs/etc.) is mid-rework.
Rules for this audit (add to its task): scope = daemon/, crates/proto|client|amctl, tools/ and the GTK files NOT owned by an in-flight claim (check `owns` of claimed issues); GTK files in flight get a "revisit after #<id> merges" note in the report, no issues. Auditor files issues with narrow `owns`, set `depends` on any in-flight issue sharing a file, group findings that touch the same file into one issue, and mark broad refactors (multi-file moves/renames) `priority: low` with `depends` on all in-flight GTK work, so they run alone when the board is quiet and nothing has to rebase over them.

### #59 APPROVED by reviewer (a2e2cd2), waiting for James
Packet .review/59/ (r2-*.png). Summary: one window header with tab bar under it (Nautilus); Open in New Tab on sections, pins, albums, artists, songs; 5 tabs <16 ms frames, RSS 140 vs 121 MB. For James: Alt+1..9 left as sections (tabs use Ctrl+Tab/PgUp/PgDn); context-menu popup not screenshotted, check by hand; #11 also edits artist_page.rs (second to merge rebases). On OK: tools/team/merge.sh 59 --james-approved. Reviewer has done 3 reviews: respawn before next.

### #11 APPROVED by reviewer-2 (393ddea), waiting for James
Fix: Top Songs page pushed with 12 rows, rest in idle chunks of 5 (song_list::append). Measured only on fake daemon LOWEND=1 (384 -> ~60 ms stall); James must try on the real session (an artist with many top songs; forward and back animate alike): `tools/dev-daemon.sh 11` then `FAKE=0 tools/try.sh 11`, back to master with `tools/dev-daemon.sh`. Merge order: #59 first, then #11 rebases (artist_page.rs). On OK: tools/team/merge.sh 11 --james-approved. #62 then unblocks. reviewer-2 has done 1 review. Slots: dev-1/dev-2 idle; next #58 (answered) with a fresh dev when usage allows.

### Shutdown state (2026-10-10 evening, James asked to wrap up)
- #59 and #11 APPROVED, waiting for James's hands-on OK (see blocks above). Merge #59 first (`tools/team/merge.sh 59 --james-approved`), then #11 must rebase (artist_page.rs), then merge. #62 unblocks after #11.
- #58 APPROVED by reviewer-2 (db70132), waiting for James: try a real partial album (ideally multi-disc), click [+] once. Edge cases noted: library song without catalog_id may duplicate; multi-disc order untested. On OK: tools/team/merge.sh 58 --james-approved (after #59, #11; rebase may be needed).
- Audit cron (19:13) is session-only and will not survive shutdown: next session start the audit once mode is not tight (see Next audit block).
- Teammates dev-1, dev-2, dev-3, reviewer, reviewer-2 are session-bound; respawn fresh ones next run. Usage log: tools/team/usage-log.tsv.
