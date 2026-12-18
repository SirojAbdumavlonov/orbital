import { describe, expect, it } from "vitest";
import { addReport, crashMessage, codePlaces, crashReport, errorParts, safeMessage } from "./crash";

const err = (E: ErrorConstructor, message: string, stack: string) => Object.assign(new E(message), { stack });

describe("crash reports", () => {
  it("keep messages made only of code", () => {
    for (const m of [
      "Cannot read properties of undefined (reading 'filter')",
      "undefined is not an object (evaluating 'e.files.map')",
      "t.usedBy is not iterable",
      "Maximum call stack size exceeded",
    ]) expect(safeMessage(m)).toBe(m);
  });

  it("leave out anything that could carry data", () => {
    for (const m of [
      `Unexpected token 'h', "hunter2" is not valid JSON`,
      "Cannot use 'in' operator to search for 'a' in DB_PASSWORD=hunter2",
      "Cannot read properties of undefined (reading 'prod-db.example.com')",
      "couldn't parse admin:hunter2@203.0.113.7",
      "Invalid URL: https://user:pw@example.com",
      "hunter2 secret is not defined",
      "Maximum call stack size exceeded hunter2",
    ]) expect(safeMessage(m)).toBeNull();
  });

  it("keep only the safe start of React and loading errors", () => {
    expect(safeMessage("Minified React error #31; visit https://reactjs.org/docs/error-decoder.html?invariant=31&args[]=hunter2")).toBe("Minified React error #31");
    expect(safeMessage("Failed to fetch dynamically imported module: http://localhost/assets/x.js?t=1")).toBe("Failed to fetch dynamically imported module");
  });

  it("find places in Orbital's own code in every engine's stacks", () => {
    expect(codePlaces("TypeError: x\n    at Foo (http://tauri.localhost/assets/DockerView-a1_B.js:1:234)\n    at http://tauri.localhost/assets/index-b2.js:2:9", "x")).toEqual(["DockerView-a1_B.js:1:234", "index-b2.js:2:9"]);
    expect(codePlaces("Foo@tauri://localhost/assets/index-b2.js:40:17\n@tauri://localhost/assets/index-b2.js:40:17", "")).toEqual(["index-b2.js:40:17"]);
    expect(codePlaces("at Foo (http://localhost:1420/src/views/DockerView.tsx?t=17:8:3)", "")).toEqual(["DockerView.tsx:8:3"]);
    expect(codePlaces("at https://user.github.io/orbital/assets/a.js:1:2", "")).toEqual(["a.js:1:2"]);
  });

  it("never take places out of the message or the server's paths", () => {
    const message = "bad line https://secret.example.com/src/key.js:1:2";
    expect(codePlaces(`Error: ${message}\n    at X (tauri://localhost/assets/i.js:1:2)`, message)).toEqual(["i.js:1:2"]);
    expect(codePlaces("/srv/app/src/secret.js:1:2", "")).toEqual([]);
  });

  it("say what happened without private data", () => {
    const r = crashReport("Docker", err(SyntaxError, `"hunter2" is not valid JSON`, `SyntaxError: "hunter2" is not valid JSON\n    at P (tauri://localhost/assets/D.js:3:4)`));
    expect(r).toContain("The Docker page stopped working.");
    expect(r).toContain("SyntaxError (its message is left out");
    expect(r).toContain("D.js:3:4");
    expect(r).not.toContain("hunter2");
    const named = Object.assign(new Error("x"), { name: "hunter2" });
    expect(crashReport("Files", named)).not.toContain("hunter2");
  });

  it("cope with anything thrown", () => {
    expect(errorParts("plain").message).toBe("plain");
    expect(errorParts(null).message).toBe("null");
    expect(errorParts({ kind: "NotFound", message: "gone" }).message).toBe("gone");
    expect(errorParts(Object.create(null)).name).toBe("Error");
  });

  it("keep what's already typed in the feedback draft", () => {
    expect(addReport("", "R")).toBe("R");
    expect(addReport("my idea", "R")).toBe("my idea\n\nR");
    expect(addReport("my idea\n\nR", "R")).toBe("my idea\n\nR");
    expect(addReport("x".repeat(3999), "R")).toBe("x".repeat(3999));
  });
});

describe("the message a crash sends", () => {
  it("adds what the user said to the report", () => {
    const m = crashMessage("Docker", new TypeError("x is undefined"), "opening   the logs\nof a container");
    expect(m).toContain("What I was doing: opening the logs of a container");
    expect(m).toContain("The Docker page stopped working.");
  });
  it("says so when nothing was written, and stays within the limit", () => {
    expect(crashMessage("Docker", new Error("secret path /home/me"), "")).toContain("(not said)");
    expect(crashMessage("Docker", new Error("a"), "x".repeat(9000), 300).length).toBeLessThanOrEqual(300);
  });
});
