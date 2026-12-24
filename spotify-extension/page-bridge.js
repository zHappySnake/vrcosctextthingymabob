// Runs in the page's own JS world (manifest "world": "MAIN"), where navigator.mediaSession
// holds Spotify's metadata. The isolated content script can't see that, so copy the bits we
// need onto a data attribute it can read.
(() => {
  const publish = () => {
    const ms = navigator.mediaSession;
    const m = ms?.metadata;
    document.documentElement.dataset.vrcoscMedia = JSON.stringify({
      title: m?.title || "",
      artist: m?.artist || "",
      album: m?.album || "",
      state: ms?.playbackState || "none",
    });
  };
  setInterval(publish, 1000);
  publish();
})();
