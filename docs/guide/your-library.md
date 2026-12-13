# Your library

DJINN reads MP3, FLAC, AAC/M4A, Ogg Vorbis and WAV files, with their tags and
cover art. A library check only reads: everything DJINN adds (artwork,
measurements, identified details, lyrics) lives in its own folder. The one
place that can change your files is the [Library Editor](library-editor.md),
and only in folders you allow.

**Admin > Library** has four tabs: **Folders and Checks**, **Library
Settings**, **Online Info** and **Genres**. Problems DJINN finds are on their
own page, [Library problems](library-problems.md).

## Music folders

**Admin > Library > Folders and Checks** lists your music folders.

![Admin > Library > Folders and Checks](images/admin-library-folders.webp)

- **Add a Folder** with the folder picker; on Windows it can be on any drive.
  DJINN reads the new folder right away.
- **Remove a folder** (×): its songs disappear from DJINN. The files stay.
- A folder that's unplugged or unreachable shows "Not found right now", and
  its songs aren't treated as missing while it's away.
- Folders listed in the settings file (`config.toml`) are marked as such and
  can only be removed there.
- DJINN watches your folders and picks up new music by itself. To look for
  changes now, use **Check for Changes**. The card says when the last check
  was, with a link to anything it found under Library problems.
- While DJINN works through new music, the top of the Library tab shows
  each step: finding music, reading songs, sorting albums and artists, and
  then sound analysis and AI listening when they're on. Songs can be played as
  soon as they've been read; the later steps carry on in the background.
- **Image Cache:** covers and artist photos DJINN finds are kept on this
  computer. **Open image folder** shows them.

