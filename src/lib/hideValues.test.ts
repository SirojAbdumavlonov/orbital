import { describe, expect, it } from "vitest";
import { hideValues, holdsSecrets } from "./hideValues";

describe("hiding values", () => {
  it("knows the files", () => {
    for (const n of [".env", ".env.production", "app.env", ".pgpass", "secrets.yml", "server.key", "id_ed25519", "credentials"]) expect(holdsSecrets(n), n).toBe(true);
    for (const n of [".env.example", "id_ed25519.pub", "nginx.conf", "environment.md", "keys.md"]) expect(holdsSecrets(n), n).toBe(false);
  });
  it("keeps names and comments, never a value", () => {
    const t = hideValues("# database\nDB_PASSWORD=hunter2\nexport KEY='a b'\nurl: https://u:p@db\nEMPTY=\nhost:5432:db:me:pw1\njust-a-token\n");
    expect(t).toContain("# database\nDB_PASSWORD=••••••••\nexport KEY=••••••••\nurl: ••••••••\nEMPTY=\n");
    for (const s of ["hunter2", "a b", "u:p", "pw1", "just-a-token"]) expect(t).not.toContain(s);
  });
  it("hides a whole private key", () => {
    const t = hideValues("-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNz\nAAAA==\n-----END OPENSSH PRIVATE KEY-----\n");
    expect(t).not.toContain("b3Blbn");
    expect(t).toContain("BEGIN OPENSSH");
  });
});
