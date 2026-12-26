# Motion

- Movement explains something: where to look, what belongs together, what changed. If it explains
  nothing, leave the thing still.
- Pick one entrance for the whole video and keep it. `rise` or `fade` suits nearly everything.
  Keep `pop`, `letters` and `typewriter` for a moment that earns it.
- Entrances take 0.35 to 0.6 seconds and slow down as they arrive (`outQuart`, `outExpo`). Exits
  take about two thirds of that. Plain cuts out are fine.
- Things that belong together arrive 0.06 to 0.12 seconds apart, in reading order.
- Never start two unrelated movements in the same moment.
- A slow push on a still picture is 5 to 10 percent over the whole clip, with `linear` ease. More
  looks like a mistake; easing makes it lurch.
- `spring` and `bounce` read as playful. Do not use them on serious subjects or on body text.
- One kind of transition per video, on perhaps one cut in five, where time or place changes.
  Everything else is a straight cut.

Move something with keys:

```json
{"op": "set", "id": "shape1", "props": {"keys": {"x": [{"t": 0, "v": "20%"}, {"t": 0.8, "v": "50%", "ease": "inOutQuart"}]}}}
```
