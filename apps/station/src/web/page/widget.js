// SPDX-License-Identifier: MPL-2.0
// For other websites. Turns links like this one into widgets of the station:
//   <a href="https://station.example/widget/player?f=7090&m=LSB" data-perfect-sdr>Our net on 7090 kHz</a>
//   <script async src="https://station.example/widget.js"></script>
// The link stays if the station is off, or if the website removes scripts. Nothing is stored and nothing else is loaded.

(() => {
  const home = new URL(document.currentScript.src).origin;
  const HEIGHTS = { receiver: 640, player: 232, card: 260, activity: 200, decodes: 620, event: 150, map: 330 };
  const frames = new Map();

  function grow(link) {
    let to;
    try {
      to = new URL(link.href);
    } catch {
      return;
    }
    const kind = to.pathname.split("/").pop();
    if (to.origin !== home || !(kind in HEIGHTS) || link.dataset.perfectSdr === "done") return;
    link.dataset.perfectSdr = "done";
    const frame = document.createElement("iframe");
    frame.src = to.href;
    frame.title = link.textContent.trim() || "Perfect SDR";
    frame.allow = "autoplay; clipboard-write";
    // A browser would throw it out if it had no size until it is there.
    frame.style.cssText = `width:100%;max-width:${link.dataset.width || (kind === "receiver" ? "none" : "460px")};`
      + `height:${parseInt(link.dataset.height) || HEIGHTS[kind]}px;border:0;border-radius:14px;color-scheme:light`;
    const show = () => {
      link.after(frame);
      // Without a place it could not say how high it is.
      Object.assign(frame.style, { position: "absolute", visibility: "hidden" });
      frames.set(frame, link);
      // Whoever does not answer is off, or this website may not show it.
      setTimeout(() => frame.style.visibility && frame.remove(), 15000);
    };
    // Only what comes into view is loaded.
    if (!("IntersectionObserver" in window)) return show();
    const watch = new IntersectionObserver((all) => {
      if (!all.some((e) => e.isIntersecting)) return;
      watch.disconnect();
      show();
    }, { rootMargin: "400px" });
    watch.observe(link);
  }

  addEventListener("message", (e) => {
    const height = e.origin === home && e.data?.perfectSdr;
    if (!(height > 0)) return;
    for (const [frame, link] of frames) {
      if (frame.contentWindow !== e.source) continue;
      Object.assign(frame.style, { position: "", visibility: "", display: "block" });
      link.style.display = "none";
      if (!frame.src.includes("/widget/receiver")) frame.style.height = Math.min(Math.ceil(height), 2000) + "px";
    }
  });

  const look = () => document.querySelectorAll("a[data-perfect-sdr]").forEach(grow);
  look();
  // The links may stand behind the script.
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", look);
})();
