# Indirect light without ray tracing (from Chimera)

From the project **Chimera** by icy, for the RX 5700 XT. This branch carries Chimera's lighting on top of
`rat-speed`.

## The problem

The title lights rooms with ray-traced bounce light. On a card without ray tracing every ray misses: rooms
get no bounce light (black walls, only the window lit), and the title's auto exposure then opens up or closes
down to make up for it, which puts the windows, the sky and the phone's screen wrong too.

## What is added

| Piece | Where | Switch |
|---|---|---|
| **The stand-in for bounce light.** Behind `CS_CacheScreenSpaceRadiance` it measures the lit picture in 64 x 36 cells and keeps a slow memory of how bright the room is. Behind `CS_ScreenProbes_TemporalResolve` it writes an estimate of the bounced light into the title's own diffuse light (160 x 90 points, taken between them by depth, shaded in creases). | `crates/larp-gpu/src/standin.rs`; hooked after a dispatch in `crates/larp-gpu/src/draw.rs` (`State::standin`); the two programs are known by name (`Shader::standin`, `pipeline.rs`) | `LARP_AMBIENT` (default 0.12 without ray tracing; `0` off) |
| **Room memory rules** inside the stand-in: the light rises fast and falls slowly (looking at a wall does not darken the room), stays within 0.6 to 1.6 times its slow mean, never under a quarter of the brightest lately, and a change of 8 times that lasts 240 frames counts as a new place. | `standin.rs`, `mean()` in its HLSL | `LARP_AMBIENT_LIMITS`, `LARP_AMBIENT_ROOM` |
| **The first 120 frames are not measured.** After a load they read about 13 times too bright and held the room too bright for a minute. | `standin.rs`, `after()` | none |
| **The water's reflection colour is cleared before its sky pass** (`8673201660135e58`): texels that pass does not write were read as neighbours by the water's temporal resolve with whatever the memory held (green streaks at some render sizes). | `crates/larp-gpu/src/blackout.rs`; `State::clear_before_run` in `draw.rs` | `LARP_CLEAR_BEFORE_RUN` |

With the stand-in on, two things of this tree step back unless asked for by their own switches: the exposure
ceiling (`LARP_EXPOSURE_CEILING`) is off, and the ambient fill is not drawn (its measures stay: the holds on
particles and reflections read them). `LARP_AMBIENT=0` gives the lighting as it was before this branch.

## Measured (RX 5700 XT, Series X profile, 2560x1440, no upscaler)

| Scene | Frame time | Picture |
|---|---|---|
| Bedroom 09:08 | 39 to 42 ms at 8,000 to 9,000 draws | walls and character lit |
| Terrace 13:00 | 35 to 39 ms at 6,000 draws | sunlit; shade on the dark side |
| Terrace 18:30 | 41 to 46 ms at 7,800 draws | sunset as it should be; no flashes in 90 s with a still camera |
| Terrace 22:00 | 37 to 49 ms at 7,500 draws | lamps and darks right |

The phone (`LARP_PHONE_SCREEN`, this tree's own) reads in the bedroom and on the terrace at 13:00.

## Known and open

- The view behind the raised phone goes dark indoors: the stand-in sees less of the window and its room
  light falls to about a third within half a minute.
- Indoors with a window in view, exposure and the stand-in's strength are tied (exposure is about
  0.0034 / strength). 0.12 was chosen so that interiors expose like a camera indoors. It is not a physical model.
- Not tried here: walking, driving, the town, a moving camera.
- Not ported from Chimera: declining alpha ray candidates in `03e3e26783a5799b`, and telling the title it
  has no ray tracing (this tree makes every ray site a miss instead).

## Lineage

The stand-in is derived from VIctory-RDNA1-Hybrid (GPL-3.0-or-later) and beloooo's VIctory-Belobug-AMD
(where the stand-in can go and in which images); the notes at the top of `standin.rs` name the commits.
