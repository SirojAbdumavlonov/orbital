import { describe, expect, it } from "vitest";
import { pathsIn } from "./pathLinks";

const paths = (t: string) => pathsIn(t, "/home/me").map((h) => h.path);

describe("paths in a terminal", () => {
  it("finds them, with the line after a colon", () => {
    expect(pathsIn('nginx: [emerg] unexpected "}" in /etc/nginx/sites-enabled/shop:12', "/home/me")).toEqual([
      { start: 33, end: 65, path: "/etc/nginx/sites-enabled/shop", line: 12 },
    ]);
    expect(paths("-rw-r--r-- 1 me me 5 ~/app/.env and '/srv/shop/'.")).toEqual(["/home/me/app/.env", "/srv/shop"]);
    expect(paths("open /var/log/syslog.")).toEqual(["/var/log/syslog"]);
    expect(paths("--config=/etc/app.conf")).toEqual(["/etc/app.conf"]);
  });
  it("leaves web addresses, options and devices alone", () => {
    for (const t of ["https://example.com/a/b", "a/b c/d", "and / or", "2>/dev/null", "10/12/2026", "// comment", "~/", "me@web:~/x$"]) {
      expect(paths(t).filter((p) => p !== "/home/me/x"), t).toEqual([]);
    }
  });
});
