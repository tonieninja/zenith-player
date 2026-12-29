# ![Phone remote](../assets/docs/remote.webp)

Turn on _Settings → Devices and controls → Phone remote_. You get an address like `http://192.168.x.x:8765/`
(or `http://zenith.local:8765/`) and a QR code. Open it on your phone on the same network and pair it once.

From the phone you can play, skip, like, seek and change the volume, and see the queue, live lyrics and search.
Add the page to your home screen and it opens like an app.

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/docs/remote-still.webp">
    <source type="image/avif" srcset="../assets/docs/remote-loop.avif">
    <img src="../assets/docs/remote-still.webp" width="838" alt="A phone in front of the Zenith window. A tap on the phone pauses the song in the window, another one plays it, and a drag changes the volume">
  </picture>
</p>

## Pairing

- Only local addresses get an answer, and a phone has to be paired with the QR code or know the PIN before it
  can do anything. Without a PIN the one-time QR link stays on.
- With the QR link on only paired phones get in; with it off only the PIN counts, so changing the PIN cuts everyone
  off. A phone you haven't used for 90 days has to pair again.

## On your own network

- On Windows tick the firewall option at the end of the installer or use the button in its options. On Linux
  Zenith shows the command to open the port when ufw or firewalld is on, for example `sudo ufw allow 8765/tcp`.
- At school or in a hotel the network is often marked Public or blocks devices from seeing each other, see
  [Problems](TROUBLESHOOTING.md).
- With the remote off there's no server at all.

## What is encrypted

The page runs over plain HTTP, because browsers don't accept a certificate for a home address. The PIN, the QR
code and the phone's key are never sent: the phone signs a one-time number from Zenith with them, so someone
listening on the same Wi-Fi gets nothing to log in with. What's playing and the commands are encrypted too. A short
PIN can be worked out from a recording of that traffic, so on a network you don't trust keep the QR link on.

## Over the internet

Switch on _Over the internet_ under the phone remote and scan the second QR code. It opens
`zenithplayer.me/remote/`, which talks to Zenith through an [ntfy](https://ntfy.sh) server instead of your
network.

- Commands and the player state are encrypted with AES-256-GCM on your computer and phone. The key sits in the
  part of the link after `#`, which the browser never sends to any server. The relay sees your IP address and
  random topic names.
- Lyrics and the long queue stay at home; the phone sees the song, a few next ones and search.
- ntfy.sh takes about 250 messages a day from one address, so Zenith only sends the state while the phone page
  is open and something changed. You can set your own ntfy server in _Settings → Devices and controls → Play Anywhere_.
- _New link_ changes the key, and phones with the old link stop working.
- The page takes the key out of the address bar once it's open, so it doesn't stay in the browser history. On an
  iPhone it stays, because the home-screen icon is made from that address.
- _Continue on this phone_ opens the song in YouTube at the same second and pauses Zenith.

## Play Anywhere

In _Settings → Devices and controls → Play Anywhere_ copy this computer's code and paste it into Zenith on your other computer, with
both open. After that the cast menu has _Continue on …_ and _Take over from …_: the song, the second it's at and
the next few songs move to the other computer, and the first one pauses. Songs from your own files stay where
they are.

Every computer with the code is trusted the same: it can see the current song and the next few, and pause the
others. So link only your own computers. If you sell one or lose it, press _New code_ and paste the new code in the
ones you keep; the old code stops working. A code from someone with their own ntfy server changes the server only
for Play Anywhere, not for the phone remote.

[All documents](README.md)
