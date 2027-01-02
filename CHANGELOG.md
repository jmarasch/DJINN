# Changelog

## Unreleased

### Party modes

- **Party modes** (Admin > Smart Play) replace Party Styles: set up a mode for each kind of party ahead of time, with the genres, artists and songs it leans into and the ones it bans. Your styles are kept as modes, with what they learned.
- **Pick the sub-genres** that go along with a genre: all, some or none.
- **A preview of the mix**, 10 to 1,000 songs, where you can ban a song, its artist or its genre on the spot.
- **While a mode is on, banned music can't be searched or requested** in the party app and doesn't play. A song with several genres is banned when more than 65% of them are.
- **End Party turns the mode off.** It can also be started from the Playlists page or the party schedule. DJINN GO isn't affected.

### Playlists

- **Recently added and Never played:** two playlists in the party app that keep themselves up to date. They can play as the auto mix and from the party schedule.

### DJINN GO

- **Send to the Party is gone** from the song menu, in the browser and the Android app. GO is for your own listening; requests are made in the party app.

### Discover

- **Throwbacks is gone** from Discover and DJINN GO's home. It only ever showed the oldest albums in the library, whatever you listen to.

### Lyrics

- **The Lyrics Checker is in Library Problems** (Library Editor) now, as something you start and pause instead of a setting. It shows how far it is and stops when it's done.
- **Open Fix Report:** one DJINN checks, another fixes. Send the zip from **Download Fix Report**, open it there, look through the songs, and the wrong lyrics come out of the tags, the `.lrc` files and DJINN. It needs no AI, and can be undone.
- **Lyrics in Tags** (same page): **Take Lyrics Out of Tags**, **Put .lrc Files Into Tags**, or **Make Tags Match** to do both, for the whole library or one folder. It counts first, and can be undone.
- **Checking is quicker:** a third of each song is enough for most, and you can choose how much. All of it is only heard when that isn't clear.
- **Lyrics are only called wrong when they're really wrong:** at least half the words heard aren't in them, and no phrases match.
- **Checking always separates the vocals** when a quick listen doesn't settle it, so the listener has to be installed with **Isolate the vocals first**.
- **Wrong lyrics stay away:** the same words aren't taken again for that song, whichever source they come from.
- **A changed `.lrc` file is noticed** at the next library check, also when the song's file didn't change.

### Library

- **New tags don't set off a new sound analysis.** DJINN tells a retagged file from a changed recording, so files fixed on another computer and synced over keep their analysis and loudness.

### DJINN GO for Android

- **Offline mode**, on Home and in Settings: GO works from the songs on the phone alone and uses no data until you turn it off. Home, Library, Liked, Playlists, search, wild play, radio and Android Auto show what's on the phone, with covers and lyrics. Plays and likes reach the server when you go back online.
- **Go offline on mobile data** (off by default) does it by itself when the phone leaves Wi-Fi.
- **Download everything you like, or a whole artist**, next to albums and playlists.
- **Music Folder** (Settings): pick a folder of music on the phone, and its songs get their own place in Library, search and Android Auto. They play without data and never lock, and their hearts, playlists and history stay on the phone.
- **Use Without a Server:** GO as a player for your Music Folder, with no sign-in and no connection. It's on the first screen and in Settings.
- **Keep downloaded** on a playlist or on Liked also downloads songs added later.
- **Your Music > On Phone shows your downloads:** what's waiting, what didn't work and why, with Try again, and the space used and free.
- **Settings shows when songs on the phone lock** if the server isn't reached, and GO warns you in the last few days.
- **Fixed: "Couldn't play this song (ERROR_CODE_IO_FILE_NOT_FOUND)".** A queued song whose copy on the phone was deleted now streams from the server instead.
- **Smart cache keeps songs in the queue** when it clears out old ones.
- **Locked songs from another server say so** instead of showing an error code.

### DJINN boxes (install disc and Pi image)

- **Fixed: the setup QR code opened 127.0.0.1** when the screen came up before the network. The code now follows the box's address, and the screen says it's waiting until there is one.
- **The setup screen is clearer:** it names the main DJINN it found and says your phone has to be on the same network. It's always dark, and the mouse pointer hides.
- **Wi-Fi power saving is off** on newly installed boxes, so a node on Wi-Fi answers in time.

## 2026.12.27 (December 27, 2026)

### Library Problems

- **Fix problems where they're listed.** **Fix...** on a row shows what's wrong and puts it right in place: the album's different covers side by side with the songs that have each, the tags that need filling, files to listen to, replace or trash, and lyrics. **Undo** is there when files were written, and **This Is Fine** takes a row off the list for good.
- **Faster to open.** The page shows what it had last time at once and brings the counts up to date while you look.
- **Covers that are one picture saved twice** in different sizes say so, and one button settles all of them.
- **Fixed: songs listed with no loudness data though everything was measured.** Songs that lost their measurement are measured again, silent songs aren't listed, and files that can't be measured because they won't play are under Songs that won't play.
- **Moved songs keep their place.** A song moved to another folder, even with new tags on the way, keeps its plays, hearts, playlists, lyrics and tag corrections, instead of coming back as a new song.
- **Fewer false alarms in Songs that went missing lately.** Songs that only moved aren't listed, found by their sound, their file name and length, or their title, artist and length, not only an unchanged file.
- **Choose how long missing songs are listed:** 7, 14, 30 or 90 days, with **List for** in that section.

### Lyrics

