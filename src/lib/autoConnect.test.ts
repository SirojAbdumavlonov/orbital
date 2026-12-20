import { describe, expect, it } from "vitest";
import { isFreshInstall, placesToReopen, wantsAutoConnect } from "./autoConnect";

describe("auto connect", () => {
  it("a server's own choice beats the default", () => {
    expect(wantsAutoConnect(true, false)).toBe(true);
    expect(wantsAutoConnect(false, true)).toBe(false);
    expect(wantsAutoConnect(null, true)).toBe(true);
    expect(wantsAutoConnect(null, false)).toBe(false);
  });
  it("reopens only the chosen places", () => {
    const places = [{ profileId: "a" }, { profileId: "b" }, { profileId: "c" }];
    const own = (id: string) => (id === "a" ? true : id === "b" ? false : null);
    expect(placesToReopen(places, own, false).map((p) => p.profileId)).toEqual(["a"]);
    expect(placesToReopen(places, own, true).map((p) => p.profileId)).toEqual(["a", "c"]);
  });
  it("tells a first start from a later one", () => {
    expect(isFreshInstall([])).toBe(true);
    expect(isFreshInstall(["theme", "other"])).toBe(true);
    expect(isFreshInstall(["orbital.lastSession"])).toBe(false);
  });
});
