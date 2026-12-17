# Indirect light without ray tracing

By icy, for the RX 5700 XT: one change cherry-picked from my own unpublished build onto
LumeGX 1.0.8.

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

With the stand-in on, the ambient fill is not drawn unless asked for (its measures stay: the holds on
particles and reflections read them). The exposure ceiling (`LARP_EXPOSURE_CEILING`, 3 EV) stays on with it:
without it daylit rooms ran 3 to 6 EV, sun patches blew out flat white and a veil hung toward the windows. `LARP_AMBIENT=0` gives the lighting as it was before this branch.

## Measured (RX 5700 XT, Series X profile, 2560x1440, the title's own upscaler)

Controlled A-B testing on 1.0.8, the same save and view with and without this change, one run each.

| Scene | 1.0.8 | With this change | Picture |
|---|---|---|---|
| Indoor environment (Jason's house in Key Lento), 09:08 | 37.3 to 39.1 ms at 7,100 to 7,300 draws | 38.3 to 40.0 ms at 7,200 to 7,450 draws | 1.0.8: the room black, only the window lit. With this change: walls, bed and character lit |
| Terrace at night, 22:00 | 36.7 to 38.1 ms at 6,700 to 6,900 draws | 36.2 to 37.4 ms at 6,450 to 6,650 draws | the same in both |

## Known and open

- The view behind the raised phone goes dark indoors: the stand-in sees less of the window and its room
  light falls to about a third within half a minute.
- Indoors with a window in view, exposure and the stand-in's strength are tied (exposure is about
  0.0034 / strength). 0.12 was chosen so that interiors expose like a camera indoors. It is not a physical model.
- Not tried on 1.0.8: daylight outdoors, sunset, the phone, walking, driving, the town, a moving camera.
- Not ported from that build: declining alpha ray candidates in `03e3e26783a5799b`, and telling the title it
  has no ray tracing (this tree makes every ray site a miss instead).

## Lineage

The stand-in is derived from VIctory-RDNA1-Hybrid (GPL-3.0-or-later) and beloooo's VIctory-Belobug-AMD
(where the stand-in can go and in which images); the notes at the top of `standin.rs` name the commits.
