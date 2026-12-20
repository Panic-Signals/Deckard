# DECKARD on the Maschine+

From system update 2.4.0, a Maschine+ can start from a USB drive. DECKARD publishes a drive
image that does exactly that: switch the Maschine+ on with the drive plugged in and it starts
DECKARD on its own pads, knobs, screens and audio, with no computer. Take the drive out and
the Maschine+ starts Maschine as before: nothing on the device itself is changed.

> **Early days.** The image is new and has only been tried on one unit. Expect rough edges, and
> keep your projects backed up.

## What you need

- A **Maschine+ with system update 2.4.0** or later.
- A **USB drive of at least 16 GB**. Writing the image erases everything on it.
- An **SD card** in the Maschine+, as for Maschine: DECKARD keeps your projects there.
- A computer to write the drive: Windows, macOS or Linux.

## 1. Unlock the advanced features

The Maschine+ starts from a USB drive only once its advanced features are unlocked. Native
Instruments' instructions (Maschine Plus Lab, *Get Started*):

1. Press **SETTINGS** and open the **SYSTEM** tab.
2. Press button 2, **ADVANCED**.
3. Read the warning and press **UNLOCK**.

The warning is Native Instruments', and it applies here too: *"Modifications you make to the
system are not supported by inMusic, may cause hardware, software or security issues and may
void warranty."* Unlocking is permanent: the device keeps a record that it was unlocked.

## 2. Write the drive