- **Check lyrics by listening** (**Admin > AI > Lyrics**): the lyrics listener hears a song and compares the words with the ones it has. Songs singing something else are listed under **Wrong lyrics** in Library Problems.
- **Lyrics that look odd** is a new list in Library Problems: the same words on another song, too many words for the length, a web address and other signs. DJINN learns from the results which signs really mean wrong lyrics.
- **Download for Fixing** makes a zip for whoever looks after your music files: the songs with wrong lyrics, the words they have and what was heard. It needs no AI to read.
- **The lyrics listener on Windows** installs the graphics card's Windows libraries, and listens on the processor when the card can't be used.

### Library Editor

- **Imports are kept when you leave the page.** Changes you haven't approved and what the online look-up found stay in your browser, and an album already looked up isn't looked up again.
- **The import list is sorted** by artist, then album, and approving one opens the next in the list.

### Visualizers

- **Rain and Snow,** two new styles on screens and Android, with gusts of wind and, for Rain, lightning on the hardest beats.
- **The visualizer stays up between songs,** while paused and while songs are lined up.

### Library

- **Songs whose tags lack a byte order mark are read** instead of being listed with unreadable tags. The files aren't changed.

### Linked servers

- **Link with a friend's or roommate's DJINN** in **Admin > Linked Servers**, on the same home network or a VPN like Tailscale. Both screens show the same code, and both admins accept with their password. Each side picks which library folders it shares, and nothing on either side can be changed from the other.
- **Their music shows in your library** with their covers, and plays at your parties, in every room, on nodes and casts, and in DJINN GO and phone apps. Albums you both have show as one, and when you both have a song yours plays. Guests aren't told where a song comes from.
- **Songs are fetched a little before their turn,** so a short dropout doesn't stop the music, and a song that isn't there yet lets the next one go first. When the other DJINN is off, its songs disappear until it's back.
- **Their lyrics and sound analysis come along,** so lyrics, radio, "more like this" and searching by description work on their songs too.
- **Two linked servers with the same song show it once,** and the other one's takes over while the first is off.
- **Reports reach the song's owner:** a listener's report on a linked song shows in its owner's Library Problems, with your server's name and no names of people.
- **From** on the Library's Songs list lets admins see only this library's songs or one linked server's.
- **Upload limit:** cap how fast linked servers may download your songs.
- **Keep copies** (off by default): the music's owner allows copies and picks how long they last once their DJINN can't be reached; the other side keeps songs that play, chosen artists and albums (**Keep Copies** on their pages) or everything it lacks, as plain files in a folder of its own, laid out by patterns for albums, various artists, soundtracks and genres like Classical, within a size limit. Copies, and songs downloaded to phones, go when the link ends, the owner stops allowing them or the time runs out.
- A new guide page, **Linked servers**, explains it all.

## 2026.12.17 (December 17, 2026)

### Playing screen

- **A new layout in three columns.** The room and the people listening sit above the cover, the controls under it, the lyrics in the middle reaching down to the bottom of the window, and requests on the right. On a wide screen only the lyrics scroll: the requests card grows with the list and fades out what doesn't fit.
- **The lyrics card's edge says where the words came from:** green for the song's own files, cyan for found online, orange for imported, yellow for timed by an AI and pink for written by an AI, named again under the card. **Report these lyrics** sits under the card, and the first and last lines are no longer hidden under the fades.
- **A Lyrics display button is back**, beside TV display and Visualizer. The three now sit in the bottom right corner, and the TV, Visualizer and Lyrics pages have their buttons in that same corner at the same size.
- **Collapse the side menu to icons** with the button at its top, in Admin too. Each browser remembers it.

### DJINN GO

- **Fixed: some Ogg songs wouldn't play in the Android app.** Songs whose tags end on an empty Ogg page (valid, but Android's player refused it) are now sent with that page fixed. The file itself is never changed.

### Lyrics

- **Say a song has no words.** **No Words** takes an instrumental off Library Problems' No lyrics list for good, and stops online lookups and the AI looking for its lyrics. It's on each song in that list, in the song menu, and in the Library Editor for a whole album or folder at once. **Has Words** takes it back.

### Library Editor

- **The Library and Import sides show tags exactly as the files have them.** Before, DJINN's tidying was already applied, so "- Topic" on an artist was hidden and couldn't be fixed, and a missing title showed the file name. Compare shows these too, as **Tidied by DJINN**. The party and DJINN GO still show the tidy names.
- **Resize columns:** drag a header's edge, or double-click it to fit the text. Widths are kept in the browser, and holding the pointer over a cell shows all of it.
- **Fold away the folders and the cover panel** to give the songs more room. Each leaves a glowing strip, **Browser** and **Album Art**; click it to open the panel again.
- **Applying changes takes less:** one **Apply** button under the grid, with the list of changes to approve gone (changed cells are still highlighted). The list of changes made, with Undo, opens from **History...**.
- **Don't ask me again** on the question before writing to files, and before approving several imports at once.
- **Fixed: some tag changes to .m4a files failed with "internal error"**, taking "- Topic" off an artist among them (any change that made the tags exactly 8 bytes shorter). One file that can't be written no longer stops the rest of an approval.
- **Undo also puts back odd values and a missing title** instead of the tidied ones.

## 2026.12.14 (December 14, 2026)

### Lyrics

- **See a song's lyrics anywhere.** A Lyrics item in the song menu (party app, DJINN GO and the Android app) opens the words on demand, not only while the song is playing.
- **Edit a song's lyrics in the Library Editor.** Click a song's Lyrics cell to type or paste the words, or paste `[mm:ss]` lines to keep them timed. The edit is saved in DJINN and a library re-scan or online lookup never overwrites it; clearing the box lets the song's own lyrics be read again. A **Write to File** button also writes the words into the song file (folders set to Read and Write), undoable from the editor's history.
- **Junk in the lyrics is caught and can be cleaned.** DJINN flags a scraper's web page code, a release group's watermark and "Instrumental" or "No lyrics" placeholders in the lyrics field, lists them under Library Problems, and **Clean Lyrics in Files** strips the junk while keeping any real words (an all-junk tag or `.lrc` is emptied, a wordless song is marked instrumental).

