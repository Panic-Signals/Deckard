# DECKARD's own drum engines

Sixteen drum engines are DECKARD's own designs, not ports of Maschine's DSP:

- **Kick:** Rasper, Snappy, Bold, Maple, Push (`synth/kick/bd.rs`, their numbers in `bd_designs.rs`)
- **Snare:** Airy, Vintage, Chrome, Iron (`synth/snare/modal.rs`), Breaker (`synth/snare/breaker.rs`); also Sharp's body and wires, under its ported attack (`synth/snare/disco.rs`)
- **Tom:** Floor, High (`synth/tom/modal.rs`)
- **Perc:** Kettle (`synth/perc/kettle.rs`)
- **Cymbal:** Crash (`synth/cymbal/metal.rs`), Ride (`synth/cymbal/ride.rs`)
- **Hi-hat:** Hybrid (`synth/hihat/hybrid.rs`)

## Why

Maschine builds these engines from its modal-drum kit: about 270 KB of state per core, around
40 interacting classes, and hand-vectorised NEON. An earlier attempt translated their machine
code to Rust automatically. That was removed because it isn't a clean-room implementation. A
hand port was estimated at millions of tokens, so these engines are designed instead. The
other engines of each drum remain ports.

## How they work

All sixteen share `synth/modal_lite.rs`, a strike voice with four parts:

- **Body oscillator:** a sine whose pitch falls to its resting note, held and then decaying.
- **Modes:** up to 64 decaying modes (frequency, level, decay, pan), bent together by a pitch
  envelope. Skins start them in phase; metal starts them at scattered phases.
- **Click:** a short burst of filtered noise at the strike.
- **Noise layer:** white, pink or one of the modal noises (`synth/noise.rs`, DECKARD's own
  stand-ins for Maschine's recordings), band-passed, under its own envelope.

Each engine maps Maschine's real parameters (Tune, Decay, Impact, Punch, Skin Tune, Spectra,
Tension, Damp, Density, Bell, …) onto a strike. The note and the velocity scaling work as
measured in Maschine.

## Tuning against Maschine

Each engine was rendered in Maschine (`maschine-ref`) and in DECKARD (`synth-null`) at its
defaults: note 60, velocity 100. They were compared on loudness, time to −60 dB, pitch over
time, brightness and the strongest partials, with extra Maschine renders at parameter extremes
to set the ranges. Some behaviour found this way:

- The modal Kicks treat Tune and the note as one control: Tune 0 plays as note 48 and 1 as
  note 72, rising ×1.69 per 12 steps.
- The modal Snares treat Tune and the note as one control (Vintage 9 semitones each way, the others an octave), though a mode can follow it only partly: Chrome's and Iron's main modes hardly move. Spectra rings resonators at its own pitches.
- Kettle moves about an octave per 20 semitones of note.

| engine | RMS (Maschine / DECKARD) | −60 dB (ms) | late pitch (Hz) | early brightness (Hz) |
| kick-rasper | -29.1 / -29.3 dB | 445 / 415 | 79 / 79 | 172 / 164 |
| kick-snappy | -29.2 / -29.4 dB | 480 / 470 | 65 / 64 | 139 / 162 |
| kick-bold | -30.6 / -31.4 dB | 385 / 385 | 67 / 67 | 181 / 102 |
| kick-maple | -26.7 / -27.3 dB | 380 / 335 | 45 / 45 | 111 / 112 |
| kick-push | -26.1 / -24.9 dB | 470 / 485 | 53 / 53 | 144 / 125 |
| tom-floor | -33.1 / -32.7 dB | 865 / 805 | 67 / 70 | 111 / 103 |
| tom-high | -29.1 / -30.6 dB | 635 / 650 | 124 / 122 | 225 / 198 |
| perc-kettle | -29.6 / -30.2 dB | 1630 / 1440 | 160 / 161 | 137 / 161 |
| cymbal-crash | -33.4 / -34.7 dB | 1200 / 1255 | 6434 / 4625 | 4738 / 6021 |
| cymbal-ride | -41.5 / -41.3 dB | 3420 / 3245 | 1863 / 2405 | 3048 / 2247 |
| hihat-hybrid | -43.4 / -43.4 dB | 905 / 870 | 2542 / 6466 | 9427 / 7716 |

The figures are at the defaults, so other settings may differ more. The Hi-hat's Hybrid and the Cymbal's Ride were retuned
on 2026-10-27 against further renders (each knob's extremes, velocities 30 and 127, notes
48 and 72), scored by the difference of half-octave spectra in four or five time windows:
Hybrid 411 → 127, Ride 372 → 200 (summed over 21 and 20 renders). Both had stopped at the
upper bands (Hybrid 3–14 kHz, Ride 1.5–10 kHz) where Maschine's spread from a few hundred
Hz to 20 kHz; the Hybrid's strike is now a broad bright burst, and the Ride's wash swells
in (`modal_lite::Patch::swell`) instead of starting on a click. The table's figures predate
that. "Late pitch" is the
strongest frequency 0.2–0.5 s in, which picks different partials of the metal engines. They
sound close, not identical: there is no sample-level null with Maschine.

