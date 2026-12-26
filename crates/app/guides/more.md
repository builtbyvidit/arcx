# Many videos, nested projects, 3D and web pages

## One project, many videos

Give a project `vars` and use them as `{{name}}` in any text, colour or file name. The value in
`vars` is the default.

```json
{"label": "Make it a template", "ops": [
  {"op": "setProject", "props": {"vars": {"city": "Oslo"}}},
  {"op": "set", "id": "title", "props": {"text": "Morning in {{city}}"}}
]}
```

`export` with `rows` makes a video for each: `[{"city": "Lima"}, {"city": "Tokyo", "number1.to": 40}]`.
A name with a dot sets one property of one clip, such as `title.fill`.

## A project inside a project

A clip of type `project` plays another project file, with its sound. Build an intro, a lower third
or one scene on its own, then place it like a video. It can be trimmed, sped up, tilted and graded.

## 3D

- `tiltX`, `tiltY` and `z` place any clip in depth. A `camera` clip moves through all tracks below it.
- `extrude` gives text and shapes thickness.
- A `model` clip shows a solid: `{"type": "model", "body": "torus", "material": "metal", "fill": "#D4AF37"}`.
  It takes `body` or `src` (an .obj or .stl file), `material` and `fill`.
- Turn a model with keys on `tiltY`, linear, about 60 degrees a second. A small steady `tiltX` of -15 shows
  its top. Give it a soft `shadow`.

## A web page as a clip

`web_clip` plays an HTML page from the project folder once and keeps it as a transparent video. Use it for
what clips cannot do: GSAP timelines, Three.js scenes, Lottie. Leave the page's background clear. CSS
animations, timers and `requestAnimationFrame` run on ArcX's clock, so every frame is exact.
