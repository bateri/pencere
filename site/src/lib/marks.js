// The marks of the two places a program and its view are in: a server (or this machine, where the
// program was started) and a terminal. Drawn in the line of the text around them (currentColor).
export const SERVER = `<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="4" y="4" width="16" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="16" height="6.5" rx="1.5"/><path d="M7.5 7.25h2M7.5 16.75h2"/></svg>`;
export const TERMINAL = `<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4.5" width="18" height="15" rx="3"/><path d="M7 10l3 2.5L7 15M12.5 15h4"/></svg>`;
// The files of an app, and the one file it is built into.
export const FILES = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 3.5h7l4 4V17a1.5 1.5 0 0 1-1.5 1.5H8A1.5 1.5 0 0 1 6.5 17V5A1.5 1.5 0 0 1 8 3.5z"/><path d="M15 3.5V7.5h4M4.5 7v12A1.5 1.5 0 0 0 6 20.5h9"/></svg>`;
export const FILE = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3z"/><path d="M4 7.5l8 4.5 8-4.5M12 12v9"/></svg>`;
// The marks of what a view can do that has no picture of its own (src/lib/gallery.js), by name.
export const ABLE = {
  files: `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 3.5h6.5l4.5 4.5v11a1.5 1.5 0 0 1-1.5 1.5H7A1.5 1.5 0 0 1 5.5 19V5A1.5 1.5 0 0 1 7 3.5z"/><path d="M13.5 3.5V8H18M12 11.5v6M9.5 15l2.5 2.5 2.5-2.5"/></svg>`,
  browser: `<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4.5" width="18" height="15" rx="2.5"/><path d="M3 9h18M6 6.75h.01M8.5 6.75h.01"/><circle cx="12" cy="14.25" r="3"/><path d="M9 14.25h6M12 11.25c1 .9 1.4 1.9 1.4 3s-.4 2.1-1.4 3c-1-.9-1.4-1.9-1.4-3s.4-2.1 1.4-3z"/></svg>`,
  motion: `<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="13" y="7" width="8" height="10" rx="2"/><path d="M3 9h6M5 12h5M3 15h6"/></svg>`,
  sound: `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5H4z"/><path d="M15.5 9a4.2 4.2 0 0 1 0 6M18 6.5a7.8 7.8 0 0 1 0 11"/></svg>`,
  haptic: `<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="5" width="12" height="14" rx="2.5"/><path d="M3 9v6M21 9v6M12 10.5v3"/></svg>`,
  reader: `<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="5.5" r="1.75"/><path d="M5 9l7 1.5L19 9M12 10.5v4M12 14.5L9 20M12 14.5l3 5.5"/></svg>`,
  carry: `<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3.5" y="3.5" width="11" height="11" rx="2"/><path d="M14.5 9.5H18a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2h-6.5a2 2 0 0 1-2-2v-3.5"/><path d="M12 12l5 5M17 13.5V17h-3.5"/></svg>`,
  commands: `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 6.5A2.5 2.5 0 1 0 6.5 9H9V6.5zM15 6.5A2.5 2.5 0 1 1 17.5 9H15V6.5zM9 17.5A2.5 2.5 0 1 1 6.5 15H9v2.5zM15 17.5a2.5 2.5 0 1 0 2.5-2.5H15v2.5zM9 9h6v6H9z"/></svg>`,
};
