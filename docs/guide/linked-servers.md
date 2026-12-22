# Linked servers

Link your DJINN with a friend's or roommate's, and each of you sees the
other's music in your own library. It plays at your parties and in DJINN GO
like your own songs. Each side keeps its own library and settings, picks which
folders it shares, and nothing on either side can be changed from the other.

Both computers need to be on the same home network, or on a VPN like
Tailscale or Headscale that puts them on one.

## Linking two servers

1. **On the other DJINN**, its admin opens **Admin > Linked Servers**, and
   turns on **Accept Link Requests** under **Options**.
2. **On yours**, open **Admin > Linked Servers > Servers**. Under **Link With
   Another Server**, type the other DJINN's address (like `192.168.1.20`),
   tick the folders you share with it, enter your password and choose **Ask
   to Link**.
3. **Compare the codes.** Both screens show the same code. If they match, the
   other admin picks the folders they share, enters their password and
   accepts. If they don't match, decline: something else answered at that
   address.
4. The other admin turns **Accept Link Requests** off again.

Either side can change what it shares (**Change What You Share**) or end the
link (**End Link**) at any time. Ending it on one side ends it on both.

## Their music in your library

A few seconds after linking, their songs appear under Artists, Albums, Songs
and search, with their covers. Albums you both have are shown as one album.
When you both have the same song, yours plays and theirs is left out. When
two linked servers have the same song, it shows once, from the server you
linked with first; if that one is off, the other's shows instead. The card
for each linked server says how many of their songs show and how many are
left out because you already have them.

Their lyrics and what their DJINN worked out about how each song sounds come
along too, so lyrics, lyrics search, radio, "more like this" and searching by
description work on their songs without your DJINN listening to them again.

Admins can pick whose songs the Library's **Songs** list shows with **From**:
everyone's, this library's own, or one linked server's. Only admins see it.

When a listener reports a problem with one of their songs, the report goes to
the DJINN that has the song, and shows in its Library Problems with your
server's name in front. No names of people go with it. If that DJINN is off,
the report waits until it's back.

Guests see linked music like any other song and aren't told where it comes
from.

When the other DJINN is off or can't be reached, its songs disappear after
about a minute and a half, and come back when it answers again. Favorites,
playlists and play counts keep their places. Songs you keep copies of (below)
stay.

Library checks, Library Problems, the Library Editor, Edit tags and online
lookups leave linked songs alone: their owner looks after them on their own
DJINN.

## Playing them

Your DJINN fetches each linked song a little before its turn, a few songs
ahead, so a short dropout doesn't stop the music. If a song hasn't arrived by
its turn, the next one plays first and it follows when it's here. A song that
can't be fetched at all is skipped. Every room, node and cast plays them.

These fetched files are temporary and deleted a few hours after they last
played.

The other DJINN sees which of its songs your server fetches, and when.

### Upload limit

Under **Options**, **Upload Limit for Linked Servers** caps how fast linked
servers may download your songs, all of them together. It's off by default.
Set it if playing at a friend's slows down your own network.

## Keeping copies

Copies keep a friend's songs playing while their DJINN is off. They're off by
default, and both sides decide:

- **The music's owner allows them.** On the card for the other server, tick
  **Let ... keep copies of your music**, then pick how long copies last once
  your DJINN can't be reached: from a day to a year, or no end.
- **The other side chooses what to keep**, once allowed, with **Keep copies of
  ...'s music**:
  - **Never.**
  - **Songs that play here**: every song of theirs that plays at your parties.
  - **Chosen artists and albums**: open an artist or album page and choose
    **Keep Copies**.
  - **Everything you don't have**: before it starts, DJINN says how many songs
    that is, how much space it takes, and how much is free.

Copies are deleted when either side ends the link, when the owner stops
allowing them, when a song is no longer shared, when keeping is set to
**Never**, or when the owner's DJINN hasn't been reached for longer than the
time they picked. After your own DJINN has been off, it tries for an hour to
reach the other side before deleting anything.

This is a cache kept by agreement. The files are ordinary music files, so
they can be copied elsewhere before they're deleted, and keeping them doesn't
change who owns the music.

### Where copies go

Under **Options > Kept Copies**:

- **Copies folder**: a full path, not one of your library folders and not
  inside one. DJINN only ever deletes files it put there itself, so anything
  else in the folder is safe. Changing the folder deletes the copies in the
  old one.
- **Size limit**: past it, the copies played longest ago go first. Chosen
  artists and albums stay, and new copies wait for room. DJINN always leaves
  1 GB free on the disk.
- **Folder patterns**: how copies are laid out, with separate patterns for
  albums, various artists, soundtracks and genres you name (like Classical).
  Use `{letter}`, `{artist}`, `{album_artist}`, `{album}`, `{year}`, `{disc}`,
  `{track}`, `{title}` and `{genre}`, with `/` between folders. `{disc}` drops
  out on single-disc albums, along with the dash after it. `{letter}` is the
  first letter of the album's artist; names that start with a number or a sign
  go under the letter you set (like `#` or `_123`). The examples below the
  patterns show where songs would go.

## DJINN GO and phone apps

Linked songs play in DJINN GO, the Android app and Subsonic apps for anyone
who can use GO. The first play of a song your DJINN hasn't fetched yet can
take a few seconds.

Downloading a linked song to a phone works only while its owner allows
copies. The phone deletes it again the next time it syncs after the link
ends, the owner stops allowing copies, or the lease runs out.
