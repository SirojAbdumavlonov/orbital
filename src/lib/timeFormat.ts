// Settings → Appearance → Clock: 12-hour or 24-hour times everywhere, or the system's choice.
// Times are formatted in many places with toLocaleString/toLocaleTimeString; rather than
// thread a setting through each, those two methods get the hour cycle added when the
// caller didn't ask for one itself. Dates without a time are unaffected.

export type Clock = "system" | "12" | "24";

/** The options to use: the caller's, plus the chosen hour cycle unless they set one. Pure; tested. */
export function withClock(options: Intl.DateTimeFormatOptions | undefined, clock: Clock): Intl.DateTimeFormatOptions | undefined {
  if (clock === "system") return options;
  if (options && ("hour12" in options || "hourCycle" in options)) return options;
  return { ...options, hourCycle: clock === "12" ? "h12" : "h23" };
}

let clock: Clock = "system";
let installed = false;

/** Sets the clock used from now on (called when the setting changes). */
export function setClock(next: Clock) {
  clock = next;
  if (installed || next === "system") return;
  installed = true;
  const proto = Date.prototype;
  const toLocaleString = proto.toLocaleString;
  const toLocaleTimeString = proto.toLocaleTimeString;
  proto.toLocaleString = function (this: Date, locales?: Intl.LocalesArgument, options?: Intl.DateTimeFormatOptions) {
    return toLocaleString.call(this, locales, withClock(options, clock));
  } as typeof proto.toLocaleString;
  proto.toLocaleTimeString = function (this: Date, locales?: Intl.LocalesArgument, options?: Intl.DateTimeFormatOptions) {
    return toLocaleTimeString.call(this, locales, withClock(options, clock));
  } as typeof proto.toLocaleTimeString;
}
