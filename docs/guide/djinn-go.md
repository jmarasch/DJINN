# DJINN GO

DJINN GO is your music library for yourself, apart from the party. Each
person signs in on their own phone or computer, picks songs, and they play
there. The DJINN computer only sends the song files; each device does the
playing, so many people can listen at once.

GO has its own address (port 8067), separate from the party's. It only
serves listening: no Admin pages, no queue, no party controls. That makes
it safer to reach from away from home.

## Turning it on

**Admin > DJINN GO**, switch **DJINN GO is on**. The tab then shows the
addresses to open on your home network, such as `http://192.168.1.20:8067`,
and your Tailscale address if this computer runs Tailscale.

![Admin > DJINN GO](images/admin-go.webp)

Who can use it is set per role under **Admin > Users and Roles** (see
[Accounts and roles](accounts-and-roles.md)):

- **Use DJINN GO:** on for Listener when you start.
- **Use GO away from home:** off for Listener. Without it, GO only lets that
  role in from your home network (and Tailscale).
- **GO streams at once:** how many devices can play at the same time.
- **Download songs:** off unless you turn it on.
- **Must use two-step sign-in for GO:** see below.

Admins can always use GO. Admin > DJINN GO > Safety also has a server-wide
**Allow connections from outside the home network** switch. It is off by
default. Both this switch and the role permission must be on for internet
listeners. Tailscale addresses count as home.

## Listening

- **Home** carries on where you left off (on this device or another), and
  shows what you played lately, your playlists, and what's new.
- **Library** is the whole library, like the party app's: browse by
  artist, album, song or genre (as a list or a grid, with the A to Z strip
  and sorting), or type to search. Tapping a song in the big lists plays it,
  then songs like it; in search results, an album or a playlist, the songs
  after it follow. To have a tap add the song to your queue instead, set
  **Your account > Playing > When you tap a song** to play it next or add it
  to the end of the queue (saved on your account, so every device does the same). With nothing
  playing, a tap always plays.
- **The player** along the bottom opens to Now Playing: seek, shuffle,
  repeat (all, or one song), and **Up next**, where you can jump to a song
  or take it out. The next song loads before the current one ends, so
  albums play on with hardly a gap. Lock-screen and headphone buttons work.
- **Lining up songs:** **Play next** goes after the current song and anything
  you lined up earlier, ahead of the rest of the album, playlist or radio, so
  several play in the order you chose them, and shuffle keeps them at the
  front. **Add to end of queue** goes after everything. Up next marks both
  "Added by you", and you can **drag songs by their handle** to change the
  order, or use the arrow keys on it.
- **A song's menu** (the dots): play next, add to the end of the queue, start radio
  from it, like it, add it to a playlist, go to its album or artist, send it
  to the party, or download it if your role allows.
- **Radio** plays songs that sound like the one you start from, and more often
  by that song's artist, and keeps going. Starting it while something plays doesn't interrupt: the radio
  lines up after the current song and anything you added. It leaves out songs you heard in the last few hours and puts ones
  you skipped lately at the end. Without sound analysis, it plays the same
  artist and genre. **Your account > Playing > Radio wanders** sets how far it
  strays: **Close** plays the song's artist about one song in three and stays
  in its genres, **Some** (the default) about one in six, and **Far** about one
  in twelve, going anywhere that sounds like it. The Android app has it in
  **Settings**, and both follow your account.
- **Wild play learns your taste.** What you do counts for the song, its
  album, its artist and its genres: a heart lifts them, a song played through
  lifts it a little, an early skip (under 30 seconds) lowers it a little, and
  **Skip, play less** lowers it a lot. Skip a lot of one artist's songs and
  all their songs come up less, even ones you never heard; heart an artist
  and all their songs come up more. Older listening counts less as time goes
  on. Radio uses the same taste, more lightly, since you chose where it
  starts. Nobody else's listening changes yours, and yours never changes the
  party's. Genre pages have a heart too, which lifts the genre's songs like a
  heart on an artist.