### Equalizer

- **Auto headroom: presets no longer overdrive loud songs.** The equalizer lowers its own output by its biggest band boost (on by default), so it can shape and attenuate the sound but never add level, and no song clips because of the equalizer. A toggle turns it off for the full boost. In the party, casts, nodes, web GO and Android.
- **The web equalizer no longer silences playback in Firefox.** Turning it on used to cut all sound until a page reload; it now works in Firefox as in other browsers.

### DJINN GO

- **The player cover loads reliably again** instead of sometimes showing the grey placeholder until you moved to another screen and back.

## 2026.12.13 (December 13, 2026)

### Admin

- **Reinstall From the Web** in Admin > System > Updates installs the latest version on your channel again, even when it's the one you have (never an older one).
- **Album Info Sources sums up your whole library:** how many albums have a genre, how many no source found, how many were found only with genres not on the list, and how many are still to look up. Before, its total only counted the albums that run went through, so albums every source had already turned down were missing from it.
- **Words not on the genre list can be put to use:** pick a genre on the list for a word a source gives ("Thug Rap" as Gangsta rap), or leave it out so it isn't listed. Choose a word to see the albums it came from and play them; the broad genres come first in the choices, and other names like "Rap" are taken too.
- **Genres typed by hand follow the genre list:** Edit Tags, Edit Album and the Library Editor's Database side suggest genres from the list, file other names under their genre ("Goth" as Gothic rock), and ask before keeping a word the list doesn't know, which then waits in Words Not on the Genre List, marked Set by hand, to be given a genre.
- **Test builds made on a developer's computer are called `-localbuild`**, not `-nightly`, and a nightly of the same day published after one counts as newer, so Updates offers it.

## 2026.12.12 (December 12, 2026)

### Genres

- **You choose where album info comes from.** Admin > Library > Online Info > Album Info Sources lists Discogs, Deezer, Apple, MusicBrainz and Spotify; move them up or down or switch them off. Each album is asked of them in that order until one has it, and for genres the first one with a genre in DJINN's genre list wins. Words outside the list are left out and listed. Discogs needs a free personal token.
- **Clear and Rebuild Genres**, on the Library Editor's Library Problems tab, removes every genre from DJINN's database except the ones you entered by hand and looks them up again.
- **Fill From File Tags** (Admin > Library > Library Settings) has a switch per field DJINN takes from the files' tags, genre so far. A clear turns its field off, so new songs still come in without the files' values while you work on it in DJINN; turning it back on fills the gaps.
- **Write Genres to Files** replaces the genre tags in every song file with DJINN's genres (folders set to Read and Write only). Undo is in the editor's history.
- A genre set by hand still wins. Once every source has been asked about an album and none found it, its songs take their file's genre when it's in DJINN's genre list. AI listening only fills in songs with no genre.
- **A tidier genre list:** 821 genres down to 583. Micro-scenes, joke genres, regional offshoots and musical forms fold into the genre above them as other names, so songs tagged with them still land in the right place.

### Library editor

- **Discogs for album lookups:** Album Layout, the cover search and an import's automatic look-up ask Discogs too, and all three ask the sources in your Album Info Sources order. A Discogs album's year is its first release's, even for a reissue.
- **The editor's Database side shows DJINN's genre**, not the file's, so cleared genres show as empty there.
- **Open the Library Editor** moved to Admin > Library > Folders and Checks, and the Library Editor page left the Admin menu.
- **Fewer false duplicates:** a song and its instrumental, live, remix or other version are never copies, and Possible Duplicates lists only copies in one folder at one track number unless you ask for more.
- **Library Problems has a Duplicates line**, so Quarantine can take only the extra copies.

### Admin

- **Online Info's cards stack in columns** with no gaps, Artist Picture Sources shows each key only while its source is on, and Picture Download Limits is more compact.
- **Online Info is laid out in sections** (Sound and Background Work, Artists, Albums and Genres, Identifying Songs, Lyrics, Other Services) that reflow to the window.
- **Album Info Sources holds each source's key on its own row** (Discogs token, MusicBrainz contact, Spotify app) and has its own on/off switch. MusicBrainz's tick box replaces its separate card, and Looking Up Artists moved to the Artists section.
- **Albums are looked up one at a time**, asking the sources in order until one has it, so each album is done at once and nothing is asked twice. The card shows a line per source (asked, found) and the total checked and found, and changing the sources starts a running lookup over with the new list.

### Security

- **The most dangerous changes ask for the password every time:** making an admin, changing another admin's account, turning off someone's two-step sign-in and deleting the audit trail.
- **Two-step is only asked of admins who have it**, so an admin without it is never stuck. DJINN GO's own "Require two-step sign-in" is unchanged.

### DJINN GO

- Android: "Skip, play less" no longer reports the song twice.

## 2026.12.11 (December 11, 2026)

### DJINN GO

