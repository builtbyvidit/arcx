# Colour, effects, 3D and templates

Decide the one feeling the video should have, choose a filter for it, and put that same filter on
everything. Effects are spice: one kind per video, at the moments that matter.

## Colour

- Correct first, then style. `exposure`, `temperature` and `tint` make shots match; `contrast`,
  `highlights` and `shadows` give shape. Move each by 0.05 to 0.3 and look again.
- `filter` is a finished look. `mix` sets its strength: 0.5 to 0.8 usually beats 1.
- `lift`, `gamma`, `gain` are colour wheels for dark, middle and light tones. `#808080` does nothing.
- `curve` is `"0,0 0.25,0.18 0.75,0.82 1,1"` for a gentle S. `lut` takes a .cube file.
- Grade a whole stretch at once with an `adjust` clip on a track above it. It changes everything
  below for as long as it lasts:

```json
{"op": "add", "track": "grade", "clip": {"type": "adjust", "start": 0, "duration": 12, "filter": "harbour", "mix": 0.7}}
```

- Green screen: `key` is the colour to remove, `keyRange` how much around it. Take the colour from
  the footage, not from memory.

## Effects

`effects` is a list applied in order: `[{"type": "grain", "amount": 0.3}, {"type": "glow", "amount": 0.4}]`.

- `amount` 0.2 to 0.4 is felt, 0.6 and up is seen.
- `glitch`, `shake` and other loud ones belong on a hit in the music, for under half a second. Put
  them on a short `adjust` clip rather than on the shot.
- Animate `mix` to bring an effect in and out.

## 3D

- `tiltY` and `tiltX` turn a clip, `z` moves it nearer or further. 8 to 20 degrees reads as depth;
  beyond 40, words are hard to read.
- `extrude` gives letters and shapes thickness. Use it on one or two big words.
- A `camera` clip moves the view of every track below it. Place pictures at different `z` first,
  then slide the camera a little: the difference in speed is what looks like depth.

```json
{"op": "add", "track": "camera", "clip": {"type": "camera", "start": 0, "duration": 5,
  "keys": {"x": [{"t": 0, "v": "46%"}, {"t": 5, "v": "54%", "ease": "linear"}], "z": [{"t": 0, "v": 0}, {"t": 5, "v": 160, "ease": "inOut"}]}}}
```

## Templates

`add_template` places finished titles, name plates, charts, quotes and overlays, made of ordinary
clips. Call it with no id for the list and the text slots each one takes. Then change what it made
with `set`: the result should look like it belongs to this video, not to the template. Use one
colour set throughout.
