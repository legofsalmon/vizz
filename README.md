# vizz

Realtime generative visuals for VJing. Native Rust + wgpu (Metal on macOS,
Vulkan/DX12 on Windows), built to feed Resolume / TouchDesigner / MadMapper
over Syphon, Spout, and NDI, and to be played live over OSC and MIDI.

**Status: phase 9 — inputs.** A procedural particle field
rendered into a fixed-resolution master texture and published over
**Syphon** on macOS (zero-copy) and **NDI** on the network (async
readback, never stalls the renderer), and sent as uncompressed
**ST 2110** video for broadcast gear.

Geometry is eight morphing modes including two strange attractors and a
point-cloud pair, with **PLY/XYZ import** and colour. Colour runs through
cosine palettes driven by index, radius, depth or height. A
feedback/mirror/glow/shift chain sits on the output, and a real camera
with orbit, field of view and depth of field looks into an optional
wireframe **room** sized to the frame for forced perspective and parallax.

Control is OSC, MIDI, and a **node graph** — sources, operators and
parameter sinks on a pannable canvas, with saved patches. Modulation
sources include LFOs, a beat clock, and **audio** analysis: four
configurable spectral bands plus tempo detection.

**Presets** capture every knob: six ship with the app, your own save
alongside them, and any of the first ten fires from a number key, from
OSC, or from a MIDI button. The control panel groups and filters its
parameters and marks the ones being modulated; the stripped-back
**performance layout** puts presets and eight assignable faders on one
screen. There is health monitoring and a headless benchmark mode, and both
outputs work windowed *and* headless.

It also **takes video and geometry in**, not just out: NDI video from
another machine or app, and **live point clouds** streamed as PLY over TCP
or watched from a file, which morph against loaded scans and attractors
like any other cloud.

Spout is the notable gap. Windows is built and tested in CI.

## Install (macOS, no developer tools)

