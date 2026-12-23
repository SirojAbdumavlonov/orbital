import { describe, expect, it } from "vitest";
import type { FirewalldStatus, FirewalldZone } from "./api";
import { shownZones, zoneRows } from "./firewall";

const zone = (name: string, over: Partial<FirewalldZone> = {}): FirewalldZone => ({ name, target: "default", interfaces: [], sources: [], services: [], ports: [], richRules: [], ...over });

describe("firewalld zones", () => {
  it("shows the zones in use, the connection's own first", () => {
    const st = { zone: "public", defaultZone: "public", zones: [zone("block"), zone("drop", { sources: ["203.0.113.9"] }), zone("public"), zone("work")] } as unknown as FirewalldStatus;
    expect(shownZones(st).map((z) => z.name)).toEqual(["public", "drop"]);
  });
  it("reads the rules it can and shows the rest as they are", () => {
    const odd = 'rule family="ipv4" source ipset="bad" drop';
    const rows = zoneRows(
      zone("public", {
        services: ["ssh"],
        ports: ["8080/tcp"],
        richRules: ['rule family="ipv4" source address="10.0.0.0/8" port port="5432" protocol="tcp" accept', 'rule port port="25" protocol="tcp" drop', odd],
      }),
      { ssh: ["22/tcp"] },
    );
    expect(rows.map((r) => [r.what, r.action, r.from])).toEqual([
      ["ssh (22/tcp)", "Allow", "Anywhere"],
      ["8080/tcp", "Allow", "Anywhere"],
      ["5432/tcp", "Allow", "10.0.0.0/8"],
      ["25/tcp", "Drop", "Anywhere"],
      [odd, "Rule", ""],
    ]);
  });
});