- **Never play a song, artist, album or genre.** The crossed-out heart on an
  artist's, album's or genre's page (or **Never Play This Song**, **Never
  Play This Artist** and **Never Play This Album** in a song's menu) asks if
  you're sure, then wild play, radio and the phone's suggested downloads leave
  all of its songs out. Tick **Don't ask me again** to skip the question on
  that device (turn it back on under **Never played for you**). On the player,
  the crossed-out heart sits at the far end of the buttons below the song, so
  it isn't hit by accident: it pauses the song and asks whether to never play
  the song, its album or its artist again; choosing one stops the song, takes
  everything that matches out of your queue and plays the next song. A genre
  counts by the song's own genre tag and its album's. You can still find and
  play them yourself, and lists and search show the crossed-out heart in
  place of the heart. Tap it to play it again, or see everything in **Your
  account > Never played for you** (in the Android app, **Settings**). Only
  you are affected; the party plays as before.
- **Your music:** your liked songs, albums, artists and genres (the heart), your
  playlists, and your history. Share a playlist with other GO listeners if
  your role allows it.
- **Apart from the party:** your own listening never changes what the party
  learns, and requests are made in the party app.
- **Even volume:** when ReplayGain is on for the party (Admin > Audio), GO
  applies the same levels on your device.
- **Lyrics:** when a song has lyrics, Now Playing shows them, and timed
  lyrics light up line by line. The **Lyrics** button fills the screen with
  them.
- **Your Year:** under Library, **Your Year** sums up your listening on GO
  this year: hours listened, plays, different songs, songs you asked for at
  the party, your top songs and artists, your busiest month and your first
  song of the year. The Android app has it on Home.
- **Equalizer:** **Account > This Device > Equalizer** shapes the sound for
  your own listening on that device, with presets (Flat, Bass Boost, Vocals,
  Rock, Electronic, Bright) or your own settings on 12 bands. It doesn't
  change what the party hears. On iPhones and iPads, music may stop when the
  screen locks while the equalizer is on. The Android app has it under
  **Settings > Equalizer**, saved per phone.