- **Wild play learns your taste** at four levels: the song, its album, its artist and its genres. A heart lifts, a song played through lifts a little, an early skip lowers a little and "play less" lowers a lot. Older listening counts half after six months. Admin > Smart Play has a DJINN GO card for how much it counts and its limits. The party's mix never uses anyone's taste.
- **Radio uses your taste lightly**, and you choose how far it wanders: Close, Some (as before) or Far, under Your account > Playing (Settings on Android).
- **Radio and wild play spread artists out**, so an artist with hundreds of songs near a sound no longer takes over a whole evening.
- **Never play a song, album, artist or genre.** A crossed-out heart on artist, album and genre pages and in song menus keeps wild play, radio and suggested downloads from picking them; playing them on purpose still works. The player has the same button at the far end of its row: it pauses, asks song, album or artist, takes every match out of the queue and plays the next song. "Don't ask me again" skips the question on that device. Search and lists show the crossed-out heart for anything you blocked, and Your account > Never played for you lists them all.
- **Hearts on genres**, in web GO, the party app and Android, shown with your other likes.
- **Android Auto** shows song pictures in the car's half-screen player.

### Search

- **Lyrics search:** switch between Everything and Lyrics under the search box to find a song by a line you remember, in the party app, web GO and Android.
- **When search boxes search** is a house setting: one second after typing stops by default, or only on Enter. Half-typed words no longer fill the search history.

### Visualizers

- **MilkDrop presets** on node screens, the Visualizer page and the Android app. DJINN comes with 13 of its own, made after its styles.
- **Add your own:** upload presets or whole packs (with their textures) to Admin > Visualizers > MilkDrop Library, browse them in groups with thumbnails, preview them, and install the ones you want. Nodes keep copies for when Main is away.
- How long presets fade into each other is a setting, from a cut to ten seconds.

### Admin

- **Basic and Advanced:** each admin chooses how much Admin shows, in Admin > System > Settings shown. Basic hides the fine-tuning; Find a setting still finds everything.
- **Nodes have a Dev page** with options only for testing, for the node's owner only.

### Server

- **Less memory over time:** DJINN hands memory back after its startup jobs.
- **The AI rests when unused:** the search reader lets go of its model after an hour with no searches, and the lyrics listener stops when it has nothing to do, freeing memory and the graphics card until they're needed.
- The AI reader's graphics card pack now follows updates instead of quietly falling back to the processor.

### Security

- **Nodes can't be taken over from the network:** a node installs only signed DJINN releases from its main DJINN and checks the signature itself, and while it isn't joined only its owner can point it at a main DJINN.
- **The rest of November's security review:** library editor writes refuse links out of allowed folders, requests from other sites are refused behind a proxy too, the encrypted port limits idle and silent connections, backup restores can't fill the disk, internet lookups follow only public HTTPS, play links are capped and recheck the account, and more.
- **DJINN GO for Android:** sign-in tokens are encrypted with a key Android's keystore holds, each saved server only accepts its own certificate, and kept songs lock when the server refuses the account.
- Dependency updates for RUSTSEC-2026-0649, 0650 and 0659.

## 2026.11.27 (November 27, 2026)

### Library editor

- **Library Problems lives in the editor's window**, as its last tab, behind the same lock as the tools that fix what it lists. An open list's own tools sit at the top under its description.
- **Quarantine:** move or copy every song a problem lists into another library folder, each keeping its place, with a preview of the files, their size and the room there first. Undo is in the editor's history.
- **Fix MP3 Lengths** checks every MP3 in the folder or search, says how many need a header, asks once, then fixes them with a progress bar and a Stop button. The fixed files leave Library Problems at once.
- **Imports are looked up on Deezer in the background.** Exact matches show green, Pick Matches picks them, and one button approves them all. Bringing songs in and approving them now show a progress window.
- Albums with discs tagged "Album CD 1", "Album CD 2" open in Album layout as one album.
- Moves and Quarantine no longer stop with an internal error when an old entry is still at the place a song is going.

### Screens and visualizers

- **Visualizer with lyrics:** a fourth page a node's or room's screen can show, the visualizer with the song's timed lyrics in a box on the left. The Visualizer page on the Playing tab has a **Show Lyrics** button for the same thing.

### Genres

- **DJINN's own genre web:** a family tree of 818 genres with what each grew out of, is close to and reacted against. Admin > Genres shows it as a family tree and as a map.
- **The Library's Genres tab is a genre map** in the party app, web GO and the Android app: families first, then any genre in the middle with its parent, kinds and links around it.
- **Genre containers** group by the family tree, from broad families down to their branches.

### AI lyrics

- **A second opinion:** when a node isn't sure of a song, this computer's bigger model listens to it before it's given up.
- **Instrumentals** are marked as such, shown with their own mark in song lists, and no longer count as missing lyrics.
- With vocal isolation on, this computer separates vocals and listens at once, keeps songs ready for every free node, and lets nodes go first.
- The Lyrics page shows this computer's work and every helping node's with status lights and a log. The counts sit on lines of their own.
- Fixed nodes failing every song with a PyAV 19 error, and a node's screen holding AI work while nothing played.

### Listening

- **Wild play in GO:** random songs from your whole library, more often ones you like, leaving out what you heard lately. Web GO and Android.
- **Artist pages** sort albums by Release (the year the album first came out, from MusicBrainz), Added or A to Z; tap again to reverse.
- A song with no disc number sorts with disc 1.
- Nodes keep their own room's volume and equalizer.

### Admin

- **Stats** moves under Overview, with the Request Log as its second tab. Music Folders lists each folder on one line again.
- **Full tracing in the log is timed** and goes back to warnings and errors on its own.

### Fixes and security

- A stolen admin session can no longer get around the protected areas: making admins, changing another admin, backups, restores and resets need them unlocked.
- No console windows flashing up on Windows from the AI page.
- Counts over 999 no longer show as NaN.
- Dependency update for RUSTSEC-2026-0592.

## 2026.11.19 (November 19, 2026)

### Library editor

