# How a project works

A project is one JSON file. Tracks are drawn in order: later tracks sit on top. Clips on a
track have a `start` and `duration` in seconds. Positions are pixels of the project's own size,
or percentages. `x` and `y` place the clip's anchor, which is its centre unless you change it.

Work in this order:

1. `get_project` to see what is there.
2. `edit` with a list of operations. They succeed together or not at all. If something is
   wrong, the answer names the first operation that failed, its problems and how to fix them.
3. `look` at the frames you changed. Trust the picture, not your expectation of it.
4. `review` before you finish.

## A complete first edit

```json
{"label": "Opening title", "ops": [
  {"op": "setProject", "props": {"width": 1920, "height": 1080, "background": "#14181B"}},
  {"op": "add", "track": "pictures", "clip": {"type": "image", "src": "media/coast.jpg", "start": 0, "duration": 5,
    "brightness": -0.2, "keys": {"scale": [{"t": 0, "v": 1}, {"t": 5, "v": 1.08, "ease": "linear"}]}}},
  {"op": "add", "track": "titles", "clip": {"type": "text", "text": "The coast is\n*moving*", "start": 0.6, "duration": 3.6,
    "x": "8%", "y": "72%", "anchor": "left", "align": "left", "size": 120, "weight": 600, "highlight": "#F2B23E",
    "enter": {"type": "rise", "duration": 0.5}, "exit": {"type": "fade", "duration": 0.3}}}
]}
```

## Things worth knowing

- `add` makes the track when it does not exist. New tracks go on top, so add backgrounds first.
- `*word*` in text takes the highlight colour. `\n` breaks a line.
- `keys` animates a property. Each key has `t` (seconds from the clip's start), `v`, and `ease`,
  which shapes the movement arriving at that key. `hold` jumps at that key.
- `transition` on a clip blends from the clip before it on the same track. They should touch.
- Change one clip with `set`; `null` removes a property. Do not remove and re-add a clip to edit it.
- Use `properties` for the full list of what a clip type can do.