The download button on **[vizz.letissier.ie](https://vizz.letissier.ie)**
always serves the newest release; the one-liner below does the same from
a terminal.

```sh
curl -fsSL https://raw.githubusercontent.com/legofsalmon/vizz/main/scripts/install.sh | bash
```

This puts `vizz.app` (with Syphon embedded — nothing else to install) in
your Applications folder. You can also grab the bundle directly from the
[latest release](https://github.com/legofsalmon/vizz/releases/latest).

**Releases are signed and notarized, so they double-click normally** —
no right-click → Open. Every release is checked with `spctl -a -t install`
and `stapler validate` before publishing, so it is asserted rather than
assumed; v0.4.0 was the first to clear it. A build made without the
Developer ID secrets (a fork, or a local `make-app.sh`) is ad-hoc signed
and does need right-click → Open on first launch. Each release's notes
say which it is.

Double-clicking runs 1280×720 with OSC on udp/7000 and Syphon on (the
window title shows the live settings). Flags below need a terminal run.
To build your own bundle from source: `./scripts/make-app.sh` → `dist/vizz.app`.

## Running from source

```sh
cargo run --release                 # windowed, OSC on udp/7000
cargo run --release -- --osc-port 9000 --width 1920 --height 1080
```

Escape (pressed twice) or closing the window quits. Logs (including the
2-second health line) go to stderr; tune with `RUST_LOG=debug`.

OSC listens on every interface by default so a tablet across the stage
can drive it — which also means anyone on the venue's wifi can. On a
network you don't control, restrict it: `--osc-bind 127.0.0.1` accepts
only this machine.

The scene renders at the fixed `--width`×`--height` output resolution into
a master texture; the window is only an aspect-fitted preview. Resizing
the window never changes what receivers see.

### Syphon output (macOS)

The master texture is published as a Syphon server named `vizz` (change
with `--syphon-name`). It appears automatically in Resolume, VDMX,
MadMapper, Syphon Simple Client, etc. Flags: `--no-syphon` disables it;
Syphon frames are published the right way up by default: Metal renders
with the origin at the top left and Syphon's convention is OpenGL's,
origin at the bottom, so the flip flag has to be set for receivers to
show vizz upright. Pass `--syphon-flip false` if your receiving app
corrects for the flip itself and so shows vizz upside down.

Syphon.framework is loaded at runtime — no link-time dependency — so the
binary runs without it (the output just reports unavailable). Easiest
setup:

```sh
./scripts/fetch-syphon.sh    # provides Syphon.framework in ./vendor
cargo run --release
```

Note: the official prebuilt Syphon SDK is Intel-only, so on Apple
Silicon the script builds the framework from source, which needs Xcode
installed (one-time, ~30s). The vizz.app bundle ships with a universal
framework already embedded, so app users never need Xcode.

Or download it yourself from
<https://github.com/Syphon/Syphon-Framework/releases> and put it in any
of, in search order:

1. `$VIZZ_SYPHON_FRAMEWORK` (path to `Syphon.framework`)
2. `<binary dir>/../Frameworks/` (app-bundle layout) or next to the binary
3. `./vendor/Syphon.framework` or `./Syphon.framework` (working dir)
4. `~/Library/Frameworks/` or `/Library/Frameworks/`

Publishing is ordered on wgpu's own Metal command queue, directly after
each frame's submit — no cross-queue synchronization, no added latency,
and `--headless` publishes too, so vizz can run as a windowless Syphon
source.

### Headless / benchmark mode

```sh
cargo run --release -- --headless --frames 600 \
    --report bench.json --dump frame.png
```

Renders offscreen at a fixed 60 fps timestep, then writes a JSON health
report (fps, frame-time percentiles, over-budget frames, RSS, CPU) and
optionally the final frame as a PNG. This is the regression benchmark:
run it before and after a change and diff the reports. It exercises the
exact frame path of a live set minus the swapchain.

### Finding out where a frame goes

Every two seconds vizz logs a health line:

```
fps 118.4 | frame avg  8.42ms p95  9.10ms p99 11.30ms worst 14.02ms | over-budget 0.2% (total 12) | rss 412 MiB | cpu 91% | ui  1.83ms
```

`ui` is the part of the frame spent building and drawing the interface —
CPU work on the render thread, which scales with what is on screen rather
than with the output size. The rest is the render passes and the wait for
vsync. When a frame goes over budget that split is what says which half to
look at, and it is the number to quote in a bug report.

Two readings worth knowing:

- **`avg` high and `p99` close to it** is uniform work — every frame costs
  more. **`avg` high while `p95` is low and `worst` is in the hundreds of
  milliseconds** is a periodic stall dragging the mean, which is a
  completely different problem with completely different causes.
- **Run once with `--no-gui`** to get the frame cost with the whole
  interface out of the picture. The health line still prints, so this is a
  one-command A/B for "is it the visuals or the panel".

Note that `over-budget` is measured against 60 fps. On a 120 Hz display
the real deadline is 8.33 ms, so read `frame avg` rather than the
percentage there.

### NDI output (all platforms)

```sh
cargo run --release -- --ndi --ndi-name vizz --width 1920 --height 1080
```

Publishes the master texture as an NDI source on the network, so other
machines running Resolume/TouchDesigner/OBS can pick it up. Requires the
[NDI Tools/Runtime](https://ndi.video/tools/) redistributable — like
Syphon it is loaded at runtime, so the binary builds and runs without it
and the output simply reports itself unavailable. Set `VIZZ_NDI_RUNTIME`
to point at the library explicitly if it lives somewhere unusual.

Or press **Send out** and turn NDI on there, which is
remembered for the next launch. `--ndi` turns it on for a launch whatever
the panel last said.

Unlike Syphon, NDI cannot be zero-copy: it needs pixels in main memory.
The render thread still never waits for them —
`crates/vizz-io/src/readback.rs` keeps a ring of staging buffers, encodes
each frame's GPU→CPU copy and returns immediately, and a dedicated send
thread transmits whatever has finished. Rows keep wgpu's 256-byte padded
stride all the way to the wire (NDI accepts a line stride), so pixels are
never repacked. If the GPU or the network falls behind, frames are
**dropped for that output** and counted — never awaited, because losing an
NDI frame is survivable and missing vsync is not.

### ST 2110 output (all platforms)

```sh
cargo run --release -- --st2110 239.1.1.1:5004 --st2110-rate 50 --width 1280 --height 720
```

Sends the master as uncompressed SMPTE ST 2110-20 video, for broadcast
gear that takes no NDI: vision mixers, multiviewers, IP-to-SDI
gateways. It goes out as YCbCr 4:2:2 at 10 bits, BT.709 SDR, the form
those receivers take without being asked, which is heavy: 720p50 is
0.92 Gb/s and 1080p50 2.07 Gb/s, so anything above 720p50 needs a
10 Gb/s link. Send it on a wired media network, never over Wi-Fi, where
multicast at that rate takes the network down for everyone. The
master's eight-bit values are sent as R'G'B' as they stand, and alpha is
dropped.

A receiver joins from the stream's SDP file, which is written when the
output starts: `st2110.sdp` in the config folder, or wherever
`--st2110-sdp` says. Give `--st2110` a second time for the other leg of
an ST 2022-7 pair, `--st2110-interface` to pick the network port, and
`--st2110-name` for the name receivers list.

Frames go out on the SMPTE Epoch, stamped by the system clock. On a
machine whose clock follows PTP (`ptp4l` and `phc2sys` on Linux), name
the grandmaster with `--st2110-clock <grandmaster>:<domain>`, or
`traceable`, and the stream lines up with every other source in the
plant. Without it the SDP file names this machine's own clock
(`localmac`): a receiver with a frame synchroniser takes the stream, but
it lines up with nothing else.

The stream keeps its own rate, `--st2110-rate` or else `--fps`, whatever
vizz renders at: ST 2110 wants a frame every period. Pictures from a
renderer running faster are left out, and a renderer running slower, or
held while the licence is checked, has its last picture repeated, so the
stream freezes rather than breaks up.

Like NDI it needs pixels in main memory, and takes them through the same
readback ring, so the render thread never waits. A packing thread turns
the newest picture into pixel groups just before each frame is due
(about 6.5 ms for 1080 lines on one 2.1 GHz Xeon core), and a send
thread paces the packets across the frame, which keeps one core busy.
That pacing, on ordinary sockets, holds an ST 2110-21 wide sender's
limits at HD on a quiet machine and bursts on a busy one, so a receiver
that only takes narrow senders may refuse it. The packing and pacing are
[st2110](https://github.com/legofsalmon/st2110)'s `st2110-media` crate,
which also has `st2110 receive` to check what arrives.

### Recording

`/record/active` (the REC chip on the performance layout, a button in
the panel's outputs section, OSC, or a learned MIDI button) records
the master output as an **image sequence** — JPEG at quality 92 and
30 fps by default, PNG on request from the panel's recording section —
where every finished frame is a finished file, so a crash mid-take costs
nothing already written. Takes land in `~/Movies/vizz/vizz-<timestamp>/`
(macOS) or `~/Videos/vizz/…` elsewhere; the recording section says so
and has a **reveal** button that opens the folder. Alongside the frames
is a `take.json` naming the look that was recalled, the size, the rate,
the format and the build that wrote it — what assembling a video needs to
know — and the folder itself is named for the look (`vizz-night-bus-…`)
when one was on screen. Beside them
is a `frames.csv` of per-frame wall-clock times so a variable-rate
capture assembles honestly:

```sh
ffmpeg -framerate 30 -i frame_%06d.jpg -pix_fmt yuv420p take.mp4
```

Use `.png` and the rate you recorded at if you changed either. Recording
never stalls the show: a slow disk drops frames on the recording only,
the drops are counted and reported, and a full disk stops the take with
a notice instead of retrying sixty times a second. Heavy resolutions will
drop frames — PNG encoding at 1080p60 is at the edge of one core — and
the counters say exactly how many.

### Fullscreen

**Send out → Full screen** fills a display with the picture alone; with more
than one display it asks which. **Esc** brings the controls back.

**F11** goes fullscreen on the monitor the window is on — drag the
preview to the projector first. The first **Esc** leaves fullscreen;
`--fullscreen` (optionally `--monitor <index>`) starts that way, and
the last F11 choice is remembered between launches. A dedicated second
output window is future work; fullscreen-on-the-preview covers the
single-machine venue case, and Syphon/NDI cover the rest.

### Live point clouds

```sh
vizz --live-cloud tcp://192.168.1.9:9000    # connect to a streaming app
vizz --live-cloud listen://0.0.0.0:9000     # wait for one to connect here
vizz --live-cloud /tmp/live.ply             # re-read a file as it is rewritten
```

While it is listening, the panel prints the address to send to —
`send to 192.168.1.42:9848`, with a copy button. Telling somebody to point
their sender at "this Mac's address" and not saying what that address is
leaves the one setup step the feature needs to a trip through System
Settings, at a venue, in the dark. It is only shown for a `listen://`
address: dialling out to `host:port` means the address that matters is the
*other* machine's.

Frames land in their own cloud slot, which is shown when the first frame
arrives — a stream nobody can see is indistinguishable from one that never
connected. Only the first: re-pointing the shape every frame would take
`/shape/mode` away from you sixty times a second. From there it morphs
against a loaded scan or an attractor like any other cloud.

**The framing needs no wrapper protocol.** An app that streams PLY just
concatenates whole files onto a socket, and a PLY header already declares
`element vertex N` and the properties each vertex carries — which is
exactly enough to compute the body's size. The header is its own frame
length, so anything that writes ordinary PLY files back to back works.

Both ASCII and binary little-endian are handled. Handing the socket
straight to the file parser would *not* have worked: its ASCII path reads
to end of stream, so the first frame would have swallowed every frame
after it. Binary would have framed correctly by accident, which is worse —
it would have passed testing and failed on whichever app sends ASCII.

The vertex count comes off the wire and sizes an allocation, so it is
bounded, and a stream with no `end_header` in the first 64 KB is refused
rather than read forever — pointing vizz at the wrong port should fail
quickly, not hang.

Same rules as every other input here: one slot rather than a queue,
because the newest cloud is the only one worth drawing; `try_lock` on the
render side, so a stalled sender costs a frame of staleness rather than
vsync; and reconnection as the normal path, so restarting the streaming
app does not mean restarting vizz.

Uploads happen only when the frame actually changed, and the cloud is
normalised on the way in exactly as a file is — so a stream in metres and
a scan in millimetres land at the same size on screen.

### NDI input

```sh
vizz --list-ndi          # what is visible on the network
```

Everything else in this project sends. This is the first path that takes
something *in*, which is what makes vizz mixable rather than only a
source: another app's output, a camera over NDI, or a second vizz
instance can come in and go through the same effects chain.

Same two rules as the output side. **The render thread never waits** — a
receive thread owns the NDI instance and writes finished frames into a
single slot, and the renderer takes whatever is there with `try_lock`, so
a stalled network drops a frame rather than missing vsync. One slot rather
than a queue, because for a visual input the newest frame is the only one
worth having. **Fail soft** — no runtime, no source, or a source that
disappears mid-set all log and leave the input reporting itself
unavailable, and reconnection is the normal case rather than an error.

Frames are requested as BGRA so the conversion happens inside NDI's own
optimised path, and the padded row stride is passed through to the texture
upload rather than repacked.

The FFI is hand-declared like the sender's, so the struct layouts are
asserted field by field against the C headers in tests. That is the only
thing between a header change and silent memory corruption.

**Not wired to the renderer yet.** Discovery, connection and frame capture
work and are tested; drawing the received frame is the next step.

### Simulations

```sh
vizz --live-cloud sim:fluid       # Stam's stable fluids, driven by the audio
vizz --live-cloud sim:reaction    # Gray–Scott reaction–diffusion
vizz --live-cloud sim:smoke       # the same solver in three dimensions, with heat
vizz --live-cloud sim:liquid      # water, as particles, in a box that tilts
vizz --live-cloud sim:slime       # Physarum: a network from three rules
vizz --live-cloud sim:swarm       # swarmalators: swarming and syncing at once
vizz --live-cloud sim:cloth       # a sheet in the wind
vizz --live-cloud sim:sand        # an Abelian sandpile, toppling
vizz --live-cloud sim:spiral      # Belousov–Zhabotinsky waves
vizz --live-cloud sim:cyclic      # states chasing each other round a ring: scroll waves
vizz --live-cloud sim:tangle      # one long rod, tying itself in knots
vizz --live-cloud sim:crystal     # a snow crystal, grown one cell at a time
vizz --live-cloud sim:vortex      # smoke rings, as the filaments they are made of
vizz --live-cloud sim:polytope    # a tesseract turning through the fourth dimension
vizz --live-cloud sim:growth      # differential growth: a thread buckling into coral
vizz --live-cloud sim:scope       # an oscilloscope in XY mode, left against right
```

A simulation is a live cloud that needs no sender: it runs on its own
thread, at the frame rate, and publishes through exactly the path a
network stream does — the same slot, the same `try_lock`, the same
first-frame show. The panel's *simulate…* button beside *receive* starts
one, and the one running is remembered across launches (a network stream
is not — its sender is another machine's business).

**fluid** is Jos Stam's stable solver for the incompressible
Navier–Stokes equations — semi-Lagrangian advection and a pressure
projection, unconditionally stable at any frame rate — on a 128² periodic
grid, with Fedkiw's vorticity confinement to keep the swirls alive and
sixty-five thousand tracers riding the field as the cloud. The vorticity
stands up as relief and brightens the point, so eddies read as eddies.
Two stirrers orbit on their own, so it moves with no audio at all; with
audio the loudness sets their reach, a kick bursts from the middle, a
snare spins a vortex somewhere and the highs roughen the field.

**reaction** is the Gray–Scott system in Pearson's parameterisation, one
cell per point on a 256² grid, in the corner of the feed/kill map where
spots divide like cells. Eight unit steps a frame is a division every few
seconds. A kick plants a seed; left alone it re-seeds itself while it is
sparse, so it never goes blank.

**flock** is Reynolds' boids — four thousand of them in a periodic cube,
separation, alignment and cohesion on a neighbour grid, each drawing its
last sixteen positions as a fading streak. The loudness is their pace, a
kick is a predator bursting through a random point, a snare scatters
their headings.

**wind** is curl noise (Bridson, Hourihan & Nordenstam, 2007): the curl of
a smooth noise field is divergence-free, so tracers carried by it flow
like a fluid with no solve at all. The field is sampled onto a 24³ grid
every few frames and trilinearly interpolated, because sixty-five thousand
tracers evaluating six noise gradients each would not make the frame. A
kick is a gust — the field jumps to a new moment and the tracers run —
and the highs roughen it with a finer octave.

**kuramoto** is Kuramoto's coupled oscillators: every oscillator has its
own pace, every one pulls every other towards the crowd's phase, and
above a critical coupling they lock. Drawn as a torus — the ring is which
oscillator, the tube is its phase, the trail is its recent past — so a
locked crowd is a thin ribbon and a free one is the whole tube. The
loudness is the coupling: a loud passage locks them; a kick scatters half.
With no audio the coupling breathes across the threshold on its own.

**life** is a three-dimensional cellular automaton on a 48³ lattice, a
generation every three frames. It ships in the "Pyroclastic" rule
(`4-7/6-8/10`), which boils: about a third of the lattice turns over
every generation, for ever. A kick drops a new seed.

It used to ship in "Clouds", which grows into lovely slow masses and
then *stops* — sixty changed cells a generation out of a hundred and ten
thousand, which in a live slot is a still image with a name on it. Every
test passed, because the tests asked that it neither die out nor flood.
One now measures the churn instead, and an automaton that stops, in any
rule you type, is started again after four dead generations, because a
frozen automaton is as dead as an empty one.

The rule is a knob, written as *survive/born/states* in neighbour counts
and ranges. The third field is the interesting one. With two states a cell
is alive or dead; with more, a cell that fails to survive counts *down*
through the intermediate states, one a generation, and only the top state
counts as a live neighbour to anybody. Those counting-down cells are the
ash a growing front leaves behind it, drawn dimmer than the front, and
they turn a flat rule into a solid that grows, hollows and crusts.

```sh
vizz --live-cloud 'sim:life?rule=4/4/5'              # Bays' 4-4-5, a spiking crystal
vizz --live-cloud 'sim:life?rule=4-7/6-8/10'         # Pyroclastic, which boils
vizz --live-cloud 'sim:life?rule=9-26/5-7,12-13,15/5'  # Amoeba
vizz --live-cloud 'sim:life?rule=2,6,9/4,6,8-9/10'   # a builder
```

**orbits** is gravity by direct summation: five hundred bodies, every one
of the hundred and thirty thousand pairs of them summed honestly every
frame, round a centre six times their total mass. They start as a disc on
near-circular orbits — the one arrangement that holds together long enough
to watch — and then do to each other whatever they do. Each keeps its last
two seconds as an arc, so the cloud is orbits rather than dots. Plummer
softening, because without it one close pass sends a body away at the
speed of arithmetic, and a spring past nine tenths of the box, because
nothing outside it can be seen. The loudness is the clock, a kick is a
shockwave out of the centre and a snare knocks the disc out of its plane.

**pendulum** hangs four thousand double pendulums in a sheet, each started
a hair from its neighbour. One double pendulum is the standard
demonstration that four numbers can be unpredictable; four thousand of
them are the demonstration of *why*. For the first second they swing as
one surface, then it creases, then it tears, and within ten seconds two
that started indistinguishable point opposite ways. Nothing here is
random: the same start gives the same tearing every time. The loudness is
gravity — quiet is the moon, loud is a heavy planet — and a kick hangs the
sheet again from a new place, so the tearing can be watched more than once.

**smoke** is the fluid solver again in three dimensions, with heat. Thirty
-two cells a side, where the sheet has a hundred and twenty-eight, because
a cube of cells costs thirty-two times what a square of the same side
does; the detail comes from the sixty-five thousand tracers, two per cell,
drawing filaments finer than the field that carries them. Buoyancy is
Boussinesq — proportional to how much hotter a cell is than the box's
average, so the net force is zero and a periodic box does not accelerate
away — and what rises is a plume with a mushroom on it. A vent wanders the
floor on its own; a kick is a blast somewhere else, a snare a shove
sideways, the highs the roughness.

**slime** is Physarum polycephalum, which is a single cell the size of a
dinner plate with no nervous system and a habit of solving mazes. Jones'
model is three rules: leave a trail, look a short way ahead in a few
directions, steer towards whichever has the most trail on it. Nothing in
it knows about paths or networks; what comes out anyway is a transport
network that keeps rebuilding itself, which is what the real organism
does when it reproduces the Tokyo rail map out of oat flakes. One agent
per point, so the cloud is the colony rather than a picture of it. The
loudness is their speed, the highs widen the sensor cone, and a kick
throws a share of them somewhere else to start a new front.

**swarmalators** swarm and synchronise at once, and each depends on the
other: how strongly two are drawn together depends on how close their
phases are, and how strongly their phases pull depends on how close they
are in space. Sperm do this, so do magnetic colloids and the Japanese
tree frogs that arrange themselves in a pond by call. Five states come
out of two numbers and the transitions are sharp — a ball in phase, a
ball at random phase, a disc with phase running round the rim, a disc
splintered into blocks of one phase, and the same disc circulating — so
the loudness and the mids walk a set between them.

**sand** is the Abelian sandpile of Bak, Tang and Wiesenfeld — the model
that named self-organised criticality. Drop grains on a square; any
square holding four or more topples, sending one to each neighbour,
which may make them topple in turn. That is the whole rule, and two
things about it are surprising: the arrangement it settles into does not
depend on the order the grains were added in, which is what "Abelian"
means here and is what a test checks; and a large pile is not a heap but
a fractal of nested triangles that nobody designed and which is still
not fully explained.

**spirals** is the Belousov–Zhabotinsky reaction. Belousov found in the
1950s that a dish of citric acid, bromate and a cerium salt would change
colour back and forth rather than settling, and could not get it
published — a chemical reaction that oscillates looked to every referee
like a violation of the second law. Three chemicals chase each other
round a cycle here, and the rotating fronts annihilate where they meet
rather than interfering, which is why a spiral's arm is a front and not
a ripple.

**cloth** is a sheet of sixty-five thousand particles hung from its top
edge, in the same Arnold–Beltrami–Childress wind that `/shape/wind`
blows through the particle field. What makes mass-spring cloth behave is
not the springs but how they are solved: integrating spring forces at a
frame's step blows a stiff sheet apart, so the links are treated as
constraints and satisfied by moving the particles, which cannot add
energy. The loudness is the wind and a kick is a gust.

**liquid** is smoothed-particle hydrodynamics — four thousand particles of
water in a box, each drawn as a small cluster of points — solved by
position-based fluids (Macklin & Müller, 2013) rather than the textbook
weakly-compressible form. The textbook form is a spring system, and a
spring stiff enough to look like water needs a time step far finer than a
frame. The position-based solver works on the positions directly,
projecting them three times a frame onto the constraint that the density
is right, and is stable at any step at the price of looking slightly soft.
Gravity tilts and swings round once a bar, so the liquid pours from corner
to corner in time with the music; a kick thumps it through the floor.

**cyclic** is Fisch, Gravner and Griffeath's cyclic cellular automaton:
states in a ring, each one waiting to be eaten by the next. A cell in
state *k* becomes *k + 1* as soon as enough of its neighbours already
are, and the states wrap round, so nothing is ever finished and nothing
has an equilibrium to fall into. Started from pure noise it goes through
three phases nobody put in it — the noise clears into debris, the debris
organises into expanding droplets, and the droplets are all eventually
consumed by spirals, which once formed cannot be destroyed, because a
spiral's own wave comes back round to feed it. In three dimensions the
core is a line rather than a point and the waves are scrolls, which is
what an arrhythmic heart does and what Belousov–Zhabotinsky does in a
tall jar. Only the crest is drawn, so the picture is the wave and not
the volume it is crossing. The loudness is the pace, the highs make the
rule grudging, and a kick scatters a corner into fresh defects.

**tangle** is one long elastic rod loose in a wind. A rod is the one
thing here with no resolution: it is a single curve, and everything
interesting about it is in how it bends. Stretching is stiff beyond any
use — a rope does not get longer — so the length is held as a constraint
and satisfied by moving the beads, which cannot add energy; bending is
held the same way, as a constraint on the distance across three beads,
which is the discrete rod's curvature written as something the same
solver can do. What it needs beyond that is to know it is there: a rod
with no self-repulsion passes through itself, and then it cannot knot,
it can only look as though it has. That is the difference between a
tangle and a scribble. The mids set how stiff it is, so it either
sweeps in long curves or folds up small, and a kick is a whip.

**crystal** is Reiter's snowflake, a cellular automaton with real-valued
cells on a hexagonal lattice. Cells that are ice, or next to ice, drop
out of the diffusion and take a trickle of vapour instead; everything
else diffuses. Out of that come plates, sectored plates, stellar
dendrites and needles, sorted by the background vapour exactly as real
crystals are sorted by humidity in the Nakaya diagram. The six-fold
symmetry is imposed nowhere — it is in the lattice. The mids set the
vapour and the highs the trickle, so the habit is the music's; each flake
grows until it reaches the edge of its plate, and then the next one
starts in whatever air has been left behind.

**vortex** is the thin cores that smoke rings are made of. Vorticity in
an ideal fluid is carried rather than spread — Helmholtz, 1858 — so a
flow whose spin is all in a few thin loops stays that way, and the whole
thing can be integrated as those loops alone by Biot–Savart: no grid, no
pressure solve, no tracers. What that buys is the behaviour no grid fluid
at this resolution can show — rings that shrink as they speed up, catch
the one in front, thread through it and swap places. The loudness is
their circulation, a kick throws a new ring in over the oldest, and one
light smoothing pass a frame takes out the wiggles finer than the core,
which are not physical and grow until a filament is noise.

**polytope** is one of the six regular solids of four dimensions — the
5-cell, the tesseract, the 16-cell, the 24-cell, the 600-cell or the
120-cell, set with `?kind=` — turning in the plane that pairs x with the
fourth axis and projected into ours in perspective. A rotation in four
dimensions can carry a cell from the far side of the solid, through the
middle of the others, to the near side, so the projection turns itself
inside out, which nothing turning in three dimensions can do. The points
run along the edges as one unbroken walk, an Eulerian circuit, so the
*lines* stroke draws the wireframe and the cloud crawls along it. The
loudness turns it faster and the kick throws a quarter turn. After
Coxeter's *Regular Polytopes* (1948).

**growth** is differential growth: one closed thread whose nodes hold
their neighbours at a set distance, push off any other node that comes
near, and ease towards the line between their neighbours, while new
nodes go in wherever it stretches and at random along it. It grows
faster than it has room for and buckles into a coral meander to fit,
never crossing itself — the one rule behind Anders Hoff's *Differential
Line* and Andy Lomas' *Cellular Forms*. The loudness is the growth rate,
the kick buds a lobe, and when it has grown out it starts again.

**scope** is an oscilloscope in XY mode: the left channel across, the
right channel up, and the last second and a bit of the signal trailing
back into the screen, the newest brightest. A tone in both ears is a
loop, two tones a Lissajous figure, and oscilloscope music — written to
be watched this way — draws its pictures. It takes the first two
channels of the input; a mono input is drawn against itself a moment
earlier, which still opens a tone into a loop, and with no input at all
it plays two slowly detuning tones of its own.

What a simulation gets from the app is deliberately narrow — the four
bands, the loudness, where the bar is — because it is meant to be a
*cloud*, chosen, crossed to, captured and lit like the others, that
happens to be alive.

## Releasing

```sh
./scripts/preflight-release.sh v0.2.0    # refuses if anything is off
# then dispatch the Release workflow with that tag
```

A published release is effectively irreversible — you can delete it from
GitHub but not from machines that already downloaded it — so everything
machine-checkable is checked before anything is tagged.

Preflight refuses on: a malformed tag, a workspace version that does not
match it, a dirty tree, a HEAD that is not `origin/main`, a release build
that fails, a binary that cannot render 30 headless frames, or a binary
that self-reports the wrong version. An existing tag is a warning rather
than a failure, because re-running to repair a release with a missing
asset is a legitimate thing to want.

The version check is not bureaucracy. The update banner compares a
published tag against the running build's own version, so a tag ahead of
`Cargo.toml` makes every user nag about a release they already have.

The Release workflow then repeats the smoke test **on the bundled binary**
— launching the executable inside `vizz.app` and making it render. Building
is not evidence that it runs, and without this a bundle that dies on
startup would publish clean and pass the asset-presence check, with the
first person to find out being someone downloading it.

### Signing and notarization

When `APPLE_CERT_P12` and the App Store Connect API-key secrets are
present, the workflow signs with the Developer ID under the hardened
runtime, notarizes, staples, and then verifies with `stapler validate` and
`spctl -a -t install`. That last check is the important one: `codesign
--verify` only says the signature is well formed, while `spctl` asks the
question Gatekeeper will ask on a user's machine — so the "does it
double-click" property is asserted in CI rather than discovered on
download.

Stapling matters separately: without it, first launch needs a network
round-trip to Apple, which at a venue with no wifi is exactly the failure
this is meant to remove.

Without those secrets the workflow still publishes, ad-hoc signed, with a
warning in the log. Nothing is a flag day.

**The hardened runtime enforces library validation**, which would block
both the NDI runtime and any Syphon framework the user supplies
themselves — neither is signed by us. `scripts/vizz.entitlements`
therefore sets `com.apple.security.cs.disable-library-validation`. That is
a deliberate loosening, permitting third-party code we have not signed to
load; the alternative is dropping NDI from signed builds.

## Updates

vizz checks once at startup whether a newer release exists, and says so in
a banner at the top of the panel. On macOS it can also install it:

**download → install and restart**, without leaving the app. Your patches,
presets, palettes, MIDI mappings and settings live outside the bundle and
are untouched.

Every step is something you press. The check is automatic; **nothing else
is** — no background download, no install on quit, no countdown, no
deferral. Each of those is a way for the app to pick the moment instead of
the person at the desk, and an update landing mid-set is the one failure a
VJ cannot afford. For the same reason the install refuses outright while a
recording is running, rather than queueing behind it.

Nothing is replaced while it is running. vizz downloads the bundle,
verifies it, and leaves a small script that waits for the process to exit
before swapping and relaunching. If the swap fails the script puts the
original back — a machine with no vizz on it an hour before doors is the
outcome the whole arrangement exists to avoid.

**The download must be signed by the same Developer ID team as the copy
you are running.** That is the security boundary: TLS says the bytes came
from GitHub, not that they are ours, and this is bytes off the network
becoming an executable. Someone who could serve you a substitute still
cannot sign it as us. A build with no team of its own — an ad-hoc CI build,
or one you compiled — is refused rather than trusted, because it has
nothing to compare against; the banner says so and links to the download.

The banner also declines, with the reason, when vizz is running from
outside an app bundle, from a read-only location, or from Downloads under
App Translocation (move it to Applications and it can update itself).

Turn the check off entirely with `--no-update-check`.

## After a crash

A frame that panics is skipped: vizz notes it once in the panel and draws
the next one, so a bad shader or a broken source costs a frame, not the
show. What it cannot catch — a driver crash, the OS killing it, the power
going — is noticed at the next launch, from a marker file that a clean exit
removes.

vizz saves the look that is playing (every value a preset holds, plus which
preset was last recalled and whether NDI was on) to `recovery.json` in the
config folder every five seconds. After an unclean exit the next launch puts
that look back and turns NDI back on, on top of what every launch already
restores (clouds, output size, audio device, modulation). After a clean exit the file is ignored.

### Crash reports

Nothing is sent without asking. After a crash vizz asks once — *Send a crash
report to LeTissier Creative Studios?* — with a box for a note and a choice
to always send. **Don't send** deletes the report. *Send crash reports
automatically*, under **help & feedback** in the panel, is off unless you
turn it on.

A report carries: the product and version, the OS name, version and
architecture, a random install id (not tied to the machine or the licence),
the kind of crash, the panic message and backtrace with your home folder
and user name replaced, a short signature for grouping, the time, and your
note if you wrote one. It never carries shows, presets, media, sources,
file names beyond the scrubbed backtrace, the licence key, an email or the
machine id.

Reports wait in `reports/pending` until you agree and `reports/outbox`
until letissier.ie takes them, twenty at most in each; a failed send is
tried again at the next launch. `LETISSIER_API` points them somewhere else
for testing.

## Feedback

**help & feedback** in the panel sends a bug, an idea, a question or praise
to LeTissier Creative Studios, with an email if you want a reply. Your licence
key and permission to post it publicly (without your name or email) are
each a separate box, both unticked. With no network it waits in the outbox and goes when
there is one.

## Audio input

```sh
vizz --list-audio                        # device names
vizz --audio-device "Scarlett"           # substring match
vizz --no-audio                          # off entirely
```

**The system default is usually the laptop's microphone**, which hears the
room — the crowd, the PA's slap-back — rather than the mix. For the music
itself, take an interface input fed from the mixer, or a loopback device
(BlackHole on macOS, VB-Cable on Windows) carrying what the DJ software
plays. The panel says under the picker when the chosen input is a
microphone, and the stage strip's device name is a click target with the
same list behind it.

Four bands, each with its own frequency range, gain and envelope timing,
available as modulation sources alongside the LFOs. Defaults are kick/sub,
bass, mids and highs; the edges are draggable in the panel because what
counts as "the kick" depends on the material.

Band levels read as the **RMS of the signal inside them**, the same units
as the broadband level, which is what makes the gain control predictable
across tracks. The panel meters both: the top bar is what modulation
receives, the bottom is what is arriving at the input, and the gap between
them is the gain. Levels are deliberately not auto-normalised — no
automatic gain survives a track that opens on silence.

**Gain is in decibels**, because that is the unit a sensitivity control is
read in everywhere else and because it is the unit that makes the four
rows comparable: the top band is not "ten" against the kick band's "six",
it is fifteen decibels hotter, which is a statement about how mixes are
built rather than an arbitrary multiplier.

The shipped gains are much larger than they look — a band's RMS is a few
percent of full scale once the spectrum is split four ways, and the top
band is the quietest of all — and they err high on purpose. Too much gain
shows up as a clipped meter you turn down; too little shows up as visuals
that barely move, which reads as the audio input not working.

**`fit` sets every band from what is actually arriving.** Play something,
press it, and each gain is scaled so that band peaks just short of the
clamp. This is the honest answer to "what should the default be": it
depends on the interface, the track and how hard it is driven, so no
shipped number is right for two rigs. The measurement is a peak held over
roughly the last four seconds, so a kick from a moment ago still counts. A
band with nothing in it is left exactly as you set it rather than having
its noise floor driven up to full scale.

Envelopes are asymmetric one-poles, fast up and slow down, so a kick lands
on the frame it happened but the value stays usable as a modulator rather
than a strobe. Audio sources are unipolar: they push a parameter up from
where you set it, rather than swinging it either side like an LFO.

### Tempo

BPM can be typed, tapped, or detected. Detection autocorrelates the onset
signal — spectral flux, positive differences only, so it follows attacks
rather than loudness — and peak-picks over the lags corresponding to
60–200 BPM.

The characteristic failure of that method is the octave error: reporting
150 for a 75 BPM track, because a signal that correlates at one period
also correlates at its multiples. Two guards, both in `beat.rs`: a
log-normal prior around 120 BPM that breaks ties without overriding a
genuinely unusual tempo, and an explicit check of whether half the
candidate also explains the signal.

Detected tempo only drives the clock when **auto** is ticked *and*
confidence clears a threshold. Ambient material with no pulse still
produces a peak, and letting that retune the clock mid-set is worse than a
stale tempo. Tapping switches auto off — an explicit manual override
should not be overwritten a frame later.

Capture never blocks: the device callback pushes into a lock-free ring, an
analysis thread drains it, and results are published through atomics. If
analysis falls behind, samples are dropped and counted rather than
awaited. No device at all is a normal condition — the engine reports
itself unavailable and everything else runs.

## Geometry

`/shape/mode` sweeps through seven forms — **sphere, torus, trefoil knot,
grid plane, hollow shell, Lorenz, Aizawa** — and fractional values sit
*between* two of them. Particles keep their identity across the blend
(every form is sampled from the same per-particle hashes), so the field
flows from one shape into the next rather than being re-scattered. A
swept knob is playable; a stepped one is not. The range wraps, so the top
morphs the Aizawa attractor back into the sphere.

`/shape/wind` blows through the field: an Arnold–Beltrami–Childress flow
— a steady solution of Euler's equations, divergence-free by
construction, chaotic in its streamlines — read as a displacement of
where each point already is, so it costs no particle state and works on
a scan exactly as on a sphere. Six trigonometric terms per octave, two
octaves drifting at their own paces, which is why it can run per vertex
where a noise curl could not. `/shape/wind_rate` is how fast it changes.
Zero by default, so every look saved before it existed draws as it did.

`/shape/twist` adds shear plus a height-dependent twist, and pairs well
with a slow LFO.

### Attractors

The last two modes are strange attractors, integrated **once on the CPU at
startup** into a 65k-point lookup texture rather than iterated in the
shader. Iterating is the obvious approach and it is the wrong one here: an
attractor only appears after its transient decays — a few hundred Euler
steps for Lorenz — and the vertex shader would pay that six times per
particle (two triangles), twice over while morphing, every frame. It is
also unnecessary, because the shape never changes.

Storing the trajectory in time order pays for itself twice. Consecutive
texels are consecutive points in time, so advancing every particle's index
by the same amount sweeps the cloud *along* the attractor — the flow you
want, and it costs one addition. `/particles/speed` drives the rate.

Attractors rotate rigidly while the other modes keep their per-particle
spin. That differential spin is what shears the blobs into ribbons, but
the Lorenz butterfly is not a body of revolution: giving each particle its
own rate smears the two lobes into an anonymous cone within seconds.

## Modulation

Modulation is a directed graph. Sources, operators and parameter sinks are
all nodes; every node has one output and zero or more inputs. Press **G**
for the canvas.

Node kinds: LFO, audio band, level, phasor, beat trigger and constant
(sources); curve, math, scale, smooth, quantise, sample & hold, gate and
envelope (operators); parameter (sink). The rhythm chain is the reason
the last three exist: a **beat trigger** pulses on a beat division,
phase-locked to the transport; a **gate** turns any band into a clean
trigger (with hysteresis, so a hovering level cannot chatter); an
**envelope** fires a full attack/decay hit per rising edge — kick in,
size punch out. Drag from an output port to an input to wire; drag an input away
to unplug; right-click for the add menu; Delete removes the selected node. **fit**
frames every node — an infinite canvas otherwise has a state you cannot
get out of, where you have panned far enough that nothing is on screen and
nothing points home. It is also the fastest way to read a patch you have
just loaded, whose layout came from someone else's screen.
Scroll zooms about the cursor. Node positions save with the patch.

Three behaviours worth knowing:

**Cycles degrade, they do not explode.** Wiring an output back into its
own chain is a two-second mistake to make live. Nodes in a cycle are
excluded from evaluation and drawn red, and unrelated chains keep running.
A connection that *would* cycle is refused at the drop rather than
accepted and then disabled — a wire that appears and goes dead is worse
than one that never lands.

**One edge per input.** Summing several wires into a port invisibly is how
patches become unreadable; combine with an explicit Math node instead.

**Bypass passes through rather than mutes**, so it auditions a chain
without an operator instead of silencing it.

Parameters are edited in the inspector strip below the canvas rather than
inside the node boxes: inline widgets would have to be hit-tested through
the zoom transform and become unusable when zoomed out, which is exactly
when a patch is big enough to need editing.

### Patches and the palette

The canvas has a palette down the left listing every node kind, grouped
into sources, operators and outputs. It reads the same catalogue the
right-click menu does, so a new kind appears in both — and it makes the
operators discoverable rather than hidden behind a right-click nobody
thinks to try.

Patches save to `~/.config/vizz/projects/<show>/patches/*.json`, including
node positions:
a patch that reloads with its layout scrambled has to be re-read from
scratch. Writes go to a temporary file and are renamed over the target, so
a crash or a full disk mid-save cannot destroy the patch that was already
there.

Patch names are user-typed and become filenames, so they are reduced to a
conservative allowlist rather than trusted — `../../../.ssh/config` is a
name someone can type, and it has to land in the patch directory as a
mangled filename. The sanitised name is shown back after saving, because
silently renaming a patch makes it unfindable later.

The flat route list still works and its offsets sum with the graph's.

## Performance layout

Press **P**, or **Play** at the top. The picture and the looks stay where
Build has them. Along the bottom are your faders and the master, in one row.
Beside the picture are five moments to hold (flash, strobe, black, freeze,
invert), each with its key on it, and a switch that changes scenes for you
in time with the music.

**More** opens the rest in the same column: the set list, the scene pads,
flat layers, gravity, and MIDI learn under each fader. Nothing else on the
screen moves, and vizz remembers whether you left it open.

Deliberately not a smaller control panel. Build is for making a look, with
every parameter in reach. This is for playing one. A control you did not
decide to reach for in advance is a control you will not find in a dark
room, and having it on screen only makes the ones you do want harder to hit.

The faders are drawn by hand rather than with `egui::Slider`, because the
built-in vertical slider is a thin rail with a small handle whatever size
it is given — the premise of this screen fails with it. Here the **whole
column** is the drag target, and grabbing anywhere in it jumps to that
value rather than dragging relatively, which is what you want when
reaching quickly.

Click a fader's name to reassign it. Assignments live in
`macros.json` inside the open show, separately from patches: which parameters
you want under your fingers is a property of how you play, not of the
modulation graph, and loading someone else's patch should not rearrange
your faders. A slot pointing at a parameter this build no longer has draws
as an empty placeholder rather than vanishing, so the layout cannot reflow
mid-set.

A new show starts with eight: enough for the things worth reaching for, few
enough that each stays large under stage lighting. The **−** and **+** beside
"Your faders" change that, from four to twenty-four, and a show keeps the
number it was saved with.

The looks under the picture are numbered to match the number keys, so the
row doubles as the legend for them. See
[Pictures and families](#pictures-and-families) for what is on a tile.

## Camera and room

```
/camera/distance /camera/orbit /camera/elevation
/camera/fov /camera/focus /camera/defocus
/room/brightness /room/depth /room/fade
/room/converge /room/vanish_x /room/vanish_y
/room/anchor /room/embed
```

The camera used to be four hardcoded lines in the vertex shader. It is now
a real view/projection, because parallax, forced perspective and depth of
field all depend on *where you are* and none of them can be expressed
without one.

Distance and field of view are both "zoom" and are deliberately separate:
moving closer changes the perspective, narrowing the lens does not.

**Depth of field** resizes the sprite rather than blurring the frame. A
defocused point light *is* a larger, dimmer disc, so this is closer to the
real thing than a post-process blur and costs nothing — brightness falls
as the square of the disc, or defocusing would brighten the image instead
of softening it.

### The room

A wireframe box drawn with the same projection, so camera movement
parallaxes it against the cloud. That parallax is the point: a static
backdrop reads as wallpaper, one that shifts against the foreground reads
as space. Off by default — it is a strong look, not a neutral one.

Its opening is sized from the camera frustum rather than by eye, so **at
the design viewpoint the frame edge is the room edge** and the screen
reads as a window. Guessing the numbers instead leaves a sliver of
background along one edge, which reads as a floating box and gives the
illusion away. The opening tracks the output aspect automatically, so it
is correct for whatever canvas you configure.

There is a real trade here, and it is the interesting one. The room is
fixed in world space, so the illusion is exact only at
`elevation 0, orbit 0`. Moving off that viewpoint reveals the room's
edges — but that is also what produces the parallax. Orienting the room to
the camera instead would keep the illusion everywhere and eliminate the
parallax entirely, which would defeat the purpose.

The opening actually reaches 1% past the frame. Landing it exactly on the
edge puts its outline at clip ±1, where whether a pixel draws is a coin
flip, and the glow pass smears the resulting ragged line into a soft bar
down the border. The walls should run *off* the edge of the frame; nobody
needs to see the opening's outline.

### Steering the perspective

`/room/converge` is the room's own angle of view, and it is separate from
the lens on purpose. `/camera/fov` decides what the frame contains;
converge decides how deep it feels. At `1.0` the walls are physically
parallel and you get only the perspective the projection gives you; lower
values pull the far end in, which is the forced-perspective exaggeration a
stage set does with physical scenery. At `0` the back wall collapses to a
point.

`/room/vanish_x` and `/room/vanish_y` slide the far end around, in units
of the opening's half-size — `±1` puts the vanishing point on the frame
edge. **The opening never moves**, whatever these do. That is the property
worth protecting: the far end is free to swing, the frame edge stays the
room edge, and there is no setting that unsticks the two. Vertically it is
the difference between looking along a floor and looking along a ceiling.

Both are ordinary parameters, so an LFO on `vanish_x` swings the whole
space while the frame stays locked.

### Putting the cloud in the room

Drawing the room and the cloud with the same camera gives you two objects
in one frame, not an object in a space — the walls converge, the cloud
does not, and the eye reads it as a sprite pasted over a backdrop.

`/room/embed` fixes that by handing the room's volume to the particle
shader. At `1` the cloud takes the same compression as the walls, read at
each point's own depth, so its near side stays larger than its far side
and it belongs to the set. Sprites scale with it: leaving the grain at a
fixed size while the shape around it shrinks is what gives a miniature
away.

`/room/anchor` is where along the room's depth it sits — `0` at the
opening, `1` against the back wall. Sweeping it walks the cloud into the
distance, and it shrinks and drifts toward the vanishing point as it goes.

`embed` defaults to `0`, so turning the room on never moves the cloud.
Reaching for a control mid-set must not teleport the thing the audience is
looking at.

## Build

**The picture has its own place**, large and whole. The looks sit under it as
pictures, and the controls of the look on screen are beside it, so nothing
covers what you are changing. In a window under 820 points wide the picture
goes on top and the controls underneath. **Tab** clears everything away and
leaves the picture.

**Build and Play** are the two screens, and the switch between them is at the
start of the top line on both. `P` does the same.

**Send out** is beside the switch: a projector or second display, Syphon, NDI
and ST 2110, with what each one reaches and whether it is getting frames.
Everything works on this computer's own screen without a licence. A trial or a
key is asked for there, when the picture is about to go somewhere else or be
recorded, and a picture shown alone without one carries the VIZZ mark.

**The first launch has four steps**, one at a time over the picture: pick a
look, let it hear the music, change one thing, send it out. Doing a step moves
it on. They can be skipped, and `?` has a button to show them again.

**Press a look's picture to open it.** Every look vizz comes with has one from
the first launch. The field above the row saves what is on screen as a new
look, or replaces the one you name. Right-click a picture to rename the look,
delete it, take a new picture, put it on a scene pad or give it a MIDI button.

**Controls** are what the look is made of. **Setup**, the other tab, is this
machine and what is plugged into it: outputs, recording, video in, audio, MIDI,
modulation, health, licence and help. Clouds are with Shape, and palettes and
the background with Colour.

## The control panel

Everything the panel shows is generated from the parameter table, so
registering a parameter gives it a control automatically and the GUI can
never drift out of sync with the OSC surface.

**One line stays visible along the top**: the switch, Send out, undo and redo, the look
that is open and how far you have moved it, then frame rate, an indicator per
output, audio input, tempo, and tap.

**The controls run in the order a look is made**, in seven stages: Shape,
Drawn as, Colour, Light, Camera, Pattern, Finish. Each says in a few words
what it decides and keeps its main controls on show; the rest fold under one
heading each, and a fold never holds another. Live comes last, with the
master and the punches. The row of names at the top goes straight to a stage.

**A fold in use is lit and says so**: `Lamps · 3 set · 1 ~` has three controls
away from their defaults and one moving on its own. One that a look uses
starts open, and one it does not costs a single line.

**Controls have plain names, and addresses stay as they were.** `/shape/mode`
is called Form and `/light/2/tint` is Lamp 2's Gel; hover a name for what it
does and the address to send. Nothing in the OSC surface moved.

**A control that does nothing says why.** Its value goes grey, and a line
above it gives the reason and the press that puts it right: `This lamp is off`
with `Turn it on` beside it. It can still be set, so a lamp's colour can be
ready before the lamp is up. Hover the press for what it will change.

**Press a name to see what it is tied to.** It lists what the control depends
on and what it affects, each a press away, and outlines them in the list; a
closed fold holding one says `linked`. **Show me** moves the control through
its range and puts it back, in three seconds. Your outputs show that too, and
it stops at once if anything else moves the control. Which control needs which
is `crates/vizz-app/src/needs.rs`, and the tests hold it to real pictures.

**Drawn as is one choice**: light, solid or paint. Pressing one sets the
switches underneath it and opens its own controls.

**A modulated parameter is marked**, and hovering the mark shows the
current offset. A slider that will not stay where you put it is otherwise
indistinguishable from a broken one — the value is still yours, modulation
rides on top as an offset.

**A stepped parameter reads as its position's name.** `/shape/mode` at
`5.000` is legible and tells you nothing; `Lorenz` tells you what is on
screen. Same for `/fx/mirror`, `/color/drive` and `/color/palette`. Only
genuinely discrete controls get names — a swept one has none to give.

**Press `/` to filter**, by name, by address, by stage, or by a position:
`haze`, `/light/haze`, `lamp 2` and `lorenz` all find something. Typing flattens
the stages, because when you have typed a name you already know what you want.

### Keyboard

```
1 – 9, 0   fire preset slot 1–10
Space      flash — white out while held; shift latches
S B F I    strobe, black, freeze, invert while held; shift latches
Tab        clear everything but the picture, and bring it back
G          modulation canvas
P          Build or Play
V          watch the output — the controls stand aside (Play)
T          tap the tempo — three taps set it
/          find a control
Ctrl/⌘ Z   undo your last change; with shift, or Ctrl Y, redo it
?          the shortcut list, on screen
F11        fullscreen on the window's monitor, controls and all
Esc        leave fullscreen; otherwise quit (twice)
```

The punch keys are the row's initials rather than its order, because a
hand reaching for BLACK without looking wants B. They are handled by the
window rather than the row, so they work whatever screen is up — including
the window sizes at which the row has stood down for want of room. Holding
a key repeats nothing: a held Escape used to deliver its own second press
and end the show.

`?` exists because a shortcut that lives only in a README is a shortcut
nobody uses. The number keys write `/preset/recall` exactly as OSC or MIDI
would, so there is one recall path rather than a second that can drift.

**Undo takes back your own changes**, one press for each thing you did: a
drag, a pressed button, a look opened by mistake. The buttons in the top
line say what they will undo, and `Ctrl/⌘ Z` does the same on any screen.
It never takes back what a controller, a scene or another machine did, and if
one of those has moved a control since, that control is left where they put it.
Tempo and transport, modulation, MIDI bindings and saved files are not part of
it.

**A look says how far you have moved it**: `Butterfly, 3 changes`. `put it
back` returns it to how it was opened or last saved, and undo brings your
changes back.

## Presets

```
/preset/recall     0 = none, 1..N = the list below
```

A preset is **where every knob is sitting**. A patch is the modulation
*graph* — what moves what. They are stored separately on purpose: recalling
a look should not rewire your LFOs, and loading someone else's patch should
not jump your visuals to their settings.

Six ship with the app: **Slow bloom** (wide breathing sphere, a neutral
opener), **Butterfly** (the Lorenz attractor), **Tunnel** (grid plane driven
into feedback, the high-energy one), **Stage** (cloud sitting inside the
room with forced perspective on), **Confetti** (dense, fast, per-particle
colour) and **Ribbon** (torus sheared by twist, mirrored).

They are compiled into the binary rather than written to disk on first run,
so they are always present, cannot be half-installed, and cannot be lost by
clearing the config directory. They are also read-only — "put it back how
it shipped" has to stay available.

Your own go to `presets/*.json` inside the open show, beside its patches. Type a name, press save. Names are sanitised the same way patch names
are, because they become filenames.

**Recall does not snap.** Values go in as parameter *targets*, and the
registry's per-parameter smoothing carries them from wherever they are, so
a preset arrives as a glide of a few hundred milliseconds rather than a
cut. That is what makes them usable during a set instead of only between
tracks.

**Two parameters are never captured and never written.** `/master/dim` is
the panic fader — a preset that restored it could black out the show, or
silently undo a blackout somebody reached for. `/preset/recall` is excluded
because a preset containing it would fire another preset on load.

Each preset sets only the parameters that matter to its look, so recalling
one changes the thing you asked for and leaves everything else where you
left it.

### Pictures and families

Every look on the performance layout wears a **picture of itself**: the
master output as it was when the look was saved, shrunk to a 128-point
thumbnail and kept beside the presets in `presets/thumbs/*.png`.

A preset is a list of numbers under a name somebody typed at 2am, and by
the next gig the name is a guess. Recognition beats recall, and the only
thing that reliably says what a look is, is the look.

Pictures are taken without being asked for:

- **on save** — what is on screen is the thing being saved, so it is
  photographed on the next frame;
- **the first time a look is fired** — a second or so after, so the morph
  has finished. That is what gives every look saved before this existed a
  tile worth looking at with no migration. The looks vizz comes with already
  have one, in `crates/vizz-mod/src/looks.pack`.

A look that has a picture keeps it; recalling it again does not replace
it. **update picture** on a tile's right-click menu takes a new one from
whatever is on the output now — on Build or on Play. Deleting a preset deletes its picture with it.

They are a cache, not part of the preset: throw the `thumbs` folder away
and the app carries on, filling it back in as you play.

Looks are also **grouped by what they were built on**, which each preset
records when it is saved — the cloud slot's own name for a cloud look, the
shape's name otherwise. Those sort into five families, each with its own
colour on the tile's leading edge. The heading in front of a group is what
its looks were built on:

| family | what is in it |
| --- | --- |
| clouds | a loaded scan, mesh or live stream |
| shapes | sphere, torus, knot, grid, shell |
| attractors | Lorenz, Aizawa |
| demo set | the shipped set's looks, whose source ends in " set" |
| built in | the looks that ship with the app |

Anything saved before looks recorded a source comes last, under **other**.

Grouping changes where a look sits on screen and never what fires it: the
slot number stays on every tile, because that is what `/preset/recall`,
the number keys and every MIDI binding address.

### Firing them from a controller

`/preset/recall` is an ordinary parameter, which is what gets it OSC and
MIDI learn for free. **Slot 0 means nothing selected and presets start at
1** — that is what makes startup safe by construction, since the control
rests at 0 and the first frame has nothing to recall. Numbering from 0
instead would also make the first preset unreachable from a fresh start,
because the control is already sitting on it.

Recall is edge-triggered: it fires when the slot *changes*. A button parked
on a slot would otherwise re-apply its preset every frame, pinning every
parameter it names so you could not adjust one by hand afterwards. It is
also unsmoothed — a smoothed value glides through every slot between where
it was and where it is going, firing each preset on the way.

Built-ins come first and keep their order, so a slot learned onto a MIDI
button keeps meaning the same preset after you save your own.

## The scene grid

```
/scene/fire        0 = none, 1..16 = the pads
/scene/time        transition length in seconds; 0 is a cut
/scene/curve       linear · smooth · ease in · ease out · cut
/scene/auto        autopilot off/on
/scene/bars        bars between autopilot steps
```

Sixteen pads, laid out the way a sequencer is. A preset recalled by number
is a cut; firing a scene is the other thing you want during a set, where
moving from one look to the next takes musical time. Store the current
look into a pad with `store`, then press pads to travel between them.

**The blend is in the data, not in the picture.** The obvious way to cross
between two looks is to render both and dissolve the textures, and it is
the wrong way: two pictures of a particle field at half opacity is a double
image that reads as a mistake. Interpolating the *parameters* gives one
field whose settings are somewhere between the two — still one of
everything, still particles, and it looks like the material moving rather
than like a mixer. Point clouds go through the pair-morph above, so every
particle travels from where it sat in the outgoing cloud to where it sits
in the incoming one.

Two things do not interpolate. **Switches jump at the half-way point** —
`/fx/mirror` has an off, an x and a quad and nothing sensible between them,
and sweeping one would spend the transition showing states neither scene
asked for. **Cloud slots are never blended**, because the shader truncates
them to an index: half way between slot 0 and slot 2 is slot 1, a different
cloud entirely, which would flash on screen part-way through every move.
`/shape/mode` *does* sweep, because it is declared as a sweep and the
shader blends adjacent forms.

Firing during a transition re-aims from wherever the blend has reached, so
you are never locked out until the last move finishes.

**Autopilot** walks the filled pads in time with the beat clock, every
`/scene/bars` bars. It fires on the boundary and never on the frame you
switch it on — switching it on mid-bar and having the scene change
instantly is what would make it unusable in time.

The transition settings are ordinary parameters, which is what gets them
OSC and MIDI learn. All of them are excluded from presets, and so is
`/scene/fire`: a scene cell *is* a captured preset, so a cell holding the
fire control would fire itself the moment it arrived, forever.

The grid is drawn sixteen across in Play. It is
saved to `grid.json` inside the open show, beside its presets, with the
gravity layer's own grid in `gravity-grid.json` next to it.

## Decks

```
/deck/select       0 = none, 1..24 = the pages
/deck/next         a rise turns to the next page
/deck/prev         a rise turns to the previous page
/column/fire       0 = none, 1..16 = the columns
```

Sixteen scenes and sixteen gravity slots is a generous evening if the set
is one continuous thing, and nowhere near enough if it is twelve songs that
each want their own looks. A **deck** is a page of both grids together, one
per song. The chips above the pads, under **More** on Play, are the set
list: click one to turn the page, right-click for rename, duplicate, delete
and the Resolume column range, `+` for a fresh page. Twenty-four pages.

**A deck holds references, not copies.** Looks live in one pool, so the same
preset can sit on a pad in every song and refining it once improves all
twelve. A page costs a few hundred bytes rather than a megabyte of
duplicated parameters, and deleting one throws away an arrangement rather
than an evening's work.

**Turning a page changes nothing on screen.** Switching decks fires nothing
and writes no parameter: whatever is showing stays until you press a pad.
Every page turn happens in front of an audience, so a page turn that
changed the output would be unusable. A blend already running finishes —
it holds captured values rather than cell references — but it stops
claiming a pad, because after a swap no pad on screen produced what you are
looking at.

`/deck/select` is an ordinary parameter, so a chip, a controller button and
an OSC message are one gesture. Bindings name the *deck number* rather than
the address, exactly as the pads and the preset slots do, so sixteen
buttons address sixteen pages rather than one button sweeping the lot.
Right-click a chip to learn one. Two buttons do instead of twenty-four:
`/deck/next` and `/deck/prev` turn one page per press and stop at the ends,
so a controller with a spare pair of pads leafs through a set list without
a button per song. The `‹` `›` beside the set list are the same two.

Pages are saved to `decks.json` inside the open show, with the live page still
mirrored into `grid.json` and `gravity-grid.json` — so losing that file
costs the songs you are not playing tonight rather than the one you are.

### Following Resolume's columns

Arena's column launches can drive vizz. In **Arena ▸ Preferences ▸ OSC**
turn on **OSC Output** and point it at this machine on vizz's OSC port
(7000 unless `--osc-port` says otherwise), then turn on **resolume** beside
the deck chips.

Launching Arena column N then fires **column N here — the scene pad and the
gravity pad of that number, together**, which is what a column means in
Arena too. Keep the two grids arranged in parallel and one button runs the
video and the field.

**Off unless you ask for it.** The OSC listener binds every interface by
default, so following hands anyone on the venue's wifi the scene transport.
The switch is remembered between runs.

**Each page declares which columns it follows.** A deck's *origin* is the
Arena column its column 1 follows, on the chip's right-click menu. With one
grid in Arena, leave every page at 1. With one long composition and a song
every sixteen columns, set 1, 17, 33 … and each page follows its own
stretch; a column outside the live page's stretch does nothing rather than
landing on the nearest pad.

Relaunching the column already showing fires it again, unlike pressing the
same pad twice — a relaunch in Arena is a deliberate re-trigger and has to
land. `/column/fire` is an ordinary address, so anything else that speaks
OSC can play the show by column: `/column/fire 3` does exactly what
launching Arena's column 3 does.

**Arena's deck changes come too.** `/composition/decks/N/select` picks page
N here, so with the same message going to the lighting rig one launch moves
the video, the lights and the field to the same song. A deck is the song; a
column is the section.

The two addresses vizz listens for — `/composition/columns/N/connect` and
`/composition/decks/N/select` — are not vizz parameters and so are not in
the table below. They are translated into `/column/fire` and `/deck/select`
on the way in, and only while following is on.

### The built-in set

A machine that has never had a show set up on it opens with one: twenty
songs, eight sections each. It is the set the app was built alongside —
hard-edged flat geometry in the 555-5555 idiom, black paper, bold limited
palettes, layers at close frequencies interfering into moiré.

The pads are the parts of a song, in the order you play them:

```
Intro   Build   Break   Drop   Bridge   Peak   Outro   Blackout
```

Those are the same eight the lighting rig uses, which is the point — with
both programs following Arena's columns, one launch cuts the visuals and
the lights on the same word.

**Only on a machine with no show on it.** The check is deliberately strict:
no deck file, one page, and nothing on it. Anything else and the set stays
out of the way. To ask for it later, right-click the `+` beside the deck
chips — it replaces every page, so it asks once.

Each song carries one designed look, and the eight pads are that look read
through the shape a song has: a bed, a rise, something stripped back, a
hit, a hold, the biggest thing in the song, a return to the bed, and an
ember. **The `Drop` pad is the designed look exactly**; everything else is
measured from it. A quiet song's peak stays under a loud song's, so the
set's arc — peaks at 7, 12 and 18, troughs at 8–9 and 14 — survives into
the pads.

Every pad is an ordinary preset, so any of them is one `store` away from
being yours.

The full design note, including what was deliberately left out, is in
`docs/decks.md`.

## Shows

The name at the start of the panel and of the performance strip is the
**show** you have open. Click it for the list, and for `new show…`,
`save as…`, `rename…` and `delete`.

A show is everything you built for one band or one night: both grids, the
pages of pads, your looks, your patches, your fader layout and your slider
ranges. Switching shows swaps all of it at once.

**A show carries its own preset library**, which is what makes one a
complete thing you can copy to another machine and have work — a pad names
a look, so the pool it names has to travel with it. The consequence is
that `new show…` starts with an empty library: the built-in looks are
always there, `save as…` is how you carry your own into a new show, and
the built-in set is one right-click away on the deck row's `+`. What does *not* travel is
the rig — `settings.json` and `midi.json` stay put, because the output
size, the audio device and the controller map describe the machine in
front of you rather than the set you are playing. Plugging into a
different rig should not change your show, and opening a different show
should not change your rig.

**There is no save button, and that is deliberate.** Every one of those
files is written the moment it changes and always has been. A performer
who loses an hour of pad work for not having pressed a button at the end
of it has been failed by the program, so "save as" here means *copy this
show and carry on in the copy* — which is the useful half of the idea and
the half a live tool can honour. The menu says so in as many words, on the
line under the name.

Shows live in `~/.config/vizz/projects/<name>/` (`$XDG_CONFIG_HOME/vizz`
if that is set; on Windows without `HOME`, `.config\vizz` in the user
profile), one directory each, and
`open.json` beside them records which is open. The name you type is the
directory name, sanitised the way patch and preset names are. A name
already taken counts up rather than overwriting — `Warehouse` typed twice
gives you `Warehouse 2`, never one show on top of another.

Upgrading from a build without shows moves what was in `~/.config/vizz/`
into `projects/Show 1/` on first launch; nothing is copied and nothing is
left behind.

## Light

```
/light/ambient      how much light there is everywhere (1 = the unlit picture)
/light/N/level      lamp N, 0 = off
/light/torch        lamp 1 rides the camera
/sun/level          a directional key, for clouds that know which way they face
```

The controls are in the panel's **Light** stage. (In 0.23.0 they were not: nothing placed them in the
panel's section table, so they landed at the bottom of the parameter list
under a developer's to-do. They worked and nobody could find them. A test
now fails if any parameter group has no section.)

Nothing in the renderer knew where a light was until this. A point's
colour was its palette entry times the scan's own RGB times a distance
fade, and "relighting a scan" was not a thing you could ask for.

**Two movable lamps.** Each has a position, a reach, a level and a
colour. A lamp falls off as `r² / (d² + r²)` — full at its centre, half
at its radius, asymptotically nothing beyond — which is the same curve a
gravity well uses, so a lamp and a well set to the same reach reach the
same distance. Walk one through a scan and it reveals the scan.

**A sun, for surfaces.** Falloff alone lights a *volume*: points near the
lamp are bright wherever they are and whichever way they face. That is
the right model for a particle field and the wrong one for a scanned
room, where what you want is the wall facing the light to come up and the
wall facing away to go down. That needs to know which way each point
faces, and `/light/shape` is the dial between the two readings.

**Lamps are white until you colour them.** Hue *and* tint, because hue
alone has no value meaning "no colour" — every hue is some colour, and
hue 0 is red, so a lamp described by hue alone turns the scan red the
moment you raise it to see what it does.

**Off by default, and off means unchanged.** Ambient is 1.0 and every
level is 0, which multiplies the picture by exactly one. Every preset
ever saved and the whole shipped set render identically to before this
existed — pinned by a test that holds the defaults against the constant
the shader's identity is written against, and by a GPU test that renders
both.

`/light/torch` puts lamp 1 on the camera. It is the partner to a
walkthrough: light arriving from where you are is what makes moving
through a scan read as moving, rather than as the scan fading up.

### Haze and light beams

```
/light/haze      0..1, how thick the haze is; 0 is off (the default)
/light/smoke     0..2, how much the particles thicken it into smoke (1)
/light/scatter   0..0.95, how much it scatters forwards (0.6)
```

A lit medium between the camera and the scene, like stage haze. The
lamps and the sun light it, so a lamp shows as a glow in the air rather
than only in what it lands on, and the particles thicken it: a cloud
becomes smoke, lit on the side facing a lamp and casting a shadow into
the haze behind it. Put a lamp behind a lattice, a tree or an open
attractor and its light comes through the gaps as beams.

The space in front of the camera is cut into a grid of 160 × 90 cells
across and 64 slices deep, spaced by distance so the near slices are thin
and the far ones thick. Each frame every particle is counted into the
cells round it, each cell is lit by both lamps and the sun with the
light dimmed by the smoke between it and each light (sixteen steps
through the grid), and the light is gathered front to back along each
column. The frame is then dimmed by what the haze hides and brightened by
what it scatters. In the surface mode the haze stops at each surface; in
the glowing mode, which has no depth, the frame is taken to lie at the
focus distance. Smoke is measured by how the particles crowd, not by how
many there are, so the same cloud reads as the same smoke at any
`/particles/count`.

`/light/scatter` is the Henyey-Greenstein anisotropy: at 0 the haze is as
bright from any side, and towards 0.95 it glows mostly when you look
towards a lamp through it. With every lamp and the sun at 0 the haze is
only a dim grey veil, from a trace of `/light/ambient`; it is the lights
that make it.

The volume follows Wroński, "Volumetric Fog and Lighting", SIGGRAPH 2014
Advances in Real-Time Rendering, with the per-slice integration of
Hillaire, "Physically Based and Unified Volumetric Rendering in
Frostbite", SIGGRAPH 2015. The light is single scattering through an
absorbing medium as Max sets it out in "Optical Models for Direct Volume
Rendering", IEEE TVCG 1(2), 1995, with the phase function of Henyey &
Greenstein, "Diffuse radiation in the galaxy", Astrophysical Journal 93,
1941.

### Normals, and where they come from

A point cloud is points. Whether it also knows which way its surface
faces depends entirely on whoever exported it, and most exports leave the
field empty.

- **From the file.** `nx`/`ny`/`nz` are read when a PLY carries them.
- **Estimated otherwise.** Each point's nearest neighbours are fitted
  with a plane, and the plane's normal is the surface's — about a tenth
  of a second for a full slot, done at load beside a file read that costs
  more.
- **Never invented.** A cloud with no normals — a procedural shape, a
  video frame — reports the zero vector, and every directional term
  stands down rather than guessing. A made-up normal lights a wall the
  wrong way round, which is worse than not lighting it.

Shading is **two-sided**: a plane fit cannot tell `n` from `-n`, and
resolving that across a whole cloud is a global problem that still comes
out backwards for a scan of a room, where the surfaces you want lit face
inwards. The normal is flipped towards the eye instead. There are no
shadows here for that to be inconsistent with, and the alternative is
half of every scan rendering black for a reason nobody could diagnose
from the front of a stage.

### Lines and streaks

```
/particles/stroke       0 = dots (the default), 1 = lines, 2 = streaks
/particles/stroke_len   0..1, how long each one is
```

In the glowing mode a particle can be drawn as more than a dot.

- **Lines** draw each particle back along its own path at the current
  moment. A cloud stores its trajectory in time order, so on a flow or a
  curve the strokes join up into the path itself: the Lorenz butterfly
  becomes wire instead of dust. They hold still when `/particles/speed`
  is down. On a map, a surface or a fractal the order along the path is
  not a shape, and lines read as hatching rather than as the form.
- **Streaks** draw each particle back through time instead, fading
  towards where it was: motion blur. They vanish when nothing moves.

Each stroke is four segments, a ribbon turned to face the eye with round
caps at its ends, and spends four quads of `/particles/count`, so turning
strokes on does not multiply the cost of a frame; the same count simply
buys a quarter as many particles. Strokes are additive like the dots, so
long lines on a dense cloud get bright quickly: bring
`/particles/brightness` down with them. The surface mode still draws
discs.

Lines after Zöckler, Stalling & Hege, "Interactive Visualization of
3D-Vector Fields Using Illuminated Stream Lines", IEEE Visualization
1996; streaks after Reeves, "Particle Systems — a Technique for Modeling
a Class of Fuzzy Objects", SIGGRAPH 1983, which drew each particle as a
motion-blurred streak.

### Plexus

```
/particles/plexus         0..2, how bright the links are; 0 is off (the default)
/particles/plexus_reach   0.02..0.5, how near two particles must be to link (0.15)
```

Lines between the particles that come near each other: the network, or
the constellation, over any cloud and in either draw mode. Up to 2048 of
the particles, spread evenly over the field, are the nodes. Each frame a
compute pass places them with the dots' own shader functions, a second
finds each node's four nearest within the reach by testing every other
node (four million distance tests at the most, which a GPU does without
needing a grid), and a thin additive line is drawn along each link in
the colours of its two ends. A link fades to nothing as its pair drifts
out of reach, so links come and go softly instead of snapping, and a
pair that lists each other is drawn once. The reach is in world units,
where a cloud spans about two, so it is a good thing to put on an
envelope: the network knits together on the loud parts. After the
motion-graphics look Rowbyte's *Plexus* plug-in for After Effects (2010)
gave its name to.

### Gaussian splats

```
/particles/splat   0..1, the splats' opacity; 0 is off (the default)
```

A third way to draw, in place of the glow: every particle a soft,
oriented ellipse of colour, blended over the frame from the farthest to
the nearest, so the near ones cover the far ones instead of adding up to
light. A cloud loaded from a 3D Gaussian Splatting capture (Kerbl,
Kopanas, Leimkühler & Drettakis, "3D Gaussian Splatting for Real-Time
Radiance Field Rendering", SIGGRAPH 2023) keeps each splat's own size,
turn, opacity and colour, so a capture of a place or a person renders as
the photographs it was trained from, and still turns, twists and morphs
with everything else. Anything else is drawn as round splats of the
particle size, which reads as soft, overlapping paint.

Each frame a compute pass evaluates every particle with the dots' own
shader functions and carries its ellipsoid to the screen as a 2D
Gaussian through the projection's Jacobian (EWA splatting: Zwicker,
Pfister, van Baar & Gross, "EWA Volume Splatting", IEEE Visualization
2001). A bitonic sort (Batcher, AFIPS 1968) orders them by depth, one
dispatch a step, and a draw lays a quad over each with premultiplied
"over" blending. While splats are up, each particle takes its own point
of a cloud, evenly over it, and a cloud holds still rather than flowing
through its points, so each splat is drawn once. Only the colour's first
spherical-harmonic band is read, so a capture's colours do not shift as
the view turns, and the palette does not tint them; it tints round
splats as it tints dots. A solid, ink or the liquid need the surface
mode and win over splats; the plain surface switch gives way to them.

### Solid surfaces

```
/particles/surface   0 = glow (the default), 1 = solid, lit surfaces
```

Everything above lights a field of light. `/particles/surface` makes the
field a *thing*: each particle becomes an opaque disc — a surfel, after
Pfister et al., "Surfels: Surface Elements as Rendering Primitives",
SIGGRAPH 2000 — so nearer ones hide farther ones, lamps light the side of
the form that faces them, and the sun casts a shadow. The room, when it
is up, is drawn as dark plaster walls, floor and ceiling with its grid in
them, and the lamps and the cloud's shadow land on it.

#### Glyphs

```
/particles/glyph   0 disc (the default), 1 tetrahedron, 2 cube,
                   3 octahedron, 4 shard, 5 a mix of the four
```

A disc is right for a surface sampled by points and wrong for a cloud of
things. A glyph replaces each disc with a small solid, turned so its long
axis follows the way the particle is travelling (where it was a twentieth
of a second of visual time ago) and rolling slowly about it, and lit by
its own faces: their normals are exact, so the facets catch the lamps and
the sun as facets instead of being smoothed into the envelope of the
cloud. They cast their own shapes into the shadow map. A field of them
reads as confetti, scales or debris. Each glyph is drawn as up to 36
vertices, six times a disc's six, so dense clouds cost more here than
in any other mode. After Borgo et al., "Glyph-based Visualization:
Foundations, Design Guidelines, Techniques and Applications",
Eurographics State of the Art Reports, 2013.

#### Fractal solids

```
/particles/solid          0 none (the default), 1 Mandelbulb, 2 Mandelbox,
                          3 quaternion Julia, 4 Menger sponge
/particles/solid_detail   0..1, the solid's one knob (default 0.6)
```

Some forms are not clouds at all. A solid is a fractal drawn as a lit,
opaque surface where the cloud sits, at the size of the spread and
turning as the rigid shapes turn (faster with `/shape/twist`). Each pixel
marches a ray from the camera, stepping each time by the fractal's
distance estimate — a bound on how far away its nearest surface can be —
until it is within a pixel of the surface: Hart, "Sphere tracing: a
geometric method for the antialiased ray tracing of implicit surfaces",
*The Visual Computer* 12, 1996. The hit writes its colour, its exact
normal (from the estimate's gradient, sampled on a tetrahedron, after
Íñigo Quílez) and its depth into the same G-buffer the cloud fills, so a
cloud can wrap a solid and each hides the other properly, under the same
lamps. A ray that took many steps to get in found a crevice, and is
darkened for it. The colour is the palette, read along the orbit trap —
the nearest the iteration came to the origin.

`/particles/solid_detail` means something different for each:

- **Mandelbulb** (White & Nylander, 2009): the power, 2 to 12. Eight is
  the familiar one, at 0.6.
- **Mandelbox** (Lowe, 2010): the scale, −2.6 to −1.5 over the lower
  half and 2 to 3 over the upper; the stretch between is a shapeless
  lump, so it is skipped.
- **Quaternion Julia** (Hart, Sandin & Kauffman, SIGGRAPH 1989): the
  turn of the constant, once round a circle, so it can be played.
- **Menger sponge** (Menger, 1926): the depth, one to six levels.

A solid costs a ray march for every pixel it might cover, up to 160
steps of ten iterations each, so it is the heaviest thing in the surface
mode on a large output. It does not yet cast into the sun's shadow map.

#### Ink

```
/particles/ink          0 off (the default), 1 outlines, 2 hatching, 3 stipple
/particles/ink_weight   0..1, how heavy the pen is (default 0.5)
```

The lit surface as a pen drawing, done on the finished G-buffer, so it
draws whatever the surface pass drew — surfels, glyphs, a solid, the
walls — for a few texture reads a pixel. Choosing one turns the surface
mode on.

- **Outlines** keep the lit colour and ink its edges: silhouettes, folds
  and overlaps where the depth's second difference across a pixel is
  large against its distance (not the steady slope of a plane seen at an
  angle), and, where the normals are exact, creases where they turn.
  Saito & Takahashi, "Comprehensible Rendering of 3-D Shapes", SIGGRAPH
  1990. A pinhole between surfels is not a silhouette, and the bar for a
  fold sits above a surfel's own bumps, so a smooth cloud is not all edge.
- **Hatching** puts the form on paper and lays its tone down as up to
  three layers of crossed lines, each fading in where the surface took
  less light than the last: the tonal art map of Praun, Hoppe, Webb &
  Finkelstein, "Real-Time Hatching", SIGGRAPH 2001, reduced to three
  fixed layers.
- **Stipple** lays the tone down as dots on a jittered grid, more of them
  and larger where it is dark, after Secord, "Weighted Voronoi
  Stippling", NPAR 2002, without the relaxation.

The tone is the light that fell on the surface as a share of all the
light the rig has — ambient, lamps and sun — rather than the brightness
of its colour, so a dark palette is not drawn as a dark form and a
brighter rig does not wash the drawing out. With every lamp off it is
the sky's shading alone: tops are paper, undersides take all three
layers. The paper takes a little of the surface's colour. Hatching and
stipple are fixed to the screen, so the marks stay where they are as the
form turns under them; the outlines move with it. `/particles/ink_weight`
scales the line width, the hatching's spacing and the dots together.

#### Liquid

```
/particles/liquid   0..1, how far the discs melt into one surface; 0 is off (the default)
```

The surfels smoothed into one glossy surface: screen-space fluid
rendering, after van der Laan, Green & Sainz, "Screen Space Fluid
Rendering with Curvature Flow", I3D 2009. After the G-buffer pass, one
pass blurs the depth the surfels left, as a distance along each pixel's
ray, over a few surfels' width on screen (more as the knob goes up). The
blur is bilateral: a tap that is much nearer or farther than the centre
counts for little, so the surface does not melt across a gap into
whatever is behind it. The lighting then reads its normals from the
smoothed depth, so the bumps of the separate discs are gone, and shades
it as a liquid: the light that gets in, tinted by its colour, and on top
what the surface reflects, the sky and sharp highlights of the lamps and
the sun, more of it at a glancing angle (Schlick's Fresnel term with
water's 2% head on). Surfaces with exact normals, glyphs, a solid and
the walls, are left as they are. Choosing it turns the surface mode on.
A slow envelope on it is a cloud that condenses and evaporates.

How it is drawn:

- **Each particle is evaluated once**, by a compute pass, into a buffer
  the other passes read — the same shader functions the additive pass
  uses, so switching modes never moves the cloud.
- **The sun gets a shadow map**: the surfels from the sun into a 2048²
  depth map fitted to the cloud (Williams, SIGGRAPH 1978), read with 3×3
  percentage-closer filtering (Reeves, Salesin & Cook, SIGGRAPH 1987).
  Only the cloud casts.
- **Surfels and walls go into a G-buffer**, and one pass lights every
  covered pixel. Deferred, because the normal a cloud of discs needs is
  not any one disc's: it is the orientation of the surface they make
  together, which the lighting pass reads from the depth buffer a few
  surfels away on each side. So a procedural sphere with no normals at
  all still shades as a sphere. Where a scan has its own normals they
  win, with a fifth left to the depth so the grain survives.
- **The ambient is a sky**: full on a surface facing up, 0.3 facing down.
  A flat fill on an opaque form paints it one colour and it reads as a
  cut-out.

Nothing about the additive mode changed; a frame drawn in it is
byte-for-byte what it was. The surface mode costs more — a compute pass,
a shadow pass when the sun is up, and the lighting pass — which on the
software rasteriser the tests run on was 122 ms a frame against 72 ms for
the same look drawn as glow. It has not been timed on a real GPU yet.

## Camera moves

```
/camera/at_x /at_y /at_z    where in the world the camera is aimed
/camera/move                off, orbit, sway, push, pull, crane, spiral,
                            look around, fly through, walkthrough, drift
/camera/move_bars           bars per cycle
/camera/move_size           how far it travels
```

A camera move is the one gesture you cannot make by hand. Orbiting
smoothly for eight bars while also firing pads is two jobs and one pair
of hands, and an LFO on `/camera/orbit` drives one parameter where a
crane is elevation and distance moving together on a shape neither of
them knows about.

`/camera/at_*` is the piece that had been missing. Pan moves the target
in the camera's *own screen plane*, which keeps the subject centred by
construction — right for framing, and it makes travelling impossible.
This is the world-space one, so a path through a space is a path through
a space at any orbit.

| move | what it is for |
| --- | --- |
| `orbit` | a full turn per cycle. The one that can run all night |
| `sway` | handheld: a partial turn back and forth, horizon breathing |
| `push` | in and back out — the build |
| `pull` | out and back in — the reveal |
| `crane` | rising over the top, looking down by the end |
| `spiral` | a helix: turn, rise and close together. The drop |
| `look around` | the camera holds still and its *aim* sweeps |
| `fly through` | in through the front, out the back, and round again |
| `walkthrough` | four legs and four corners of a square, at eye level, inside |
| `drift` | very slow, never repeating in a song, always moving |

**Everything is an offset.** A move is added to the camera the faders
already describe, never written back into it. Switching one off returns
you exactly to your framing, and a move running is never a reason you
cannot still steer. Rate is in bars, so a move locks to the same clock
the sequencer and the LFOs are on.

**Switching is a hand-off.** A move fades in over half a second, fades
out before the next one is adopted, and starts its phase from the moment
you engage it. Several moves do not begin at home — a walkthrough starts
already inside the space — so without the fade the picture jumps the
moment a fader passes a step.

The full design note is in `docs/light-and-camera.md`.

## Point clouds

```sh
vizz --cloud scan.ply --cloud other.xyz
```

Reads **PLY** (ASCII and binary little-endian) and plain **XYZ/CSV/PTS**,
with per-point colour where the file has it; **OBJ** and **STL** meshes
(STL binary or ASCII), scattered over by area with sixty-five thousand
points that face the way their triangles do, so a model is lit as soon as
it lands; and **PNG/JPEG** images,
sampled to a coloured relief (position from the pixel grid, colour from
the pixel, a shallow depth from luminance; transparent pixels are not
part of the picture, so a logo keeps its silhouette). A **3D Gaussian
Splatting** capture is a binary PLY too, and is read with its splats'
sizes, turns, opacities and colours, which `/particles/splat` draws (see
[Gaussian splats](#gaussian-splats)); up to sixty-five thousand of them,
spread over the capture, fit a slot. Six loadable slots
sit alongside the two built-in attractors, giving eight in total.

**Type a word and the particles form it.** The clouds section of the
panel has a text field: the string is rasterized with the app's own font
into a cloud, morphable against any other slot like any shape. Typed
clouds come back after a restart — they persist as `text:WORD` entries
in the settings and re-rasterize deterministically on launch.

**Or make one from an equation.** The clouds section's *generate…* menu,
or `--cloud gen:<name>`, fills the next slot from a formula rather than a
file. The menu groups them by what they are, because seventy-two names
under two headings is a wall. **[The whole catalogue is a page on the
site](https://vizz.letissier.ie/clouds)**, with a picture of each one,
its knobs, and the paper it comes from — and below it, where the rest of
the picture came from, from the shader's own shapes to the beat
detection:

| group | what is in it |
| --- | --- |
| flows | twenty-five strange attractors: Thomas, Halvorsen, Dadras, Rössler, four-wing, Chen, Sprott B, Nosé–Hoover, Arneodo, Burke–Shaw, Chua's circuit, the Hadley circulation, Rucklidge, the three-scroll system, Rabinovich–Fabrikant, Aizawa, Newton–Leipnik, Sakarya, the Rikitake dynamo, Shimizu–Morioka, the finance system, Coullet, Genesio–Tesi, Lorenz-96 and the forced Duffing oscillator |
| maps | Clifford, de Jong, Hénon, Ikeda and Gumowski–Mira, lifted into depth by delay embedding, and Chirikov's standard map drawn on its torus |
| searched | the two quadratic searches, one over maps and one over flows |
| surfaces | a Raup seashell, a Gielis supershape, a harmonic-rippled sphere, a real spherical harmonic as an orbital, the Hopf fibration, a Klein bottle, Boy's surface, Dini's twisted pseudosphere, Enneper's minimal surface, and the gyroid with Schwarz' P and D |
| curves | a 3:4:7 Lissajous knot, a (3,7) torus knot, the figure-eight knot, a spirograph and the three-dimensional Hilbert curve |
| fractals | the Sierpinski tetrahedron, Draves' fractal flames, the Buddhabrot, a Kleinian limit set from Indra's Pearls, the Menger sponge, the Mandelbulb, the Mandelbox, a quaternion Julia set, the twisted gasket, Newton's basins and the Markus–Hess Lyapunov fractal, and the Mandelbrot and a Julia set as reliefs |
| grown | four L-system plants — a generic one, a fern, a coral and a tree — a tree grown by space colonisation, and a diffusion-limited aggregate |
| patterns | Chladni sand, a hyperbolic tiling on its dome, a Voronoi foam, an icosahedral quasicrystal and phyllotaxis |

Each is made once on the CPU — flows in time order, so the cloud crawls
along itself; surfaces in scan order; fractals by the chaos game or by
marching rays — and then it is a cloud like any other: chosen by name,
crossed to with a scene change, recorded as a look's source and filed
under *attractors* or *shapes*. A generated cloud persists as `gen:<name>`
and is remade deterministically on launch, on the loader thread, so a
fractal's search never delays the first frame.

**Some take knobs.** Picking one of those from the menu opens its row —
the supershape's fold and exponents, the knot's windings, the Chladni
mode numbers, the orbital's degree and order, the Julia constant, the
plant's rule and angle, the foam's cell count — and the row's *make*
button writes them into the spec: `gen:plant?rule=F[+X]F;angle=22`,
`gen:torus-knot?p=2;q=5`, `gen:orbital?l=5;m=3`. Settings left at their
defaults are left out, so the saved line stays short.

**Two of them are searches.** **quadratic** is Sprott's: random
three-dimensional quadratic *maps* drawn on his coefficient grid until
one is chaotic, judged by a positive Lyapunov exponent. **quadratic
flow** is the same search with an integrator inside it — random quadratic
*vector fields*, which is the smallest thing that can be chaotic at all,
and gives smooth ribbons where the map gives dust. Perhaps one draw in a
few hundred is a strange attractor; the rest run away to infinity or fall
onto a point. The one knob is the seed: *roll* is an attractor nobody has
seen, and `gen:quadratic?seed=7` is the same one on every machine.

Deciding a candidate is worth keeping takes three things, and each was
added after the previous one let something through. A positive exponent
over a short run is not enough: a field still spiralling *in* towards a
limit cycle pushes a neighbour off its trajectory while it settles, so
it is measured again over twenty times as long. A positive exponent over
a long run is not enough either: if it is barely positive, the orbit
drawn over one slot separates by a factor of eighty and reads as a thick
loop, so the candidate is kept only if what gets drawn stretches by e⁸.
And being chaotic is not the same as being an *attractor*: a chaotic
saddle holds an orbit for a long while and then lets it go, in a
direction decided by the last bit of the arithmetic, so a candidate must
also stay inside a box four times its own width for a further hundred
thousand steps. Points are then placed evenly along the trajectory
rather than evenly in time, because a field drawn at random changes
speed as it goes round.

**Some of them are worth knowing about.** The **gyroid** is one of three
triply periodic minimal surfaces here, the family nature keeps building:
two labyrinths that fill space, never touch, and have the same shape as
each other. It turns up in butterfly wings and block copolymers, and
Schwarz found the other two in 1865. The **quasicrystal** is six plane
waves along the five-fold axes of an icosahedron; five-fold symmetry
tiles no lattice, so the pattern never repeats and is nowhere random,
which is what Shechtman was told for two years could not exist.
**phyllotaxis** is the sunflower's packing, and its angle is the knob:
the golden angle is the only one that never lines up, and a tenth of a
degree either side of it the seamless packing falls into a fixed number
of spiral arms. The **standard map** is a portrait rather than a path —
two hundred and fifty-six orbits rather than one — because what there is
to see is which starting points stay on a ring and which wander; at
K = 0.971635 the last ring across the picture breaks. The **aggregate**
grows by diffusion-limited aggregation, where nothing in the rules says
anything about branching and a dendrite comes out anyway, because a
wanderer is far likelier to meet a tip than to find its way into a
fjord.

**Every named flow is tested for chaos, not for looks.** A test
integrates all twenty-three and measures the largest Lyapunov exponent by
following a neighbour and renormalising. It earns its keep: two of the
shipped attractors turned out to have constants that put them on a limit
cycle — Halvorsen at *a* = 1.89 and the Hadley circulation at *a* = 0.2 —
which fills the same box, crawls along itself, and looks from any still
frame exactly like an attractor. They are now at 1.4 and Lorenz' own
0.25.

`/shape/mode 7` shows a **cloud**. Which one is chosen by clicking its
name in the panel's clouds section — the names are there, and a slot
index is not something anyone can read. **Loading a cloud points the
shape there for you** — dropping a file, typing a word or naming one with
`--cloud` all select the new slot and glide `/shape/mode` onto the cloud,
because a cloud that arrives while the shape is still on `sphere` is
invisible and the load reads as having done nothing. Restoring the saved
bank at startup deliberately does not, or every launch would open on
whatever was dropped last.

**Crossing from one cloud to another is what a scene change does.** The
pair — `/cloud/a`, `/cloud/b` and `/cloud/morph` — is machinery rather
than a control: a transition pins `a` to the cloud it is leaving, `b` to
the cloud it is arriving at, and sweeps the morph across, so every
particle travels from where it sat in one scan to where it sits in the
other. It used to be three sliders in the parameter list, which was one
control too many and one idea too many; the pair only ever exists in
order to make that crossing, and the app already knows when a crossing is
happening because it is the one running it. `/cloud/b` and `/cloud/morph`
are accordingly refused from OSC, MIDI and modulation — a second hand on
those values fights the transition and lands the blend somewhere other
than the scene it was fired at. `/cloud/a` stays settable, because it is
*which cloud this look shows*: captured by every preset, restored on
recall, and read back by the next transition to know what it is blending
from.

Particles keep their index across the blend, so the same point travels
from one cloud to the other rather than the field being re-scattered. Be
aware that a linear blend between two unrelated clouds passes through a
shapeless middle — that is inherent to index-based morphing, not a bug.
Clouds with related structure morph far better than arbitrary pairs.

Imported colour multiplies the palette rather than replacing it, so the
palette still works as a tint and an uncoloured cloud is unaffected.
Colour is packed into the position texture's unused `w` channel, eight
bits per channel, so carrying it costs nothing over positions alone.

Clouds are resampled to fill their slot: fewer points than the slot means
each is repeated with a small deterministic jitter, because a dense clump
at the origin is far more visually wrong than slight duplication. Position
is centred and uniformly scaled to the same box the procedural shapes use,
so `/particles/spread` means one thing everywhere — uniformly, since
fitting each axis independently would stretch a scan into something that
is no longer the thing scanned.

A file that will not parse is a warning, never a startup failure.
Arriving at a venue to find the app refuses to open because a scan has a
malformed header is precisely the wrong trade. A truncated body keeps
whatever was read.

## Live video as a point cloud

```sh
vizz --video-source test          # the built-in pattern
vizz --video-source "OBS"         # an NDI source, matched as a substring
vizz --list-ndi                   # what is on the network
```

A video input **arrives as a cloud in its own slot**, which is the whole
design: `/cloud/a` selects it and a scene change blends it,
the palette tints it, the spread scales it, and it can be morphed against
a scan or an attractor with nothing else knowing it is live. The first
frame points the shape at it, the way a dropped file does.

Each particle takes a fixed cell of the picture and stays there, so the
field reads as a cloud *of* the video rather than as noise sampled from
it. Position comes from the cell, colour from the pixel, and depth from
whatever `/video/relief` names:

```
/video/depth     -2 .. 2   how far the relief pushes along z; 0 is flat
/video/relief    luminance · hue · saturation · chroma
```

Depth is signed because a picture standing proud of the plane and one
sunk into it are different looks, and it is centred on zero so opening
the relief spreads it either side rather than pushing the whole picture
away from the camera. Luminance is the honest default; hue and saturation
give a relief that follows colour instead of brightness, which is what a
flat, evenly lit source needs.

**`--video-source test` is a diagnostic.** "Nothing on screen" has two
causes — the feed, or the wiring — and they need telling apart. The
pattern is generated in-process and goes through the identical path, so a
blank output with it running is a fault in vizz and a blank output
without it is the network or the sender. It moves, deliberately: a still
pattern proves a frame arrived once, a moving one proves frames are
still arriving.

## Vector layers

The print side of the app: four layers of hard-edged procedural
pattern — rings, stripes, checker, polygon, star, rays, dots — in flat
ink colours from a shared four-slot palette, composited with
multiply/screen/difference-style blends. Two layers at near frequencies
interfere into moiré, which is the aesthetic this exists for. Edges are
analytically antialiased and stay razor-sharp at any resolution; the
full design note is in `docs/vector.md`.

**Start from a preset.** Three vector looks ship after the six particle
ones: **Interference** (two ring fields multiplied), **Poster** (a star
cut from a checkerboard by exclusion) and **Signal** (rays through a
dot grid on dark). Recall one and the print look arrives whole — the
particle field steps aside via `/particles/count 0`, which is itself
part of the look and comes back with the next particle preset.

**Play has the layers under More.** Per layer: the ink swatch, the generator
(click cycles, right-click lists them all), the
blend mode, and drags for opacity and frequency. Faders remain the way
to ride any layer parameter under MIDI.

```
/vec/place    0 scene · 1 print
```

**Where the stack renders is a choice.** `scene`, the default, sits
behind the particles inside the feedback chain — trails, punch and the
tone-map all apply, and layering with the field works. `print` draws
after the post chain: exact ink bytes, unaffected by feedback — and
deliberately out of reach of punch gestures and particles. A preset
captures its placement, so recalling a look also restores where it
lives; sending a `/vec/place` override in the same burst as a recall
will lose to the preset — send it after the recall lands.

**The "Pulse" patch** ships in the modulation canvas's load menu: the
kick band gates a snap envelope that blinks layer 2 out on each hit,
and a four-beat phasor drifts layer 1's phase. Load it on top of any
vector preset and the layers move with the music.

Driving it from a script: OSC strings are NUL-terminated *then* padded
to four bytes — always one to four NULs. `/l1/kind` is exactly eight
bytes, so a pad that appends nothing produces packets that are
silently dropped.

## Colour

`/color/palette` starts at **0 = the original HSV behaviour** and
crossfades up through four cosine gradients — spectrum, amber/magenta,
teal/gold, and a graphic red/blue two-tone. These are Inigo Quilez
gradients (`a + b·cos(2π(c·t + d))`): a whole smooth ramp from four
coefficients, one cosine to evaluate, and it loops seamlessly, which
matters because the drive value wraps.

`/color/drive` picks what maps to palette position — **particle index,
radius, depth, or height**. Index gives per-particle confetti; the other
three tie colour to geometry, which is what makes a shape read as a solid
object rather than a cloud of unrelated dots. It is stepped, not swept:
these are four different ideas, not a continuum.

`/color/spread` sets how much of the palette the field spans, and
`/particles/hue` still offsets into it.

## Effects

The scene renders into an HDR buffer and passes through two full-screen
stages before becoming the master output.

**Feedback** (`/fx/trail`) mixes the previous frame back in, and because
the history is sampled through a per-frame zoom and rotation
(`/fx/zoom`, `/fx/spin`) a sustained setting builds a tunnel out of
whatever is on screen. This is the single effect that most changes how
the output reads. 0.7–0.85 is the useful range; the parameter stops at
0.98 because nothing would ever decay at 1.0.

Feedback *blends* rather than accumulates. Adding the history outright
makes a geometric series with gain `1/(1-trail)` — at 0.96 that is 25×
the scene, which saturates to flat white within a second regardless of
tone-mapping. A lerp keeps the steady state at the scene's own level
while still holding bright cores for a long time.

**Mirror** (`/fx/mirror`) folds UV space: horizontal, quad, or a six-wedge
kaleidoscope. Stepped rather than swept — half a mirror is not a look.

**Glow** (`/fx/glow`) adds a cheap wide-tap bloom, which is what makes
additive particles read as luminous.

**Shift** (`/fx/shift`) splits the red and blue channels along the vector
from the centre of the frame. Offsetting radially rather than by a fixed
amount is what makes it read as a lens: the middle stays sharp and the
fringing grows towards the edges. Green is left alone, so the image
fringes without shifting hue overall.

**Grade** (`/fx/grade`) swaps the finish for a filmic one, and fades
between the two. Three things change together. Exposure is metered: a
histogram of the lit pixels each frame, with the exposure eased towards
putting the brightest 1% on the curve's shoulder. It only ever darkens, so
a look that clips is pulled back while a fade or a master dim still
reaches black. **Exposure** (`/fx/exposure`) biases it in stops. The glow
becomes a mip-chain bloom (Jimenez, SIGGRAPH 2014) that falls off from a
sharp core to a wide haze, still set by `/fx/glow`. And the curve is AgX
(Sobotka), which rolls a dense core of saturated sprites off to white
rather than clipping it to a flat disc of colour. At 0, the default, none
of it runs, so every saved look draws exactly as it did. **Burn**
(`/fx/burn`) goes further: AgX keeps a pure primary that colour however
bright it is, so a red flare stays red. Burn lifts every channel of the
hottest light towards its brightest, the way a camera clips an overexposed
LED wall, so the cores go white and the dimmer light and the bloom keep the
hue. It is what makes one saturated colour read like Joëlle Snaith's red
shows for Richie Hawtin.

Buffers are `Rgba16Float`: trails accumulate past 1.0, and 8-bit would
band and clip before the tone-map could roll it off.

## How the panel is built

The window carries an egui panel (press **Tab** to toggle, or start with
`--no-gui`) showing:

- **Health at a glance** — fps and average frame time, coloured by whether
  the 60 fps budget is being held, over a frame-time sparkline with the
  budget drawn as a reference line, plus p95/p99, worst, over-budget
  count, RSS and CPU.
- **Output status** — which of Syphon/NDI actually came up.
- **Modulation** — beat clock with a downbeat indicator, per-LFO shape
  and rate with a live output dot, and the route list with depth.
- **A slider for every parameter**, generated from the registry's own
  metadata, each with a MIDI **learn** and a **mod** button. Registering a parameter in `params.rs` gives it a control
  automatically, so the panel can never drift from the OSC surface, and
  the labels double as live documentation of the OSC addresses.
  Right-click a slider to restore its default.

The panel is a control-thread citizen exactly like OSC: it writes targets
into the same lock-free store and gets no privileged access to the
renderer. Its draw is one extra render pass inside the frame's existing
command encoder — no added synchronisation point.

To review the layout without a display (or in CI):

```sh
cargo run -p vizz-ui --example render_panel -- panel.png 1440 900 picture=frame.png
```

`picture=` puts a rendered frame (`vizz --headless --dump frame.png`) where the
output goes.

## MIDI control

Any connected controller can drive any parameter. Devices are
hot-pluggable — ports are rescanned every couple of seconds, so plugging
a controller in mid-set connects it, and unplugging one disturbs nothing
else.

**To map a control**: click **learn** next to a parameter in the panel,
then move the knob or fader. The panel echoes whatever it is hearing
while learning, so a silent controller is immediately distinguishable
from a mapping problem. Click the binding label to clear it.

Supported sources:

| Source | Behaviour |
|--------|-----------|
| Control change | 0–127, or **14-bit** when the device sends the LSB pair (CC *n* + CC *n*+32) |
| Note | momentary — velocity while held, 0 on release |
| Pitch bend | full 14-bit range |

Mappings are saved as JSON to `~/.config/vizz/midi.json` (override with
`--midi-map`) the moment they change, so a crash mid-set cannot cost the
mapping you just set up. MIDI failing to start is a degraded mode, not a
failure: the visuals and OSC keep running.

### Controllers vizz knows

Some controllers arrive already mapped. Plug one in and its grid is the
app's grid, its faders are the first eight on Play, and its
pads light up to show what is loaded, what is playing, and where the
autopilot is going next.

| Device | Layout |
|--------|--------|
| **Akai APC40 mkII** | Clip grid rows 1–2 → the 16 gravity pads · rows 4–5 → the 16 scene pads (row 3 left clear, as a landmark for the hand) · the 8 track faders → size, speed, count, mode, morph, trail, glow, mirror · the master fader → master dim |

Nothing is ever overwritten. A default only fills a slot that has no
binding at all, so a controller plugged in halfway through an evening
cannot undo the mapping you spent it building — and every one of these
bindings is ordinary, so learn replaces any of them and clicking a
binding label clears it.

**The lights** need no setup: if the device is recognised, vizz opens its
output port too. A pad with a preset on it glows white, the one playing
goes green, and the one the autopilot will fire next goes amber. Only
changes are sent, at about 30 ms, so the feedback cannot crowd the clock
sharing the same cable. vizz never sends to an output port it does not
recognise, and hands every device back dark on the way out.

Those velocities index a colour table in the device's own firmware, and
the tables are published inconsistently and rendered differently by
different units — driven very low, an RGB pad's red element dominates and
every "nearly off" shade drifts warm. If a colour looks wrong on yours,
set it at launch rather than waiting for a release:

```sh
VIZZ_PAD_COLOURS=3,21,9 vizz     # loaded, playing, next
VIZZ_PAD_COLOURS=,,45 vizz       # leave two alone, change only "next"
```

An empty or unparseable field keeps the shipped value, so a typo costs
that one colour and nothing else.

### MIDI clock sync

vizz follows MIDI clock when asked: tick **midi clock** in the panel's
audio section and the beat clock takes its tempo from the wire — the
median of the last two beats of ticks, so USB scheduling spikes cannot
drag it. A transport **Start** resets the downbeat. The performance
layout shows a green `MIDI` badge while ticks arrive and an amber one
while the wire is silent. Tapping the tempo or enabling auto-BPM
switches back to the internal clock: an explicit human gesture always
wins. The clock stream never arms MIDI learn and never touches a
binding.

Building on Linux needs ALSA headers (`libasound2-dev`); macOS and
Windows use CoreMIDI/WinMM and need nothing extra.

## OSC control

Send standard OSC messages (float, int, double, or bool args) to the UDP
port. Unknown addresses and malformed packets are logged and ignored —
control input can never crash the renderer.

The words on screen are accepted on the wire as aliases: `/look/…` for
`/preset/…`, `/song/…` for `/deck/…`, `/background/…` for `/bg/…`,
`/ink/N/…` for `/pal/N/…` and `/print/N/…` for `/lN/…`. The stored
addresses in the table stay canonical — presets and bindings hold them —
and the aliases are read on the way in only.

| Address | Range | Default | Meaning |
|---------|-------|---------|---------|
| `/particles/count` | 0 – 500000 | 60000 | live particle count |
| `/particles/size` | 0.001 – 0.2 | 0.015 | sprite size |
| `/particles/speed` | 0 – 4 | 0.6 | motion rate (phase-continuous) |
| `/particles/spread` | 0.05 – 3 | 1.2 | field radius |
| `/particles/hue` | 0 – 1 | 0.58 | base hue |
| `/particles/saturation` | 0 – 1 | 0.8 | color saturation |
| `/particles/brightness` | 0 – 2 | 1 | value multiplier |
| `/particles/surface` | 0 – 1 | 0 | draw mode: glowing light, or solid lit surfaces with depth and the sun's shadow |
| `/particles/stroke` | 0 – 2 | 0 | what a glowing particle is: a dot, a line along its own path, or a streak of its motion |
| `/particles/stroke_len` | 0 – 1 | 0.3 | how long a line or streak is |
| `/particles/plexus` | 0 – 2 | 0 | lines between particles that come near each other; 0 is off |
| `/particles/plexus_reach` | 0.02 – 0.5 | 0.15 | how near two particles must be to link, in world units |
| `/particles/glyph` | 0 – 5 | 0 | what a solid particle is in the surface mode: a disc, or a small solid turned to its heading |
| `/particles/solid` | 0 – 4 | 0 | a sphere-traced fractal solid in the surface mode: none · Mandelbulb · Mandelbox · quaternion Julia · Menger sponge |
| `/particles/solid_detail` | 0 – 1 | 0.6 | the solid's one knob: the bulb's power, the box's scale, the Julia constant's turn, the sponge's depth |
| `/particles/ink` | 0 – 3 | 0 | the surface mode as a pen drawing: off · outlines · hatching · stipple |
| `/particles/ink_weight` | 0 – 1 | 0.5 | how heavy the pen is: line width, hatching spacing, stipple dot size |
| `/particles/liquid` | 0 – 1 | 0 | the surface mode's discs smoothed into one glossy liquid surface; 0 is off |
| `/particles/splat` | 0 – 1 | 0 | particles as soft, sorted Gaussian splats at this opacity; a splat capture keeps its own; 0 is off |
| `/shape/mode` | 0 – 8 | 0 | geometry; fractional values morph: sphere · torus · knot · grid · shell · Lorenz · Aizawa · cloud pair · sphere again |
| `/shape/morph` | 0 – 1 | 0 | extra blend into the next form |
| `/shape/twist` | 0 – 2 | 0 | shear and vertical twist |
| `/shape/wind` | 0 – 1 | 0 | a wind through the field — an ABC flow, divergence-free, blowing every form |
| `/shape/wind_rate` | 0 – 2 | 0.3 | how fast the wind changes |
| `/fx/trail` | 0 – 0.98 | 0 | feedback: how much of last frame survives |
| `/fx/zoom` | 0.9 – 1.1 | 1 | per-frame zoom of the feedback (tunnels) |
| `/fx/spin` | -0.1 – 0.1 | 0 | per-frame rotation of the feedback |
| `/fx/mirror` | 0 – 3 | 0 | 0 off · 1 mirror · 2 quad · 3 kaleido |
| `/fx/glow` | 0 – 1 | 0.25 | bloom lift |
| `/fx/shift` | 0 – 1 | 0 | radial RGB split (chromatic aberration) |
| `/fx/grade` | 0 – 1 | 0 | filmic grade: metered exposure, mip bloom and AgX, mixed over the original picture |
| `/fx/exposure` | -4 – 4 | 0 | graded exposure bias, in stops |
| `/fx/burn` | 0 – 1 | 0 | graded: how far the hottest light goes to white, as an overexposed LED does on camera |
| `/punch/flash` | 0 – 1 | 0 | white-out while held — Space, a punch button, or a learned MIDI note |
| `/punch/black` | 0 – 1 | 0 | blackout while held; rgb only, coverage stays |
| `/punch/invert` | 0 – 1 | 0 | invert the finished picture while held |
| `/punch/freeze` | 0 – 1 | 0 | hold the picture; the set keeps moving underneath |
| `/punch/strobe` | 0 – 1 | 0 | beat-synced strobe while held |
| `/punch/strobe_div` | 0.25 – 4 | 0.5 | beats per strobe cycle |
| `/color/palette` | 0 – 15 | 0 | palette row: 0 one hue · 1 warm · 2 ember · 3 ice · 4 neon · 5+ loaded palettes |
| `/color/spread` | 0 – 1 | 0.12 | how much of the palette the field spans |
| `/color/drive` | 0 – 3 | 0 | what picks the colour: 0 index · 1 radius · 2 depth · 3 height |
| `/cloud/a` | 0 – 8 | 0 | which cloud this look shows; set by clicking a name, not listed as a row |
| `/cloud/b` | 0 – 8 | 1 | the cloud a transition is crossing *to* — driven by the transition, refused from OSC/MIDI/modulation |
| `/cloud/morph` | 0 – 1 | 0 | where that crossing has got to — driven by the transition, refused from OSC/MIDI/modulation |
| `/video/depth` | -2 – 2 | 0.6 | how far the picture's relief pushes along z; 0 is flat |
| `/video/relief` | 0 – 3 | 0 | what pushes it: 0 luminance · 1 hue · 2 saturation · 3 chroma |
| `/lN/kind` (N = 1–4) | 0 – 7 | 0 | layer generator: off · rings · stripes · checker · polygon · star · rays · dots |
| `/lN/freq` (N = 1–4) | 0.5 – 64 | 8 | pattern frequency |
| `/lN/phase` (N = 1–4) | 0 – 1 | 0 | pattern phase offset; unsmoothed, so steps snap |
| `/lN/drift` (N = 1–4) | -2 – 2 | 0.1 | how fast the pattern walks on its own, turns/sec of visual time; 0 is still, negative reverses |
| `/lN/duty` (N = 1–4) | 0.05 – 0.95 | 0.5 | ink/paper ratio within a period |
| `/lN/sides` (N = 1–4) | 2 – 16 | 4 | polygon/star sides; a sweep, fractional counts morph |
| `/lN/inset` (N = 1–4) | 0 – 1 | 0.5 | star valley depth |
| `/lN/fold` (N = 1–4) | 0 – 12 | 0 | kaleidoscope wedges; below 2 is off |
| `/lN/invert` (N = 1–4) | 0 – 1 | 0 | 0 fill · 1 invert |
| `/lN/x` (N = 1–4) | -2 – 2 | 0 | layer centre, sideways |
| `/lN/y` (N = 1–4) | -2 – 2 | 0 | layer centre, vertical |
| `/lN/rot` (N = 1–4) | -2 – 2 | 0 | layer rotation, turns |
| `/lN/scale` (N = 1–4) | 0.05 – 8 | 1 | layer scale |
| `/lN/color` (N = 1–4) | 0 – 3 | 0 | which ink the layer prints with |
| `/lN/blend` (N = 1–4) | 0 – 6 | 0 | normal · multiply · screen · add · difference · exclusion · subtract |
| `/lN/opacity` (N = 1–4) | 0 – 1 | 1 | layer opacity |
| `/pal/0/r` | 0 – 1 | 0.05 | ink 0 (near-black), r channel |
| `/pal/0/g` | 0 – 1 | 0.05 | ink 0 (near-black), g channel |
| `/pal/0/b` | 0 – 1 | 0.05 | ink 0 (near-black), b channel |
| `/pal/1/r` | 0 – 1 | 0.92 | ink 1 (red), r channel |
| `/pal/1/g` | 0 – 1 | 0.1 | ink 1 (red), g channel |
| `/pal/1/b` | 0 – 1 | 0.14 | ink 1 (red), b channel |
| `/pal/2/r` | 0 – 1 | 0.1 | ink 2 (blue), r channel |
| `/pal/2/g` | 0 – 1 | 0.3 | ink 2 (blue), g channel |
| `/pal/2/b` | 0 – 1 | 0.95 | ink 2 (blue), b channel |
| `/pal/3/r` | 0 – 1 | 0.98 | ink 3 (yellow), r channel |
| `/pal/3/g` | 0 – 1 | 0.8 | ink 3 (yellow), g channel |
| `/pal/3/b` | 0 – 1 | 0.05 | ink 3 (yellow), b channel |
| `/vec/place` | 0 – 1 | 0 | where the stack renders: 0 scene (behind particles, in the feedback chain) · 1 print (after post, exact ink) |
| `/camera/distance` | 0.4 – 12 | 3.5 | orbit distance from the field |
| `/camera/orbit` | -3.15 – 3.15 | 0 | orbit angle around the field |
| `/camera/elevation` | -1.4 – 1.4 | 0.34 | height angle of the orbit |
| `/camera/fov` | 0.2 – 2 | 0.9 | field of view, radians |
| `/camera/focus` | 0 – 12 | 3.5 | focus distance |
| `/camera/defocus` | 0 – 1 | 0 | depth-of-field blur amount |
| `/camera/pan_x` | -4 – 4 | 0 | sideways pan of the view |
| `/camera/pan_y` | -4 – 4 | 0 | vertical pan of the view |
| `/camera/at_x` | -8 – 8 | 0 | where in the world the camera is aimed, X |
| `/camera/at_y` | -8 – 8 | 0 | where in the world the camera is aimed, Y |
| `/camera/at_z` | -8 – 8 | 0 | where in the world the camera is aimed, Z |
| `/camera/move` | 0 – 10 | 0 | canned path: off, orbit, sway, push, pull, crane, spiral, look around, fly through, walkthrough, drift |
| `/camera/move_bars` | 1 – 64 | 8 | bars per cycle of the move |
| `/camera/move_size` | 0 – 1 | 0.5 | how far the move travels |
| `/room/brightness` | 0 – 1 | 0 | wireframe room visibility |
| `/room/depth` | 1 – 20 | 7 | how deep the room extends |
| `/room/fade` | 0 – 1 | 0.75 | distance fade of the room lines |
| `/room/converge` | 0 – 1 | 0.35 | perspective convergence of the grid |
| `/room/vanish_x` | -1 – 1 | 0 | vanishing point, sideways |
| `/room/vanish_y` | -1 – 1 | 0 | vanishing point, vertical |
| `/room/anchor` | 0 – 1 | 0.35 | where the cloud sits between front and back |
| `/room/embed` | 0 – 1 | 0 | how much the room's perspective bends the cloud |
| `/light/ambient` | 0 – 1 | 1 | how much light there is everywhere; 1 is the unlit picture |
| `/light/shape` | 0 – 1 | 1 | how much a surface's own orientation counts (needs normals) |
| `/light/torch` | 0 – 1 | 0 | lamp 1 rides the camera |
| `/light/haze` | 0 – 1 | 0 | a lit haze the lamps and the sun cut beams through; 0 is off |
| `/light/smoke` | 0 – 2 | 1 | how much the particles thicken the haze into smoke |
| `/light/scatter` | 0 – 0.95 | 0.6 | how much the haze scatters forwards, so a lamp seen through it glows |
| `/light/N/x` (N = 1–2) | -6 – 6 | 0 | lamp N position, X |
| `/light/N/y` (N = 1–2) | -6 – 6 | 0 | lamp N position, Y |
| `/light/N/z` (N = 1–2) | -6 – 6 | 0 | lamp N position, Z |
| `/light/N/radius` (N = 1–2) | 0.05 – 8 | 1.5 | lamp N reach |
| `/light/N/level` (N = 1–2) | 0 – 2 | 0 | lamp N brightness |
| `/light/N/hue` (N = 1–2) | 0 – 1 | 0 | lamp N colour |
| `/light/N/tint` (N = 1–2) | 0 – 1 | 0 | how much of lamp N's colour to use; 0 is white |
| `/sun/level` | 0 – 2 | 0 | directional key brightness (needs normals) |
| `/sun/azimuth` | -3.15 – 3.15 | 0.8 | which way the sun is, around |
| `/sun/elevation` | -1.57 – 1.57 | 0.6 | which way the sun is, up |
| `/sun/hue` | 0 – 1 | 0.12 | sun colour |
| `/sun/tint` | 0 – 1 | 0 | how much of the sun's colour to use; 0 is white |
| `/gravity/amount` | 0 – 1 | 0 | master depth of the gravity layer |
| `/gravity/N/x` (N = 0–3) | -3 – 3 | 0 | well N position, X |
| `/gravity/N/y` (N = 0–3) | -3 – 3 | 0 | well N position, Y |
| `/gravity/N/z` (N = 0–3) | -3 – 3 | 0 | well N position, Z |
| `/gravity/N/strength` (N = 0–3) | -2 – 2 | 0 | pull (positive) or push (negative) |
| `/gravity/N/radius` (N = 0–3) | 0.05 – 4 | 1 | well reach |
| `/gravity/fire` | 0 – 16 | 0 | fire gravity scene 1–16 on change; 0 = none |
| `/gravity/time` | 0 – 60 | 2 | gravity blend time, seconds |
| `/gravity/curve` | 0 – 4 | 1 | 0 linear · 1 smooth · 2 ease in · 3 ease out · 4 cut |
| `/gravity/auto` | 0 – 1 | 0 | gravity autopilot on/off |
| `/gravity/bars` | 0.25 – 16 | 4 | bars between gravity autopilot steps |
| `/bg/red` | 0 – 1 | 0.004 | background red |
| `/bg/green` | 0 – 1 | 0.004 | background green |
| `/bg/blue` | 0 – 1 | 0.008 | background blue |
| `/bg/alpha` | 0 – 1 | 1 | background opacity; 0 delivers the field on nothing |
| `/preset/recall` | 0 – 512 | 0 | recall preset N on change; 0 = none |
| `/scene/fire` | 0 – 16 | 0 | fire scene 1–16 on change; 0 = none |
| `/scene/time` | 0 – 60 | 2 | scene blend time, seconds |
| `/scene/curve` | 0 – 4 | 1 | 0 linear · 1 smooth · 2 ease in · 3 ease out · 4 cut |
| `/scene/auto` | 0 – 1 | 0 | scene autopilot on/off |
| `/scene/bars` | 0.25 – 16 | 4 | bars between scene autopilot steps |
| `/deck/select` | 0 – 24 | 0 | turn to page 1–24 on change; 0 = none |
| `/deck/next` | 0 – 1 | 0 | turn to the next page on a rise; stops at the last |
| `/deck/prev` | 0 – 1 | 0 | turn to the previous page on a rise; stops at the first |
| `/column/fire` | 0 – 16 | 0 | fire column 1–16 — the scene pad and the gravity pad of that number, together |
| `/record/active` | 0 – 1 | 0 | record the master to an image sequence; 1 starts, 0 stops |
| `/tempo/tap` | 0 – 1 | 0 | tap the beat: each rise is one tap, and three set the tempo |
| `/master/dim` | 0 – 1 | 1 | master fader |

The table is checked against the parameter registry by a test
(`the_readme_osc_reference_matches_the_registry`), so it cannot silently
go stale again.

Every parameter has a per-parameter smoothing time constant, so stepped
controller input becomes a glide on screen.

## Architecture

```
crates/
  vizz-params   lock-free parameter store: control threads write atomic
                targets; the render thread pulls a smoothed snapshot each
                frame. No locks anywhere on the render path.
  vizz-osc      UDP OSC listener thread → writes into the param store.
  vizz-health   frame-time percentiles, over-budget counts, RSS/CPU.
                Serializable snapshots = the benchmark artifact, and later
                the GUI HUD's data source.
  vizz-render   wgpu GPU context + scenes. First scene: a fully procedural
                particle field (all per-particle state derived in the
                vertex shader — per frame the CPU uploads 32 bytes and
                issues one draw call, regardless of count).
  vizz-io       FrameSender / FrameReceiver traits and the output backends:
                Syphon (runtime-loaded framework, objc2 bindings, publish
                ordered on wgpu's Metal queue) and NDI (runtime-loaded
                library, async readback ring, dedicated send thread).
                Spout will follow the same trait.
  vizz-mod      modulation: LFOs and a beat clock producing normalised
                per-parameter offsets applied on top of the base value.
  vizz-midi     MIDI input: wire-format parsing, bindings with 14-bit CC
                pairing, MIDI-learn, and JSON persistence. Hot-plugs
                devices; writes into the param store exactly like OSC.
  vizz-design   the design language: the studio's shared design system
                (vendored tokens.rs) as vizz's colour roles, ink ramp,
                surfaces, type/space/radius scales, motion timings,
                egui visuals and shared widgets (the armed button, the
                status dot) — see docs/design.md and the rendered
                specimen sheet.
  vizz-ui       egui control panel + a wgpu 30 paint backend for egui
                (the published egui-wgpu still targets wgpu 29, and two
                wgpu versions cannot share a device).
  vizz-app      the `vizz` binary: winit event loop (windowed) and the
                fixed-timestep headless runner.
```

Threading model: the render thread owns the GPU and never blocks — control
I/O (OSC now; MIDI, UI later) lives on its own threads and communicates
only through the atomic parameter store. Everything external (OSC packets,
and later MIDI devices and NDI sources) is treated as hot-pluggable and
fallible; failures degrade, log, and recover — they never stop the output.

## Platform notes

Primary targets: macOS (Apple Silicon, Metal) and Windows (NVIDIA,
DX12/Vulkan). Linux (Vulkan) builds and runs, including on Mesa's
software rasterizer (`llvmpipe`) for CI.

Planned output/input transports:

| Transport | Platform | Mechanism | Cost |
|-----------|----------|-----------|------|
| Syphon    | macOS    | IOSurface-backed Metal texture | zero-copy |
| Spout     | Windows  | DXGI shared handle | zero-copy |
| NDI       | all      | network (SpeedHQ) | CPU encode + async readback ring |

## CI

Every push runs `.github/workflows/ci.yml`:

- **Linux**: build, full test suite, and the NDI ABI check
  (`scripts/test-ndi-abi.sh`) — this runs vizz against a stub library
  implementing the NDI C ABI, verifying struct layout, FourCC, stride
  handling, and pixel delivery without needing the proprietary SDK.
- **macOS (Apple Silicon)**: build + tests, then fetches Syphon.framework
  and does a 120-frame headless run on real Metal, failing if the Syphon
  server doesn't start or a publish errors. The health report
  (`bench-macos.json`), last frame (`frame-macos.png`), and run log are
  uploaded as artifacts — a per-commit performance record on real
  Apple-silicon hardware. It also builds and uploads the `vizz.app`
  bundle on every push.

Releases are cut by `.github/workflows/release.yml`, either way round:

- **Push a `v*` tag** — builds the bundle and publishes the release.
- **Actions → Release → Run workflow**, entering a tag (e.g. `v0.1.1`)
  and optionally a branch/commit to tag. This creates the tag if it does
  not exist, then builds and attaches the bundle — one action, no
  ordering pitfalls. Dispatching an *existing* tag rebuilds and
  re-attaches the bundle, which repairs a release that is missing its
  download.

The download is named for its version — `vizz-0.14.0.app.zip` — so a
Downloads folder holding several of them can be told apart without
unzipping each one and reading Get Info. The bundle *inside* stays plain
`vizz.app`: that name is the application's identity in `/Applications`,
in the Dock and as the Syphon server. The job fails if the versioned
asset does not end up attached, so a release can never silently ship
without the app.

Because the filename now moves, the landing page's download button pins
a release rather than using GitHub's `/releases/latest/download/`
permalink, which can only resolve a constant name. Two checks keep that
pin honest: a test in `vizz-update` (so CI fails on the version-bump PR)
and `preflight-release.sh` (so it fails before a tag exists). The order
to cut a release is therefore:

1. One PR bumping `Cargo.toml`, the site's download link and its
   changelog entry; merge it on green CI.
2. `./scripts/preflight-release.sh vX.Y.Z` on `main`.
3. Dispatch the release workflow — promptly, since the site is already
   advertising the new file by then.

CI itself can also be re-run on demand via **Actions → CI → Run
workflow** (useful to regenerate the `vizz.app` artifact without an
empty commit).

## Roadmap

1. ~~Skeleton: render loop, param store, OSC, health monitoring, headless benchmark~~
2. Outputs: ~~Syphon send~~, ~~NDI send (async staging-buffer ring)~~ ← here; Spout send
3. Control depth: MIDI + MIDI-learn, beat clock / Ableton Link, audio FFT
   input, LFO/envelope modulation on any parameter
4. Content: point-cloud & 3D-model generators, effect chains, external
   NDI/Syphon/Spout inputs as scene sources, scene crossfading, ISF support
5. GUI: control surface + health HUD (egui), preset save/recall
6. e2e performance suite: scripted OSC playback against headless runs,
   report diffing across commits

## Licence

vizz is source available under the [Elastic License 2.0](LICENSE), with
LeTissier Creative Studios Ltd as the licensor. You can read, build and
modify it, but you may not offer it to others as a hosted service or
work around its licence key. Earlier releases were published under MIT
and stay under MIT. Third-party components keep their own licences; see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
