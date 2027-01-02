# Smart play, the mood dial and the party schedule

When nobody has requested anything, DJINN picks songs itself (the auto mix:
a playlist, wild play or radio; see [Playlists and radio](playlists-and-radio.md)).
**Admin > Smart Play** shapes how it picks. It has three tabs: **Smart Play**,
**Party Modes** and **Party Schedule**.

## Learning from the party

Smart play lets the auto mix learn from the party. Songs people request come
up more, and so do other songs by the same artists and in the same genres.
Songs people send away come up less.

![Admin > Smart Play](images/admin-smart-play.webp)

What counts against a song: someone choosing **Skip and play less like this**,
or the room's skip votes sending it away (which counts double). A plain skip
counts for nothing, since it may only mean someone wanted the next song
sooner. Plays and "play less" skips on DJINN GO count too.

On the **Smart Play** tab:

- **Learn from the party for wild play and radio:** on by default. Off, wild
  play is plain random and radio goes by sound alone.
- **Also use it for shuffled playlists:** off by default. When on, songs the
  party likes tend to come earlier in each shuffle, and ones it avoids later.
  Every song still plays once before any repeats, so nothing is left out of
  your playlist.
- **How much it counts:** from Off (0%) to Strong (100%, the default). Lower
  it if the mix keeps leaning on the same favorites.

## DJINN GO: each person's taste

In DJINN GO, each person's own hearts, plays, early skips and **play less**
steer their own wild play and radio, on songs, albums, artists and genres (see
[DJINN GO](djinn-go.md#listening)). It never touches the party's mix. The
**DJINN GO: each person's taste** card sets how:

- **How much it counts:** 100% is as designed, 0% turns it off, 200% doubles it.
- **Early skips count a little:** on by default. Off, only **play less** says no.
- Advanced: **How much it counts in radio** (25% of wild play's, by default),
  **Older listening counts half after** (6 months), and the limits: a song
  can come up at most 8 times as often as an ordinary one and at least 1/20 as
  often. Each level has its own limit too, so one heart on a big genre can't
  swamp everything else.

## The mood dial

Everyone at the party gets a dial on the Playing tab, from **Chill** through
**Easy**, **In between** and **Lively** to **Hype**. The auto mix then favors
songs whose energy fits what the room wants: faster, punchier songs for hype,
calmer ones for chill.

- Each person's setting counts for 40 minutes, then fades out.
- The dial shows what the party as a whole wants, and how many people are
  nudging.
- It works for wild play, radio and shuffled playlists. A playlist playing in
  order keeps its order.
- It uses [sound analysis](your-library.md#sound-analysis) to know each
  song's energy, so songs not analyzed yet aren't moved either way.

On the **Smart Play** tab: **Show the mood dial** (on by default) and **How
much the dial counts** (60% by default). The party schedule can also set
where the dial rests when nobody is nudging it.

## Party modes

A Halloween party and a family BBQ want different music. A party mode says
what a party leans into and what it bans. Make as many as you like ahead of
time on the **Party Modes** tab; one can be on at a time.

![A party mode with its preview](images/admin-party-modes.webp)

To make one, type a name ("Halloween") and tap **Create**. Then, under **Add
Music**, find genres, artists and songs, and for each tap:

- **Lean Into:** the mode plays more of it. **How much of the mix it makes
  up** sets how much: 70% to start with, and at 100% nothing else plays,
  except requests.
- **Ban:** it isn't played, found or requested while the mode is on.

A genre first shows its sub-genres in your library: pick all, some or none of
them. Tap a genre already in the mode to change that.

**Preview** shows songs the mode would play, 50 to start with and up to
1,000. Tap the three dots on one to ban or lean into that song, its artist or
one of its genres; another song takes its place. **Shuffle Again** draws new
ones.

What counts as banned:

- A banned artist's guest spots on other people's songs are banned too.
- A song with several genres is banned when more than 65% of them are. It goes
  by the song's and its album's genres, never by what the AI heard.
- A ban beats a lean.

**Start** a mode there or on the Playlists page:

- The song playing finishes, then the mode's own mix begins, in your room.
- In every room, banned music is skipped in playlists, wild play and radio,
  and waiting requests for it are taken out.
- Search, Discover and genre pages in the party app leave it out, for admins
  too. Searching for something banned says it isn't available at this party.
  The Library's artist, album and song lists still show it, but it can't be
  requested.
- DJINN GO isn't affected.

**End Party** or **Turn Off** turns the mode off. It stays saved for next
time.

Each mode also has its own memory, so what people request at one party doesn't
change what plays at another. Requests, songs played through and skips count
toward the mode that's on, or toward **Everyday** when none is. For each you
can see:

- **What It Learned:** the most favored and most avoided songs, artists and
  genres. The number next to each is how much more (or less) often it comes
  up: 2.0x is twice as often, 0.5x half as often. Artists and genres count for
  less than a song itself.
- **Clear History:** forget what it learned and start fresh. The request log
  keeps its history, and recently played songs still won't repeat too soon.

## Party schedule

The **Party Schedule** tab sets time rules for the evening, like a quiet
playlist until 9, then wild play turned up.

![A party schedule with an example evening](images/admin-schedule.webp)

1. Pick the **Room** (when you have more than one; each room has its own
   schedule) and tick **Follow the schedule**.
2. **Add a Rule**, or **Start from an Example Evening** and change it.
3. For each rule choose the **Days** (or **Every day**), **From** and
   **Until**, and what it does:
   - **Auto mix:** **Leave as it is**, **Wild play (the whole library)**,
     **Recently added**, **Never played**, a [party mode](#party-modes), or a
     playlist. A party mode started this way goes off when its rule ends.
   - **Mood dial rests at:** Chill, Easy, the middle, Lively or Hype.
   - **Set the volume**, if you want it to.
4. **Save**.

As each rule starts, DJINN sets what it says once. Anything changed by hand
afterwards stays until the next rule starts. A rule that ends earlier than it
starts runs past midnight (from 22:00 until 02:00). Times are this computer's.
DJINN remembers which rule it last applied, so a restart doesn't apply it
again; changing a rule applies it again.

## Ending the party

**End Party** on the Playing tab (admins) stops the music in every room,
empties every request queue, switches the auto mix off and turns the
[party mode](#party-modes) off. The song that was
playing isn't counted as skipped.

## Tips

- It learns as the party goes, so a new party mode starts out neutral and gets
  better over a few parties.
- What it learned is reread every couple of minutes while music plays.
  Switching party modes or changing a setting takes effect right away.
- Radio also adjusts within a session on its own, whatever these settings are.
- The **Coming up** list on the Playing tab shows the next few songs the auto
  mix has planned. A request that bumps one puts it back at the front, and a
  big move of the mood dial plans again.