- **A library editor in Admin**, opened in a window of its own: the folders as they are on disk, the songs in a grid you can sort and group, and the album's cover. Change any cell and the change stays marked until you approve it from a preview, into DJINN's database or into the files themselves. Every change can be undone.
- **Each library folder is view only** until you allow changes in it. Opening the editor asks for your password (and two-step code), and every change goes in an audit trail.
- **Tools:** set a field on many songs, number tracks in order, clean up titles, rename and file songs into folders from a pattern, copy, move, set aside or delete to a trash, replace a song's file with a better copy (it keeps its plays and playlists), fix MP3s that show the wrong length, and compare the database with each file's own tags.
- **Album layout**, like Picard: every MusicBrainz release of an album, or a search on MusicBrainz, Deezer, Apple or Spotify, with the songs laid on the track list and a cover search across them all.
- **Import new albums:** bring in a folder, split into one import per album by its layout, matched on Deezer automatically, previewed where the songs will go, and added with one Approve Import button.
- **Lyrics and sound tools:** find lyrics, have the AI write or time the missing ones, and identify songs by their sound.

### Library checks

- **Many more problems found:** identical files, impossible numbers, odd lengths, low bit rates, leftovers in titles, artist spellings, split albums, track number gaps, messy genre tags, albums filed twice, MP3s with no length header, and songs with no lyrics or loudness. Each has a fix, most of them in the editor.

### Lyrics

- **Import lyrics from a zip**, matched to songs by the file's header or its path, with a report.
- **Report bad lyrics** (web and Android), and **Remove and block** them so the same text isn't taken again.
- **AI lyrics listening** (Admin > AI > Lyrics): DJINN installs a local listener on request and writes or times lyrics for songs that have none, between parties. Nothing leaves your network once it's installed. Nodes can help, getting everything from Main. A minimum score (85% by default) and genres to leave out keep weak results away, and an install disc can carry the packages and models for computers with no internet.
- **Microphone marks** show when an AI made a song's lyrics (pink) or only timed a person's (green).

### Rooms, casts and nodes

- **Cast devices belong to rooms** and play that room's music. Admin > Rooms shows a card per room with its speakers, nodes and casts to drag between rooms, and windows for display, plays, queue rules and timing.
- **Nodes play to several speakers**, each with its own device, delay and trim.
- **Screens follow their room** unless the node picks its own, and their QR codes join that room.
- **End party** stops the music in every room and empties the queues.
- Nodes help with AI lyrics on Windows too, report their own addresses so Manage finds them, and say which build they run.

### Accounts

- **Protected areas:** a lock on anything that changes the library's folders or files (password and code, password, or off), with an audit trail.
- **Locked accounts:** ten wrong two-step codes lock an account until another admin unlocks it, and `djinn recover` helps on the computer itself when no admin can sign in.

### Search and radio

- **Mixes from descriptions** like "80s hair metal" show only songs that really fit, artists spread out, and nothing rather than a poor guess. "Hair" alone means hair metal, a greatest hits counts by when its songs were made, and "upbeat" or "sad" go by how a song sounds.
- **Radio** sounds more like the song it started from and stays near its era.

### Everywhere

- **Translated:** the whole web app, DJINN GO and the Android app in English, Spanish and German, with a house language in Admin > System and your own pick on your account page.
- **The user guide is built in** (Admin > User Guide), searchable, and comes with every update.
- **Genre containers** (off by default) group similar genres under one name.
- **Overview** shows the hours of music and an all-time listening card.
- Updates now bring the guide and language files, and a copy missing them fetches them.
- The AI search reader loads and answers faster.

## 2026.11.14 (November 14, 2026)

### Nodes on Windows

