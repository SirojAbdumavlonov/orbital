import { describe, expect, it } from "vitest";
import { nginxHint } from "./nginxHint";

describe("nginxHint", () => {
  it("explains a permission error from the real output", () => {
    const out = `2026/12/06 08:35:49 [warn] 477704#477704: the "user" directive makes sense only if the master process runs with super-user privileges, ignored in /etc/nginx/nginx.conf:1
nginx: the configuration file /etc/nginx/nginx.conf syntax is ok
2026/12/06 08:35:49 [emerg] 477704#477704: open() "/run/nginx.pid" failed (13: Permission denied)
nginx: configuration file /etc/nginx/nginx.conf test failed`;
    expect(nginxHint(out)).toMatch(/sudo permission/);
  });
  it("names the other common causes", () => {
    expect(nginxHint('[emerg] unknown directive "servr" in /etc/nginx/sites-enabled/a:3')).toMatch(/mistake/);
    expect(nginxHint("[emerg] bind() to 0.0.0.0:80 failed (98: Address already in use)")).toMatch(/port/);
    expect(nginxHint('[emerg] cannot load certificate "/etc/letsencrypt/live/example.com/fullchain.pem": BIO_new_file() failed')).toMatch(/certificate/);
    expect(nginxHint("bash: nginx: command not found")).toMatch(/isn't installed/);
  });
  it("says nothing for output it doesn't know", () => {
    expect(nginxHint("")).toBeNull();
    expect(nginxHint("all fine")).toBeNull();
  });
});
