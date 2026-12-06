import { describe, expect, it } from "vitest";
import { problemHint, withHint } from "./problemHint";

describe("problemHint", () => {
  it("explains each service's common failure and what to do in Orbital", () => {
    const cases: [Parameters<typeof problemHint>[0], string, RegExp][] = [
      ["docker", "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?", /Docker isn't running.*Services/],
      ["docker", "permission denied while trying to connect to the Docker daemon socket at unix:///var/run/docker.sock", /admin access/],
      ["docker", "Error response from daemon: pull access denied for acme/app, repository does not exist", /image/],
      ["firewall", "ERROR: You need to be root to run this script", /root/],
      ["fail2ban", "ERROR   Failed to access socket path: /var/run/fail2ban/fail2ban.sock. Is fail2ban running?", /Start fail2ban/],
      ["database", 'psql: error: connection to server on socket "/var/run/postgresql/.s.PGSQL.5432" failed: No such file or directory', /isn't running/],
      ["database", 'FATAL:  password authentication failed for user "postgres"', /admin account/],
      ["redis", "NOAUTH Authentication required.", /password/],
      ["apache", "AH00526: Syntax error on line 12 of /etc/apache2/sites-enabled/a.conf", /mistake/],
      ["haproxy", "[ALERT] (1) : parsing [/etc/haproxy/haproxy.cfg:20] : unknown keyword", /refused its configuration/],
      ["certbot", "too many certificates (5) already issued for this exact set of domains", /limiting/],
      ["certbot", "DNS problem: NXDOMAIN looking up A for example.com", /Domains page/],
      ["sshd", "/etc/ssh/sshd_config line 4: Bad configuration option: PermitRoot", /mistake/],
      ["nginx", '[emerg] open() "/run/nginx.pid" failed (13: Permission denied)', /sudo permission/],
    ];
    for (const [service, text, expected] of cases) expect(problemHint(service, text), text).toMatch(expected);
  });
  it("falls back to general reasons, and to nothing", () => {
    expect(problemHint("stacks", "write /var/lib/x: no space left on device")).toMatch(/disk is full/);
    expect(problemHint("stacks", "Permission denied")).toMatch(/sudo/);
    expect(problemHint("docker", "")).toBeNull();
    expect(problemHint("docker", "something unexpected")).toBeNull();
  });
  it("explains systemd failures and adds the reason under the raw text", () => {
    expect(problemHint("systemd", "Failed to start nginx.service: Interactive authentication required.")).toMatch(/admin access/);
    expect(problemHint("systemd", "Job for app.service failed because the control process exited with error code.")).toMatch(/Logs pane/);
    expect(problemHint("systemd", "Failed to start x.service: Unit x.service not found.")).toMatch(/doesn't know/);
    expect(withHint("systemd", "Unit x.service is masked.")).toMatch(/^Unit x.service is masked\.\n\n.*Unmask|unmask/);
    expect(withHint("systemd", "odd")).toBe("odd");
  });
});
