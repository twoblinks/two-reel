// Starts an animation's player (two-reel-web): the module `animation.js`
// that wasm-bindgen made of the animation's binary, whose `main` starts the
// player. Once it opened its window, `window.twoReel` holds its functions (`info`, `status`,
// `play`, `pause`, `toggle`, `seek`, `step`, `drawFrame`, `setSpeed`, `setLooping`,
// `setBackdrop`, `set`, `resetSettings`) and `setZoom`, and the page sends the event `two-reel-ready`
// (or `two-reel-failed`, with the error as `detail`) to its parent's window
// when it is in a frame, and to its own.
//
// Zoom: gpui draws at the device pixel ratio. A page that shows this one
// scaled (e.g. a gallery: a frame at the canvas size, scaled with CSS) sets
// the zoom to that scale, so that gpui draws at the pixels shown and the
// picture stays sharp. `?zoom=<factor>` sets it at the start.
//
// gpui takes the canvas's size in device pixels from the browser where it
// can (ResizeObserver's `devicePixelContentBoxSize`, Chromium and
// Firefox): that size ignores the zoom, so the player hides it, and gpui
// computes the size from CSS pixels times the (zoomed) ratio, as in
// Safari (at a fractional ratio, a canvas may come out a pixel off its
// device pixels). It reads both when the canvas changes size: a new zoom makes the
// body (and the canvas, its full size) a pixel shorter for one frame.

// How long the graphics may take to start (a software renderer is slow).
const START_LIMIT = 30_000;

const FUNCTIONS = [
  "info",
  "status",
  "play",
  "pause",
  "toggle",
  "seek",
  "step",
  "drawFrame",
  "setSpeed",
  "setLooping",
  "setBackdrop",
  "set",
  "resetSettings",
];

function announce(type, detail) {
  for (const target of new Set([window, window.parent])) {
    try {
      target.dispatchEvent(new CustomEvent(type, { detail }));
    } catch {
      // A parent of another origin: it cannot use the player anyway.
    }
  }
}

function positive(value) {
  const factor = Number(value);
  return factor > 0 && Number.isFinite(factor) ? factor : undefined;
}

let zoom = positive(new URLSearchParams(location.search).get("zoom")) ?? 1;

async function start() {
  // The browser's own getter: on the window itself (Chromium) or its
  // prototype.
  const native =
    Object.getOwnPropertyDescriptor(window, "devicePixelRatio") ??
    Object.getOwnPropertyDescriptor(Window.prototype, "devicePixelRatio");
  if (!native?.get) throw new Error("the browser has no devicePixelRatio to zoom");
  Object.defineProperty(window, "devicePixelRatio", {
    configurable: true,
    get: () => native.get.call(window) * zoom,
  });
  if (typeof ResizeObserverEntry !== "undefined") {
    delete ResizeObserverEntry.prototype.devicePixelContentBoxSize;
  }

  // After the zoom: gpui reads the ratio when it starts.
  const player = await import("./animation.js");
  await player.default();
  // The window opens once the graphics started; gpui says nothing when
  // they cannot (no WebGPU, no WebGL2), so the wait has a limit.
  let timer;
  const limit = new Promise((_, reject) => {
    timer = setTimeout(
      () => reject(new Error(`no window after ${START_LIMIT / 1000} s: no WebGPU or WebGL2?`)),
      START_LIMIT,
    );
  });
  try {
    await Promise.race([player.ready(), limit]);
  } finally {
    clearTimeout(timer);
  }
  const info = JSON.parse(player.info());
  const api = Object.fromEntries(FUNCTIONS.map((name) => [name, player[name]]));
  api.setZoom = (factor) => {
    const value = positive(factor);
    if (value === undefined) throw new Error("setZoom: the factor must be a number above 0");
    if (value === zoom) return;
    zoom = value;
    // gpui reads the ratio again when the canvas changes size.
    // Back a frame later: animation frame callbacks run before the
    // ResizeObserver's, which would see no change within one frame.
    document.body.style.height = "calc(100% - 1px)";
    requestAnimationFrame(() =>
      requestAnimationFrame(() => (document.body.style.height = "")),
    );
  };
  window.twoReel = api;
  document.title = info.title;
}

start().then(
  () => announce("two-reel-ready"),
  (error) => {
    console.error("two-reel-web:", error);
    announce("two-reel-failed", String(error));
  },
);