- **A node's page stays up on Windows.** Started from the Start menu, a node shut its own page down at once, so Admin > Nodes > Manage couldn't open it.
- **Restarting and updating a node on Windows works.** The old copy now lets go before the new one starts.
- **A tray icon for nodes, on Windows and Linux:** Node status, Node TV page, Open main DJINN, Stop (silences the music on that computer until unticked), Room (moves the node to another room), Show code (the QR code for joining the party in the node's room) and Shut down.
- **Main never offers a node a release older than its database.** A node on a newer test build keeps what it has.

## 2026.11.12 (November 12, 2026)

### New look

- **A neon look across the party app, DJINN GO in the browser and the Android app:** the Outfit font, glowing switches, neon-edged cards and rows, a side menu on wide screens with your room and light or dark mode, bottom tabs on phones, and big page titles.
- **Backgrounds.** Pick the picture behind every page in Admin > System > Background: a built-in one (waves, two vinyl records, stage lights, aurora, a grid, or plain) or your own upload, with a slider for how strongly it shows.
- **Library lists** show genre chips, album and song counts, plays and how many people favorited each artist, album and song; phones show photo tiles by default. The A to Z strip no longer sits on the search box. Genre tags and the genre map are tidier.
- **Playing.** Lyrics sit under the cover (a button that opens them full screen on phones), the host's controls are always shown, and there are a start over button and a thumbs-down for "skip, play less". The people-in-the-room count and the room are easier to see. The Add a song box moved to the Join button.
- **Admin.** An overview with library totals, two-column cards with no gaps, tabs inside Library, Smart play (now with Party styles) and Audio (Sound, Outputs, Casting), and the build, status and credits on the System page.
- **API key boxes are hidden** as dots with an eye button to show them.

### Discover

- **A new Discover page** in the party app and on DJINN GO's home, and a Discover home in the Android app: a speed dial, genres to dive into, listen again, new albums, quick picks, mixes, forgotten favorites, throwbacks, and artists like ones you listen to. Mixes and the "because you listen" shelves learn from your DJINN GO and phone plays and from what you asked the jukebox for. A few shelves change each time, as often as Admin > Library > Library settings says.

### DJINN GO for Android

- Restyled to match, with picture tiles and a switch between list and tiles, similar artists on an artist page, genre links, and the house background.

### Updates

- GitHub no longer starts nightlies on its own; the owner's computer does.

### DJINN GO

- **Artist pages show every song.** **Show more** under an artist's songs lists the rest, and **Play all** plays every song by the artist, shown or not (it used to miss most songs on their own albums). Album pages get a **Radio** button.
- **The Android app is laid out like DJINN GO in the browser:** Home, Library (search, with the artist, album, song and genre lists below it while nothing's typed), Your music (Liked, Playlists, History, Your year, On phone) and Account. Liked is its own place instead of a filter, and every song, album and artist row has a heart.
- **Your year.** See how long you listened, your top songs and artists, your busiest month and your first song of the year, under Library > Your year in the browser, or from Home in the Android app. Pick earlier years too.
- The Android app has **Not in the library?** under search results, like the browser, when the admin allows it.

### Party app

- **Favorites.** Heart songs, albums and artists in the party app too; they're the same favorites as on DJINN GO. Find them under Playlists > Favorites. Guests don't have favorites or playlists, and don't see hearts.
- **Show more** under an artist's songs lists every song by them.

### Admin

- **A new Admin page.** Sections are grouped in a side menu (Party, People, Library, System), which sits at the top on phones. **Find a setting** searches every setting by name or a word like "skip" or "backup", opens its section and highlights it. A dot marks sections with settings changed from the default, and a list shows them all.
- **One page or sections.** A switch at the top of the Admin menu shows every section on one long page, with the menu listing each section's cards and jumping straight to them, or one section at a time as before. Your browser remembers which.
- **Admin Home** shows how DJINN is doing at a glance: what's playing and on which speakers, whether extra speakers and casts are in time, library problems, the nightly check, the computer's processor, memory and disk, when you last saved a backup, and whether an update is waiting. Each line links to where to fix it.
- Library problems, possible duplicates and the nightly check have their own **Problems** section, with a count in the menu.
- **Stats.** Admin > Stats shows the songs played and asked for most, top artists, who asked most, songs skipped most, and the busiest hours and days, for the last party, today, 7 or 30 days, this year or all time, for everyone or one person, at the party, on DJINN GO or both. Download the lists as a spreadsheet, or clear just that stretch of history (it says how much first).
- **Party recap.** "Last party" covers everything since the first song after a break of six hours or more.
- **Search history.** See what people searched for, and especially what found nothing: a shopping list for the library. Typing one search counts once. Turn it off in Stats.
- **The TV page shows Requests, then Coming up.** Requests are listed first; below them, the next few songs the auto mix will play, in the room the requests leave. The auto mix now plans a few songs ahead, so they play in the order shown, and a request that cuts in puts the next auto mix song back first in line.
- **Wishlist.** "Not in the library?" under search results lets people ask for a song. Admins see every ask with how many people want it, and a library check that adds the song marks it Got. Only admins see the button until you let everyone use it.

### Library

- **Library problems.** Admin > Library has a **Problems** list: files a library check couldn't add (formats DJINN doesn't play, folders it isn't allowed to open, names it can't read, music folders that aren't there), songs that won't play or whose tags couldn't be read, and gaps such as songs with no artist or albums with no cover. Each kind says what to do about it. Hide kinds you already know about, or download the whole list as a spreadsheet. The first library check after updating reads every file once.
- **Possible duplicates.** Admin > Library lists songs you have more than one copy of: the same title and artist at about the same length (notes like "Remastered" are ignored, "Live" is not), songs identified as the same recording, and, with sound analysis on, copies that sound the same even when named differently. The best copy (lossless, then the higher bit rate) is marked to keep. DJINN never deletes files; mark a group **Not duplicates** if it's wrong. With sound analysis on, each song is analyzed once more after updating to take its fingerprint.
- **The auto mix won't play another copy of a song that just played.** A copy counts as played, the same as the song itself. Turn this off in Admin > Rules.
- **Report a problem with a song.** Everyone, guests included, can flag a song from its menu (in the party app, DJINN GO and the Android app): wrong title or artist, wrong cover, sounds bad, plays a different song, or something else, with an optional note. Reports show under Problems until you mark them **Done**.
- **Nightly check.** Admin > Library can check the library every night at an hour you pick (or when DJINN starts, if it was off then) and sums up what changed: songs added and gone, problems, songs with copies, and listener reports. Useful for network folders that don't say when they change.
- A library check could fail with "database is locked" when sound analysis was saving at the same moment. Writes now wait their turn, and analysis and AI listening wait while a library check runs.
- A file that crashed the tag reader used to take the files read alongside it out of the library. Now only that file is affected, and it's listed under its name.

### Updates

- **Choose Stable or Nightly** in Admin > System > Updates. Stable gets a tested release about once a week. Nightly gets the newest work every morning there's something new, and may have rough edges.

### DJINN GO for Android

- **Favorites:** Artists, Albums and Songs in the Library have a **Favorites** filter.
- **Hearts on album and artist pages.**
- **The app asks when your server has a new version,** once per version. You can turn this off in Settings.

## 2026.11.05 (November 5, 2026)

### Fixes

- **The library no longer freezes while scrolling in grid view.** An album cover that wasn't square made its tile taller, and the page could lock up trying to lay out rows of different heights. This was easiest to hit scrolling albums in DJINN GO on a phone. Covers in grids are now always square, and the lists can't get stuck like that again even if rows differ.

## 2026.11.04 (November 4, 2026)

### Security

This release follows a security review. A few things work differently:

- **Away from home, signing in to DJINN GO over plain HTTP is refused**, since passwords would cross the internet readable. The app and `https://` addresses work as before. If you need it anyway, for a Subsonic app that can't accept DJINN's certificate, Admin > GO has **Also allow unencrypted connections from outside**.
- **App passwords are only shown when they're made**, and making one asks for your password. Changing your password, or an admin turning the account off, removes it, so apps need a new one after that.
- **Setting up two-step sign-in, or moving it to a new phone, asks for your password.**
- **The TV page in a browser is silent unless you turn on** Admin > Rules > **Sound on the TV page**, because anyone who can open the page can listen. Casting to a TV still has sound. The casting section of Admin can give the live stream a **new address**.
- Wrong passwords from someone else no longer lock you out of your account: tries count per account and address, with higher limits per address and per account.
- A phone's sign-in only works on GO's port, and song links end when their session does.
- Bursts of sign-ins can't use up the computer's memory, and each port limits how many connections it keeps.
- On Linux, the database and logs can only be read by your own account. A backup left half downloaded no longer stays on disk, and backups only bring art cache files with them.
- The party port now sends the same security headers GO does, and pages from elsewhere can't press its buttons.
- Over DJINN's own HTTPS the sign-in cookie is marked secure.
- DJINN GO for Android: other apps on the phone get play and pause buttons, not the library.
- The Linux installer checks the release's signature when OpenSSL 3 is available.

### Library

- **Albums show their original release year**, not a reissue's, when the tags have one. **Use the original release year** in Admin > Library turns this off. The next library check re-reads every file once.
- **Correcting a year on an album's songs now changes the album's year too.**
- **Albums with the same name stay apart** when their folders hold different releases, such as two different "track 1"s, and each shows its folder's name. Discs of one album stay together, and so does one stray song. **Keep albums with the same name apart** in Admin > Library turns this off.
- **The genre cloud zooms in.** It opens on the 100 biggest genres, with more of the lines between them. Tap one to center on it with what's near it and what's near those, which reaches every genre; tap the center to open its page. Home, fit and zoom buttons sit in the corners, and you can choose how many genres and lines to show.
- **Genre pages show the whole genre.** Artists are a sideways row with pictures, and songs keep loading as you scroll, instead of stopping at 24 artists and 100 songs. Everything comes in a shuffled order that favors what's been played, so a list doesn't stop after a few albums. **Admin > Library** sets how many load at a time and how many hours before a genre is shuffled again.
- **Plays on GO and phone apps now count toward what's popular**, along with the jukebox. A song skipped early doesn't count.
- **Sideways rows show there's more:** the cut-off side fades, and with a mouse there are arrows.

### DJINN GO

- **Genres in GO:** GO on the web gets a Genres page, and GO on both the web and Android has the zooming cloud as well as the list.
- **Clear the queue at once.** Up next has **Clear upcoming**, which lets the song finish, and **Clear all**, which stops it too. Both can be undone.
- **When a sign-in ends, the music stops**, including one ended from elsewhere, such as an admin removing a device. That's noticed within about 15 seconds. On Android, casts stop too.
- **Android: choose what the music does when another app needs to talk**, such as an assistant screening a call or directions: **Lower the music**, **Keep playing** or **Pause**, in Settings. A call you answer always pauses.

## 2026.11.03 (November 3, 2026)

### Search

- A song, album or artist whose name begins with exactly what you typed now comes first. Short names like **S&M** could be buried by thousands of other matches and never show up.

### Library

- Years that can't be real, like the 9999 some files carry as a placeholder, now count as unknown, and a song's year can be next year at the latest. One bad year could stretch the year lists by thousands of years. Your files aren't changed.

### DJINN GO for Android

- **Browse by genre**, and jump through artists, albums, songs and genres with an **A to Z (or year) strip** beside the list.
- On Now Playing, **tap the artist or album** to open its page.
- **Search uses the server's AI** when it's on and allowed for your account, for searches like "music for cooking dinner".
- The first tab is called **Home** again.
- The import box says whether YouTube links are on for your server.

### Fixes

- On Windows, audio should come back after an HDMI output switches off and on, such as a TV and receiver sharing a remote, without restarting DJINN.
- The log no longer fills with harmless notes from reading song files, which could be nearly all of a day's lines. A song that can't play still shows up as a failed play.

### Playlists

- **One set of playlists.** Your playlists are now the same in the jukebox app, on GO and in the Android app. They're private until you share them with everyone or with particular people. Anyone signed in can request from their playlists, and a new role permission lets chosen people start one as the auto mix. Guests don't have playlists. Existing party playlists are shared with everyone, so admins keep them. A song listed twice in a GO playlist now keeps only its first place.
- **Import playlists** from Spotify, YouTube Music, Pandora, Apple Music and other services, using a file they export or a list of songs you paste. YouTube and YouTube Music playlist links work too, once an admin adds a YouTube API key: DJINN sends only the key and which playlist. Only the list comes in, never the music. See [the guide](docs/guide/playlists-and-radio.md#importing-playlists).
- Playlists now **flag songs that can't play** and skip them: imported songs you don't have, files that are missing, and files that are damaged. **Check files** on a playlist looks for damage ahead of time. Songs fill back in by themselves once a library check finds them.

## 2026.11.02 (November 2, 2026)

### Radio and the queue

- Radio now favors the artist it started from, both at the party and on GO, while still mixing in other artists that sound alike. GO's radio also stays around that artist as it runs on, instead of drifting away from it.
- On GO, drag songs in Up next to change the order. Tapping a song or using its menu can now **play it next** or **add it to the end of the queue**.

### DJINN GO for Android

- Added the official Android app (Android 7 and newer): streaming, downloads and smart cache for offline listening, songs saved as alarm, ringtone and notification sounds, visuals, a widget, voice requests, Android Auto and Cast. See [the guide](docs/guide/djinn-go.md#on-your-phone).
- FLAC and WAV songs kept on a phone can be converted to MP3, 128 kbit/s VBR by default, when converting is on. Compressed songs stay as they are.

### Faster library

- The Library tab opens right away and stays quick however far you scroll, on the party app and on GO. Only the rows near the screen are on the page, and lists are worked out once until the library changes.
- The first start after updating moves sound analysis into its own table and compacts the database, once. This can take a minute or more on a big library and needs free disk space about the size of the database. Nothing needs analyzing again.

### Encryption and finding servers

- Connections are now encrypted, on by default with nothing to set up: DJINN makes its own certificate. The Android app uses it, remembers it, and warns if it ever changes. Admin > GO shows a security code to compare, and scanning the QR code checks it for you. Browsers can use `https://` but warn about the certificate, so plain addresses keep working for them, cast devices and Subsonic apps. Turn it off in Admin > GO > Safety.
- Servers can be named in Admin > GO and announce themselves on the network (this can be turned off). The app lists what it finds, so nobody has to type an address.

### Keeping songs across servers

- The app remembers several servers, each with its own sign-in. **Settings > Other servers** moves between them without signing out.
- Kept songs belong to one account on one server, and moving to another server or someone else signing in leaves them alone. **Library > On phone > All servers** plays them whichever server you're on.
- Admin > GO > **Songs kept on devices** chooses what happens at sign-out (delete, or keep locked) and after too long away from the server (lock, delete or nothing, 30 days by default). Too long away now locks songs rather than deleting them.

### Library

- Artists and albums can be sorted by **Recently added**, as songs could.
- Scrolling back up brings the tabs and sort options back, with a button to the top. The search box no longer disappears behind the top menu.
- The Android app can sort and filter its lists.

### Android app

- Your server now carries the app. Open GO on an Android phone, or scan the QR code in Admin > GO, to install it with no store. It offers its own updates when your server has a newer version. **If you installed a test build, uninstall it first**, because this one is signed differently.
- **Home** is now **Playlist**, and a **Playing** button pulls up the player.
- Now Playing shows the cover by default, and a button switches to visuals on devices that can run them. The cover and visuals go full screen, with controls that appear on a tap and fade.
- Visuals no longer shake: Tunnel, Stars and Nebula were following every tiny change in the bass. Settings can now choose colors, RGB rotation, the number and spacing of bars, line thickness and smoothing.
- Android Auto only shows apps from outside the Play Store once **Unknown sources** is on. The guide has the steps.

## 2026.11.01 (November 1, 2026)

### DJINN GO away from home

- Added **Allow connections from outside the home network** in Admin > GO > Safety. It's off by default and works together with the role's **Use GO away from home** permission. **After updating, anyone using GO from outside your home network needs this switched on.** Tailscale addresses still count as home.
- Added a guide to public HTTPS with a Caddy reverse proxy, and direct HTTP forwarding for those who choose it. The Admin page shows the address to forward to.
- Added an optional UPnP switch that forwards HTTPS (port 443) on the router after checking the public address, DNS, and certificate. The one-hour lease renews while the switch is on. GO's HTTP port is never forwarded this way.

### System

- Added **Server ports** in Admin > System to change the party and GO ports. Saved ports apply after a restart and override `config.toml`.
- Logs now go to one dated file per day, kept for seven days by default (1 to 365).
- Added a **Record in the log** choice that takes effect immediately, and downloads of earlier days under **Daily logs**.

### Fixes

- Playback has its own database connections, so heavy library browsing can't hold up the music.
- Cancelled library requests no longer affect the next request.
- Songs with no album stay in the artist list.

## 2026.10.31 (October 31, 2026)

### Interface

- Moved the jukebox navigation to the top and added a large Back button beside Home.
- Added a Back button to DJINN GO and made Now Playing a full page.
- Added artwork for empty playback and listening screens, and changed artist photos into a faded page background.
- Added a switch between the regular Playing page and the TV display.
- Gave Playing the TV layout's large artwork, song details, Up Next list, and join code while keeping its playback controls.
- Extended the subtle Playing artwork and artist photo backgrounds across their full pages.
- Moved TV display controls clear of the Up Next heading.
- Hid Tune In when the jukebox browser is on the server computer.
- Added a 12-band equalizer in Admin > Audio, with vertical sliders, editable presets, an output level control, and a flat reset. Soft peak limiting keeps boosts from lowering the whole mix.
- Placed the Albums Show and Sort by filters side by side when space allows.
- Kept artist song lists above the photo fade and added a subtle full-page album art background to album pages.
- Added username changes in Your account and Admin > Users, and a second password field when admins add accounts.

### Releases

- Adopted date-based release numbers (`YYYY.MM.DD`). Cargo keeps the same date without zero padding; published tags and the About page show the padded date.

### Artist images

- Added artist picture source choices, browse links for licensed libraries, and admin import and management controls.
- Added admin controls for per-artist picture count and storage, total image cache size, image dimensions, and minimum resolution.
- Added image resizing on download and cache usage reporting.

### Library

- Added an admin switch for showing secondary credited artists in the Artists library. Search, song links, and direct artist pages still include them.
- Grouped untagged albums with three or more distinct lead artists from the same folder as Various Artists; explicit soundtrack labels and genres take precedence.
- Added Various Artists and Soundtracks filters to the Albums library.
- Added a restore script for backups made before testing a local Linux build.

## 0.4.5 (October 2026)

See [ROADMAP.md](ROADMAP.md) for the released feature history.
