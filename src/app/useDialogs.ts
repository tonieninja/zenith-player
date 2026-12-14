import { useEffect, useMemo, useState } from 'react';
import type { ChannelInfo } from '../api/accounts';
import { refreshShelf, useOwnShelf } from '../api/library';
import { TRANSFER_OPEN } from '../api/transfer';
import type { Track } from '../api/youtube';
import type { FolderEdit } from '../components/dialogs/FolderDialog';
import type { PlaylistEdit } from '../components/dialogs/PlaylistEditDialog';
import type { NowPlayingInfo } from '../plugins/types';

export function useDialogs() {
  const [queueOpen, setQueueOpen] = useState(false);
  const [nerdOpen, setNerdOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [keysOpen, setKeysOpen] = useState(false);
  const [pmOpen, setPmOpen] = useState(false);
  // okno przenoszenia muzyki z linkiem, który wklejono; pusty napis otwiera je bez linku
  const [moveLink, setMoveLink] = useState<string | null>(null);
  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    track: Track;
    /** Wiersz listy, w której można zaznaczać. */
    row?: HTMLElement;
    at?: number;
    added?: string[];
    last?: string | null;
  } | null>(null);
  useEffect(() => void refreshShelf(), []);
  useEffect(() => {
    const open = () => setMoveLink((link) => link ?? '');
    window.addEventListener(TRANSFER_OPEN, open);
    return () => window.removeEventListener(TRANSFER_OPEN, open);
  }, []);
  const { collections } = useOwnShelf();
  // inteligentne playlisty układa reguła, więc utworu się do nich nie dodaje
  const libCollections = useMemo(() => collections.filter((c) => !c.rule), [collections]);
  const [tagTrack, setTagTrack] = useState<Track | null>(null);
  const [fileTagsTrack, setFileTagsTrack] = useState<Track | null>(null);
  const [tweakTrack, setTweakTrack] = useState<Track | null>(null);
  const [scrobbleTrack, setScrobbleTrack] = useState<Track | null>(null);
  const [creditsTrack, setCreditsTrack] = useState<Track | null>(null);
  // otwarte okno radia; lista to wykonawcy wybrani na start
  const [radioSeeds, setRadioSeeds] = useState<Track[] | null>(null);
  const [tasteOpen, setTasteOpen] = useState(false);
  const [newCollectionFor, setNewCollectionFor] = useState<Track[] | null>(null);
  const [showOnboarding, setShowOnboarding] = useState(false);

  const [npOpen, setNpOpen] = useState(false);
  const [plEdit, setPlEdit] = useState<PlaylistEdit | null>(null);
  const [fdEdit, setFdEdit] = useState<FolderEdit | null>(null);

  const [logoutAsk, setLogoutAsk] = useState(false);
  const [uploadsAsk, setUploadsAsk] = useState<Track[] | null>(null);
  // otwarte okno wyboru kanału; niepusta lista przyszła już po logowaniu
  const [channelPick, setChannelPick] = useState<ChannelInfo[] | null>(null);
  const [closeAsk, setCloseAsk] = useState(false);

  const [cardInfo, setCardInfo] = useState<NowPlayingInfo | null>(null);

  return {
    queueOpen,
    setQueueOpen,
    nerdOpen,
    setNerdOpen,
    paletteOpen,
    setPaletteOpen,
    keysOpen,
    setKeysOpen,
    pmOpen,
    setPmOpen,
    moveLink,
    setMoveLink,
    ctxMenu,
    setCtxMenu,
    libCollections,
    tagTrack,
    setTagTrack,
    tweakTrack,
    setTweakTrack,
    scrobbleTrack,
    setScrobbleTrack,
    creditsTrack,
    setCreditsTrack,
    fileTagsTrack,
    setFileTagsTrack,
    radioSeeds,
    setRadioSeeds,
    tasteOpen,
    setTasteOpen,
    newCollectionFor,
    setNewCollectionFor,
    showOnboarding,
    setShowOnboarding,
    npOpen,
    setNpOpen,
    plEdit,
    setPlEdit,
    fdEdit,
    setFdEdit,
    logoutAsk,
    setLogoutAsk,
    uploadsAsk,
    setUploadsAsk,
    channelPick,
    setChannelPick,
    closeAsk,
    setCloseAsk,
    cardInfo,
    setCardInfo,
  };
}

export type Dialogs = ReturnType<typeof useDialogs>;
