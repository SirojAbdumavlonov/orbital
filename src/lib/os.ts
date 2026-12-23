// Which system this is. On its own, so that anything can use it without importing the rest.
const ua = typeof navigator === "undefined" ? "" : `${navigator.platform} ${navigator.userAgent}`;
export const isMac = /Mac/i.test(ua);
export const isWindows = /Win/i.test(ua);
