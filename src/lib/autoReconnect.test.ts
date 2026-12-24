import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("sonner", () => ({ toast: Object.assign(() => {}, { success() {}, error() {}, info() {} }) }));
// A window that can be selected or not, and servers that answer or not.
const heard: Record<string, (() => void)[]> = {};
const listen = (e: string, f: () => void) => void (heard[e] ??= []).push(f);
let selected = true;
const kept = new Map<string, string>();
vi.stubGlobal("localStorage", { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v), removeItem: (k: string) => void kept.delete(k) });
vi.stubGlobal("document", { addEventListener: listen, removeEventListener: () => {}, visibilityState: "visible", hasFocus: () => selected, documentElement: { dataset: {}, style: { setProperty() {} }, setAttribute() {} } });
vi.stubGlobal("window", { addEventListener: listen, removeEventListener: () => {}, setTimeout: (...a: Parameters<typeof setTimeout>) => setTimeout(...a) });
const fire = (e: string) => { for (const f of heard[e] ?? []) f(); };
const select = (on: boolean) => { selected = on; fire(on ? "focus" : "blur"); };

let answer: () => unknown = () => { throw { kind: "Timeout", message: "no answer" }; };
let connects: string[] = [];
let n = 0;
vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {},
  invoke: vi.fn(async (cmd: string, args: any) => {
    if (cmd === "connect") { connects.push(args.profileId); return answer(); }
    if (cmd === "list_dir" && String(args.sessionId).startsWith("old")) throw { kind: "NotConnected", message: "lost", data: null };
    return null;
  }),
}));

const { useStore } = await import("../store");
const { api } = await import("./api");
const { nextTry, onScreen } = await import("./onScreen");

const info = (id: string, p: string) => ({ id, profileId: p, label: p, home: "/root", hasSystemd: true, dockerVersion: null, elevation: null, via: [], connectedAt: "", protocol: "sftp" });
const session = (id: string, p: string, lost: boolean) => ({ uiKey: id, info: info(id, p), profile: { id: p, name: p }, tab: "files", cwd: "/", files: [], activeFile: null, terminals: [], activeTerminal: null, lost, tools: null, toolTabs: [] });
/** Two servers, a in front and b behind it. */
function open(lost: boolean) {
  const a = `old-a${++n}`, b = `old-b${n}`;
  useStore.setState({ sessions: { [a]: session(a, "a", lost), [b]: session(b, "b", lost) } as any, order: [a, b], active: a, globalView: null, wsShown: null, prompt: null, connecting: {} });
  return { a, b };
}
const works = () => { const p = connects[connects.length - 1]; return info(`new-${p}${++n}`, p); };
const lostNow = () => Object.values(useStore.getState().sessions).filter((s) => s.lost).map((s) => s.profile.id);

beforeEach(() => {
  vi.useFakeTimers();
  selected = true;
  answer = () => { throw { kind: "Timeout", message: "no answer" }; };
  useStore.setState({ sessions: {}, order: [], active: null });
  connects = [];
});
afterEach(() => { useStore.setState({ sessions: {}, order: [], active: null }); vi.useRealTimers(); });

describe("a lost server", () => {
  it("is tried until it answers, only the one on screen", async () => {
    open(true);
    await vi.advanceTimersByTimeAsync(1);
    expect(connects).toEqual(["a"]);
    await vi.advanceTimersByTimeAsync(15_000 + 30_000);
    expect(connects).toEqual(["a", "a", "a"]);
    answer = works;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(lostNow()).toEqual(["b"]);
    await vi.advanceTimersByTimeAsync(600_000);
    expect(connects.length).toBe(4);
  });

  it("waits while the window isn't selected, and is tried at once on return", async () => {
    selected = false;
    open(true);
    await vi.advanceTimersByTimeAsync(600_000);
    expect(connects).toEqual([]);
    answer = works;
    select(true);
    await vi.advanceTimersByTimeAsync(1);
    expect(connects).toEqual(["a"]);
    expect(lostNow()).toEqual(["b"]);
  });

  it("stops being tried when the window or the server is left", async () => {
    const { b } = open(true);
    await vi.advanceTimersByTimeAsync(1);
    select(false);
    await vi.advanceTimersByTimeAsync(600_000);
    expect(connects).toEqual(["a"]);
    answer = works;
    useStore.getState().setActive(b);
    select(true);
    await vi.advanceTimersByTimeAsync(1);
    expect(connects).toEqual(["a", "b"]);
    expect(lostNow()).toEqual(["a"]);
  });

  it("isn't tried again when only the user can answer", async () => {
    answer = () => { throw { kind: "AuthFailed", message: "no", data: {} }; };
    open(true);
    await vi.advanceTimersByTimeAsync(600_000);
    select(false);
    select(true);
    await vi.advanceTimersByTimeAsync(600_000);
    expect(connects).toEqual(["a"]);
    expect(Object.values(useStore.getState().sessions)[0].needsUser).toBe(true);
  });
});

describe("a call that finds its connection gone", () => {
  it("reconnects the server on screen", async () => {
    const { a } = open(false);
    answer = works;
    await expect(api.listDir(a, "/")).resolves.toBe(null);
    expect(connects).toEqual(["a"]);
  });

  it("only marks a server in the background as lost", async () => {
    const { b } = open(false);
    answer = works;
    await expect(api.listDir(b, "/")).rejects.toMatchObject({ kind: "NotConnected" });
    await vi.advanceTimersByTimeAsync(600_000);
    expect(connects).toEqual([]);
    expect(lostNow()).toEqual(["b"]);
  });

  it("goes over to the slower tries when the quick ones fail", async () => {
    const { a } = open(false);
    const call = expect(api.listDir(a, "/")).rejects.toMatchObject({ kind: "NotConnected" });
    await vi.advanceTimersByTimeAsync(13_000);
    await call;
    expect(connects.length).toBe(3);
    await vi.advanceTimersByTimeAsync(14_000);
    expect(connects.length).toBe(3);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(connects.length).toBe(4);
  });
});

it("Reconnect clicked by the user makes one connection", async () => {
  const { a } = open(false);
  answer = works;
  const job = useStore.getState().reconnect(a);
  await vi.advanceTimersByTimeAsync(1000);
  await job;
  expect(connects).toEqual(["a"]);
});

it("a workspace on screen counts for the servers in it", () => {
  const s = session("s1", "a", true);
  const at = { active: "s1", globalView: null, wsShown: null };
  expect(onScreen(at, s, [])).toBe(true);
  expect(onScreen({ ...at, globalView: "settings" }, s, [])).toBe(false);
  expect(onScreen({ ...at, wsShown: "w" }, s, ["b"])).toBe(false);
  expect(onScreen({ ...at, active: null, wsShown: "w" }, s, ["a", "b"])).toBe(true);
});

it("tries less and less often", () => {
  expect([1, 2, 3, 50].map(nextTry)).toEqual([15, 30, 60, 60]);
});
