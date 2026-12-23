const EARLY = 10;
const LONGEST = 90;
const KEEP = 500;

let song = null;
let last = 0;
let moved = false;

zenith.on('track', (track) => {
  song = track.id;
  last = 0;
  const spots = zenith.storage.get('spots') || {};
  // our own jump must not count as yours
  moved = spots[song] !== undefined;
  if (moved) zenith.player.seek(spots[song]);
});

function look({ position }) {
  if (song && !moved && last < EARLY && position > last + 3 && position <= LONGEST) {
    moved = true;
    const spots = zenith.storage.get('spots') || {};
    spots[song] = Math.floor(position);
    const old = Object.keys(spots);
    if (old.length > KEEP) delete spots[old[0]];
    zenith.storage.set('spots', spots);
  }
  last = position;
}

zenith.on('state', look);
zenith.on('tick', look);
