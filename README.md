# ArcX

A video studio that people and AI agents share. One program holds a timeline editor, a command
line, and a set of tools any AI agent can use. All three make the same edits to the same project
file, so an agent's change shows up in your timeline, marked, and one undo takes it back.

It draws on the processor. There is no browser inside it, no graphics card is needed, and nothing
has to be installed besides FFmpeg.

## Start

```
arcx open film.json
```

opens the editor in your browser and makes the project if it does not exist. (In PowerShell, inside the
folder that holds the program, write `.\arcx` for `arcx`.) The project is one
readable JSON file. Media sits in the folder beside it.

From a terminal:

```
arcx new film.json --size 1080x1920
arcx add film.json image coast.jpg scale@0=1 scale@5=1.08:linear --for 5
arcx template film.json headline "title=The coast is *moving*" --palette lagoon --at 0.5
arcx subtitles film.json talk.srt --style duet.lagoon
arcx check film.json
arcx export film.json -o coast.mp4
```

`arcx help` lists everything.

## With an AI agent

ArcX speaks MCP. For Claude Code:

```
claude mcp add film -- C:\path\to\arcx.exe mcp C:\path\to\film.json
```

Other agents take the same command, `arcx mcp film.json`. The agent gets 19 tools with plain
arguments and short guides it can read on pacing, type, captions, sound, colour and more. It can
look at frames of its own work and check it for mistakes. The editor also has an assistant panel
that uses an agent you already have installed.

## As code

A film can also be a script. You change the script, and the video follows.

```js
import { film, text, video, model, sequence, move } from './arcx.js';

export default ({ title = 'Hello' }) => film({ width: 1920, height: 1080 },
  sequence([video('beach.mp4', { for: 4 }), video('town.mp4', { for: 4 })], { transition: move('fade', 0.5) }),
  [text(title, { for: 3, size: 140, y: '87%', enter: move('words', 0.8) })],
  [model('torus', { for: 8, material: 'metal', fill: '#D4AF37', animate: { tiltY: t => t * 60 } })]);
```

`arcx run film.js --watch` writes `film.json` each time you save, and an open editor follows along.
`arcx code film.json` goes the other way and turns a project into a script. Scripts need Node, Bun or
Deno; projects do not. Your code editor completes every property from the `arcx.d.ts` beside the script.

## Many videos from one

Put `{{city}}` in any text, colour or file name and a default in the project's `vars`. Then:

```
arcx export card.json -o "out/{{city}}.mp4" --batch cities.csv
```

## Web pages as clips

`arcx web film.json page.html` plays a page made with CSS, GSAP, Three.js or Lottie and adds it as a
transparent clip. This is the only command that needs a browser. It uses the Chrome, Edge or Brave
that is already on the computer.

## What is inside

| | |
|---|---|
| Caption styles | 28 designs. With their colour sets and typefaces, 768 looks |
| Transitions | 30 |
| Effects | 40 |
| Colour filters | 24, plus exposure, wheels, curves, .cube tables and green screen |
| Entrances and exits | 19 |
| Templates | 32, each in 10 colour sets |
| 3D | Tilt, depth, thick letters, a camera over all tracks. 16 solid bodies in 8 materials, and .obj and .stl models |
| Editing skills | Cut pauses, cut ums, punch in, cut to the beat, split scenes, reframe, slideshow, music bed, review |
| Sound | Composed music in 10 moods, 23 effects, voices already on the computer, ducking, loudness |
| Speech to text | Runs on the computer with models you choose. A model is downloaded only if you say so |
| Stock | Wikimedia Commons, Openverse, NASA and Internet Archive without a key; Pexels, Pixabay and Freesound with one. Credits are kept with the project |
| Files | SRT and VTT in and out. MP4, WebM, MOV with transparency, GIF, WAV, picture sequences and HLS for streaming. A part, another frame rate, or the graphics chip on request |

`arcx effects`, `filters`, `transitions`, `moves`, `templates`, `styles` and `looks` list them.
`arcx preview film.json effect glitch` draws one.

## Limits

- 3D models are lit as in a photo studio. They have no textures, bones or shadows on each other.
- Colour is 8 bits a channel. There is no HDR.
- There is no motion tracking, automatic cut-out of people, or picture and video generation.
- Music is composed by rules. It is a bed to talk over, not a song.
- Built and tested on Windows. The code has macOS and Linux paths that have not been run.

## Building

Built with Rust 1.100: `cargo build --release`. `cargo test --workspace` needs FFmpeg on the path.
[CONTRACTS.md](CONTRACTS.md) describes the parts and how they fit.

## Licence

MIT, see [LICENSE](LICENSE). The libraries inside the program keep their own licences, listed in
[THIRD-PARTY.txt](THIRD-PARTY.txt). The clip and the pictures of a forest in `site/` come from Big Buck Bunny,
© Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/). The site's typeface is
Epilogue, under the SIL Open Font License.
