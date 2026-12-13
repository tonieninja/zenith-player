import { BROWSE_PARAMS_SEP, moodBrowse } from './ids';

export function moodBrowseIdFor(categoryId: string): string | null {
  // kategorie pobrane na żywo i chipy Głównej mają za id samo zapytanie
  if (categoryId.includes(BROWSE_PARAMS_SEP)) return categoryId;
  const hit = [...MOODS_AND_MOMENTS, ...GENRES].find((c) => c.id === categoryId);
  return hit ? hit.browseId : null;
}

export const MOODS_AND_MOMENTS = [
  {
    id: 'chill',
    title: 'Chill',
    browseId: moodBrowse('ggMPOg1uX1JOQWZFeDByc2Jm'),
    color: '#4285F4',
  },
  {
    id: 'christmas',
    title: 'Christmas',
    browseId: moodBrowse('ggMPOg1uX280STVTNVQwRGZ0'),
    color: '#0F9D58',
  },
  {
    id: 'commute',
    title: 'Commute',
    browseId: moodBrowse('ggMPOg1uX044Z2o5WERLckpU'),
    color: '#F4B400',
  },
  {
    id: 'energize',
    title: 'Energize',
    browseId: moodBrowse('ggMPOg1uX2lRZUZiMnNrQnJW'),
    color: '#F4B400',
  },
  {
    id: 'feelgood',
    title: 'Feel good',
    browseId: moodBrowse('ggMPOg1uXzZQbDB5eThLRTQ3'),
    color: '#0F9D58',
  },
  {
    id: 'focus',
    title: 'Focus',
    browseId: moodBrowse('ggMPOg1uX0NvNGNhWThMYWRh'),
    color: '#9C27B0',
  },
  {
    id: 'gaming',
    title: 'Gaming',
    browseId: moodBrowse('ggMPOg1uX3NmUVV4Vzl3WGQ0'),
    color: '#009688',
  },
  {
    id: 'party',
    title: 'Party',
    browseId: moodBrowse('ggMPOg1uX2w1aW1CRDFTSUNo'),
    color: '#9C27B0',
  },
  {
    id: 'romance',
    title: 'Romance',
    browseId: moodBrowse('ggMPOg1uX1JCQnB2QXVYVEIz'),
    color: '#DB4437',
  },
  { id: 'sad', title: 'Sad', browseId: moodBrowse('ggMPOg1uX3NISTh4UmtWcFgz'), color: '#607D8B' },
  {
    id: 'sleep',
    title: 'Sleep',
    browseId: moodBrowse('ggMPOg1uX1MxaFQ3Z0JMZkN4'),
    color: '#673AB7',
  },
  {
    id: 'workout',
    title: 'Workout',
    browseId: moodBrowse('ggMPOg1uXzIxYkNac21YZ2Z0'),
    color: '#FF5722',
  },
];

export const GENRES = [
  {
    id: 'african',
    title: 'African',
    browseId: moodBrowse('ggMPOg1uX0UzWGxlRE5jMDVk'),
    color: '#0F9D58',
  },
  {
    id: 'arabic',
    title: 'Arabic',
    browseId: moodBrowse('ggMPOg1uX3VOQWxsblVZTFNE'),
    color: '#FF9800',
  },
  {
    id: 'autumn',
    title: 'Autumn',
    browseId: moodBrowse('ggMPOg1uXzl4dDJmbUJXVGVU'),
    color: '#795548',
  },
  {
    id: 'blues',
    title: 'Blues',
    browseId: moodBrowse('ggMPOg1uX2NXUkgxdW0zUHJp'),
    color: '#2196F3',
  },
  {
    id: 'bollywood',
    title: 'Bollywood & Indian',
    browseId: moodBrowse('ggMPOg1uX0JrcUJGUHhxaTFV'),
    color: '#9C27B0',
  },
  {
    id: 'classical',
    title: 'Classical',
    browseId: moodBrowse('ggMPOg1uX1N4VmduTmdUR3dm'),
    color: '#E0E0E0',
  },
  {
    id: 'country',
    title: 'Country & Americana',
    browseId: moodBrowse('ggMPOg1uX1RXcFlyZEpRb1d3'),
    color: '#2196F3',
  },
  {
    id: 'dance',
    title: 'Dance & electronic',
    browseId: moodBrowse('ggMPOg1uX1NPTld3SDN3WGs4'),
    color: '#00BCD4',
  },
  {
    id: 'decades',
    title: 'Decades',
    browseId: moodBrowse('ggMPOg1uX1V4cTVVT0JjY0xI'),
    color: '#4CAF50',
  },
  {
    id: 'family',
    title: 'Family',
    browseId: moodBrowse('ggMPOg1uXzMyY3J2SGM0bVh5'),
    color: '#03A9F4',
  },
  {
    id: 'folk',
    title: 'Folk & acoustic',
    browseId: moodBrowse('ggMPOg1uXzBTRFBmQ3N4b0R6'),
    color: '#00E676',
  },
  {
    id: 'hiphop',
    title: 'Hip-hop',
    browseId: moodBrowse('ggMPOg1uX2E4aVJuU05GOVQ0'),
    color: '#FF5722',
  },
  {
    id: 'indie',
    title: 'Indie & alternative',
    browseId: moodBrowse('ggMPOg1uX21NWWpBbU01SDgy'),
    color: '#9E9E9E',
  },
  {
    id: 'jpop',
    title: 'J-Pop',
    browseId: moodBrowse('ggMPOg1uXzAwSjVITDBZckJR'),
    color: '#E91E63',
  },
  { id: 'jazz', title: 'Jazz', browseId: moodBrowse('ggMPOg1uX3lPcDFRaE9wM1BS'), color: '#3F51B5' },
  {
    id: 'kpop',
    title: 'K-Pop',
    browseId: moodBrowse('ggMPOg1uX0JrbjBDOFFPSzJW'),
    color: '#AB47BC',
  },
  {
    id: 'latin',
    title: 'Latin',
    browseId: moodBrowse('ggMPOg1uX29wWTRjMHV1dWN5'),
    color: '#FFC107',
  },
  {
    id: 'mandopop',
    title: 'Mandopop & cantopop',
    browseId: moodBrowse('ggMPOg1uX2hXVUQwc0JTNXlE'),
    color: '#F44336',
  },
  {
    id: 'metal',
    title: 'Metal',
    browseId: moodBrowse('ggMPOg1uXzdlSXhKZ0hMV1Z4'),
    color: '#9E9E9E',
  },
  { id: 'pop', title: 'Pop', browseId: moodBrowse('ggMPOg1uX1BmNzc2V2p0YXJ5'), color: '#E040FB' },
  {
    id: 'rnb',
    title: 'R&B & soul',
    browseId: moodBrowse('ggMPOg1uX2JxQ2hxc2J5UFhR'),
    color: '#7E57C2',
  },
  {
    id: 'reggae',
    title: 'Reggae & caribbean',
    browseId: moodBrowse('ggMPOg1uX1JUc2lFcDFuUUth'),
    color: '#FFEB3B',
  },
  { id: 'rock', title: 'Rock', browseId: moodBrowse('ggMPOg1uXzJKTm5jUEZ5Uzlu'), color: '#F44336' },
  {
    id: 'soundtracks',
    title: 'Soundtracks & musicals',
    browseId: moodBrowse('ggMPOg1uX2tWZXBsRm05cHNR'),
    color: '#00BCD4',
  },
];
