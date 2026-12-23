import { describe, expect, it } from "vitest";
import { movers } from "./makeRoom";

describe("what glides when a banner comes or goes", () => {
  it("takes the siblings that are in the layout", () => expect(movers([1, 2, 3, 4], (n) => n % 2 === 0)).toEqual([2, 4]));
  it("leaves a long list alone", () => expect(movers(Array.from({ length: 41 }, (_, i) => i), () => true)).toEqual([]));
});
