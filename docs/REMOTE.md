# Phone remote

Turn on _Plugins → Control and remote → Phone remote_. You get an address like `http://192.168.x.x:8765/`
(or `http://zenith.local:8765/`) and a QR code. Open it on your phone on the same network and pair it once.

From the phone you can play, skip, like, seek and change the volume, and see the queue, live lyrics and search.
Add the page to your home screen and it opens like an app.

- Only local addresses get an answer, and a phone has to be paired before it can do anything.
- On Windows tick the firewall option at the end of the installer or use the button in the plugin. On Linux open
  the port yourself, for example `sudo ufw allow 8765/tcp`.
- With the plugin off there's no server at all.
- At school or in a hotel the network is often marked Public or blocks devices from seeing each other, see
  [Problems](TROUBLESHOOTING.md).
