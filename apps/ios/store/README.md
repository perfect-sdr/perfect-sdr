# App Store pictures

- [`build.js`](build.js) puts pictures of the app into a frame with a title, in the sizes Apple asks for. Its first lines say how to start it.
- [`shots.json`](shots.json) has the titles, the order, the colors and the sizes.
- [`sstv_radio.py`](sstv_radio.py) is a made-up network radio that sends the test card [`card.png`](card.png) as SSTV, so that the
  picture on the SSTV screen is really decoded by the app.

Take the pictures from the app on a computer, in a window as large as the screen without the clock at the top and the
home bar at the bottom: 1290x2517 at scale 3 for the iPhone, 2752x1976 at scale 2 with `PERFECT_SDR_IPAD=1` for the iPad.
`build.js` adds the clock and the home bar. A picture from the simulator works too: leave `top` and `foot` out of
`shots.json` then. Use only the sample radios (`--samples`), a made-up callsign and place, and contacts whose callsigns
start with Q.

To send them, prepare a version first, then give [`app_store.py`](app_store.py) the folder that `build.js` has made:
`apps/ios/store/app_store.py pictures FOLDER`. A picture that is already there is not sent again.