- **Save data:** **Account > This Device** can play smaller MP3 copies on
  that device, when converting is on (see [Converting](#converting)).

![DJINN GO's home on a phone](images/go-home.webp)

![Your Year in DJINN GO](images/go-year.webp)

## On your phone

**Finding your music:** the library lists artists, albums and songs. Each can be
sorted, including by **Recently added**, in the app, in GO on a computer (under
Search) and on the party page. Scroll down and the options move out of the way;
start scrolling back up and they return, with a button to jump to the top.

![Your liked songs in DJINN GO](images/go-library.webp)

**Getting there:** in GO on a computer, **Account > Open on your phone**
shows a QR code for GO's address; scan it with the phone's camera. If
Chrome on Android won't open it (ERR_TOO_MANY_RETRIES), allow Chrome's
**Nearby devices** permission in the phone's settings.

**Getting the Android app:** your server carries it. Open GO on an Android phone
and choose **Get the Android app** (on the sign-in page, or under Account), or scan
the QR code in Admin > DJINN GO with the phone's camera. Android asks you to allow the
install and may warn about where it came from. After that, the app offers new
versions itself when your server has one, and Android checks each is signed by the
same people. Admin > DJINN GO and the download show a SHA-256 checksum, worth comparing
on a network you don't trust, since that first download can't check itself. It's
also on each release on GitHub.

**The Android app** is DJINN GO's own app, for Android 7 and newer. On top of
what the web player does, it can:

- **Keep music on the phone.** Download a song from its menu, or a whole album,
  artist or playlist, or everything you like. **Keep downloaded** on a playlist
  or on Liked also downloads songs added later. **Smart cache** keeps what you
  play most and like, on Wi-Fi while charging. All of it needs the role's
  **Download songs** permission.
- **See your downloads.** **Your Music > On Phone** shows the space used and
  free, and above the songs what's waiting, what didn't work and why, with
  **Try again**. Downloads carry on by themselves after a lost connection.
- **Go offline.** See **Offline mode** below.
- **Save space.** FLAC and WAV songs become MP3s of about 128 kbit/s on the way
  to the phone, if converting is on for your account (below). Settings in the
  app can choose another rate or full quality. Without converting they stay at
  full size, and a large download says so first.
- **Use a song as a sound.** A song's menu saves it as an alarm, ringtone or
  notification sound, which you then choose in Clock or the phone's sound
  settings. It works with no connection and with the app closed. DJINN GO isn't
  listed among the music services inside Google's Clock; those are Google's
  partners only.
- **Show visuals.** Tap the cover on Now Playing to move through the styles:
  bars, ring, wave, mirror, spectrogram, scope, mountain, VU meters, circle,
  particles, terrain, flyover, warp, tunnel, plasma, kaleidoscope, nebula and
  stars. **Visuals** or **full screen** fills the screen and keeps it on, in
  either direction; tap for controls, or let the styles change by themselves.
  They react to the song's bass, mids, treble and beats. If they seem early or
  late, **Settings > Visuals > Timing** lines them up with what you hear.
- **MilkDrop on the phone.** After the styles come DJINN's own MilkDrop
  presets and every preset installed on the server (Admin > Visualizers), with
  the textures they draw with, the same as node screens show. The app keeps
  copies of the installed ones, so they draw away from home too, and fetches
  changes each time it opens. A preset this phone can't draw is left out, and
  Settings can try it again. MilkDrop works the phone harder than the other
  styles, so it uses more battery.
- **Work with the rest of the phone:** lock screen and headset buttons, a home
  screen widget, voice requests, Android Auto, and Cast to a Chromecast or
  Google TV.

To sign in, choose your server from the list the app finds on your network.
On a network with several, go by the name set under Admin > DJINN GO (**Server name**).
If yours isn't listed (some networks block this, and Admin > DJINN GO can turn it off),
scan the QR code above or type the address from Admin > DJINN GO. Anyone on a network
can give a computer any name, so only sign in to a server you recognize.
Android may ask about **nearby devices**; that's how newer Android lets an app
reach a computer on your home network. 
**In the car:** Android Auto only shows apps from the Play Store unless told
otherwise, and DJINN GO isn't on it, so it won't appear on the car's screen until
you allow it:

1. On the phone, open **Settings > Connected devices > Connection preferences >
   Android Auto**.
2. Scroll to the bottom and tap **Version** about 10 times, then accept the
   developer mode prompt.
3. Open the **⋮** menu at the top right, choose **Developer settings**, and turn
   on **Unknown sources**.
4. Unplug from the car and connect again. If DJINN GO still isn't on the car's
   screen, turn it on under **Customize launcher** on the same Android Auto page.

Sign in on the phone first; the car uses whichever server the phone is on. Android
Auto draws the screen itself, so the app's full screen view and visuals don't appear
in the car.

**Encryption** is on unless an admin turns it off (Admin > DJINN GO > **Safety**), with
nothing to set up: the server makes its own certificate. The app uses it for
everything, remembers it, and warns if it ever changes. To check you've reached
the right server the first time, compare the security code in the app with Admin > DJINN GO, or scan the QR code, which checks for you. Browsers can use it too by opening
an address with `https://`, but they warn that no authority vouches for it, so
they keep working with `http://` as well. Cast devices still get songs
unencrypted, since they won't accept this kind of certificate, and so do other
phone apps unless they're told to use `https://` and accept it. If the server is
moved to another computer, copy the `tls` folder beside its database, or the app
will warn that the certificate changed.

**Offline mode** is for places where mobile data is slow or expensive. Download
your music on Wi-Fi, then turn on **Offline mode** on Home or in Settings. Until
you turn it off:

- GO uses no data. Anything still downloading or streaming stops.
- Home, Library, Liked, Playlists, search, wild play and radio work from the
  songs on the phone, with their covers and lyrics. So does Android Auto.
- Songs in the queue that aren't on the phone are skipped.
- Casting, your history and anything else that needs the server is off.
- What you play and like is saved, and reaches the server when you go back
  online. Waiting downloads carry on then too.

**Settings > Go offline on mobile data** does this by itself whenever the phone
leaves Wi-Fi, and goes back online when it returns. It's off until you turn it
on. Another phone's hotspot counts as mobile data.

If your server locks or deletes songs after too long away, Settings shows the
date, and GO warns you in the last few days.

**What happens to kept songs** is the admin's choice, under Admin > DJINN GO > **Songs
kept on devices**:

- **Signing out** deletes them, or keeps them locked until you sign back in.
- **Too long without reaching the server** (30 days unless changed) locks them
  until the phone reconnects, deletes them, or does nothing. The app learns the
  rules each time it reaches the server, and follows them while it's away.
- **A role losing the download permission** deletes them, for that server only.

The phone can use several servers, each with its own sign-in. **Settings > Other
servers** moves between them without signing out. Songs belong to one account on
one server, so being on another server, or someone else signing in, leaves them
alone: time away is counted for each server, and they're there when you come
back. Removing a server from that list deletes what was kept for it.

**Your Music > On Phone > All servers** lists everything on the phone from every
server, and plays it whichever server you're on, as long as that server's rules
allow it. Songs from a server you've signed out of, or that's been out of reach
past its limit, stay locked and are counted at the top. The car's **On this phone**
list shows the same songs. Those songs can't be cast, and their covers don't show
unless you're on their server. Plays reach their server the next time you use it.

A locked song stays on the phone but won't play. Locking is the app refusing to
play it, not encryption. If a phone has been away long enough for its sign-in to
end, signing in again unlocks its songs.

**Install it as an app:** open GO in your phone's browser, then use
**Add to Home Screen** (Safari: the Share button; Chrome: the menu). It
opens full screen with its own icon, and keeps playing with the screen off.

**Or use a Subsonic app.** GO speaks the Subsonic API, so many music apps
work with it, with offline downloads (when your role allows downloads),
CarPlay and Android Auto:

- Android: Symfonium, DSub, Ultrasonic, Tempo
- iPhone: play:Sub, Amperfy, Substreamer
- Computers: Feishin, Sonixd

In GO, **Account > Phone apps > Make an app password**. In the app, add a
Subsonic (or OpenSubsonic) server with GO's address, your username, and
that app password. The app password only works in these apps, never to sign
in to DJINN, and it skips two-step sign-in, so keep it to your own devices.
Making one asks for your password, and it's only shown then, so copy it right
away. Make a new one (or remove it) any time and apps using the old one stop
working. Changing your password removes it too. Likes, playlists, history and "carry on" are shared between the
apps and GO's page. Apps get the original files, whatever quality they ask
for.

### Music Folder

GO for Android can also play music files that are already on your phone. In
**Settings > Music Folder**, tap **Choose Folder** and pick the folder they're
in; the folders inside it count too. GO reads the songs' titles, artists and
covers, which takes a minute or two for a large folder the first time.

- **Library > Music Folder** has its artists, albums, songs, liked songs and
  playlists, apart from the server's. Searches show them under their own
  heading, and Android Auto has a **Music Folder** too.
- They play without using data, in offline mode too, and never lock.
- Songs without tags go by their names and folders, such as
  `Artist/Album/01 - Title.mp3`.
- Lyrics come from the song file, or from a `.lrc` file beside it with the same
  name.
- Hearts, playlists and what you played stay on the phone. The server isn't
  told about these songs, so they can't go to a Chromecast.
- GO looks for new and removed songs each time you open it, or with **Look for
  New Songs**.

Android doesn't let apps use all of its **Download** folder or the phone's top
folder. Make a folder inside **Music** instead.

**No server at all?** Tap **Use Without a Server** on the first screen, or in
**Settings > Music Folder** if you're signed in. GO is then a player for your
Music Folder: no sign-in, and it never connects to anything. **Settings >
Connect to a Server** goes back, and a server you were signed in to still knows
you. New versions of the app come from a server, so without one it doesn't
update itself.

## Submitting music

Roles with **Submit music** see **Submit music** under Your music in GO. Pick
song files (MP3, FLAC, M4A with AAC, Ogg Vorbis or WAV: the formats DJINN plays) and they upload one by one.

- DJINN checks each one is audio it can play, reads its tags, and refuses
  a file that was sent before.
- A song that looks like one the library already has (same title, artist
  and length) is marked as a likely duplicate.
- With **Submitted music goes straight in**, songs join the library at once,
  except likely duplicates, which wait for you. Otherwise each one waits.
- **Reviewing:** Admin > DJINN GO > **Submitted music** lists what's waiting, with
  its tags and a player. **Add to library** or **Turn down** (with a note
  for the sender; the file is deleted). Senders see what happened to each
  song under Submit music, and can take back one still waiting.
- **Where they go:** approved songs move into one folder just for uploads
  (`Uploaded music` next to DJINN's database, or a folder you pick), sorted
  into Artist/Album folders. It becomes a library folder the first time.
  DJINN never writes to your other music folders.
- **Size:** files up to 15 MB by default, enough for a long song as a
  high-quality MP3. Lossless files (FLAC, WAV) are often bigger; raise the
  limit under Submitted music to allow them.

## Formats

Devices play the files as they are. MP3, AAC (M4A), FLAC and WAV play in
every current browser. Ogg files may not play on older iPhones, and ALAC
only on Apple devices. GO tells you when your device can't play a song.

## Converting

Off unless you turn it on, under Admin > DJINN GO > **Converting**. Then DJINN
makes MP3 copies:

- for a device that can't play a song's format (GO asks for one by itself);
- for people who turn on **Save data** under Account in GO, to use less
  mobile data;
- for phone apps that ask for a lower quality (or for MP3).

Downloads are always the original file. Pick the quality (192 kbit/s is
good), how many songs convert at once (1 keeps the party smooth on most
computers), and how much space the copies may use; the oldest go first.
Each song is converted once and kept, so only the first play waits a few
seconds. Roles choose who can use it with **Have songs converted**.

## Two-step sign-in

With two-step sign-in, signing in asks for a 6-digit code from an
authenticator app on your phone after the password, so a stolen password
isn't enough.

![DJINN GO's Account page](images/go-account.webp)

- **Turn it on for yourself:** in the party app, **Menu > Your Account**, or in GO under **Account**. Scan
  the QR code with an authenticator app (Google Authenticator, Microsoft
  Authenticator, 1Password, Bitwarden and others), type the code, and save
  the recovery codes somewhere safe. Each recovery code works once if you
  lose your phone.
- **Require it:** per role with **Must use two-step sign-in for GO**, and
  for admins under Admin > DJINN GO > Safety. People who need it set it up the
  first time they open GO.
- **New phone, or turning it off:** both ask for your password and a code
  from the app (a recovery code works too), so a stolen password can't
  take your second step over.
- **Lost phone and codes:** an admin can **Turn off two-step** for that
  account under **Admin > Users and Roles**.

Once it's on for an account, every sign-in asks for a code, on the party
address too.

## Safety

- **Lockouts:** five wrong passwords for an account lock it for 15
  minutes; twenty from one address lock that address.
- **Sign-in log:** **Admin > Sign-In Log** lists every sign-in and failed
  try, with the address and device, for 90 days.
- **Devices:** everyone can see where they're signed in and sign devices
  out under **Your Account**. Sessions end after 30 days unused.
- **Song links** are private and expire after a few hours.
- **Passwords** need at least 8 characters and can't be common ones.

## Using GO away from home

Your home router keeps the internet out. There are three ways to let
yourself and your listeners in, safest first.

### Tailscale (recommended)

[Tailscale](https://tailscale.com) is a free app that links your devices
into a private network, wherever they are. Nothing is opened to the
internet, and it works even when your internet provider blocks incoming
connections.

1. Install Tailscale on the DJINN computer and sign in.
2. Install it on your phone (and each listener's) and sign in to the same
   Tailscale network. To add other people, invite them from the Tailscale
   admin console, or share the DJINN computer with them.
3. Admin > DJINN GO shows the Tailscale address, like `http://100.101.102.103:8067`.
   Open it on the phone.

Tailscale addresses count as home, so roles without **Use GO away from
home** work over Tailscale too. Turn that permission on only for people
coming in some other way.

### Cloudflare Tunnel

A [Cloudflare Tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/)
gives GO a public `https://` address on your own domain, with no router
changes, and listeners don't install anything. You need a free Cloudflare
account and a domain on Cloudflare.

1. Install `cloudflared` on the DJINN computer and create a tunnel, with a
   public hostname (like `music.example.com`) pointing to
   `http://localhost:8067`.
2. In Admin > DJINN GO > Safety, set **Trusted proxies** to `127.0.0.1` and save.
   DJINN then sees each visitor's real address, so lockouts and the
   home-network check work. Without it, every visitor through the tunnel
   counts as away from home.
3. Turn on **Allow connections from outside the home network** and **Use GO
   away from home** for the roles that should get in, and consider requiring
   two-step sign-in for them.

### Port forwarding

When the admin turns on **Allow connections from outside the home network**
and a listener's role has **Use GO away from home**, GO accepts direct
connections. Forward TCP port 8067 on your router to the DJINN computer's LAN
IP on port 8067; the Admin page shows the exact `IP:PORT`. The DJINN GO app
encrypts these connections with the server's own certificate. In a browser,
open the address with `https://` and accept the warning.

Away from home, signing in over plain HTTP is refused, because passwords, app
passwords, and music would travel without encryption. If you need it anyway,
for example for a Subsonic app that can't accept the certificate, Admin > DJINN GO
has **Also allow unencrypted connections from outside**. A trusted HTTPS proxy,
below, is the better answer.

### Recommended HTTPS setup

For an encrypted public address, run an HTTPS reverse proxy such as
[Caddy](https://caddyserver.com/docs/) on the DJINN computer. Register a DNS name, such as `music.example.com`,
and point its A record at your router's public IPv4 address. Add this site
to Caddy's configuration, replacing the name and GO port as needed:

```caddyfile
music.example.com {
    tls {
        issuer acme {
            disable_http_challenge
        }
    }
    reverse_proxy 127.0.0.1:8067
}
```

Caddy obtains and renews the HTTPS certificate using the TLS challenge on
port 443. If your public IP changes, keep the DNS record updated with a
dynamic DNS service. In Admin > DJINN GO > Safety,
enter the public hostname, set **Trusted proxies** to `127.0.0.1`, and turn
on **Allow connections from outside the home network**. Give the relevant
roles **Use GO away from home**. Caddy must be running on this computer and
listening on TCP 443.

For HTTPS, you can then:

- Turn on **Use UPnP to forward HTTPS on the router**. DJINN asks a local
  UPnP-IGD router to map public TCP 443 to Caddy on this computer. It checks
  that the router has a public WAN address, DNS points there, and a valid
  HTTPS certificate serves the hostname. The mapping lasts one hour and is
  renewed while the option stays on. DJINN removes it when you turn the
  option off; if removal fails, the lease expires on its own.
- Leave UPnP off and set up your router manually to forward TCP 443 to the
  DJINN computer's LAN IP on TCP 443. The Admin page shows the address.

UPnP is offered only for the HTTPS setup; it will not forward HTTP port
8067. If the router reports a private or carrier-grade NAT WAN address,
incoming port forwarding cannot
work until your provider gives you a public address. Tailscale or
Cloudflare Tunnel still work in that case.

## Settings file

GO listens on `0.0.0.0:8067`. To change it, add this to `config.toml`:

```toml
[go]
listen = "0.0.0.0:8067"
```
