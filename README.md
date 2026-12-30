# vestigator

![Made with VHS](https://vhs.charm.sh/vhs-1kdIVDxdpKS7YCXpVJeEUO.gif)

An all-in-one study tracker for the terminal: syllabus progress, a planner with recurring tasks,
habits, daily question counts, spaced revision, mock-test analysis and a mistake notebook. Its
features are modelled on [chaosprep](https://chaosprep.in). Timing is done by
[portside](https://github.com/jayanaxhf/portside).

- **Syllabus**:
  - Subject › Unit › Chapter › Topic, with built-in presets for JEE, NEET, CBSE 10/12 and
    DSA / competitive programming.
  - Presets can ship resources. The DSA preset has tutorials and problems on every chapter.
  - Chapters have a priority (A–D) and three progress tracks: lectures, practice and revision.
  - Each chapter shows its time from portside.
- **Timing with portside**: press `s` on a chapter to start a portside session linked to it, or
  `S` to resume the unfinished one. vestigator steps aside while portside runs, then reads the
  time back.
- **Planner**: a week agenda and a month calendar. Tasks can have time slots, estimates,
  subtasks, chapter links and repeat rules (daily, weekdays, `mon,thu`, `every:3d`).
- **Habits**: schedules, counts with targets, streaks and a heatmap.
- **Questions**: a daily target, a streak, a 7-day chart and a heatmap.
- **Revision**: standard, Fibonacci or SuperMemo interval ladders, with a due queue.
- **Mocks**: per-subject scores and accuracy, a trend, and a trajectory against your target.
- **Mistakes**: a log by type (conceptual, calculation, silly, formula, time), linked to chapters
  and mocks, with a profile of which kinds dominate.
- **Today and Stats**: the exam countdown, today's numbers, study heatmaps, per-subject time and
  your top chapters.
- **Look**: borderless surfaces, accent stripes and subject tints, as in
  [étudier](https://github.com/jayanaxhf/etudier). Four themes, plus your own.

Everything is stored locally in SQLite.

## Install

```sh
cargo install --path .
cargo install portside-tui   # for timing
vestigator
```

## Getting started

```
:presets                                 pick a built-in syllabus and start an exam from it
:exam new jee "JEE 2027" 2027-01-22      create an exam from a preset, with its date
:exam new custom "Boards" 2027-03-01     or start from a blank syllabus
```

Use `1`–`9` or `Tab` to switch screens, `:` to open the command line, `?` for help and `q` to
go back. The keys `a`, `e`, `m` and `t` open the command line pre-filled, so a form is just
the rest of a command.

## Screens and keys

| Screen | Keys |
|---|---|
| **`:presets`** | A popup of the built-in syllabi and a blank exam. `Enter` starts an exam from the highlighted one (type its name and date), `m` adds its subjects to the active exam, `Esc` close |
| **Any screen: `E` exams** | A popup of every exam with its countdown and progress. `Enter` switch, `a` add, `e` rename, `d` set the date, `x x` delete, `Esc` close |
| **1 Today** | `a` add a task, `+` one question, `t`/`h`/`r` jump to planner, habits, revision |
| **2 Syllabus** | `j`/`k` move, `h`/`l`/`Enter` fold. `1`/`2`/`3` cycle lectures, practice and revision; `!`/`@`/`#` cycle them back. `Space` cycles a topic's status. `p` priority. `s`/`S` time and resume in portside. `r` revise. `t` task, `m` mistake. `a` add child, `A` add subject. `e` rename, `n` notes, `o` resource. `J`/`K` reorder. `x x` delete. `/` filter, `c` clear the filter, `z`/`Z` fold or unfold all |
| **3 Planner** | `Space` cycles to do → doing → done. `a` add, `b` subtask, `e` edit. `<`/`>` move a day. `s` time. `x x` delete, or skip one occurrence of a repeating task. `X` end a series. `[`/`]` change week, `T` today, `v` month view |
| **4 Habits** | `Space`/`+` log, `-` undo, `a` add, `x x` archive |
| **5 Questions** | `+`/`-` one, `]`/`[` ten, `e` set the count |
| **6 Revision** | `Enter` reviewed (next rung), `s` time, `x x` drop |
| **7 Mocks** | `a` add a mock, `s` add a subject score, `m` log a mistake, `x x` delete |
| **8 Mistakes** | `a` add, `f` filter by kind, `s` time the chapter, `x x` delete |
| **9 Stats** | `d`/`w`/`m`/`a` range, `r` refresh |

In the syllabus, `1`–`3` are the progress tracks, so only `4`–`9` and `Tab` switch screens there.

## Commands

| Command | Effect |
|---|---|
| `:exam new <preset\|custom> <name> [date]` | Create an exam and switch to it |
| `:exam use <slug>` · `:exam date <date\|none>` · `:exam rename <name>` | Switch exams, set the date, rename. `date` and `rename` act on the active exam, or on another with `exam:<slug>` |
| `:exam merge <preset>` · `:exam rm <slug>` · `:exam` | Add a preset's subjects, delete an exam, open the exam switcher |
| `:subject <name>` · `:add <name>` | Add a subject, or a child of the selected node |
| `:rename <name>` · `:note <text>` | Rename the selection (a syllabus node, or a task in the planner); set notes (`\n` for new lines) |
| `:res <book\|video\|notes\|dpp\|link\|problem> <title> [url]` | Attach a resource to the selected node |
| `:filter pri:a status:doing\|todo <words>` | Filter the syllabus |
| `:task <title> [due:] [est:] [at:] [repeat:] [until:] [ch:]` | Add a task, e.g. `due:fri est:45m at:9-10:30 repeat:weekdays ch:phy/kinematics` |
| `:sub <title>` | Add a subtask to the selected task |
| `:habit <name> [every:<rule>] [target:<n>]` | Track a habit |
| `:solved <n\|+n\|-n>` · `:target <n>` | Set today's question count for the active exam; set the daily goal, shared by all exams |
| `:method standard\|fibonacci\|supermemo` | Interval ladder for chapters added to revision |
| `:mock <name> [on:<date>] [target:<marks>]` | Log a mock test |
| `:score <subject> <got>/<max> [att:N] [cor:N]` | Add a subject score to the selected mock |
| `:mistake <kind> <text> [ch:<key>] [mock:<id>]` | Log a mistake |
| `:theme <name>` · `:rollover <hour>` · `:portside <path>` | Settings |
| `:export [file]` · `:import <file>` | Full JSON backup and restore |

Dates can be `today`, `tomorrow`, a weekday such as `fri` (the next one), `+3d` or `2027-01-22`.
Repeat rules are `daily`, `weekdays`, `weekends`, `mon,wed,fri` or `every:3d`.

## How timing works

vestigator never runs a clock. When you press `s`, it suspends itself and runs:

```
portside --topic <chapter> --link-exam <exam slug> --link-path <chapter key>
```

The exam slug (`jee-2027`) and the chapter key (`phy/kinematics`) are stable ids. Renaming
either one never orphans time you have tracked. When portside exits, vestigator reads the time
back:

- `portside --print-linked-summary <exam> <key>` gives the selected node's total, its session
  count, and the unfinished session that `S` resumes.
- `portside --print-linked-report <exam> [--since DATE]` gives seconds per day per chapter.
  This feeds the dashboard, streaks, heatmaps and per-subject stats.

In portside, pause (`p`) or complete (`c`) a session before quitting with `q`. portside only
saves time when a session stops running; a session quit while running is left unfinished, and
`S` resumes it.

`--print-linked-report` is newer than portside 0.6.4. With an older portside, the Stats screen
says so, and the syllabus falls back to per-node summaries.

## Configuration

`config.toml` lives in the platform config directory (`~/.config/vestigator/` on Linux):

- `theme`: `default`, `paper`, `rose`, `mono`, or your own theme. `vestigator --init-theme mine`
  writes a starter `themes/mine.toml`.
- `active_exam`
- `day_rollover_hour` (default 4): work before this hour counts toward the previous day.
- `question_target` (default 50)
- `revision_method`
- `portside_bin` (default `portside`)

The database is `vestigator.db` in the platform data directory. Use `--db <path>` for another
file.

## Presets

Presets live in `content/*.toml` and are compiled into the binary. A preset looks like this:

```toml
id = "jee"
name = "JEE Main & Advanced (PCM)"

[[subject]]
key = "phy"
name = "Physics"

[[subject.unit]]
name = "Mechanics"

[[subject.unit.chapter]]
key = "kinematics"
name = "Kinematics"
priority = "A"                  # optional, A–D
topics = [                      # optional
  "Projectile motion",
  # a topic can be a table with its own resources
  { name = "Relative velocity", resource = [{ kind = "problem", title = "River crossing" }] },
]
resource = [                    # optional; kinds are those of :res
  { kind = "notes", title = "Kinematics notes", url = "https://example.com/kinematics" },
]
```

`vestigator --check` validates the built-in presets: unique slug keys, names, priorities, and
resource kinds, titles and URLs.
`vestigator --check my.toml` validates your own files. `cargo test` runs the same checks.

### Notes on sources

- **JEE** follows the chapter list of the NTA JEE Main syllabus, split into the chapters most
  coaching material uses. For example, Coordinate Geometry becomes Straight Lines, Circles,
  Parabola, Ellipse and Hyperbola. Topics that are only in the JEE Advanced syllabus are not
  marked separately; add them with `a`. The A–D priorities are a rough weightage guide, not
  official data.
- **NEET** uses the NCERT Class 11 and 12 chapters for Physics and Biology, grouped into NEET
  units, and the units of the NMC NEET UG syllabus for Chemistry.
- **CBSE 10 and 12** use the rationalised NCERT chapters, grouped into CBSE units. Languages,
  electives and commerce subjects are not included; add them with `:subject`.
- **DSA** (`:exam new dsa "CP"`) runs from first loops to ICPC World Finals and past it, in five
  tiers: Foundations, Core, Advanced, ICPC and Beyond. The tiers roughly match Codeforces ratings
  below 1200, 1200–1700, 1700–2200, 2200–2600 and above 2600. Every chapter below Beyond
  comes with a tutorial and problems. The tutorials come from the Competitive Programmer's
  Handbook, cp-algorithms, the USACO Guide and Codeforces EDU. The problems come from CSES,
  the AtCoder DP and Library practice contests, Library Checker, Codeforces and Kattis. Key
  topics have their own problem. Use Lectures for learning the idea, Practice for solving the
  problems and Revision for coming back to them. Priority A is core to its tier and D is niche.
  The links were checked in December 2026.
- Syllabi change from year to year, so check a preset against the current official syllabus
  before relying on it.

## License

Dual-licensed under MIT and the Unlicense, at your option.

## Other tools that may be useful
- [portside](https://github.com/jayanaxhf/portside): A standalone study session tracker.
- [starboard](https://github.com/jayanaxhf/starboard): A simple, TOML based syllabus tracker.
