import { expect, it } from "vitest";
import { sameMachine } from "./sameMachine";

it("a reconnect is the same machine whoever signs in, unless the address changed", () => {
  const at = (label: string, protocol: "sftp" | "ftp" = "sftp") => ({ label, protocol }) as Parameters<typeof sameMachine>[0];
  expect(sameMachine(at("ann@web.example.com:22"), at("root@WEB.example.com:22"))).toBe(true);
  expect(sameMachine(at("ann@web.example.com:22"), at("ann@203.0.113.7:22"))).toBe(false);
  expect(sameMachine(at("ann@web.example.com:22"), at("ann@web.example.com:22", "ftp"))).toBe(false);
});
