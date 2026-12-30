# ![Phone remote](../assets/docs/remote.webp)

1. Turn on _Settings → Devices and controls → Phone remote_.
2. Scan the QR code with a phone on the same network, or open the address shown there (`http://192.168.x.x:8765/` or
   `http://zenith.local:8765/`).
3. Pair it. Once per phone.

Play, skip, like, seek, volume, search, queue and live lyrics. Add the page to your home screen to get an icon.

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/docs/remote-still.webp">
    <source type="image/avif" srcset="../assets/docs/remote-loop.avif">
    <img src="../assets/docs/remote-still.webp" width="838" alt="The remote on a phone controlling Zenith: pause, next song and volume">
  </picture>
</p>

## Firewall and network

- Windows: tick the firewall option at the end of the installer, or use the button in the remote's options
- Linux: if ufw or firewalld is on you need to open the port. Zenith shows the command, e.g. `sudo ufw allow 8765/tcp`
- School and hotel Wi-Fi is often marked Public or blocks devices from seeing each other, see
  [Troubleshooting](TROUBLESHOOTING.md#the-phone-remote-cant-connect)
- With the remote off, no server is running

## Pairing and security

- Only local addresses get an answer. A phone needs the QR code or the PIN before it can do anything
- QR link on: only paired phones get in. QR link off: only the PIN counts, so changing it disconnects everyone. Without a PIN the
  one-time QR link stays on
- A phone you haven't used for 90 days has to pair again
- The page is plain HTTP, since browsers don't accept a certificate for a home address. The PIN, the QR code and the phone's key are
  never sent. The phone uses them to sign a one-time number from Zenith. Commands and what's playing are encrypted
- A short PIN can be worked out from recorded traffic. On a network you don't trust, keep the QR link on

## Over the internet

Turn on _Over the internet_ under the phone remote and scan the second QR code. It opens `zenithplayer.me/remote/`, which talks to
Zenith through an [ntfy](https://ntfy.sh) server.

- AES-256-GCM between your computer and phone. The key is in the part of the link after `#`, which browsers don't send. The relay
  sees your IP address and random topic names
- You get the current song, the next few and search. No lyrics and no full queue
- ntfy.sh allows about 250 messages a day per address, so Zenith only sends the state while the page is open and something changed. You
  can set your own ntfy server in _Settings → Devices and controls → Play Anywhere_
- _New link_ changes the key, old links stop working
- The page removes the key from the address bar, so it doesn't end up in browser history. Except on iPhone, where the home screen icon
  is made from that address
- _Continue on this phone_ opens the song in YouTube at the same second and pauses Zenith

## Play Anywhere

Moves the current song between computers.

Copy the code from _Settings → Devices and controls → Play Anywhere_ and paste it into Zenith on the other computer, with both running.
The cast menu then has _Continue on …_ and _Take over from …_. The song, the position and the next few songs move over, and the first
computer pauses. Local files don't move.

Every computer with the code can see the current song and the next few, and pause the others. Only link your own. If you sell or lose one,
press _New code_ and paste it in the rest, the old code stops working. A code from someone with their own ntfy server changes the server for
Play Anywhere only, not for the phone remote.

[All docs](README.md)
