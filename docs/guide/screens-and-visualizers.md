# Screens and visualizers

DJINN has three full-screen pages for a TV, projector, tablet or spare
monitor: the **TV page**, the **lyrics page** and the **visualizer**. None of
them needs a sign-in, so any browser on your network can show them.

## The TV page

What's playing (big cover, title and artist, and who asked for it), the
request queue, what the auto mix plays next, and the QR code for joining
("Scan the code to start the music").

![The TV page](images/tv-page.webp)

- On by default; turn it off under **Admin > Party and Queue > TV page**.
- Open `/tv` on the screen's browser, for example
  `http://djinn.local:8066/tv`, or use the tray icon's **Open TV page** on this
  computer, or the **TV display** button on the Playing tab.
- On a Chromecast or Google TV, use **Show on TV** in
  [casting](casting-and-tv.md).
- **Full Screen** hides the browser around it. The buttons on the TV page,
  the lyrics page and the visualizer sit in the bottom right corner, and fade
  away while the mouse rests.
- The page is silent unless you turn on **Admin > Party and Queue > Sound on
  the TV page**; then **Play Sound Here** on the page plays the party through
  the TV's browser. Anyone who can open the page can listen. Casting has its
  own sound and doesn't need this.
- With [artist slideshows](your-library.md#artist-photos-and-bios) on, the
  background shows pictures of the artist playing, with credits.
- In a house with rooms, `/tv?room=2` shows room 2, and its QR code puts
  phones in that room. **Admin > Rooms > Display Settings > Open This Room's
  Pages** has each room's links.

## The lyrics page

Full-screen lyrics at `/lyrics` (or **Lyrics display** on the Playing tab), lit
line by line as they're sung, for a karaoke-ish screen at the party. On by default; turn it off under **Admin >
Library > Online Info > Lyrics > Lyrics page**. Songs without timed lyrics
show "No timed lyrics for this song." If the words run ahead of or behind the
music on a particular screen, **Earlier** and **Later** shift them for that
screen. See [Lyrics](lyrics.md).

![The lyrics page](images/lyrics-page.webp)

## The visualizer

**Visualizer** on the Playing tab opens a visualizer drawn from the room's own
speakers, in step with what you hear, with the song and what's coming up.
It switches to the TV page when there's nothing to draw. It uses the same
styles as the screens on nodes, below.

**Show Lyrics** (move the mouse to see the buttons) puts the song's timed
lyrics in a box on the left, over the visual; a song with no timed lyrics
shows no box. The screen remembers the choice. To set it up once, for a
screen plugged in here, open the visualizer's address with `?lyrics=side`
on the end, for example `http://<server>:8066/visualizer?lyrics=side`.


### Styles

**Admin > Visualizers** sets the styles for every screen in the house:

- **Bars:** a bar for each part of the sound, bass on the left.
- **Ring:** the bars around a circle that kicks on each beat.
- **Mirror:** bars growing up and down from the middle.
- **Wave:** the sound wave itself, across the screen.
- **Spectrogram:** the song drawn as it plays: time across, pitch up,
  loudness as color.
- **Scope:** left against right: a line for mono, a cloud for wide stereo.
- **Mountain:** the spectrum as a lit range of hills with its reflection.
- **VU meters:** two needle meters, left and right, like an old amplifier.
- **Circle:** the wave wrapped around a ring that swells with the bass.
- **Particles:** sparks thrown out from the middle, a burst on every beat.
- **Terrain:** a checkerboard of glowing pillars, bass in the middle, treble
  at the edges.
- **Flyover:** the same pillars seen from a helicopter circling slowly.
- **Rain:** rain pouring where the music is busiest (bass on the left,
  treble on the right), heavier drops as it gets louder, leaning one way,
  with a gust on each bar that turns the fall for a moment before it settles
  back, and lightning on the hardest beats. Its **Lightning** setting is
  **Off**, **Now and then**, **On the hardest beats** or **Often**.
- **Snow:** snowflakes falling where the music is busiest, bigger as it gets
  louder, drifting one way with the same kind of gusts, each flake wandering
  a little on its own, twinkling with the high notes, and a drift along the
  bottom that builds while the music is loud and melts when it goes quiet.
  Rain and Snow both have **Wind gusts** (**Off** for a steady lean, or a
  gust every 1, 2, 4 or 8 bars) and **Gust strength** (how far a gust turns
  the fall).
- **Warp, Tunnel, Plasma, Kaleidoscope, Nebula, Stars:** drawn on the
  graphics chip. A box that can't keep up skips them and moves on to the
  next.

![Admin > Visualizers](images/admin-visualizers.webp)

Tick the ones you want **In the rotation**; they take turns in the numbered
order. **Take
turns** chooses when the screen moves to the next: **With each song**,
**Every few seconds**, or **Never (only the first)**. **In a random order**
takes them in any order instead, starting anywhere. Open a style for its
settings and a preview with a made-up song: its **Colors** (the app's,
your own, a rainbow, or an RGB rotation), how strongly it reacts, and for bar
styles the number of bars, line thickness and rounded bars. **Back to the
defaults** undoes your changes. **Earlier** and **Later** move a style up or
down in the rotation.

### MilkDrop presets

MilkDrop is the visualizer from the old Winamp days, and thousands of its
presets (`.milk` files) are shared online. DJINN draws them on node screens
and on the **Visualizer** page.

- **MilkDrop versions of DJINN's styles:** Bars, Ring, Mirror, Wave, Scope,
  Circle, Particles, Warp, Tunnel, Plasma, Kaleidoscope, Nebula and Stars
  redrawn as presets, with trails and glow. They come with DJINN.
- **The MilkDrop library:** presets you add are in Admin > Visualizers >
  MilkDrop Library, a tab of its own. **Add presets...** takes `.milk` files,
  pictures, or a zip of a whole pack. You can also copy `.milk` files into the
  `milkdrop` folder beside DJINN's database.
- **Textures:** some presets draw with pictures of their own (textures), which
  packs ship as pictures beside the presets or as a texture pack of their own.
  Pictures in a zip, or added on their own, are kept as textures (scaled down
  to at most 1024 pixels across), and the library says how many there are,
  with **Remove all textures**. A preset's details list the textures it draws
  with and any there are none of; those draw MilkDrop's clouds instead until
  the pictures are added.
- **Groups:** a pack becomes a group named after its zip, and its folders
  become groups inside it, up to three deep (copied by hand, folders inside
  the `milkdrop` folder are groups too). The groups are a tree on the left:
  click one to list its presets in the middle, and the arrow beside it to open
  the groups inside it. Presets added while a group is open go into it.
  **Rename group...** renames it (a name already used joins the two, and a
  `/` puts it inside another group), and **Remove group** takes it and every
  preset in it off this DJINN. Type a group's name under the search box to
  move all the presets listed into it.
- **Previewing and installing:** click a preset in the list and it plays on
  the right, with **Install**, how strongly it reacts, a move to another group
  and **Remove this preset**. Installing puts the preset on the Visualizers
  tab, under **Installed MilkDrop presets**, ready to tick into the rotation;
  installed presets carry an **Installed** mark in the list, and installing
  one again just says it's already installed and ready to use. With the list
  selected, the up and down arrow keys step through it with the preview
  following, and Enter installs the preset. **Find a preset** narrows the list
  by name and group, and **Install these** installs every preset listed, so a
  whole group goes in with one click.
- **Installed presets:** on the Visualizers tab, each installed preset has a
  tile like DJINN's own styles: tick **In the rotation**, or open it for its
  settings and **Remove from installed**, which takes it out of the rotation
  and leaves it in the library to install again. Removing a preset from the
  library uninstalls it too.
- **On nodes:** each node keeps a copy of every installed preset and the
  textures they draw with, fetched from the main DJINN in the background, so
  its screen draws them even while the main DJINN is away. A preset taken off
  the installed list is deleted from the nodes too.
- **Thumbnails:** the first time a preset's row is on screen, the browser
  draws its thumbnail (the rows in view first) and DJINN keeps it, so a big
  pack is only drawn once. A shimmer shows one being drawn, and a preset that
  can't be drawn says **No preview** and isn't tried again. A preset replaced
  by a new file is drawn again.
- **The fade:** the slider under the MilkDrop heading sets how long one preset
  takes to fade into the next, from a quick cut to ten seconds.

Presets are small programs, so they run sealed off from the rest of DJINN:
they can't sign in, reach the network or see anything but the sound. Most
draw as they did in MilkDrop; a few use tricks DJINN can't translate yet and
draw a plainer picture. A screen that can't draw one at all skips it. Like
the other styles drawn on the graphics chip, they need a box with a decent
graphics chip; if one can't keep up, give that node visualizers of its own
without them.

## Screens on nodes

A [node](nodes.md) with a screen plugged in (for example a box installed with
**Install DJINN with a screen**) shows the room's pages on it by itself. What
it shows:

- **What the room says:** the room's choice, under **Admin > Rooms > Display
  Settings**. This is the default.
- **Lyrics, visualizer or TV page, in an order:** the screen shows the first
  of these that can show now, and switches as songs change. For example
  lyrics while the song has timed lyrics, else the visualizer, else the TV
  page. The TV page always works. **Visualizer with lyrics** is the
  visualizer with the song's timed lyrics in a box on the left, shown on its
  own with nobody needed to click anything; a song without timed lyrics gets
  the visualizer alone.
- **This node's status**, or **Nothing (blank screen)**.

Set it for each node in its settings (**Speaker and Screen**), on the node's
own page, or from the node's tray icon (**Screen shows**). A screen already on
changes within a few seconds.

A node draws its visualizer from its own speaker, so it's always in step with
what that room hears. A node can also have its own visualizer styles instead
of the house's.

If Windows' display scaling isn't 100%, the screen pages show a warning for a
while, since the page may not fit the screen.
