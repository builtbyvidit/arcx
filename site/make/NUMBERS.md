# Putting in final numbers

Rebuild from any folder: `python site/make/build.py`. It writes `site/index.html` and prints
every figure it used, plus a WARNING when a sentence no longer matches the log.

Edit only `final.json`. In its texts, `[arcx.time]`, `[mica.memory]` and `[remotion.ratio]` (its time divided
by ArcX's) are filled in from the race log. The names are those in `race.py`. `[runs]` says how often each tool ran.

| Key in final.json | Change it to | Where it comes from |
|---|---|---|
| `first_race_line` | Index, from 0, of the first line of the new race (now 15) | `out/bench/tools/race.log`: number of lines before the new race. Everything after it counts |
| `heavy.arcx.seconds`, `heavy.arcx.mb` | Time and peak of the heavy film (now 90.0 and 2120, from "2.07 GB") | `seconds` and `peak_mb` printed by `out/bench/heavy/race.py arcx` |
| `text.heavy_remotion` | The result for Remotion, or the reason it failed | The worker looking into it. If it finished, add `"remotion": {"seconds": ..., "mb": ...}` under `heavy` and write `[heavy.remotion.time]` |
| `stress` | Time and memory in each row, in place of `null` | Output of `out/stress/stress.py`. Or save that output as `make/stress.log`: lines starting `ok` fill the rows by the last name in each row. Rows without a result stay off the page |
| `text.speed_note` | Remove "These figures are provisional: other programs were running on the laptop." if the new race ran on a quiet computer | `background_cpu` in race.log |
| `github_arcx`, `github_mica` | Address of each project. `null` leaves its links out | GitHub |
| `not_measured` | Why a tool has no time ("Did not finish here") | race.log lines with `"made": false`. A tool with a good run shows its time and ignores this |
| `must_be_faster`, `must_use_less_memory` | Only if you change those sentences | Checked by build.py |

Nothing to type: the bars, the times and memory in "Ten seconds of film, timed", the "times as long" figures,
the last column of the full tool list, the number of tools, "was faster/slower" for Pycairo and the number of runs. All use the best time and the highest memory among
finished runs from `first_race_line` on.

`cpu` in race.log is wrong on this computer (Windows counts it badly). build.py never reads it. Do not quote it.

If the damaged, missing and empty file tests at the end of stress.py all say `ok`, this can be added to
`text.stress_text`: "Damaged, missing and empty files were refused with a message."

Publish everything in `site/` except `make/`: `index.html`, `hero.mp4`, the jpg files, `icon.svg`, `robots.txt` and `sitemap.xml`. The `make` folder stays here.