The Snare's Breaker was rebuilt on 2026-11-02, because it sounded like a tuned drum rather than
a snare: above 1.2 kHz it was 20 to 45 dB short after the first 5 ms. It now has its own
`patch` in `synth/snare/breaker.rs`. Its low modes follow Tune and the note, which are one
control. Fixed resonances at 1.3 to 4.3 kHz make the crack, and wires run under the whole
strike even with Spectra at 0. Spectra is noise ringing resonators at their own pitches, a few
milliseconds after the strike. Each part follows velocity on its own curve, so a soft strike is
mostly wires. Scored by octave-band spectra in six time windows over 20 renders (each knob's extremes,
velocities 30 and 127, notes 48 and 72), the mean difference went from 13.5 dB to about 3 dB.
It isn't a port, so it doesn't null against Maschine.

The other modal Snares were rebuilt the same way on 2026-11-02, for the same reason. Airy,
Vintage, Chrome and Iron now share one `Design` (`synth/snare/modal.rs`), with their measured
data in `synth/snare/designs.rs`: decaying modes recovered from Maschine's renders, sorted into
those that follow the tuning (and how far) and those that stay put, Spectra's resonators, and
each part's response to velocity, Impact, Decay and Tune fitted to the renders. Sharp keeps its
ported attack and gains a measured body and wires in place of the silent stubs under it, found
in what's left of Maschine's renders once the attack is taken away.

Mean difference by the same score over each engine's renders (17 to 20, each knob's extremes,
velocities 30 and 127, notes 48 and 72):

| engine | before (dB) | now (dB) |
|---|---|---|
| Sharp | 11.6 | 2.1 |
| Airy | 13.6 | 3.0 |
| Vintage | 8.5 | 2.8 |
| Chrome | 11.6 | 3.3 |
| Iron | 13.5 | 2.9 |

Velocity 30 is the weakest setting or close to it on all of them. None of them null against Maschine.

The modal Kicks were rebuilt on 2026-12-09. They were tuned at the defaults only, and above
250 Hz they went silent after the first 5 ms, where Maschine's keep a band of noise under the
whole first 100 ms, 30 to 40 dB under the body, which is most of their knock. They now share
one `Design` (`synth/kick/bd.rs`): a body that rises in over a few milliseconds, two shell
modes, a click, and that noise. Measured along the way:

- Rasper, Snappy and Push move an octave per 12 steps of Tune or note; Bold and Maple about
  three quarters of one.
- A soft strike loses the click and the noise faster than the body.
- Snappy's Punch Amount, Decay and Mode act on the noise (Amount 0 takes 10 to 20 dB off it),
  and Snap moves the strike's transient from the first 5 ms to the next 15.
- Maple's Skin Tune moves its two skin modes, and its room is a pink tail that Size stretches.
- Rasper's Crispness Mode, Decay and Amount change nothing in Maschine's render (by 1e-5 at
  most), so they change nothing here.

Each engine's numbers were fitted to its renders (each knob's extremes, velocities 30 and 127,
notes 48 and 72) by an optimiser over a model of `modal_lite`'s voice, scored by octave bands in
six time windows, third-octave bands below 400 Hz (to hold the pitch) and the level. The fit
also weighs the strike: octave bands over 0–3, 3–8 and 8–20 ms, and the energy above 1 kHz
against below 300 Hz at the strike and in the knock after it. Each setting is scored over three
noise patterns, since a click this short swings by up to 5 dB with its noise; the model draws
the click's and the shell's noise apart, as `modal_lite` does. Bold, Maple and Push hold the
pitch shape read off Maschine's renders (a hold of 8 to 30 ms before the fall). Maple and Push
were also fitted to the loudness curve (5 ms peaks over the first 160 ms): Push's body rises in
1 ms, so its 89 Hz mode no longer cancels the body's first 10 ms, and Maple's body has a front
boost (×1.5, falling over 8 ms) for Maschine's harder first swings. That costs Maple about 1 dB
on the octave-band score, which misses the thump. Mean difference
by the octave-band score over each engine's renders, DECKARD's own renders:

| engine | before (dB) | now (dB) |
|---|---|---|
| Rasper | 11.6 | 3.7 |
| Snappy | 12.5 | 4.5 |
| Bold | 18.0 | 4.0 |
| Maple | 12.4 | 5.3 |
| Push | 13.9 | 4.4 |

The level is within 0.2 dB of Maschine's in half the renders and 2.8 dB in the worst (Push at
Punch 0). Notes far from 60 are the weakest renders. None of them null
against Maschine. The table of figures at the defaults above predates this.

The Cymbal's Ride was rebuilt on 2026-12-20 (`synth/cymbal/ride.rs`). The `modal_lite` version
missed the stick strike by 22–24 dB in the first 3 ms (its 12 ms `swell` swallowed the strike
and `Impact` barely moved it), mapped `Tail` to attack swell instead of diffuse sustain, choked
the ringing wash on every repeated strike in a groove, had static sine-only tails with no
diffusion, and boomed 26–32 dB at 250 Hz at high Tune / low Edge. The dedicated Ride engine
combines four clean-room layers: a crisp wooden stick impact (`Impact`), a continuously excited
72-mode bronze plate + 1.7–9.2 kHz bell bank (phase-coherent additive retriggering, monotonic
0..1-clamped `Tune` + note), a bronze strike-bloom / metallic wash / wide stereo `Character`
splash, and an 8-line Walsh-Hadamard FDN diffuse tail controlled by `Tail`, `Width`, and
`Character`. Over 21 renders (defaults, knob extremes, velocities 30–127, 8th-note groove, and
factory Ride presets) against Maschine 3, the mean octave-band spectral difference is 2.9 dB
and the 8th-note groove envelope difference is 1.0 dB. It isn't a port, so it doesn't null
against Maschine.
