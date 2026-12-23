const SHORTEST = 60;
let fresh = false;

zenith.on('track', () => {
  fresh = true;
});

// the length is known a moment after the track starts, so it's checked once per track here
zenith.on('state', ({ playing, position, duration }) => {
  if (!fresh || !playing || !(duration > 0)) return;
  fresh = false;
  if (duration < SHORTEST && position < 5) zenith.player.next();
});
