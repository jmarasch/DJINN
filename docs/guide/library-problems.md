# Library problems

**Library Problems** is the last tab of the Library Editor's window
(**Admin > Library > Open the Library Editor**), so it's behind the
same lock as the tools that fix what it finds. It shows what the last library
check couldn't add or found broken, and gaps in your tags, so you can tidy
your library. Only music files are checked; pictures, playlists and other
files in your folders are left alone. **Library** in the Admin menu shows a
count when something needs a look, and Admin's Overview links
straight to the tab.

DJINN never deletes or changes anything from here by itself. Each kind of
problem has a way to fix it: a button that opens the
[Library Editor](library-editor.md) on the right songs, or a plain hint.

## How the page works

Problems come in two groups:

- **Needs a Look:** things that are broken: music folders not found, folders
  and files DJINN can't open, names it can't read, formats it doesn't play,
  songs with unreadable tags, songs that won't play, what listeners
  reported, and copies (albums filed twice, the same file twice in one
  folder, duplicates).
- **Worth a Look:** things that work but could be better, like gaps in tags,
  messy titles or missing lyrics.

![Library Problems](images/admin-problems.webp)

Open a kind to see its songs. **Hide This Kind** tucks away a kind you know
about and don't care to fix; hidden kinds are listed at the bottom, and
selecting one shows it again. **Download as a Spreadsheet** saves the list.
**Check Again** runs a library check.

If everything's fine, the page says "Every file in your music folders made it
in and plays."

## What's checked

**Broken:**

- **Music folders not found:** a folder that's unplugged, renamed or offline.
- **Folders and files DJINN can't open:** usually a permissions problem.
- **Names DJINN can't read:** file or folder names in an odd character set.
- **Formats DJINN doesn't play:** Opus, WMA, AIFF, APE and others.
- **Songs with unreadable tags:** the file plays, but its tags are damaged.
- **Songs that won't play:** found when a song fails while playing, or by a
  playlist's **Check files**. DJINN tries them again after each library
  check, and replacing the file clears them.