A library check can also run every night: see
[Library problems](library-problems.md#the-nightly-check).

## Library settings

**Admin > Library > Library Settings**:

- **Show all credited artists in the Artists library:** on by default. Off,
  secondary "&" and "feat." artists stay searchable and linked from songs, but
  only artists with their own music appear in Artists.
- **Names that should never be split, one per line:** songs credited to
  "A & B" or "A feat. B" count for each artist. Band names that contain &,
  commas or "x" (like "Earth, Wind & Fire") go here so they stay one artist.
  Saving re-reads the library.
- **Use the original release year** and **Keep albums with the same name
  apart:** see below.
- **A play counts once this much of the song is heard:** 50% by default. For
  the play counts in the library lists. 0 counts every play.
- **Songs and artists a genre page loads at a time** and **Hours before a
  genre's order is shuffled again:** see [Genres](#genres).
- **How often Discover's shelves change:** the Discover tab picks which
  favorites, albums and artists to show; refreshing shows the same ones until
  this long has passed.

![Admin > Library > Library Settings](images/admin-library-settings.webp)

### Fill from file tags

**Fill From File Tags** has a switch for each field DJINN fills in from your
files' tags (genre so far). On, DJINN fills in what it's missing from the
tags. Clearing a field in DJINN (like
[Clear and Rebuild Genres](library-editor.md#clear-and-rebuild-genres)) turns
its switch off, so new songs still come in while you work on that field in
DJINN, and nothing from the files goes into it. Turn it back on to fill the
gaps from the tags; what DJINN already has stays. When you're happy, write
DJINN's values into the files (for genres,
[Write Genres to Files](library-editor.md#write-genres-to-files)).

## Online info and extras

A library check reads your music folders and the songs' tags, and that's all
DJINN needs to play them. Everything on **Admin > Library > Online Info** is
an extra, each off until you switch it on (lyrics lookups excepted), so a
modest computer isn't kept busy with work you don't want, and nothing is sent
online unless you ask.

![Admin > Library > Online Info](images/admin-library-online.webp)

### Sound analysis

Listens to every song once, on the DJINN computer, for "more like this",
similar artists, radio by sound, smart play, the mood dial, and even volume
for songs without ReplayGain tags. It also takes a short fingerprint of each
song, used to find [duplicates](library-problems.md#possible-duplicates).
It's the heaviest job DJINN does: on a modest computer about a song a second,
using up to half the processor, so a big library takes hours the first time.
After that, only new songs. The card shows how many songs are done.

### When heavy work runs

Sound analysis, AI listening and AI lyrics can run **Any time**, **Only while
no music is playing**, or **Only from** one hour **until** another (this
computer's time; from 22:00 until 06:00 runs overnight). They pause between
songs, so they stop within seconds when music starts or the hours end, and
carry on where they left off. The progress at the top of the Library tab says
when they're waiting and why. **End Party** quiets the house so they can run.

### Artist photos and bios

**Artist Photos and Bios:** from Deezer, Wikimedia Commons (with credit) and
Wikipedia. Sends artist names to them after a library check that finds new
artists. Pictures in your own folders always win.

![An artist's page, with their photo and albums](images/artist-page.webp)

**More pictures** adds a slideshow to artist pages, and to the TV page while
their songs play, each picture with its credit. It needs MusicBrainz (below)
to find the right artist. Each artist's pictures are fetched the first time
they're shown, so the first visit takes a few seconds.

- **Artist Picture Sources:** choose where pictures come from: Deezer,
  Wikipedia (bios), Wikimedia Commons, fanart.tv (needs your free API key),
  TheAudioDB (`123` is the free key), and Unsplash (needs an access key; its
  pictures load straight from Unsplash, so **Allow remote image display**
  must be on).
- **Picture Download Limits:** pictures per artist, MB per artist, the art
  cache's size in MB (0 means no limit for both), the largest image edge, and
  the smallest picture worth taking. Pictures are resized before they're kept.
- **On an artist's page**, admins can **Manage Pictures**: put them in
  slideshow order, remove one, **Find Automatic Pictures Again**, search
  Unsplash, or **Add a Picture** of your own (a file you have the rights to,
  with its photo credit).

**Looking Up Artists** runs the artist lookups: photos and bios, and with
MusicBrainz ticked in [Album Info Sources](#album-info-sources), album covers
(only for albums with no picture of their own), release years and exact
artist matches. **Look Up New Artists** does the ones not looked up yet and
**Recheck All** redoes every artist. It also runs after a library check finds
new music.

### Album info sources

**Album Info Sources** says where DJINN looks up album info: genres, track
lists and covers. **Look albums up online** switches it on or off. The sources are Discogs, Deezer, Apple, MusicBrainz and
Spotify, in that order unless you change it. The arrows move a source up or
down, and its tick box switches it off. The Library Editor's Album Layout,
cover search and imports use the same order.

Each album is asked of the sources in order until one has it. For genres, the
first one with a genre in DJINN's genre list wins; the album's songs take it,
and an artist's genres come from its songs. Answers are kept, so moving a
source up only asks it about the albums it hasn't answered yet.

- Only genres in DJINN's own genre list (the
  [family tree](#the-genre-family-tree)) are used. Anything else a source says
  is left out, and **Words Not on the Genre List** lists those words with how
  many albums gave each. Choose a word to see those albums, with what each
  source said; each album opens in a new tab, where you can play it. For each
  word you can pick a genre on the list and choose **Use** (so "Thug Rap"
  counts as Gangsta rap from then on), or choose **Leave Out** so it stops
  being listed. The broad genres (Rock, Jazz, Hip hop and so on) come first
  in the choices, and other names the list knows work too: "Rap" files a word
  under Hip hop. **Your words** lists your choices, each with **Remove**.
- An album no source has gets its files' genre, if it's on the list and
  [Fill From File Tags](#fill-from-file-tags) is on for genres.
- AI listening only fills in genres for songs that have none.
- A genre you set by hand in **Edit Tags**, **Edit Album** or the Library
  Editor's Database side always wins, and a rebuild keeps it. Those boxes
  suggest genres from the list as you type, and other names go in under
  their genre ("Goth" is saved as Gothic rock). A word the list doesn't know
  is only kept if you say so when you save; it then shows as typed and waits
  in **Words Not on the Genre List**, marked **Set by hand**, until you give
  it a genre there. The Library Editor's Library side writes your files' own
  tags, so it takes anything.

The sources are asked after each library check, for albums they haven't
answered yet. **Look Up Genres Now** asks them straight away. Discogs is asked
about one album a second and Apple about one every three seconds, so a big
library takes hours the first time. Changing the sources or a key while a
lookup runs starts it over with the new list.

The card shows a line per source: how many albums it was asked about and
found, and how many it already knew from an earlier run. A source that keeps
failing stops for that run, and its line says why. Below it, **Your library**
sums up every album: how many have a genre, how many no source found, how many
a source found only with genres not on the list (tap it to see those words),
and how many are still to look up.

A source that needs a key takes it on its own row:

- **Discogs:** a free account's token. Sign in at Discogs, open
  **Settings > Developers**, choose **Generate new token**, and paste it.
- **MusicBrainz:** a contact (email address or website), which MusicBrainz
  asks every app for. Ticking MusicBrainz also turns on album covers, release
  years and exact artist matches, and DJINN asks it at most once a second.
- **Spotify:** a developer app's Client ID and secret (see
  [Library Editor](library-editor.md#album-layout)). Spotify now only answers
  apps whose owner pays for Premium.

The Library Editor's [Album Layout](library-editor.md#album-layout), its
cover search and imports also ask the sources in this order.

To start genres over, use
[Clear and Rebuild Genres](library-editor.md#clear-and-rebuild-genres) on the
editor window's **Library Problems** tab.

### Cleaning up genres, step by step

Files often carry messy genres: several run together, ones made up by whoever
ripped the album, or none at all. To give every album a genre from DJINN's
genre list:

1. **Pick your sources.** In **Album Info Sources**, switch on **Look albums
   up online**, tick the sources you want, put them in the order you trust
   them, and give Discogs its token. Discogs knows the most albums.
2. **Start over.** On the Library Editor's **Library Problems** tab, choose
   [Clear and Rebuild Genres](library-editor.md#clear-and-rebuild-genres).
   Genres you set by hand stay. This also switches
   [Fill From File Tags](#fill-from-file-tags) off for genres, so the files'
   old genres don't come straight back.
3. **Let the lookups run.** Watch **Your library** in Album Info Sources. A
   big library takes hours, and DJINN keeps going on its own after a restart.
4. **Sort out the words not on the list.** When **Your library** says some
   albums were found only with genres not on the list, open **Words Not on
   the Genre List**. Choose a word to see and play its albums, then **Use** a
   genre on the list for it, or **Leave Out**. Those albums get their genre
   at once.
5. **Fill in what no source found.** Set those albums' genre by hand with
   **Edit Album** or in the [Library Editor](library-editor.md), picking from
   the list, or switch Fill From File Tags back on to give them their files'
   genre when it's on the list.
6. **Write the genres into the files** once you're happy, with
   [Write Genres to Files](library-editor.md#write-genres-to-files), so other
   players see them too. It's one entry in the editor's history, so **Undo**
   puts the old genres back.

### Identify songs by sound

Finds the album, year and genres for songs whose tags are missing them, by
how they sound (AcoustID, then MusicBrainz). It only runs when you start it.

1. Fill in the MusicBrainz contact (in Album Info Sources), and an **AcoustID key**: free for
   non-commercial use, register an application at
   [acoustid.org/new-application](https://acoustid.org/new-application) and
   paste its key.
2. Tap **Identify Songs**. DJINN listens for matches in the background.
3. Review what it found. Each match shows what it would fill in and how sure
   it is. Tap **Use** to keep it, or **Use All**.

A match must agree with the title and artist already in the file. What you
keep is stored in DJINN's database; your files aren't changed. Only a
fingerprint of each song (not the audio) goes to AcoustID.

### YouTube

**YouTube Playlist Links** lets people import YouTube playlists. See
[Playlists and radio](playlists-and-radio.md#turning-on-youtube-links).

### Lyrics

The **Lyrics** card is here too. See [Lyrics](lyrics.md).

## Album years

A reissue's files often carry the reissue's date. DJINN uses the original
release date when the tags have one, and an album shows the year most of its
songs give. To use the file's own date instead, turn off **Use the original
release year** in **Admin > Library > Library Settings**; that re-reads the library.

## Albums with the same name

Two releases can share a name and artist, like Weezer's Blue and Green albums.
When two folders hold different songs at the same place on an album (two
different "track 1"s), DJINN shows them as separate albums, each with its
folder's name. Discs of one album stay together, whether in folders like `CD1`
or with their own disc numbers, and so does one song in the wrong folder. Likes
and playlists stay with the biggest part. **Keep albums with the same name
apart** in **Admin > Library > Library Settings** turns this off.

## Correct tags

Wrong or missing titles, artists, albums, years and genres can be fixed in
the app (admins only). DJINN keeps the corrections in its own database and
uses them in place of the file's tags, even after the file is read again;
the files themselves aren't changed.

![An album's page](images/album-page.webp)

- **One song:** open its menu (⋯) and tap **Edit Tags**.
- **A whole album:** on the album's page, tap **Edit Album** to change the
  album name, album artist, year or genre for all its songs at once.
- **An artist:** on the artist's page, tap **Edit Artist** to fix their
  name on every song and album they're on (their photo and bio stay), or
  set the genres of the songs they lead.
- Genres are separated by commas. Corrected genres take the place of the
  ones looked up online for those songs.
- An artist like "Björk feat. Thom Yorke" is split into its artists, the
  same way as tags from the file.
- A corrected field says **Corrected · use the file's**; tap it to go back
  to what the file says. Emptying a field does the same, and **Use the
  file's tags** undoes every correction.

## Genres

The Library's **Genres** tab lists every genre with its number of songs, or
shows them as a map of DJINN's genre family tree, where bigger means more of
your songs.

![The genre map](images/genre-cloud.webp)

The map opens on the families (Rock, Metal, Electronic, Jazz and so on), with
lines for how their genres link. Tap a family to put it in the middle: what
it's a kind of sits above it, its kinds below, and the genres it's linked to
around it. Green arrows run from a genre to what grew out of it, dotted purple
lines join close genres, and dashed red arrows point from a genre to what it
was a reaction against. Genres from another family are teal. Tap another genre
to move there, or the one in the middle to open its page. That way you can
cross from one family into another and find your way back: the trail above
the map always shows where you are, from the top down, and each step in it
takes you there. **Home** goes back to the top, and your back button goes
back a step. Drag to move around, and pinch, scroll or use the buttons to
zoom. **Show genres with none of your songs** adds the rest of the tree.

Each genre's page shows related genres, a row of its artists, a radio button,
and all its songs, loading more as you scroll. They come in a shuffled order
that favors what's been played, by anyone, on the jukebox, GO or a phone app.
The same order stays for a while, so you can come back to it. **Admin > Library >
Library Settings** sets how many load at a time (100 by default) and how many
hours until it's shuffled again (24 by default; 0 shuffles on every visit).

### The genre family tree

**Admin > Genres > Family Tree** shows DJINN's own map of genres, the one it
is learning to use for playing by description, radio and containers. Families
(Rock, Metal, Electronic and so on) open into genres, and genres into styles.
Pick a genre to see its other names, what it grew out of, what it's close to,
what it was a reaction against, and how many of your songs land on it.
**Only genres in my library** hides the rest. Under the tree are your
library's genres the tree doesn't know yet.

**Admin > Genres > Map** draws one family at a time. Each genre sits under the
genre it's a kind of; green lines with arrows run from a genre to what grew out
of it, dotted purple lines join close genres, and dashed red lines point from a
genre to what it was a reaction against. Tags on the right lead into other
families. Tap a circle to open or close a branch (a closed branch carries the
lines of everything in it), and tap a name to light up its lines.

### Genre containers

A big library can have hundreds of genres, many of them close cousins
("black metal", "death metal", "speed metal"). **Genre containers** (off by
default, **Admin > Genres > Containers**) group similar genres under one name,
so they all show as "Metal", without changing anything in your library.

![Admin > Genres > Containers](images/admin-library-genres.webp)

1. Tap **Auto-group**. DJINN groups your genres by its
   [genre family tree](#the-genre-family-tree): all the way to **Broader**,
   each family is one container (Rock, Metal, Electronic...), and each step
   toward **Closer** splits the container with the most songs into its
   branches, so Rock becomes Hard rock, Punk rock, Alternative rock and so on.
   Genres the tree doesn't know stay loose for you to place.
2. Slide **How many containers** to the grouping you like.
3. Rename a container, drag genres between containers (or tap one and
   choose **Move Here**), or make your own with **Make It**. Genres you
   place by hand stay put when you Auto-group again.
4. Tick **Show genres in their containers**.

While it's on, the genre list, the cloud and genre pages show containers,
and a song's genres show its container first, in pink. Search by description
still reads the real genres. **Remove Every Container** starts over.
