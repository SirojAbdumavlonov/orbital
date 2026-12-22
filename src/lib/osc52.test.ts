import { expect, it } from "vitest";
import { copiedPreview, MAX_OSC52, parseOsc52 } from "./osc52";

const b64 = (s: string) => btoa(String.fromCharCode(...new TextEncoder().encode(s)));

it("takes the text a program copies, in any language", () => {
  expect(parseOsc52(`c;${b64("systemctl status nginx")}`)).toBe("systemctl status nginx");
  expect(parseOsc52(`;${b64("salom, привет\n")}`)).toBe("salom, привет\n");
});

it("never answers a read, and drops what isn't text", () => {
  expect(parseOsc52("c;?")).toBeNull();
  expect(parseOsc52("c;")).toBeNull();
  expect(parseOsc52("c;not base64!")).toBeNull();
  expect(parseOsc52("x;aGk=")).toBeNull();
  expect(parseOsc52("aGk=")).toBeNull();
  expect(parseOsc52(`c;${"A".repeat(MAX_OSC52 + 4)}`)).toBeNull();
  expect(parseOsc52("c;//79")).toBeNull();
});

it("previews the first line", () => {
  expect(copiedPreview("one\ntwo\n")).toBe("one (+1 more lines)");
  expect(copiedPreview("a".repeat(80))).toBe(`${"a".repeat(60)}…`);
});