- **Songs listeners reported** and **Lyrics listeners reported:** from
  **Report a Problem** and **Report these lyrics**. **Done** clears a report.
  For lyrics, **Show Lyrics** and **Remove and Block** (see
  [Lyrics](lyrics.md#bad-lyrics)).

**Copies:**

- **Albums filed twice:** albums by one artist that hold almost the same
  songs (at least 85% of the larger one's songs, with the same title at the
  same disc and track number, nearly the same number of songs, and nearly the
  same total length): a copy in another folder, or the same album under a
  slightly different name such as "(Remastered)". A deluxe edition with
  extra songs, a live album with the studio track list, or the same songs in
  another order, isn't listed. **Compare in the Editor** shows both albums' songs
  together, so you can set aside the copy you don't keep.
- **The same file twice in one folder:** same track number, size, length and
  title.
- **Duplicates:** two or more copies of a song in one folder at the same
  track number, found the same ways as [Possible duplicates](#possible-duplicates)
  (by name, identification or sound), so it also catches copies that differ
  in size or name. Each row is a copy you could remove, with the one to keep
  named under it, so **Quarantine...** with this kind ticked takes only the
  extra copies.

**Tags:**

- **Songs with no artist**, **Songs with no album**, **Albums with no cover**,
  **Albums with no year**, **Albums with no genre**.
- **Songs with impossible numbers:** a track or disc number of 0 or less, a
  length of 0, a year like 9999.
- **Titles with leftovers:** a track number and separator in front ("01 - "),
  "(Official Video)", a web address, spaces around, all capitals.
- **File names that don't match the title:** the file's name and folders
  don't contain the title, ignoring spaces, dashes, colons, quotes and other
  punctuation.
- **Artists spelled two ways:** "The Beatles" and "Beatles", "AC/DC" and
  "ACDC".
- **Albums split across artist names:** an album's folder filed under two
  artists.
- **Albums with different covers inside.**
- **Albums with missing or repeated track numbers.**
- **Messy genre tags:** several genres run together with `;`, `|` or a
  backslash, ID3 genre numbers like "(17)", placeholders like "Unknown" or
  "Other", or very long genre text.

**Sound and files:**

- **Very short or very long songs:** under 10 seconds or over 3 hours.
- **Low-quality songs:** under 96 kbps. **Look for a Better Copy** finds
  songs with the same title in the editor.
- **MP3s with no length header** (see [MP3 lengths](#mp3-lengths)).
- **Songs with no loudness data** (only once other songs have it):
  **Measure Now** measures them.
- **No lyrics:** select **No Words** on a song with nothing to sing, and it
  leaves this list for good (see [Songs with no words](lyrics.md#songs-with-no-words)).
- **Lyrics an AI made** (with the model, how well it
  matched, and the zip it came from).
- **Junk in the lyrics, not the song's words** (see
  [Junk in the lyrics](#junk-in-the-lyrics)): a scraper's web page code, a
  release group's link or an "Instrumental" placeholder sitting in the lyrics
  tag or `.lrc` file. **Clean Lyrics in Files** takes it out.
- **Songs that went missing lately:** gone from the library and not back
  somewhere else. **List for** picks how long they're listed: 7, 14, 30
  (the default) or 90 days. A song you moved isn't listed, even if its tags
  changed on the way: DJINN counts it as moved when a song in the library
  has the same sound, the same file name and length, the same title, artist
  and length, or the same size and title. **Look for It** searches the editor
  in case it came back some other way.

  When a library check finds a song you moved, the song keeps its place: its
  plays, hearts, playlists, lyrics and tag corrections stay with it at its
  new folder.

Not checked yet: covers that are tiny, huge or not square, and silent or very
quiet files.

## Fixing problems

**Fix in the Editor** opens the [Library Editor](library-editor.md) on the
song's folder, or on a search for the songs involved (for artists spelled two
ways or albums split across artists, it finds every song involved, across
folders). The editor can only change files in folders you've allowed it to.

To fix by hand instead, change the files with your usual tagger or file
manager, then **Check Again**.

## Junk in the lyrics

Some rips carry something other than the song's words in the lyrics tag or the
`.lrc` file beside it: a lyrics site's web page code (a `<script>` ad widget),
a release group's link (such as `www.t.me/pmedia_music`), a bare site address,
or an "Instrumental" placeholder standing in for a wordless track. DJINN
ignores all of it, so none of it shows as the lyrics; when real words came with
the junk it keeps the words, and a song left with none is looked up afresh.
Each affected file is listed here with a note of what was found.

**Clean Lyrics in Files** (at the top of this list) takes the junk out of the
files themselves, all at once:

- Junk sitting in front of real words is stripped and the words are kept.
- A tag or `.lrc` that was only junk is emptied.
- An "Instrumental" placeholder is taken out and the song is marked an
  instrumental, so it isn't then listed under **No lyrics**.

It writes only in folders you've allowed the editor to change (see
[Library Editor](library-editor.md)); songs in view-only folders are left
alone. The change is recorded in the editor's history, so **Undo** there puts
the files back as they were. A row leaves this list once its file is clean.

## Possible duplicates

The **Possible Duplicates** card finds songs that are in your library more
than once, by:

- **same title and artist**,
- **identified as the same recording** (from Identify songs), or
- **sound the same** (from [sound analysis](your-library.md#sound-analysis),
  which also finds copies that are named differently).

Each group lists the copy DJINN would keep first. **Not Duplicates** tells
DJINN two songs aren't copies, so it stops listing them. A song on its
single, its album and a greatest hits is fine, so by default only copies in
the same folder at the same disc and track number (or both with none) are
listed; **Also list copies in other folders or at another track** shows the
rest. A song and its instrumental, a cappella, karaoke, acoustic, demo, live,
remix or other version are never copies of each other, however alike they
sound. With the switch off, the card lists the same copies as the
**Duplicates** kind under Problems.

The auto mix treats every copy of a song as played when one plays (see
[Party and Queue](party-and-queue.md#repeats)).

DJINN never deletes files: remove or set aside the copies you don't want in
the editor, or in your music folders, then check for changes.

## The nightly check

DJINN notices most changes to your folders right away. **Check the library
every night** (off by default) also catches network folders and drives that
don't say when they change. Choose the hour **At** (04:00 by default, this
computer's time). If DJINN is off at that hour, it checks the next time it
runs.

After each nightly check, the card compares with the one before: songs
added and gone, problems needing a look, songs with copies, and songs
listeners reported, each with how it changed.

## Quarantine

**Quarantine...** (beside **Download as a Spreadsheet**) moves or copies every
song the problems you tick list into another library folder, for example a
folder where you fix songs before they go back. Each keeps its place under its own library folder, so
`Artist/Album/song.mp3` in one library folder becomes `Artist/Album/song.mp3`
in the other. A problem that lists albums takes every song of each album.

The window asks:

- **Problems to take songs from:** tick one or more (each shows how many it
  lists). A song under two problems goes once.
- **Move them** or **Copy them.** Moving takes them out of where they are, so
  it only works from library folders that are **Read and Write** (in the
  Library Editor's **Library Folders** tab); folders left with no songs go to
  the trash. Copying leaves the originals in place, so it works from a read
  only folder too, and the copies become songs of their own.
- **Library folder to put them in:** only Read and Write folders can be
  picked.

Before anything happens it shows how many files would go, how much space
they take, how much is free there, and an example of where one lands. Songs
that can't go (already in that folder, a file of that name there already, or
a read only folder when moving) stay where they are and are counted. Like
the editor's own moves and copies, it asks for your password and can be
undone from the editor's history.

## MP3 lengths

Many MP3s have no length header, so a tag reader can only guess their length, and it guesses wrong (often several times too long) for variable bit rate files that open with a quiet stretch. DJINN looks at such files: if the bit rate is the same wherever it samples, the guess stands, otherwise it counts every frame, which is exact. The figure is kept in DJINN's database; your files are never changed. The first library check after an update re-reads every file once to correct existing songs.

A thorough check reads a few frames of every MP3 after startup and after
each library check, and lists those with no length header, whose lengths
players and phones may get wrong. **Read Every MP3 Again** starts it over. The
editor can add a length header to them (see
[Library Editor](library-editor.md#mp3-length-headers)).

## Genres

At the bottom of the tab, **Clear and Rebuild Genres...** looks every genre up
again (keeping the ones you entered by hand), and **Write Genres to Files...**
puts DJINN's genres into the song files. See
[Library Editor](library-editor.md#clear-and-rebuild-genres), and
[Cleaning up genres, step by step](your-library.md#cleaning-up-genres-step-by-step)
for the whole job.