Download `deckard-<version>-maschine-plus.wic.bz2` (and the `.wic.bmap` beside it) from the
[latest release](https://github.com/Panic-Signals/Deckard/releases/latest).

- **[balenaEtcher](https://etcher.balena.io/)** (Windows, macOS, Linux): choose the
  `.wic.bz2`, the USB drive, and **Flash**.
- **Linux:** `sudo bmaptool copy deckard-<version>-maschine-plus.wic.bz2 /dev/sdX`. It writes
  only the parts of the image in use, so it's the fastest.
- **macOS, from a DECKARD checkout:**
  `sudo scripts/maschine-plus/write-stick-macos.sh deckard-<version>-maschine-plus.wic.bz2 diskN`
  (`diskutil list` shows which `diskN` is the drive; the script refuses internal disks and
  asks before it writes).

Check twice that you chose the USB drive: whatever you pick is erased.

## 3. Start it

Switch the Maschine+ off, plug the drive into its USB port, and switch it on. The first start
takes a little longer: the drive's storage grows to fill the drive. Then DECKARD comes up on
the screens.

To go back to Maschine, switch off, take the drive out, and switch on.

## Where things are

- **Projects:** the SD card's `Native Instruments/Maschine 3` folder, where Maschine+ keeps
  its own, so DECKARD and Maschine see the same projects.
- **Sounds and libraries:** the expansions on the SD card and the factory content inside the
  Maschine+ (Maschine 2 Factory Library, Kontakt Factory Selection, Monark, Reaktor). DECKARD
  reads the internal content but never writes to it.
- **Plug-ins:** the instruments and effects Native Instruments installed on the Maschine+
  (Massive, FM8, Kontakt, Reaktor, Phasis, Raum), and your own Linux VST3 plug-ins in the SD
  card's `Native Instruments/VST` folder. Native Instruments' need [activating for the drive](#activating-native-instruments-plug-ins)
  once.
- **Settings:** on the drive. Writing a new version to the drive resets them.
- **Audio:** the Maschine+'s own outputs. Plug in a class-compliant USB audio interface,
  at any time, and DECKARD switches to it; pull it out and it goes back to the Maschine+'s
  own (or to the one chosen in Settings ▸ Audio).

## Saving and opening projects

Press **FILE**. **SAVE** saves the project. A new project gets a name first, as **SAVE AS**
on the Save page and **SAVE COPY** do. On the naming page:

- turn the jog wheel to pick a character and press it to type it; push it up or down for
  capitals, small letters, digits or symbols
- **SPACE** (button 5), **BACKSPACE** (6; with SHIFT it clears the name), **CANCEL** (7),
  **SAVE** (8)

Projects go in `Native Instruments/Maschine 3/Projects` on the SD card. If one already has
the name, the page asks before it replaces it.

**FILE ▸ SAVE** with CONTENT TYPE on Group or Sound saves it under its own name in Maschine's
`Groups` or `Sounds` folder on the SD card. **FILE ▸ EXPORT AUDIO** writes the song, or each scene
in the Ideas view, to its `Exports` folder. The display says when it's done, or why a save or an
export failed.

**FILE ▸ PROJECTS** opens the browser on your projects: the ones you saved and the ones
copied to the card's Maschine 3 or Maschine 2 `Projects` folder, also while DECKARD runs.
Turn to one and press the jog wheel to open it. The File page lists the ones you opened lately on the right: turn to one and
press **LOAD**.

**FILE ▸ FOLDERS** walks the SD card, for a project copied anywhere on it. The right
display lists the folder's folders, then its projects. Turn the jog wheel to one and
press it (or **OPEN**): a folder opens, a project loads. **UP** (or LEFT) goes back a
folder, **FILE** back to the File page.

## Wi-Fi

On the Maschine+, press SETTINGS, then jog wheel ▼ for the WI-FI tab (the second row of
tabs). DECKARD lists the networks around on the right display: turn
the jog wheel to choose one and press it (or CONNECT). A network with a password that the
Maschine+ hasn't joined before asks for it first, typed as a project's name is: turn the
jog wheel for the character, press it to type it, ▲ ▼ for the rows (the last row holds the
symbols), then CONNECT. The Maschine+ keeps the network and joins it at every start.
It keeps the password of every network it joined, so you can go from one to another and back
without typing them again. One that turns out wrong isn't kept, and CONNECT asks for it again (also
when a network's password has changed). SEARCH looks again. With the network it's on chosen, CONNECT is
DISCONNECT: it then joins none until you choose one, or until the next start.

A network can have several access points under one name (a router's 2.4 and 5 GHz radios,
a mesh). The Maschine+ keeps to the one it joined, so its address doesn't change while it
runs; if that one goes away it joins another, and at every start it joins the best one
again. Your router can still give it a new address at a new start: to keep one address,
reserve one for the Maschine+ in the router's settings.

### Hotspot

With no Wi-Fi around, or no router, the Maschine+ can make its own network: press HOTSPOT
(display button 4) on the WI-FI tab. The left display shows the network's name, `DECKARD
Plus`, and the password to join it with from a computer, a phone or a tablet; the
Maschine+ is at `10.42.0.1` on it. The password stays the same from then on. Press HOTSPOT
again to turn it off, or join another network; after a restart the Maschine+ joins the
network it was on before. If it's on a network, it asks first whether to disconnect from it:
START (display button 8) or CANCEL.

The Maschine+'s own Wi-Fi does one at a time: while it's a hotspot, it isn't on your
network.

### From the SD card

You can also write the network on the SD card, in a text file `DECKARD/wifi.txt` (make the `DECKARD`
folder at the top of the card):

```
network = My Wi-Fi
password = the password
```

Leave out the `password` line for an open network, and add `hidden = yes` for one that
hides its name. Put the card in the Maschine+ and switch it on, or put the card in while
DECKARD runs. The Maschine+ keeps the network and joins it at every start from then on.

DECKARD deletes `wifi.txt` once it has read it, so the password doesn't stay on the card,
and writes `DECKARD/wifi-result.txt`: whether it connected, and the Maschine+'s address on
your network. To change networks, write a new `wifi.txt`: it replaces the old one.

## Naming inputs and outputs

SETTINGS ▸ AUDIO, then RIGHT to the routing pages. Touch (or turn) the knob of an input,
say IN 1L, then press NAME IN 1L (display button 8) and type a name, such as *Moog*: the
knob shows it, and it's the name wherever the input is offered, as a name given in
Preferences ▸ Audio ▸ Routing is. Save an empty name to go back to IN 1L. Outputs are
named the same way on their routing pages.

## CV outputs

An output that drives a modular or other control-voltage input is marked CV, as
Preferences ▸ Audio ▸ Routing's *CV only* does: on an output routing page, touch the
output's knob and press CV OUT 1L (display button 7). It's lit while the output is CV,
and audio isn't offered it. The project's master or cue output can't be CV.

## The controller's theme

The colours of the displays, pads and groups: SETTINGS ▸ HARDWARE, knob 8 (THEME), a theme
a step.

## Files from a browser

SETTINGS ▸ WI-FI, then FILES (display button 3). The first time, it asks for a password: keep
the one it made up, or type your own (8 characters at least), then TURN ON. The left display
shows an address (`http://` and the Maschine+'s address) and the password. Open the address in a browser on any computer, phone or
tablet on the same network, or joined to the Maschine+'s [hotspot](#hotspot). It shows
the SD card's folders: click a file to download it, use *Upload files* to put files in
the folder you're in, and *New folder* to make one. Nothing can be deleted from there.

FILES again turns it off. It stays on or off across restarts, and the password stays the same
until you change it: press PASSWORDS (display button 1), then CHANGE FILES (display button 3). A new password
asks every browser again. The pages aren't encrypted (`http`, not `https`): on a network with
people you don't trust, turn FILES off.

## The virtual Jam on a tablet or phone

Play and edit on a Maschine Jam drawn on a tablet or phone, beside the Maschine+'s own pads.
The tablet has to be on the same network, or joined to the Maschine+'s [hotspot](#hotspot).

1. SETTINGS, then jog wheel ▼ and ▶ for the VIRTUAL JAM tab.
2. Press START (display button 8): the right display shows a QR code.
3. Scan it with the tablet's camera and open the page. It's the same Jam as the one
   DECKARD on a computer shares with *View ▸ Tablet View…*.

Without a camera, open the address on the left display in a browser and type the code under
it. Several tablets can join; the left display says how many are on it. STOP ends it for
all of them, and so does switching the Maschine+ off: the next START makes a new code to scan.

## Syncing with DECKARD on your computer

DECKARD on your computer copies what you choose to the Maschine+, and brings back the
projects you made or changed on it. Everything goes to the same folder on the card as on
your computer, so the Maschine+'s browser shows what your computer's does: the same
libraries, sounds, groups and presets, in the same order, with the same pictures. Open
the sync with the two arrows in DECKARD's header (the last icon before the transport; a
narrow window has no room for them), or with **File ▸ Sync with Maschine+…**. It goes a step at a time; *Next* and *Back* go through
them, and a click on a step along the top goes straight to it. Your choices are kept: the
next time, it opens at *Review*.

1. **Connect.** Maschine+ units on the same network are listed by themselves. The first
   time, click *Pair*: the Maschine+ shows a six-digit code on its display for two minutes.
   Type it in and click *Pair*. (After five wrong codes there's a new one in 15 minutes.) Once paired, your computer connects by itself, even with
   FILES off; SETTINGS ▸ WI-FI shows PAIRED, and PASSWORDS, then UNPAIR (display button 4), forgets every computer. If
   yours isn't listed (some routers keep computers and the Maschine+ on separate networks),
   open *Other ways to connect*: type its address (the one SETTINGS ▸ WI-FI shows), or put
   its SD card in your computer's card reader.
2. **Projects.** Your projects, and the groups, sounds, presets and other files in your user
   folders (Maschine 3, Maschine 2 and NI's User Content). Each project says how many
   samples go with it, wherever they are on the computer, and which it can't find (point at
   it for their names).
3. **Samples.** The samples, recordings and exports in your user folders, and your own
   sample folders, anywhere on the computer (*Add a folder…*).
4. **Libraries.** The Native Instruments libraries on your computer, by what plays them on
   the Maschine+: Maschine expansions, Kontakt and Reaktor instruments, Massive presets, and
   plain samples. Those it has already say so. Libraries only for plug-ins the Maschine+
   can't run (Massive X, for one) are left out, and named at the end. Where a project you
   chose uses a library you didn't, *Select* adds it; without it the project still goes and
   plays without those samples.
5. **Plug-ins.** Linux builds of VST3 plug-ins (a `.vst3` holding `Contents/x86_64-linux`),
   from the folder you keep them in and your usual plug-in folders.
6. **Review.** What you chose, which projects come back, and what this sync copies: only
   files that are missing or different, how large they are and about how long they take. More
   than there's room for, and it says so instead of starting. *Start sync* goes.

While it syncs you can hide the window and go on working; the header's button shows how far
it is. Projects come back first, then everything chosen is sent. *Cancel sync* keeps what was
copied, and the next sync goes on from there. Nothing is ever deleted. At the end it says
what was copied, and lists anything that wasn't.

**USB stick or SD card:** libraries, samples from outside your user folders, pictures and
plug-ins go to DECKARD's USB stick, in the space its system doesn't use; choose *SD card* at the Review
to send new ones there (it reads about twice as fast as the stick, whose port is USB 2).
What one of them has already stays and grows there. Both are one list in the browser.
Projects and your user folders go to the SD card, as **writing a new DECKARD image erases
the stick**: libraries can be synced again. The window shows the free space on each.

Where things go, and what comes back (the same folders on either):

- **Projects** go to `Native Instruments/Maschine 3/Projects`, or `Maschine 2/Projects` for
  your Maschine 2 ones, and come back to the same folder (a second project of the same
  name gets " (2)"). Changed only on one side, a project replaces the other side's copy.
  Changed on both, neither is overwritten: the Maschine+'s comes back beside yours as
  "<name> (Maschine+)", and yours goes beside it as "<name> (Desktop)". The project open on
  the Maschine+ is never replaced: yours goes beside it as "(Desktop)". One that changed on the
  Maschine+ while it's open on your computer waits: save and close it, then sync again.
- **Your user folders** go to `Native Instruments/Maschine 3`, `Maschine 2` and
  `User Content`. Groups and sounds take the samples they use with them, as projects do.
- **Samples a project names by their full path**, and **your own sample folders**, go to
  `DECKARD/From Desktop`, where the Maschine+ looks for them and its browser lists them
  under USER. Samples recorded on the Maschine+ come back with
  their project into `From Maschine+` in your Maschine 3 user folder, where DECKARD looks
  for them. Neither project file is changed.
- **Libraries** the Maschine+ has (built in, or downloaded on it with Maschine) aren't sent
  again. Others go to `Native Instruments/<library>`, and the Maschine+ adds them to its
  browser with their artwork and previews. **Pictures** (NI Resources) go to
  `Native Instruments/NI Resources/image`. **Linux plug-ins** (a `.vst3` holding `Contents/x86_64-linux`), from the *Linux
  plug-ins folder* you choose and your usual plug-in folders, go to `Native Instruments/VST`.

## Activating Native Instruments' plug-ins

The activations on the Maschine+ belong to its own system. Started from the drive, its
plug-ins run as demos: Raum and Phasis go silent after 30 minutes, with all that plays
through them, until DECKARD starts again. Activate them for the drive with your Native
Instruments account:

1. Connect the Maschine+ to the internet (SETTINGS ▸ WI-FI).
2. SETTINGS, then jog wheel ▼ and ▶ ▶ for the NI ACCOUNT tab, and SIGN IN (display button 8).
3. Scan the QR code with your phone, or open the address shown and type the code. Sign in
   with the account you set the Maschine+ up with, and approve the code.
4. When the display says they're activated, press RESTART (display button 8). Only DECKARD
   starts again, not the Maschine+, and your project comes back with its unsaved changes.
   Plug-ins loaded before that are still demos.

The right display lists each product. "Another account's" means the account you signed in
with doesn't own it: press SIGN OUT, then SIGN IN with the other one. A browser may already
be signed in to the wrong one; a private window lets you choose.

This is Native Instruments' own licensing service, which every Maschine+ has. DECKARD runs
it from the Maschine+'s own system while the tab needs it, and asks it to sign in and
activate. Native Instruments decides what you own, and DECKARD never sees your password.
The licences and the sign-in are kept on the drive: writing a new version to the drive
removes them, and you sign in again. SIGN OUT forgets the sign-in and keeps the licences.
The Maschine+'s own activations don't change. Libraries you sync from your computer aren't
activated yet.

This works on the Maschine+ only. DECKARD can't activate these Linux plug-ins on a Linux
computer; there, use the [Windows versions through Wine](windows-plugins-troubleshooting.md).

## Logging in over SSH

On the Maschine+: SETTINGS ▸ WI-FI, then SSH (display button 2). DECKARD makes up a
password for root and shows it on the keyboard: keep it, or change it (8 characters at
least), then TURN ON. The left display shows how to log in (`ssh root@` and the
Maschine+'s address) and the password. SSH stays on until you press SSH again to turn it off.
The password is kept, so the next time SSH turns on with the same one; to change it, press
PASSWORDS (display button 1), then CHANGE SSH (display button 2). Holding SHIFT does as PASSWORDS
does.

Both can be switched, and their passwords changed, from DECKARD on your computer too: in the
[sync](#syncing-with-deckard-on-your-computer)'s *Connect* step, under *Settings on the
Maschine+*, once it's connected over Wi-Fi.

This password and the one for [the files](#files-from-a-browser) are kept on the USB stick, in
files only DECKARD and root can read. They aren't encrypted: someone with the stick in hand
could read them. Writing a new DECKARD image erases them.

### With a key, from the SD card

The drive has no passwords and SSH is off. To switch it on, put your SSH public key on the SD
card as `DECKARD/authorized_keys` (one key per line, as in `~/.ssh/authorized_keys`). With the
card in, the drive allows SSH for those keys only (and the password, if you turned SSH on in
SETTINGS):

```sh
ssh root@deckard-plus.local
```

The Maschine+ needs a network for that ([Wi-Fi](#wi-fi), or Ethernet through a USB adapter).
Remove the file from the card and those keys log in no more from the next start; SSH is off then too,
unless it's on in SETTINGS.

## What's on the drive

The image is Native Instruments' Maschine+ developer image (Maschine Plus Lab) with DECKARD
added. Native Instruments' demo and text console are switched off, and so are network logins
and services. The drive's `/usr/share/doc/deckard/NOTICE` names the base system, and its
packages' licences are in `/usr/share/common-licenses/`.

DECKARD isn't affiliated with or endorsed by Native Instruments or inMusic. Maschine is a
trademark of inMusic NI GmbH.

For building the image yourself, see
[DEVELOPMENT.md, "Maschine+ image"](../DEVELOPMENT.md#maschine-image).
